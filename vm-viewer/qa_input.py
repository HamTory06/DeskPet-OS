"""Run only on the viewer's new disposable guest. QMP is private to this directory."""
from __future__ import annotations

import datetime
import hashlib
import json
import re
import socket
import struct
import time


class Monitor:
    def __init__(self, work, output):
        self.work=work
        self.output=output
        self.sock=socket.socket(socket.AF_UNIX,socket.SOCK_STREAM)
        self.sock.settimeout(10)
        self.sock.connect(str(work/"qmp.sock"))
        self.stream=self.sock.makefile("rb")
        self.shutdown=False
        self.guest_resets=0
        if "QMP" not in json.loads(self.stream.readline(65536)):
            raise ValueError("가상 그래픽 모니터 응답이 없습니다.")
        self.command("qmp_capabilities")
        self.pictures={}
        self.clicks=0
        self.keys=0

    def close(self):
        self.stream.close()
        self.sock.close()

    def command(self, op, **values):
        self.sock.sendall((json.dumps({"execute":op,"arguments":values})+"\n").encode())
        while True:
            line=self.stream.readline(128*1024)
            if not line:
                raise ValueError("가상 그래픽 모니터 연결이 종료됐습니다.")
            item=json.loads(line)
            if item.get("event")=="RESET" and item["data"].get("guest"):
                self.guest_resets+=1
            if "error" in item:
                raise ValueError("QMP 호출 실패 · "+op)
            if "return" in item:
                return item["return"]

    def click(self, x, y):
        # QEMU's absolute virtio tablet uses the entire 15-bit axis range.
        if not (0<=x<800 and 0<=y<480):
            raise ValueError("좌표가 화면 밖입니다.")
        self.command("input-send-event",events=[
            {"type":"abs","data":{"axis":"x","value":round(x*32767/799)}},
            {"type":"abs","data":{"axis":"y","value":round(y*32767/479)}}])
        time.sleep(.115)
        for down in (True,False):
            self.command("input-send-event", events=[{"type":"btn","data":{"button":"left","down":down}}])
            time.sleep(.13)
        self.clicks+=1

    def escape(self):
        self.command("send-key",keys=[{"type":"qcode","data":"esc"}],**{"hold-time":80})
        self.keys+=1

    def capture(self,name):
        time.sleep(.24)
        self.command("screendump",filename="capture.png",format="png")
        data=(self.work/"capture.png").read_bytes()
        if not data.startswith(b"\x89PNG") or struct.unpack_from(">II",data,16)!=(800,480):
            raise ValueError("가상 그래픽 크기 오류")
        with (self.output/(name+".png")).open("xb") as out:
            out.write(data)
        self.pictures[name]=hashlib.sha256(data).hexdigest()
        print("FRAME",name,800,480,flush=True)

    def watch_boot(self, console):
        """Read the virtual GPU only before the native panel can start."""
        start=time.monotonic()
        while time.monotonic()-start<145:
            if b"MOMO_QA_START" in console.read_bytes():
                break
            self.command("screendump",filename="splash.ppm",format="ppm")
            pcm=(self.work/"splash.ppm").read_bytes()
            header=b"P6\n800 480\n255\n"
            if pcm.startswith(header):
                def lit(x,y):
                    offset=len(header)+(800*y+x)*3
                    r,g,b=pcm[offset:offset+3]
                    return r<190 and g>220 and b>190
                if lit(312,161) and lit(487,161):
                    self.capture("00-splash")
                    return True
            time.sleep(1.25)
        return False

    def until(self,name,*areas):
        """Check a rendered screen before injecting the next event, independent of CPU speed."""
        start=time.monotonic()
        while time.monotonic()-start<16:
            self.command("screendump",filename="probe.ppm",format="ppm")
            pix=(self.work/"probe.ppm").read_bytes()
            prefix=b"P6\n800 480\n255\n"
            if pix.startswith(prefix):
                def matches(x,y,rgb):
                    # Compare a small area; text antialiasing and the mouse pointer may affect pixels.
                    bg=bytes.fromhex(rgb)
                    count=0
                    for dy in range(y-7,y+8):
                        for dx in range(x-7,x+8):
                            i=len(prefix)+(800*dy+dx)*3
                            if max(abs(a-b) for a,b in zip(pix[i:i+3],bg))<=17:
                                count+=1
                    return count>=60
                if all(matches(*r) for r in areas):
                    if name:
                        self.capture(name)
                    return
            time.sleep(.22)
        self.capture("unexpected")
        raise ValueError("다음 화면이 준비되지 않았습니다. "+name)

    def wait_shutdown(self):
        self.sock.settimeout(38)
        while True:
            line=self.stream.readline(16384)
            if not line:
                break
            data=json.loads(line)
            if data.get("event")=="SHUTDOWN":
                self.shutdown=data["data"].get("guest") and data["data"].get("reason")=="guest-shutdown"
                break
        if not self.shutdown:
            raise ValueError("게스트 내부의 정상 종료 신호가 누락됐습니다.")


def exercise(work,process,out,started,source_sha,raw_sha):
    # The caller can only create a new QA directory. No arbitrary files are overwritten.
    out.mkdir(mode=0o700,parents=False,exist_ok=False)
    console=work/"console.log"
    controller=None
    def marker(tag,seconds,count=1):
        deadline=time.monotonic()+seconds
        while process.poll() is None and time.monotonic()<deadline:
            data=console.read_bytes() if console.is_file() else b""
            if data.count(tag.encode())>=count:
                return
            if b"MOMO_QA_FAILED" in data or b"MOMO_VIEWER_INIT_FAILED" in data:
                break
            time.sleep(.3)
        raise ValueError("가상 시험 결과가 도착하지 않았습니다. "+tag)
    try:
        marker("MOMO_VIEWER_HANDOFF",60)
        controller=Monitor(work,out)
        seen_splash=controller.watch_boot(console)
        marker("MOMO_QA_READY no-nic no-camera no-audio",230)
        ready=time.monotonic()-started
        marker("MOMO_QA_NATIVE Rust 1.0.1 AF_UNIX",8)
        marker("MOMO_QA_CATALOG 86",15)
        marker("MOMO_QA_STATE 0 0 none",15)
        marker("MOMO_QA_LANGUAGE ko",12)
        m=controller
        pointer,=m.command("query-mice")
        if not pointer["absolute"] or not pointer["current"] or "Virtio Tablet" not in pointer["name"]:
            raise ValueError("절대 좌표 입력 장치가 준비되지 않았습니다.")
        blue="0e6bdb"
        selected="0f6ddd"
        menu=((326,206,"000000"),(235,431,"283b40"),(650,27,"000000"))
        notes=((682,30,blue),(152,287,selected))
        editor=((655,437,blue),(8,70,"f5f6fa"))
        power=((150,419,selected),(269,350,"fbfbfd"))
        settings=((152,104,selected),(709,32,"ffffff"))
        welcome=((577,275,blue),(163,176,"080809"))
        m.until("01-welcome",*welcome)
        for i,(tag,x,y) in enumerate([("en",539,227),("ja",245,291),("zh-CN",535,291),("ko",245,227)]):
            m.click(636,85)
            m.until("01a-language" if i==0 else "",(198,180,"ffffff"),(321,332,"ffffff"))
            m.click(x,y)
            marker("MOMO_QA_LANGUAGE "+tag,15,2 if tag=="ko" else 1)
            m.until("01"+chr(ord("b")+i)+"-"+tag,*welcome)
        m.click(566,280)
        m.until("02-wifi",(657,47,blue),(625,53,"f4f3f6"))
        m.click(721,57)
        m.until("03-api",(628,55,blue),(725,420,blue))
        m.click(700,57)
        marker("MOMO_QA_STATE 1 0 none",12)
        m.until("04-face",*menu)
        m.click(744,33)
        m.until("04a-control",(470,151,"f7ca65"),(423,226,"6c92e2"),(95,300,"172335"))
        m.click(281,309)
        m.until("04b-capabilities",(76,194,"ffffff"),(514,131,"ffffff"),(487,42,"ffffff"),(230,181,"e8eef8"))
        m.click(393,132)
        m.until("04c-draft",(662,426,blue),(233,418,"ffffff"),(54,40,"ff5f57"))
        idle=console.read_bytes().count(b"MOMO_QA_IDLE_NO_REQUEST")
        marker("MOMO_QA_IDLE_NO_REQUEST",12,idle+1)
        # The only request submitted is a predefined read-only command in a
        # disposable, credential-free guest with no network device.
        m.click(710,429)
        marker("MOMO_QA_LOCAL_HEALTH_REPLY",22)
        time.sleep(.6)
        m.capture("04d-local-health")
        m.click(54,40)
        m.until("",*menu)
        m.click(396,408)
        m.until("05-book",(682,30,blue),(152,104,selected))
        m.click(80,291)
        m.until("",*notes)
        m.click(154,40)
        m.until("05a-zoom",(144,30,"36cf5c"),(8,75,"f5f6fa"))
        m.click(144,30)
        m.until("",*notes)
        m.click(104,40)
        m.until("05b-minimised",*menu)
        m.click(396,408)
        m.until("05c-return",*notes)
        m.click(706,40)
        m.until("05d-editor",*editor)
        m.click(457,102)
        m.until("06-keyboard",(702,42,blue),(86,431,blue))
        for x,y in ((59,299),(485,297),(59,299),(485,297)):
            m.click(x,y)
        m.click(731,42)
        m.until("07-note",*editor)
        m.click(699,435)
        marker("MOMO_QA_NOTE_OK",16)
        m.until("08-saved",*notes)
        m.click(54,40)
        m.until("",*menu)
        m.click(605,406)
        m.until("08a-settings",*settings)
        m.click(75,438)
        m.until("09-power",*power)
        m.click(645,345)
        marker("MOMO_QA_STATE 1 1 power",10)
        time.sleep(.6)
        m.capture("10-confirm")
        m.click(517,389)
        marker("MOMO_QA_STATE 1 1 none",12,2)
        m.until("",*power)
        m.click(350,345)
        marker("MOMO_QA_STATE 1 1 power",10,2)
        time.sleep(.7)
        m.capture("11-restart")
        m.click(652,387)
        marker("MOMO_VIEWER_HANDOFF",100,2)
        marker("MOMO_QA_READY no-nic no-camera no-audio",270,2)
        marker("MOMO_QA_NATIVE Rust 1.0.1 AF_UNIX",8,2)
        marker("MOMO_QA_CATALOG 86",15,2)
        marker("MOMO_QA_LANGUAGE ko",15,3)
        marker("MOMO_QA_NOTE_OK",12,2)
        m.capture("12-booted")
        if m.guest_resets!=1:
            raise ValueError("한 번의 가상 재부팅이 확인되지 않았습니다.")
        m.escape()
        m.until("",*menu)
        m.click(396,408)
        m.until("",(682,30,blue),(152,104,selected))
        m.click(80,291)
        m.until("13-restored",*notes)
        m.escape()
        m.until("",*menu)
        m.click(605,406)
        m.until("",*settings)
        m.click(75,438)
        m.until("",*power)
        m.click(645,345)
        marker("MOMO_QA_STATE 1 1 power",12,3)
        time.sleep(.8)
        m.click(652,387)
        m.wait_shutdown()
        code=process.wait(timeout=45)
        if code:
            raise ValueError("가상 머신 종료 코드가 0이 아닙니다.")
        release_hashes=re.findall(rb"MOMO_QA_RELEASE ([0-9a-f]{64})",console.read_bytes())
        if len(release_hashes)!=2 or len(set(release_hashes))!=1:
            raise ValueError("재시작 전후의 앱 해시가 일치하지 않습니다.")
        report={
            "captured_utc":datetime.datetime.now(datetime.timezone.utc).isoformat(),
            "guest":"DeskPet OS 1.0.1, QEMU virt, AArch64, Virtio GPU 800x480, SDL dummy",
            "guest_kernel":"6.12.122+deb13-arm64",
            "panel_runtime":"Rust / Wayland","native_version":"1.0.1",
            "installed_session":"momo --session / labwc / momo --present / momo --panel",
            "momo_sha256":release_hashes[0].decode("ascii"),
            "panel_transport":"AF_UNIX 0660","webengine_loaded":False,
            "languages_selected":["ko","en","ja","zh-CN","ko"],"language_after_reboot":"ko",
            "catalogue_rows":86,"control_center":True,"draft_without_submission":True,
            "sent_readonly_health_request":True,"local_health_response":True,
            "source_sha256":source_sha,"raw_sha256":raw_sha,
            "input":pointer["name"],"click_count":m.clicks,"esc_count":m.keys,
            "zoom_restore":True,"minimise_dock_restore":True,"red_close":True,
            "plymouth_frame_seen":seen_splash,
            "first_frame_ready_s":round(ready,2),"elapsed_s":round(time.monotonic()-started,2),
            "guest_poweroff":m.shutdown,"guest_reboots":m.guest_resets,"setup_initial":False,"setup_finished":True,
            "physical_devices":[],"network_interfaces":["lo"],
            "saved_note_title":"모모","note_readback":True,"note_after_reboot":True,
            "qmp_png_sha256":m.pictures
        }
        print("PASS",m.clicks,"tablet clicks",m.keys,"Esc",round(ready,2),"s to readiness",flush=True)
        return report
    finally:
        if controller:
            controller.close()
        if console.is_file():
            # Only the isolated QA guest is recorded. Never keep serial logs from regular sessions.
            (out/"serial.log").write_bytes(console.read_bytes()[-128*1024:])
