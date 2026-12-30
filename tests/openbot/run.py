#!/usr/bin/env python3
"""Offline end-to-end check. Launches a real local OpenBot graph, no personal profile or API."""
import argparse
import contextlib
import hashlib
import http.client
import http.server
import json
import os
from pathlib import Path
import secrets
import socket
import subprocess
import tempfile
import threading
import time


def check(condition, label):
    if not condition:
        raise RuntimeError(label)


def digest(f):
    with f.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def available(port=0):
    with socket.socket() as s:
        s.bind(("127.0.0.1", port))
        return s.getsockname()[1]


def clean(path):
    env = {k: os.environ[k] for k in ("SYSTEMROOT", "WINDIR", "SystemDrive", "COMSPEC", "LANG") if k in os.environ}
    env.update({key: str(path) for key in ("TMP", "TEMP", "TMPDIR", "HOME", "APPDATA", "LOCALAPPDATA", "USERPROFILE", "HF_HOME")})
    env.update(NODE_DISABLE_COMPILE_CACHE="1", HF_HUB_OFFLINE="1", NO_PROXY="127.0.0.1,localhost",
               PATH=str(Path(os.environ.get("SystemRoot", "/usr")) / ("System32" if os.name=="nt" else "bin")))
    return env


@contextlib.contextmanager
def child(argv, env, cwd):
    p = subprocess.Popen(argv, cwd=cwd, env=env, stdin=subprocess.DEVNULL,
                         stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                         creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
    try:
        yield p
    finally:
        if p.poll() is None:
            p.terminate()
            try:
                p.wait(8)
            except subprocess.TimeoutExpired:
                p.kill()
                p.wait(8)


def wait_http(p, port, route, headers=None):
    deadline = time.monotonic()+60
    while time.monotonic()<deadline:
        check(p.poll() is None, "test process quit at startup")
        conn = http.client.HTTPConnection("127.0.0.1", port, timeout=2)
        try:
            conn.request("GET", route, headers=headers or {})
            r = conn.getresponse()
            if r.status==200:
                return json.loads(r.read(16384))
        except (OSError, http.client.HTTPException):
            pass
        finally:
            conn.close()
        time.sleep(.1)
    raise RuntimeError("loopback startup timeout")


class ModelFixture(http.server.BaseHTTPRequestHandler):
    # No request body, HTTP headers, credentials or process state are logged.
    def log_message(self, *args):
        pass

    def do_POST(self):
        try:
            self.serve()
        except (BrokenPipeError, ConnectionError):
            return
        except Exception as ex:
            self.server.errors.append(str(ex)[:120])
            self.send_error(400)

    def serve(self):
        check(self.path=="/v1/chat/completions","wrong route")
        size=int(self.headers["content-length"])
        check(0<size<=786432,"bad input length")
        raw=self.rfile.read(size)
        check(self.server.token not in raw and self.server.token not in str(self.headers).encode(),"token exposed")
        check(not self.headers.get("Authorization") and not self.headers.get("x-openbot-agent-token"),"credential forwarded")
        data=json.loads(raw)
        check(data["stream"] and data["model"]=="momo-fixture","model pinned")
        rows=data["messages"]
        check(rows[0]["role"]=="system" and "DeskPet" in rows[0]["content"],"missing system role")
        names=[f["function"]["name"] for f in data.get("tools",[])]
        q=next(m["content"] for m in reversed(rows) if m["role"]=="user")
        action,tool,args,answer="greeting",None,{},"MOMO_OK"
        if "acknowledge the current alert" in q:
            action,tool,args="ack-current","os_control",{"action":"ack_current"}
        elif "open my tasks" in q:
            action,tool,args="mismatch","os_control",{"action":"volume","value":90}
        elif "clock for context" in q:
            if rows[-1]["role"]=="tool":
                check("time" in rows[-1]["content"] and rows[-1]["tool_call_id"]=="ask-clock","missing receipt")
                action,answer="readback","CLOCK_OK"
            else:
                action,tool="clock","clock"
        elif "afternoon" in q:
            action,tool="unlisted","confirm"
        elif "mountain" in q:
            action="cancel"
        if tool and action!="unlisted":
            check(tool in names,"tool not offered")
        if any("hidden-test-token" in str(x) for x in rows):
            raise RuntimeError("credential reached history")
        self.server.observations.append({"step":action,"offered":sorted(names),"rows":len(rows),"bytes":len(raw)})
        if action=="cancel":
            self.server.stopping.wait(10)
            return
        self.send_response(200)
        self.send_header("Content-Type","text/event-stream")
        self.send_header("Connection","close")
        self.end_headers()

        def chunk(delta, end=None):
            event={"id":"chatcmpl-lab", "object":"chat.completion.chunk","created":1800000000,
                   "model":"momo-fixture","choices":[{"index":0,"delta":delta,"finish_reason":end}]}
            self.wfile.write(("data: "+json.dumps(event)+"\n\n").encode())
            self.wfile.flush()
        chunk({"role":"assistant"})
        if tool:
            value=json.dumps(args)
            chunk({"tool_calls":[{"index":0,"id":"ask-"+tool,"type":"function","function":{"name":tool,"arguments":value[:1]}}]})
            chunk({"tool_calls":[{"index":0,"function":{"arguments":value[1:]}}]})
        else:
            chunk({"content":answer})
        chunk({},"tool_calls" if tool else "stop")
        self.wfile.write(b"data: [DONE]\n\n")
        self.wfile.flush()


@contextlib.contextmanager
def model_backend(a, env, folder, token, info):
    if a.llama:
        check(a.model is not None and a.model.is_file(),"model file missing")
        port=available()
        info.update(modelSha256=digest(a.model), modelServerSha256=digest(a.llama))
        argv=[a.llama,"--model",a.model,"--alias","qwen3-momo","--host","127.0.0.1","--port",str(port),
              "--offline","--no-webui","--no-ui-mcp-proxy","--no-slots","--device","none","--gpu-layers","0",
              "--prio","-1","--threads","4","--threads-batch","4","--threads-http","2","--parallel","1",
              "--ctx-size","16384","--batch-size","256","--ubatch-size","128","--cache-ram","0","--n-predict","180",
              "--reasoning","off","--temp","0","--seed","27","--jinja","--log-disable"]
        with child(argv,env,folder) as p:
            wait_http(p,port,"/health")
            yield port,"qwen3-momo"
    else:
        with http.server.ThreadingHTTPServer(("127.0.0.1",0),ModelFixture) as server:
            server.token=token.encode()
            server.stopping=threading.Event()
            server.errors=[]
            info["calls"]=server.observations=[]
            thread=threading.Thread(target=server.serve_forever,daemon=True)
            thread.start()
            try:
                yield server.server_port,"momo-fixture"
            finally:
                server.stopping.set()
                server.shutdown()
                thread.join(3)
                info["errors"]=server.errors


@contextlib.contextmanager
def engine(a, env, folder, token, port, model, engine_port):
    env={**env,"DESKPET_OPENBOT_TOKEN":token,"DESKPET_OPENBOT_PORT":str(engine_port),
         "DESKPET_OPENBOT_BASE_URL":f"http://127.0.0.1:{port}/v1","DESKPET_OPENBOT_MODEL":model}
    with child([a.node,"--no-warnings",a.worker],env,folder) as p:
        caps=wait_http(p,engine_port,"/capabilities",{"x-openbot-agent-token":token})
        check(caps["momo"]=={"version":1,"model":model},"capability mismatch")
        check(caps["custom"]["openbot.clientExecutedTools"]["version"]==1,"tools not delegated")
        yield p


def trial(a):
    t=time.monotonic()
    param="model" if a.llama else "fixture"
    info={"mode":param,"probeSha256":digest(a.probe),"workerSha256":digest(a.worker),
          "nodeSha256":digest(a.node),"endpoint":"loopback","ready":False}
    check(not a.out.exists(),"select a new report")
    a.out.parent.mkdir(parents=True,exist_ok=True)
    engine_port=available(a.port)
    token=secrets.token_urlsafe(32)
    with tempfile.TemporaryDirectory(prefix="deskpet-lab-") as temp:
        folder=Path(temp)
        env=clean(folder)
        with model_backend(a,env,folder,token,info) as (port,model):
            with engine(a,env,folder,token,port,model,engine_port) as p:
                test={**env,"DESKPET_QA_ENGINE_MODE":param,"DESKPET_QA_ENGINE_TOKEN":token,
                      "DESKPET_QA_ENGINE_PORT":str(engine_port)}
                result=subprocess.run([a.probe],cwd=folder,env=test,capture_output=True,timeout=720)
                check(p.poll() is None,"worker exited unexpectedly")
                check(token.encode() not in result.stdout+result.stderr,"credential in log")
                info["results"]=[json.loads(line) for line in result.stdout.splitlines() if line.startswith(b"{")]
                info["exitCode"]=result.returncode
                if result.returncode:
                    # Failure location only. Never echo the payload on error.
                    for line in result.stderr.decode("utf8","replace").splitlines():
                        if "panicked at" in line:
                            print(line.rsplit(" at ",1)[-1][-97:])
        info["wallSeconds"]=round(time.monotonic()-t,3)
        info["ready"]=result.returncode==0 and not info.get("errors")
        a.out.write_text(json.dumps(info,indent=2,ensure_ascii=False)+"\n",encoding="utf8")
        print(json.dumps(info["results"],ensure_ascii=False))
        if not a.llama:
            print([s["step"] for s in info["calls"]],info["errors"])
            check([s["step"] for s in info["calls"]]==["greeting"]*4+["ack-current","ack-current","clock","readback","mismatch","unlisted","cancel"],"unexpected model calls")
        check(info["ready"],"client or engine failed")


def options():
    ap=argparse.ArgumentParser()
    for name in ("node","worker","probe","llama","model","out"):
        ap.add_argument("--"+name,type=lambda x: Path(x).resolve(),required=name not in ("llama","model"))
    ap.add_argument("--port",type=int,default=4215)
    return ap.parse_args()


if __name__=="__main__":
    trial(options())
