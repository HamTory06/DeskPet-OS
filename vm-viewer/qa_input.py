"""Run only on the viewer's new disposable guest. QMP is private to this directory."""
from __future__ import annotations

import datetime
import hashlib
import json
import re
import socket
import struct
import time
import vm_runtime


def _f32(value):
    return struct.unpack("<f",struct.pack("<f",value))[0]


class Viewport:
    """Rust viewport::fit, desktop and key_rect in the virtual tablet coordinate space."""
    def __init__(self,resolution):
        self.width,self.height=vm_runtime.dimensions(resolution)
        self.scale=min(_f32(self.width/800),_f32(self.height/480))
        self.offset_x=max(0,(self.width-_f32(800*self.scale))/2)
        self.offset_y=max(0,(self.height-_f32(480*self.scale))/2)
        self.left,self.top,self.content_width,self.content_height=self.bounds(0,0,800,480)

        # A partly visible logical pixel never becomes a new hit target.
        self.dx=min(180,int(_f32(self.offset_x/self.scale)+.0001))
        self.dy=min(476,int(_f32(self.offset_y/self.scale)+.0001))
        self.w,self.h=800+2*self.dx,480+2*self.dy
        self.portrait=self.height>=self.width
        self.bottom=480+self.dy
        self.desktop=self.bounds(-self.dx,-self.dy,self.w,self.h)
        self.keyboard_height=min(self.h,620)
        self.keyboard_top=self.bottom-self.keyboard_height
        self.keyboard=self.bounds(-self.dx,self.keyboard_top,self.w,self.keyboard_height)
        self.header=f"P6\n{self.width} {self.height}\n255\n".encode("ascii")

    def bounds(self,x,y,w,h):
        def project(coord,offset,limit):
            return min(limit,max(0,int(_f32(offset+_f32(coord*self.scale))+.5)))
        left=project(x,self.offset_x,self.width)
        top=project(y,self.offset_y,self.height)
        return [left,top,project(x+w,self.offset_x,self.width)-left,
                project(y+h,self.offset_y,self.height)-top]

    def point(self,x,y):
        if not (-self.dx<=x<800+self.dx and -self.dy<=y<self.bottom):
            raise ValueError("좌표가 데스크톱 밖입니다.")
        return (int(self.offset_x+(x+.5)*self.scale),
                int(self.offset_y+(y+.5)*self.scale))

    def axis(self,x,y):
        px,py=self.point(x,y)
        return round(px*32767/(self.width-1)),round(py*32767/(self.height-1))

    def key(self,x,y):
        return ((x*self.w+400)//800-self.dx,
                self.keyboard_top+(y*self.keyboard_height+240)//480)

    def tab(self,index,count):
        """Return a tap and a text-free patch on a selected notebook or settings tab."""
        if self.portrait:
            span=(self.w-44)//4
            row,col=divmod(index,4)
            start=400-(span*min(4,count-4*row))//2+col*span
            y=self.bottom-128+row*56+27
            return (start+(span-3)//2,y),(start+span-20,y)
        h=(46 if count==8 else 50)+min(8,(self.h-480)//count)
        gap=2 if count==8 else 5
        y=77-self.dy+index*(h+gap)+h//2
        return (80-self.dx,y),(165-self.dx,y)

    def boot_eyes(self):
        # Match install/momo.script. Only the native 4-inch DSI uses the
        # rotated artwork. Other portraits center an upright scaled logo.
        if (self.width,self.height)==(480,800):
            return (170,312),(170,488)
        scale=min(self.width/800,self.height/480,2.0)
        y=round(self.height/2-69*scale)
        return tuple((round(self.width/2+dx*scale),y) for dx in (-88,88))

    def wallpaper_points(self):
        # Sample outside the original 5:3 panel on the welcome screen. In portrait
        # orientation avoid the enclosure and setup card in the middle column.
        gap_x=self.width-self.content_width-self.left
        gap_y=self.height-self.content_height-self.top
        x=self.width//40 if self.portrait else self.width//2
        points=[]
        if self.left: points.append((self.left//2,self.height//2))
        if gap_x: points.append((self.width-1-gap_x//2,self.height//2))
        if self.top: points.append((x,self.top//2))
        if gap_y: points.append((x,self.height-1-gap_y//2))
        return points


class Journey:
    """Only window and dock controls follow the expanded desktop.
    Centered setup, note-editor and confirmation sheets retain their own geometry."""
    def __init__(self,v):
        x,y=v.dx,v.dy
        blue,selected="0e6bdb","0f6ddd"
        dock=v.bottom-(141 if v.portrait else 119)
        self.control_button=(744+x,33-y)
        self.book_button=(396,dock+47)
        self.settings_button=(605,dock+45)
        self.close=(54-x,40-y)
        self.minimise=(104-x,40-y)
        self.expand=(154-x,40-y)
        self.restore=(144-x,30-y)
        self.add=(706+x,40-y)
        self.send=(710+x,429+y)
        self.shortcut=(400,132-y)
        self.note_tab,note=v.tab(4,8)
        _,today=v.tab(0,8)
        _,ai=v.tab(0,7)
        self.display_tab,display=v.tab(3,7)
        self.system_tab,system=v.tab(6,7)
        panel_left=(25 if v.portrait else 209)-x
        panel_height=v.h-80-(126 if v.portrait else 0)
        right=790+x
        display_right=right-(19 if panel_height<835 else 12)
        self.modes=(display_right-77,170-y)
        self.aspects=(display_right-77,110-y)
        power_right=right-(19 if panel_height<385 else 12)
        power_width=(power_right-panel_left-38)//2
        self.restart=(panel_left+15+power_width//2,345-y)
        self.shutdown=(panel_left+23+power_width+power_width//2,345-y)
        if v.portrait:
            card_h=min(530,max(395,v.h*43//100))
            start_y=v.bottom-44-card_h+card_h*43//100+card_h*17//200
            self.start=(400,start_y)
            self.language=(632,71-y)
            welcome=((564,start_y,blue),(65,57-y,"ffffff"))
            self.guide=(281,387)
            control=((147,218,"f7ca65"),(134,302,"6c92e2"),(95,378,"172335"))
        else:
            self.start=(566,280)
            self.language=(636,85)
            welcome=((577,275,blue),(163,176,"080809"))
            self.guide=(281,309)
            control=((470,151,"f7ca65"),(423,226,"6c92e2"),(95,300,"172335"))
        self.lang_choices=(("en",539,227),("ja",245,291),("zh-CN",535,291),("ko",245,227))
        self.letter_m=v.key(59,299)
        self.letter_o=v.key(485,297)
        self.done=v.key(731,42)
        step=(v.w-80)//5
        self.probes={
            "welcome":welcome,
            "languages":((198,180,"ffffff"),(321,332,"ffffff")),
            "wifi":((657,47,blue),(625,53,"f4f3f6")),
            "api":((628,55,blue),(725,420,blue)),
            "dock":((326,206,"000000"),(235,dock+70,"283b40"),(650+x,27-y,"000000")),
            "control":control,
            "abilities":((76-x,194-y,"ffffff"),(82-x+3*step,131-y,"ffffff"),
                         (487+x,42-y,"ffffff"),(112-x+(v.w-90)//6,181-y,"e8eef8")),
            "chat":((662+x,426+y,blue),(233-x,418+y,"ffffff"),(*self.close,"ff5f57")),
            "book":((682+x,30-y,blue),(*today,selected)),
            "notes":((682+x,30-y,blue),(*note,selected)),
            "zoom":((*self.restore,"36cf5c"),(8-x,75-y,"f5f6fa")),
            "editor":((655,437,blue),(8,70,"f5f6fa")),
            "keyboard":((*v.key(702,42),blue),(*v.key(86,431),blue)),
            "ai-local-ready":((*ai,selected),(709+x,32-y,"ffffff")),
            "settings":((*display,selected),(panel_left+26,109-y,"e2f6f2"),
                        (display_right-114,169-y,"ffffff"),(display_right-127,430-y,"fafbfd")),
            # The dimmed header stays outside the sheet at every size. The original
            # midpoint can hit the motion switch on a tall portrait display.
            "aspect":((727+x,35-y,"a1a5af"),(103,236,"fbfbfd"),(697,236,"fbfbfd")),
            "system":((*system,selected),(panel_left+60,350-y,"fbfbfd")),
            # Require both sides of the enabled red button and the cancel button.
            "power-review":((609,389,"c73841"),(691,389,"c73841"),(560,389,"fbfcfd")),
        }


class Monitor:
    def __init__(self, work, output,viewport):
        self.work=work
        self.output=output
        self.viewport=viewport
        self.wallpaper_samples=[]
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
        self.tablet_positions=[]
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
        tx,ty=self.viewport.axis(x,y)
        self.tablet_positions.append({"logical":[x,y],"pixel":self.viewport.point(x,y),"axis":[tx,ty]})
        self.command("input-send-event",events=[
            {"type":"abs","data":{"axis":"x","value":tx}},
            {"type":"abs","data":{"axis":"y","value":ty}}])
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
        size=(self.viewport.width,self.viewport.height)
        if not data.startswith(b"\x89PNG") or struct.unpack_from(">II",data,16)!=size:
            raise ValueError("가상 그래픽 크기 오류")
        with (self.output/(name+".png")).open("xb") as out:
            out.write(data)
        self.pictures[name]=hashlib.sha256(data).hexdigest()
        print("FRAME",name,*size,flush=True)

    def watch_boot(self, console):
        """Read the virtual GPU only before the native panel can start."""
        start=time.monotonic()
        while time.monotonic()-start<145:
            if b"MOMO_QA_START" in console.read_bytes():
                break
            self.command("screendump",filename="splash.ppm",format="ppm")
            pcm=(self.work/"splash.ppm").read_bytes()
            header=self.viewport.header
            if pcm.startswith(header):
                def lit(x,y):
                    offset=len(header)+(self.viewport.width*y+x)*3
                    r,g,b=pcm[offset:offset+3]
                    return r<190 and g>220 and b>190
                if all(lit(x,y) for x,y in self.viewport.boot_eyes()):
                    self.capture("00-splash")
                    return True
            time.sleep(1.25)
        return False

    def until(self,name,*areas):
        """Check a rendered screen before injecting the next event, independent of CPU speed."""
        start=time.monotonic()
        while time.monotonic()-start<22:
            self.command("screendump",filename="probe.ppm",format="ppm")
            pix=(self.work/"probe.ppm").read_bytes()
            prefix=self.viewport.header
            if pix.startswith(prefix):
                def matches(x,y,rgb):
                    # Compare a small area; text antialiasing and the mouse pointer may affect pixels.
                    bg=bytes.fromhex(rgb)
                    count=0
                    for dy in range(y-7,y+8):
                        for dx in range(x-7,x+8):
                            px,py=self.viewport.point(dx,dy)
                            i=len(prefix)+(self.viewport.width*py+px)*3
                            if max(abs(a-b) for a,b in zip(pix[i:i+3],bg))<=17:
                                count+=1
                    return count>=60
                if all(matches(*r) for r in areas):
                    if name=="01-welcome":
                        for x,y in self.viewport.wallpaper_points():
                            i=len(prefix)+(self.viewport.width*y+x)*3
                            self.wallpaper_samples.append([x,y,pix[i:i+3].hex()])
                        if any(rgb=="000000" for x,y,rgb in self.wallpaper_samples):
                            self.capture("unexpected-background")
                            raise ValueError("첫 설정 화면 배경이 가상 화면의 가장자리까지 이어지지 않았습니다.")
                    if name:
                        self.capture(name)
                    return
            time.sleep(.22)
        self.capture("unexpected")
        raise ValueError("다음 화면이 준비되지 않았습니다. "+name)

    def wait_shutdown(self):
        self.sock.settimeout(38)
        while True:
            try:
                line=self.stream.readline(16384)
            except socket.timeout as exc:
                raise ValueError("가상 기기의 종료 확인 시간이 지났습니다.") from exc
            if not line:
                break
            data=json.loads(line)
            if data.get("event")=="SHUTDOWN":
                self.shutdown=data["data"].get("guest") and data["data"].get("reason")=="guest-shutdown"
                break
        if not self.shutdown:
            raise ValueError("게스트 내부의 정상 종료 신호가 누락됐습니다.")


def exercise(work,process,out,started,source_sha,raw_sha,resolution=vm_runtime.DEFAULT_DISPLAY):
    # The caller can only create a new QA directory. No arbitrary files are overwritten.
    out.mkdir(mode=0o700,parents=False,exist_ok=False)
    console=work/"console.log"
    controller=None
    viewport=Viewport(resolution)
    def marker(tag,seconds,count=1):
        deadline=time.monotonic()+seconds
        while process.poll() is None and time.monotonic()<deadline:
            data=console.read_bytes() if console.is_file() else b""
            if data.count(tag.encode())>=count:
                return
            if b"MOMO_VIEWER_MODE_MISMATCH" in data:
                raise ValueError("가상 그래픽 장치가 요청한 해상도를 지원하지 않습니다.")
            if b"MOMO_QA_FAILED" in data or b"MOMO_VIEWER_INIT_FAILED" in data:
                break
            time.sleep(.3)
        raise ValueError("가상 시험 결과가 도착하지 않았습니다. "+tag)
    try:
        marker("MOMO_VIEWER_HANDOFF",60)
        controller=Monitor(work,out,viewport)
        seen_splash=controller.watch_boot(console)
        marker("MOMO_QA_READY no-nic no-camera no-audio",230)
        ready=time.monotonic()-started
        marker("MOMO_QA_NATIVE Rust 1.0.5 AF_UNIX",8)
        marker("MOMO_QA_OUTPUT "+resolution,8)
        marker("MOMO_QA_CATALOG 116",15)
        marker("MOMO_QA_MODEL_FILES",15)
        marker("MOMO_QA_OPENBOT_PROFILE",15)
        marker("MOMO_QA_DISPLAY "+resolution,15)
        marker("MOMO_QA_STATE 0 0 none",15)
        marker("MOMO_QA_LANGUAGE ko",12)
        m=controller
        pointer,=m.command("query-mice")
        if not pointer["absolute"] or not pointer["current"] or "Virtio Tablet" not in pointer["name"]:
            raise ValueError("절대 좌표 입력 장치가 준비되지 않았습니다.")
        journey=Journey(viewport)
        def screen(name,scene):
            m.until(name,*journey.probes[scene])

        def power_review(name,count):
            # Serial state can arrive before a large framebuffer has painted
            # the confirmation. Do not inject a tap into the previous screen.
            marker("MOMO_QA_STATE 1 1 power",16,count)
            screen(name,"power-review")

        screen("01-welcome","welcome")
        for i,(tag,x,y) in enumerate(journey.lang_choices):
            m.click(*journey.language)
            screen("01a-language" if i==0 else "","languages")
            m.click(x,y)
            marker("MOMO_QA_LANGUAGE "+tag,15,2 if tag=="ko" else 1)
            screen("01"+chr(ord("b")+i)+"-"+tag,"welcome")
        m.click(*journey.start)
        screen("02-wifi","wifi")
        m.click(721,57)
        screen("03-api","api")
        m.click(700,57)
        marker("MOMO_QA_STATE 1 0 none",12)
        screen("04-face","dock")
        m.click(*journey.control_button)
        screen("04a-control","control")
        m.click(*journey.guide)
        screen("04b-capabilities","abilities")
        m.click(*journey.shortcut)
        screen("04c-draft","chat")
        idle=console.read_bytes().count(b"MOMO_QA_IDLE_NO_REQUEST")
        marker("MOMO_QA_IDLE_NO_REQUEST",12,idle+1)
        # The only request submitted is a predefined read-only command in a
        # disposable, credential-free guest with no network device.
        m.click(*journey.send)
        marker("MOMO_QA_LOCAL_HEALTH_REPLY",22)
        time.sleep(.6)
        m.capture("04d-local-health")
        m.click(*journey.close)
        screen("","dock")
        m.click(*journey.book_button)
        screen("05-book","book")
        m.click(*journey.note_tab)
        screen("","notes")
        m.click(*journey.expand)
        screen("05a-zoom","zoom")
        m.click(*journey.restore)
        screen("","notes")
        m.click(*journey.minimise)
        screen("05b-minimised","dock")
        m.click(*journey.book_button)
        screen("05c-return","notes")
        m.click(*journey.add)
        screen("05d-editor","editor")
        m.click(457,102)
        screen("06-keyboard","keyboard")
        for position in (journey.letter_m,journey.letter_o)*2:
            m.click(*position)
        m.click(*journey.done)
        screen("07-note","editor")
        m.click(699,435)
        marker("MOMO_QA_NOTE_OK",16)
        screen("08-saved","notes")
        m.click(*journey.close)
        screen("","dock")
        m.click(*journey.settings_button)
        screen("08a-settings","ai-local-ready")
        m.click(*journey.display_tab)
        screen("08b-display","settings")
        for label,button in (("08c-modes",journey.modes),("08d-aspect",journey.aspects)):
            m.click(*button)
            screen(label,"aspect")
            m.escape()
            screen("","settings")
        m.click(*journey.system_tab)
        screen("09-power","system")
        m.click(*journey.shutdown)
        power_review("10-confirm",1)
        m.click(517,389)
        marker("MOMO_QA_STATE 1 1 none",12,2)
        screen("","system")
        m.click(*journey.restart)
        power_review("11-restart",2)
        m.click(652,387)
        marker("MOMO_VIEWER_HANDOFF",100,2)
        marker("MOMO_QA_READY no-nic no-camera no-audio",270,2)
        marker("MOMO_QA_NATIVE Rust 1.0.5 AF_UNIX",8,2)
        marker("MOMO_QA_OUTPUT "+resolution,8,2)
        marker("MOMO_QA_CATALOG 116",15,2)
        marker("MOMO_QA_MODEL_FILES",15,2)
        marker("MOMO_QA_OPENBOT_PROFILE",15,2)
        marker("MOMO_QA_DISPLAY "+resolution,15,2)
        marker("MOMO_QA_LANGUAGE ko",15,3)
        marker("MOMO_QA_NOTE_OK",12,2)
        m.capture("12-booted")
        if m.guest_resets!=1:
            raise ValueError("한 번의 가상 재부팅이 확인되지 않았습니다.")
        m.escape()
        screen("","dock")
        m.click(*journey.book_button)
        screen("","book")
        m.click(*journey.note_tab)
        screen("13-restored","notes")
        m.escape()
        screen("","dock")
        m.click(*journey.settings_button)
        screen("","ai-local-ready")
        m.click(*journey.system_tab)
        screen("","system")
        m.click(*journey.shutdown)
        power_review("14-shutdown",3)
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
            "guest":f"DeskPet OS 1.0.5, QEMU virt, AArch64, Virtio GPU {resolution}, SDL dummy",
            "resolution":resolution,"frame_width":viewport.width,"frame_height":viewport.height,
            "content_bounds":[viewport.left,viewport.top,viewport.content_width,viewport.content_height],
            "desktop_bounds":viewport.desktop,"keyboard_bounds":viewport.keyboard,
            "bottom_tabs":viewport.portrait,"tablet_positions":m.tablet_positions,
            "control_scale":viewport.scale,
            "wallpaper_samples":m.wallpaper_samples,
            "power_dialogs_verified_before_input":3,
            "resolution_picker_opened_and_closed":True,
            "aspect_picker_opened_and_closed":True,
            "openbot_profile_and_model_files_both_boots":True,
            "panel_size_and_mode_list_confirmed_both_boots":True,
            "output_confirmed_both_boots":True,
            "guest_kernel":"6.12.122+deb13-arm64",
            "panel_runtime":"Rust / Wayland","native_version":"1.0.5",
            "installed_session":"momo --session / labwc / momo --present / momo --panel",
            "momo_sha256":release_hashes[0].decode("ascii"),
            "panel_transport":"AF_UNIX 0660","webengine_loaded":False,
            "languages_selected":["ko","en","ja","zh-CN","ko"],"language_after_reboot":"ko",
            "catalogue_rows":116,"control_center":True,"draft_without_submission":True,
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
