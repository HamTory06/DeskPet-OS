"""Frame, permission, lifecycle and approval checks for the local panel protocol."""
import concurrent.futures
import io
import os
from pathlib import Path
import socket
import stat
import tempfile
import threading
import time
import unittest
from unittest.mock import patch

from deskpet import Problem
from deskpet.app import DeskPet
from deskpet.ipc import (Client, Direct, LinkError, MAX_IN, NativeService,
                         encode, message, response)


class Protocol(unittest.TestCase):
    def test_one_frame_at_a_time(self):
        line=encode({"단위":"접기\n펼치기","rows":[1,2]})
        stream=io.BytesIO(line+encode({"op":"state"}))
        self.assertEqual(message(stream,len(line))["단위"],"접기\n펼치기")
        self.assertEqual(message(stream,100),{"op":"state"})
        with self.assertRaises(EOFError):
            message(stream,100)
        with self.assertRaises(ValueError):
            message(io.BytesIO(line),len(line)-1)

    def test_rejects_malformed_frames(self):
        for line in (b'{"op":"state","op":"action"}\n',b'{"b":{"a":true,"a":false}}\n',
                     b'{"s":true}',b'\xff\n',b'{}\x00\n',b'null\n',b'[]\n',
                     b'{"a":NaN}\n',b'{"a":Infinity}\n',b'{"a":1e9999}\n',b'{"a":"\\ud800"}\n'):
            with self.subTest(line=line),self.assertRaises(ValueError):
                message(io.BytesIO(line),100)

    def test_too_long_client_request_fails_before_connecting(self):
        with patch("socket.socket",side_effect=AssertionError("must not connect")):
            with self.assertRaises(LinkError):
                Client().request("action",{"value":"가"*MAX_IN})
            self.assertFalse(response(None,{"x":"X"*MAX_IN})["ok"])

    def test_exception_message_not_sent(self):
        class Fault:
            def do_action(self,_):
                raise RuntimeError("private failure text")
        answer=response(Fault(),{"action":"state"})
        self.assertFalse(answer["ok"])
        self.assertNotIn("private",str(answer))

    def test_pc_calls_in_process(self):
        with tempfile.TemporaryDirectory() as location:
            app=DeskPet(Path(location))
            try:
                transport=Direct(app)
                with patch("socket.socket",side_effect=AssertionError("no network needed")):
                    self.assertTrue(transport.request("ready")["ok"])
                    self.assertTrue(transport.request("health")["display"])
                    self.assertTrue(transport.request("action",{"action":"setup"})["ok"])
                    self.assertTrue(transport.request("state")["setup"])
                    with self.assertRaises(LinkError):
                        transport.request("unknown")
            finally:
                app.close()


@unittest.skipUnless(hasattr(socket,"SO_PEERCRED") and hasattr(os,"geteuid"),"Linux peer credentials")
class LocalSocket(unittest.TestCase):
    def setUp(self):
        root=tempfile.TemporaryDirectory()
        self.addCleanup(root.cleanup)
        self.dir=Path(root.name)
        self.path=self.dir/"momo.sock"
        self.app=DeskPet(self.dir)
        self.addCleanup(self.app.close)
        self.uid=os.geteuid()
        self.client=Client(self.path)

    def start(self,allowed=None,display=None):
        service=NativeService(self.app,self.path,allowed=[self.uid] if allowed is None else allowed,
                              display_uid=self.uid if display is None else display)
        thread=threading.Thread(target=service.serve,daemon=True)
        thread.start()
        def cleanup():
            service.close()
            thread.join(3)
            self.assertFalse(thread.is_alive())
            self.assertFalse(self.path.exists())
        self.addCleanup(cleanup)
        self.assertTrue(service.bound.wait(3))
        return service

    def test_mode_real_peer_id_and_readiness(self):
        service=self.start()
        info=self.path.lstat()
        self.assertTrue(stat.S_ISSOCK(info.st_mode))
        self.assertEqual(stat.S_IMODE(info.st_mode),0o660)
        self.assertEqual(info.st_uid,self.uid)
        self.assertFalse(self.client.request("health")["display"])
        self.assertTrue(self.client.request("ready")["ok"])
        self.assertTrue(self.client.request("health")["display"])
        service.ready_at=time.monotonic()-130
        self.assertFalse(self.client.request("health")["display"])
        self.assertTrue(self.client.request("state")["notebookAvailable"])
        self.assertTrue(self.client.request("health")["display"])

    def test_unknown_account_cannot_read(self):
        self.start(allowed=[])
        with self.assertRaises(LinkError):
            self.client.request("state")

    def test_only_panel_can_report_ready(self):
        service=self.start(display=self.uid+100)
        self.assertFalse(self.client.request("ready")["ok"])
        self.assertFalse(service.status()["display"])
        self.assertFalse(self.client.request("state",{})["ok"])
        self.assertFalse(self.client.request("bad_op")["ok"])

    def test_no_overwrite_of_existing_file_or_link(self):
        other=self.dir/"other"
        other.write_text("keep")
        for dest in (other,self.path):
            if dest==self.path:
                dest.symlink_to(other)
            with self.assertRaises(Problem):
                NativeService(self.app,dest,allowed=[self.uid]).serve()
        self.assertTrue(self.path.is_symlink())
        self.assertEqual(other.read_text(),"keep")

    def test_bad_request_does_not_poison_next_connection(self):
        self.start()
        for raw in (b'{"op":"health","op":"state"}\n',b'{"op":"health","uid":0}\n',
                    b'{"op":"health","arg":"'+b'x'*MAX_IN+b'"}\n'):
            with socket.socket(socket.AF_UNIX,socket.SOCK_STREAM) as conn:
                conn.settimeout(3)
                conn.connect(str(self.path))
                conn.sendall(raw)
                with conn.makefile("rb") as f:
                    self.assertFalse(message(f,512)["ok"])
            self.assertTrue(self.client.request("health")["ok"])
        with concurrent.futures.ThreadPoolExecutor(4) as pool:
            self.assertTrue(all(pool.map(lambda _:self.client.request("health")["ok"],range(24))))

    def proposal(self):
        def planner(name,**values):
            return self.client.request("action",dict(action="planner",name=name,arguments=values))
        item=planner("desk_add",kind="note",title="검증용 메모")["item"]
        return planner("desk_action",action="delete",id=item["id"])["pending"]

    def test_decision_is_atomic_and_cannot_be_replayed(self):
        self.start()
        proposal=self.proposal()
        def approve(_):
            return self.client.request("action",{"action":"confirm","id":proposal["id"],"allow":True})["ok"]
        self.assertEqual(len(self.client.request("state")["items"]),1)
        with concurrent.futures.ThreadPoolExecutor(4) as pool:
            self.assertEqual(sum(pool.map(approve,range(5))),1)
        self.assertFalse(approve(0))
        self.assertEqual(self.client.request("state")["items"],[])

    def test_disconnect_with_pending_action_fails_closed(self):
        service=self.start()
        stop=threading.Event()
        events=self.client.events(stop)
        self.addCleanup(events.close)
        self.assertEqual(next(events),{"type":"refresh"})
        self.client.request("ready")
        proposal=self.proposal()
        for _ in range(8):
            event=next(events)
            if event["type"]=="confirm":
                self.assertEqual(event["pending"]["id"],proposal["id"])
                break
        else:
            self.fail("No confirmation event delivered")
        events.close()
        deadline=time.monotonic()+5
        while time.monotonic()<deadline and (self.app.pending or service.subscribers):
            time.sleep(.05)
        self.assertEqual(service.subscribers,0)
        self.assertFalse(service.status()["display"])
        self.assertIsNone(self.app.pending)
        reply=self.client.request("action",dict(action="confirm",id=proposal["id"],allow=True))
        self.assertFalse(reply["ok"])
        self.assertEqual(len(self.client.request("state")["items"]),1)
