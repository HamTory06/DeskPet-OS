"""Disposable virtual-machine assertions only. This is never installed on the image."""
import json
import socket


class Client:
    def request(self,op,body=None):
        req={"op":op}
        if body is not None:
            req['body']=body
        with socket.socket(socket.AF_UNIX,socket.SOCK_STREAM) as c:
            c.settimeout(65)
            c.connect('/run/deskpet-session/momo.sock')
            c.sendall(json.dumps(req,ensure_ascii=False).encode()+b"\n")
            with c.makefile('rb') as stream:
                line=stream.readline(12*1024*1024+1)
            if not line.endswith(b'\n') or len(line)>12*1024*1024:
                raise OSError('Bad IPC frame')
        return json.loads(line)
