"""Only on a blank ARM64 VM. Exercise three local provider profiles against a synthetic peer."""
import json
import hashlib
from http.server import HTTPServer, BaseHTTPRequestHandler
from pathlib import Path
import threading
import time
from guest_client import Client


def require(ok, message):
    if not ok:
        raise RuntimeError(message)


PROMPT = "For this device please acknowledge the current alert now"
TITLE = "Workshop countdown"
MODEL = "workshop-local"
DENIED = "Open and change settings on the device. Momo can only read their status."


class Mock(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def respond(self, body):
        data = json.dumps(body).encode()
        self.send_response(200)
        self.send_header("Content-Length", str(len(data)))
        self.send_header("Content-Type", "application/json")
        self.send_header("Connection", "close")
        self.end_headers()
        self.wfile.write(data)

    def check_request(self, method):
        require(self.client_address[0]=="127.0.0.1", "loopback only")
        require(not self.headers.get("Authorization") and not self.headers.get("x-api-key"), "unexpected credentials")
        self.server.received.append(method)

    def do_GET(self):
        self.check_request("models")
        require(self.path=="/v1/models", "unexpected model endpoint")
        self.respond({"data":[{"id":MODEL},{"id":"workshop-small"}]})

    def do_POST(self):
        self.check_request("chat")
        require(self.path=="/v1/chat/completions", "unexpected chat endpoint")
        size=int(self.headers["Content-Length"])
        require(0<size<500000,"request length")
        data=json.loads(self.rfile.read(size))
        require(data.get("model")==MODEL and PROMPT in json.dumps(data["messages"]), "wrong active model")
        require(TITLE not in json.dumps(data["messages"]), "unrequested notification body")
        tool,=data["tools"]
        function=tool["function"]
        require(function["name"]=="os_control", "unexpected function")
        menu=function["parameters"]["properties"]["action"]["enum"]
        require("ack_current" in menu and not set(menu).intersection({"volume","mic","model","provider","restore"}),
                "settings in model choices")
        arguments=self.server.proposal
        require(arguments is not None, "unexpected completion")
        self.server.proposal=None
        call={"id":"work_"+str(len(self.server.received)), "type":"function",
              "function":{"name":"os_control","arguments":json.dumps(arguments)}}
        self.respond({"choices":[{"message":{"role":"assistant","content":None,"tool_calls":[call]}}]})


class Peer(HTTPServer):
    def handle_error(self, *args):
        self.bad=True


def main(provider):
    require("deskpet.owner_check=1" in Path("/proc/cmdline").read_text().split(),"VM flag")
    require(provider in ("lmstudio","ollama","gateway"),"private test profile")
    require([n.name for n in Path("/sys/class/net").iterdir()]==["lo"], "external interface")
    client=Client()
    for _ in range(150):
        if Path("/run/deskpet-session/momo.sock").is_socket() and client.request("health").get("display"):
            break
        time.sleep(.6)
    else:
        raise RuntimeError("no panel")

    def action(op, **values):
        result=client.request("action",dict(action=op,**values))
        require(result.get("ok"),"request "+op)
        return result

    before=client.request("state")
    require(before["version"]=="1.0.5" and not before["simulator"] and not before["setup"]
            and not before["items"] and not before["history"],"new test device")
    action("setup")
    with Peer(("127.0.0.1",0),Mock) as peer:
        peer.bad=False
        peer.received=[]
        peer.proposal=None
        worker=threading.Thread(target=peer.serve_forever,daemon=True)
        worker.start()
        # Owner setup uses the manual channel once, before any chat turn.
        url="http://127.0.0.1:"+str(peer.server_port)+"/v1"
        request=dict(provider=provider,auth="none",model=MODEL,base_url=url)
        grant=action("ai_apply",ai=request)["pending"]
        require(grant["kind"]=="ai","provider confirmation")
        action("confirm",id=grant["id"],allow=True)
        cfg=client.request("state")["config"]
        require(not cfg["share"] and not cfg["mic"] and cfg["ai"]["provider"]==provider,"manual profile")
        action("settings",values={"share":True,"language":"en","volume":50})
        cfg=client.request("state")["config"]
        require(cfg["share"] and not cfg["mic"] and cfg["volume"]==50 and cfg["ai"]["model"]==MODEL,"fixture")
        settings=Path("/var/lib/deskpet/settings.json")
        original=settings.read_bytes()
        votes=set()
        records=[]

        def state():
            current=client.request("state")
            require(not peer.bad, "unexpected peer request")
            require(current["config"]==cfg and settings.read_bytes()==original, "changed preferences")
            require(not current["cameraActive"] and not current["voice"], "unexpected media")
            return current

        def chat(name, text, approval=None, proposal=None, expected_http=None):
            peer.proposal=proposal
            at=len(peer.received)
            action("chat",text=text)
            until=time.monotonic()+25
            voted=False
            while time.monotonic()<until:
                s=state()
                p=s["pending"]
                if p and not voted:
                    require(approval is not None and p["id"] not in votes and p["kind"]=="system",
                            "unexpected review "+name)
                    if proposal is not None:
                        require(proposal=={"action":"ack_current"} and TITLE in p["detail"],"wrong confirmation")
                    votes.add(p["id"])
                    action("confirm",id=p["id"],allow=approval)
                    voted=True
                if not s["busy"]:
                    break
                time.sleep(.16)
            else:
                raise RuntimeError("timeout "+name)
            require(voted==(approval is not None) and not s["pending"],"vote "+name)
            require(peer.proposal is None and peer.received[at:]==([] if expected_http is None else [expected_http]),
                    "wrong request count "+name)
            user,reply=s["history"][-2:]
            require(user["text"]==text and reply["role"]=="assistant" and reply["text"] and not reply["sources"],
                    "receipt "+name)
            records.append(dict(test=name,request=expected_http,approval=approval,unread=len(s["alerts"]),
                                replySha256=hashlib.sha256(reply["text"].encode("utf8")).hexdigest()))
            return reply["text"]

        for name, text in (("manual-volume","Set volume to 30%"), ("manual-settings","Open settings"),
                           ("manual-model","Change AI model to qwen-test")):
            require(chat(name,text)==DENIED, "setting was not handled locally")
        require("50%" in chat("read","What is the current volume?"), "local readback")
        chat("decline-list","Refresh the model list",False)
        listed=chat("list","Refresh the model list",True,expected_http="models")
        require(MODEL in listed and "workshop-small" in listed, "missing model names")
        chat("test","Test the AI connection",True,expected_http="models")
        action("planner",name="timer",arguments=dict(title=TITLE,seconds=1))
        for _ in range(90):
            if state()["alerts"]:
                break
            time.sleep(.2)
        require(len(state()["alerts"])==1,"timer")
        for name, instruction, vote in (
            ("different-preference",{"action":"volume","value":77},None),
            ("different-view",{"action":"open","value":"settings"},None),
            ("different-scope",{"action":"ack_all"},None),
            ("cancel",{"action":"ack_current"},False),
            ("approve",{"action":"ack_current"},True),
        ):
            answer=chat(name,PROMPT,vote,instruction,"chat")
            require(("Alert acknowledged." in answer)==(vote is True)
                    and len(state()["alerts"])==int(vote is not True),"decision "+name)
        peer.shutdown()
        worker.join(timeout=3)
        require(not worker.is_alive() and len(votes)==5 and len(peer.received)==7,"traffic or confirmation count")
        require(not state()["alerts"] and state()["items"][0]["done"], "timer completion")
        print("RULES_OK "+json.dumps(dict(profile=provider,peer="loopback fixture",requests=peer.received,
                                         noCredentials=True,preferencesUnchanged=True,turns=records),
                                    separators=(",",":")),flush=True)
