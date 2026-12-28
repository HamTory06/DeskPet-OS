"""Actual local SQLite, plus simulated devices. No personal data or paid calls."""
from __future__ import annotations
import concurrent.futures
from datetime import datetime, timedelta
import json
import os
from pathlib import Path
import re
import secrets
import tempfile
import threading
import time
import unittest
from unittest.mock import patch

from deskpet import Problem
from deskpet.app import DeskPet, EventHub
from deskpet.budget import Ledger, estimate, KST, LIMIT, RESPONSE_HOLD, TRANSCRIBE
from deskpet.hardware import Hardware, parse_networks
from deskpet.mcp_search import SearchError
from deskpet.planner import PlannerError
from deskpet.settings import Settings, read_private
from install.boot import render
from install.kiosk import MATRICES


class Temp(unittest.TestCase):
    def setUp(self):
        d=tempfile.TemporaryDirectory()
        self.addCleanup(d.cleanup)
        self.home=Path(d.name)


class Price(Temp):
    def setUp(self):
        super().setUp()
        self.time=datetime(2026,12,31,23,59,tzinfo=KST)
        self.db=Ledger(self.home/"ledger.db",clock=lambda:self.time)

    def test_token_details_and_unknown(self):
        usage=dict(input_tokens=1000,input_token_details=dict(text_tokens=300,image_tokens=100,
                audio_tokens=600,cached_tokens=150,cached_tokens_details=dict(text_tokens=100,audio_tokens=50)),
                output_tokens=200,output_token_details=dict(text_tokens=100,audio_tokens=100))
        price,total,_=estimate(usage)
        self.assertEqual(total,1200)
        self.assertEqual(price,200*.6+100*.06+100*.8+550*10+50*.30+100*2.4+100*20)
        self.assertEqual(estimate(dict(input_tokens=10,output_tokens=8))[0],260)
        t=self.db.reserve()
        self.assertTrue(self.db.settle(t,usage))
        self.assertFalse(self.db.settle(t,usage))
        s=self.db.summary()
        self.assertEqual((s["tokens"],s["estimated"],s["reserved"],s["billed"]),(1200,price/1e6,0,None))

    def test_missing_usage_keeps_reservation_on_restart(self):
        t=self.db.reserve()
        for bad in (None,{},{"input_tokens":False,"output_tokens":1},
                    {"input_tokens":1,"output_tokens":4,"input_token_details":{"text_tokens":3}},
                    {"input_tokens":1,"output_tokens":4,"total_tokens":7}):
            self.assertFalse(self.db.settle(t,bad))
        s=Ledger(self.home/"ledger.db",clock=lambda:self.time).summary()
        self.assertEqual((s["tokens"],s["reserved"]),(0,RESPONSE_HOLD/1e6))

    def test_reported_transcription_and_unknown_audio(self):
        t=self.db.reserve(TRANSCRIBE)
        self.db.transcription(t,1.2)
        self.db.transcription(t,0,finish=True,sent_seconds=2)
        s=self.db.summary()
        self.assertEqual((s["estimated"],s["reserved"],s["seconds"]),(.00009,.00006,1.2))

    def test_atomic_limit_warn_reset_and_clock_rollback(self):
        def take(_):
            try:return self.db.reserve()
            except Problem:return None
        with concurrent.futures.ThreadPoolExecutor(9) as pool:
            ids=list(filter(None,pool.map(take,range(110))))
        self.assertEqual(len(ids),LIMIT//RESPONSE_HOLD)
        self.assertTrue(self.db.summary()["warning"])
        self.assertLessEqual(self.db.summary()["reserved"],100)
        with self.assertRaises(Problem):self.db.reserve()
        self.time+=timedelta(minutes=1)
        self.assertEqual(self.db.summary()["reserved"],0)
        self.db.reserve()
        self.time-=timedelta(days=1)
        with self.assertRaises(Problem):self.db.reserve()


class SettingsTests(Temp):
    def test_key_separation_and_backup(self):
        s=Settings(self.home)
        key="sk-"+secrets.token_urlsafe(24)
        s.key("openai",key)
        s.change(dict(volume=39,mic=True,camera=True,share=True),setup=True)
        with self.assertRaises(Problem):s.key("tavily",key)
        self.assertNotIn(key,json.dumps(s.public()))
        self.assertNotIn(key,json.dumps(s.backup()))
        if os.name=="nt": self.assertNotIn(key.encode(),s.vault.read_bytes())
        t=Settings(self.home)
        self.assertEqual(t.credentials()["openai"],key)
        opts=t.load_backup()
        self.assertEqual(opts["volume"],39)
        self.assertFalse(opts["share"] or opts["mic"] or opts["camera"])
        with self.assertRaises(Problem):t.load_backup({"format":"deskpet-prefs-1","config":{"share":True}})
        t.key("openai","")
        self.assertFalse(Settings(self.home).public()["openai"])

    def test_validate_configuration(self):
        s=Settings(self.home)
        for x in ({"volume":True},{"volume":101},{"brightness":0},{"rotation":180},
                  {"mic":"yes"},{"servers":[]},{"provider":"internal"},{"share":1}):
            with self.assertRaises(Problem):s.change(x)
        s.change({"volume":33})
        self.assertEqual(Settings(self.home).public()["volume"],33)

    def test_unreadable_planner_remains_unchanged_and_app_boots(self):
        path=self.home/"notebook.sqlite3"
        original=b"corrupt fixture, not an SQLite database"
        path.write_bytes(original)
        app=DeskPet(self.home)
        try:
            self.assertFalse(app.state()["notebookAvailable"])
            self.assertTrue(app.state()["warning"])
            with self.assertRaises(PlannerError):
                app.planner.execute("desk_add",{"kind":"note","title":"새 내용"})
            self.assertEqual(app.state()["items"],[])
            self.assertEqual(app.state()["alerts"],[])
            self.assertIsNotNone(app.search)
        finally:
            app.close()
        self.assertEqual(path.read_bytes(),original)

    def test_invalid_credential_file_never_overwritten(self):
        s=Settings(self.home)
        s.vault.write_bytes(b"\x00bad")
        t=Settings(self.home)
        self.assertTrue(t.warning)
        self.assertFalse(t.credentials())
        with self.assertRaises(Problem):t.key("openai","")
        self.assertEqual(s.vault.read_bytes(),b"\x00bad")

    @unittest.skipUnless(os.name=="posix","POSIX mode bits")
    def test_storage_permissions(self):
        s=Settings(self.home)
        s.key("tavily",secrets.token_hex(20))
        self.assertEqual(s.vault.stat().st_mode&0o777,0o600)
        self.assertEqual(s.home.stat().st_mode&0o777,0o700)
        s.vault.chmod(0o644)
        with self.assertRaises(Problem):read_private(s.vault)


class PiPolicy(Temp):
    def test_idempotent_config_and_root_identity(self):
        cfg='display_auto_detect=1\n[all]\ndtoverlay=vc4-kms-v3d\n'
        cmd='console=tty1 root=PARTUUID=00000000-02 resize quiet splash rootwait\n'
        a,b=render(cfg,cmd)
        self.assertEqual(render(a,b),(a,b))
        self.assertEqual(a.count('dtoverlay=vc4-kms-v3d'),1)
        self.assertIn('dtoverlay=vc4-kms-dsi-waveshare-panel,4_0_inch\n',a)
        self.assertIn('root=PARTUUID=00000000-02',b)
        self.assertIn('resize',b)
        self.assertEqual(b.count('\n'),1)
        with self.assertRaises(ValueError):render("dtoverlay=vc4-kms-dsi-other",cmd)

    def test_touch_coordinates(self):
        for angle,txt in MATRICES.items():
            a,b,c,d,e,f=map(int,txt.split())
            self.assertEqual(a*e-b*d,1)
            corners=[(a*x+b*y+c,d*x+e*y+f) for x,y in [(0,0),(1,0),(0,1),(1,1)]]
            self.assertEqual(set(corners),{(0,0),(1,0),(0,1),(1,1)})
            self.assertEqual(corners[0],(1,0) if angle==90 else (0,1))
            self.assertEqual(((a+b)*.5+c,(d+e)*.5+f),(.5,.5))

    def test_wifi_escaping_and_no_host_power(self):
        raw="모모\\:집:60:WPA2\n모모\\:집:91:WPA2\nopen:10:\nbad:wrong:\n".encode()
        self.assertEqual(parse_networks(raw),[dict(ssid="모모:집",signal=91,secure=True),
                                               dict(ssid="open",signal=10,secure=False)])
        sim=Hardware(self.home)
        with patch("deskpet.hardware.control",side_effect=AssertionError):
            sim.power("reboot")
            with self.assertRaises(Problem):sim.photo()
            with self.assertRaises(Problem):sim.connect("not-demo","")
            sim.connect("DeskPet Demo","")
        self.assertEqual(sim.last_control,"reboot")

    def test_control_request_validation(self):
        from install.control import perform
        for data in ({"op":"shell"},{"op":"reboot","cmd":"ignored"},{"op":"brightness","value":-10},
                     {"op":"brightness","value":True},{"op":"wifi","ssid":"x\nbad","password":""}):
            self.assertFalse(perform(data))


class Local(Temp):
    def setUp(self):
        super().setUp()
        self.app=DeskPet(self.home)
        self.addCleanup(self.app.close)

    def do(self,action,**body):return self.app.do_action({"action":action,**body})

    def chat(self,q):
        self.do("chat",text=q)
        self.app.worker.join(5)
        self.assertFalse(self.app.busy)

    def test_acceptance_context_offline_and_restart(self):
        self.do("simulate_network",offline=True)
        self.chat("내일 오후 3시에 거래처 미팅 등록해줘.")
        self.chat("그거 30분 전에 알려줘.")
        s=self.app.state()
        self.assertFalse(s["online"])
        row,=s["items"]
        self.assertEqual((row["title"],row["at"][11:],row["notify_at"][11:]),("거래처 미팅","15:00","14:30:00"))
        self.assertIn("2시 30분",s["history"][-1]["text"])
        self.do("simulate_network",offline=False)
        self.assertFalse(self.app.state()["simulatedOffline"])
        self.app.close()
        self.app=DeskPet(self.home)
        self.addCleanup(self.app.close)
        self.assertEqual(row,self.app.state()["items"][0])
        self.assertFalse(self.app.state()["history"])

    def test_delete_is_bound_to_revision_and_nonce(self):
        pl=self.app.planner
        i=pl.execute("desk_add",{"kind":"note","title":"내 메모"})["item"]
        def propose():
            return self.do("planner",name="desk_action",arguments={"id":i["id"],"action":"delete"})["pending"]
        first=propose()
        self.do("confirm",id=first["id"],allow=False)
        with self.assertRaises(Problem):self.do("confirm",id=first["id"],allow=True)
        second=propose()
        pl.execute("desk_edit",{"id":i["id"],"title":"내용 변경"})
        with self.assertRaises(PlannerError):self.do("confirm",id=second["id"],allow=True)
        self.assertEqual(pl.get(i["id"])["title"],"내용 변경")
        last=propose()
        self.do("confirm",id=last["id"],allow=True)
        self.assertFalse(pl.list())

    def test_expiry_and_power(self):
        p=self.do("power",mode="reboot")["pending"]
        self.app.expiry=time.monotonic()-1
        self.app.tick()
        with self.assertRaises(Problem):self.do("confirm",id=p["id"],allow=True)
        self.assertFalse(self.app.device.last_control)
        p=self.do("power",mode="poweroff")["pending"]
        self.do("confirm",id=p["id"],allow=True)
        self.assertEqual(self.app.device.last_control,"poweroff")

    def test_camera_default_deny_and_revocation(self):
        with patch.object(self.app.device,"photo",return_value="preview") as take:
            with self.assertRaises(Problem):self.do("photo")
            self.do("settings",values={"camera":True})
            p=self.do("photo")["pending"]
            self.do("confirm",id=p["id"],allow=False)
            take.assert_not_called()
            p=self.do("photo")["pending"]
            self.do("confirm",id=p["id"],allow=True)
            take.assert_called_once()
            self.assertNotIn("preview",json.dumps(self.app.state()))
            p=self.do("photo")["pending"]
            self.do("settings",values={"camera":False})
            with self.assertRaises(Problem):self.do("confirm",id=p["id"],allow=True)
            take.assert_called_once()

    def test_cancel_public_query_before_call(self):
        with patch.object(self.app.search,"search") as lookup:
            self.do("search",query="Raspberry Pi 5")
            for _ in range(50):
                if self.app.pending:break
                time.sleep(.01)
            self.do("confirm",id=self.app.pending["id"],allow=False)
            self.app.worker.join(2)
            lookup.assert_not_called()
            self.assertEqual(self.app.ledger.summary()["requests"],0)

    def test_outbound_key_rejection_and_payment(self):
        k="sk-"+secrets.token_hex(16)
        self.chat("인증 "+k)
        self.assertNotIn(k,json.dumps(self.app.state()))
        self.chat("이 물건 대신 결제해줘")
        self.assertIn("지원하지",self.app.history[-1]["text"])
        self.assertEqual(self.app.ledger.summary()["tokens"],0)

    def test_event_hub_is_bounded(self):
        h=EventHub()
        with h.subscribe() as s:
            for i in range(300):h.publish("phase",phase="idle")
            self.assertIsNone(s.get(timeout=1))
            self.assertFalse(h.streams)


if __name__=="__main__":
    unittest.main()
