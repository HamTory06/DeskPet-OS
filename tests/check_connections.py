"""Opt-in, unauthenticated transport diagnostic. No key lookup or inference."""
import argparse
import http.client
import json
from pathlib import Path
import ssl
import sys
sys.path.insert(0,str(Path(__file__).resolve().parents[1]))
from deskpet.budget import MODEL
from deskpet.realtime import URL
from websockets.sync.client import connect
from websockets.exceptions import InvalidStatus


def check():
    result={"model":MODEL,"requests_with_key":0,"response_create":0}
    context=ssl.create_default_context()
    client=http.client.HTTPSConnection("api.openai.com",timeout=10,context=context)
    try:
        client.request("GET","/v1/models/"+MODEL)
        response=client.getresponse()
        result["model_http_status"]=response.status
        response.read(4096)
    finally:
        client.close()
    try:
        with connect(URL,proxy=None,open_timeout=12,close_timeout=4,ssl=context) as ws:
            event=json.loads(ws.recv(timeout=8))
            result["websocket_upgrade"]=True
            result["event"]=event.get("type") if event.get("type") in ("error","session.created") else "unknown"
            message=str((event.get("error") or {}).get("message","")).lower()
            result["authentication_required"]=any(k in message for k in ("authorization","authenticat","api key","api_key","credential","bearer"))
    except InvalidStatus as exc:
        result["websocket_status"]=exc.response.status_code
        result["websocket_upgrade"]=False
        result["authentication_required"]=exc.response.status_code==401
    print(json.dumps(result))
    return int(not (result["model_http_status"]==401 and result["authentication_required"]))


if __name__=="__main__":
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("--no-key",required=True,action="store_true")
    p.parse_args()
    raise SystemExit(check())
