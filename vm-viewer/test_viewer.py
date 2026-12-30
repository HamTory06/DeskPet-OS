"""Read-only checks for the local viewer. No VM, physical device or internet needed."""
from pathlib import Path
import json
import lzma
import os
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

sys.path.insert(0,str(Path(__file__).resolve().parent))
import viewer
import qa_input
import vm_runtime as runtime


class Checks(unittest.TestCase):
    def setUp(self):
        root=tempfile.TemporaryDirectory()
        self.addCleanup(root.cleanup)
        self.work=Path(root.name)
        self.image=self.work/viewer.RELEASE
        self.image.write_bytes(b"sample")
        self.sha=runtime.digest(self.image)
        self.sidecar=self.work/(viewer.RELEASE+".sha256")
        self.line=self.sha+"  "+self.image.name+"\n"

    def test_missing_or_conflicting_hash_rejected(self):
        with self.assertRaises(ValueError):
            viewer.image_identity(self.image)
        self.sidecar.write_text(self.line)
        self.assertEqual(viewer.image_identity(self.image),(self.sha,None))
        index=self.work/"SHA256SUMS"
        index.write_text(self.line.replace(self.sha,"7"*64))
        with self.assertRaises(ValueError):
            viewer.image_identity(self.image)
        index.write_text(self.line*2)
        with self.assertRaises(ValueError):
            viewer.image_identity(self.image)

    def test_manifest_and_modification(self):
        item=dict(extract_size=runtime.IMAGE_BYTES,
                  extract_sha256="0"*64,image_download_size=6,image_download_sha256=self.sha)
        (self.work/viewer.MANIFEST).write_text(json.dumps({"os_list":[item]}))
        self.assertEqual(viewer.image_identity(self.image),(self.sha,"0"*64))
        self.image.write_bytes(b"tamper")
        with self.assertRaises(ValueError):
            viewer.image_identity(self.image)

    def test_no_device_or_symlink(self):
        dest=self.work/"alias"
        dest.symlink_to(self.image)
        for path in (Path("/dev/null"),dest,self.work):
            with self.assertRaises(ValueError):
                viewer.ordinary(path)

    def test_extracted_image_uses_only_raw_hash(self):
        raw=self.image.with_suffix("")
        raw.write_bytes(b"unpacked")
        raw_hash=runtime.digest(raw)
        item=dict(extract_size=8,extract_sha256=raw_hash,
                  image_download_size=6,image_download_sha256=self.sha)
        (self.work/"SHA256SUMS").write_text(self.line)
        (self.work/viewer.MANIFEST).write_text(json.dumps({"os_list":[item]}))
        with patch.object(runtime,"IMAGE_BYTES",8):
            self.assertEqual(viewer.image_identity(raw),(raw_hash,raw_hash))
            raw.write_bytes(b"modified")
            with self.assertRaises(ValueError):
                viewer.image_identity(raw)

    def test_bad_deb_never_overwritten(self):
        row=viewer.requirements()[1]
        bad=self.work/row["name"]
        bad.write_bytes(b"keep")
        with patch("subprocess.run", side_effect=AssertionError("no curl")):
            with self.assertRaises(ValueError):
                viewer.checked_package(self.work,row,True)
        self.assertEqual(bad.read_bytes(),b"keep")

    def test_guest_env(self):
        with patch.dict(os.environ,{"CUSTOM_SECRET":"empty","PULSE_SERVER":"dummy","DISPLAY":":0"}):
            hidden=runtime.qemu_environment(self.work,True)
            regular=runtime.qemu_environment(self.work,False)
        self.assertNotIn("DISPLAY",hidden)
        self.assertEqual(regular["DISPLAY"],":0")
        for env in (hidden,regular):
            self.assertNotIn("CUSTOM_SECRET",env)
            self.assertNotIn("PULSE_SERVER",env)
            self.assertEqual(env["SDL_AUDIODRIVER"],"dummy")

    def test_expansion_rejects_oversize(self):
        self.image.write_bytes(lzma.compress(b"data"*200))
        with patch.object(runtime,"IMAGE_BYTES",400), self.assertRaises(ValueError):
            viewer.expand(self.image,self.work,None)

    def test_invalid_layout(self):
        # Use an intentionally tiny file model. Never touch a partition or device.
        raw=self.work/"wrong.img"
        with raw.open("wb") as f:
            f.write(bytes(510)+b"\x55\xaa")
        with patch.object(runtime,"IMAGE_BYTES",512), self.assertRaises(ValueError):
            runtime.verify_raw(raw)

    def test_manifest_hash_not_used_as_an_image_path(self):
        self.assertEqual(viewer.select_image(str(self.image)),self.image)
        with self.assertRaises(ValueError):
            viewer.select_image("https://invalid.example/no.img.xz")

    def test_packages_locked(self):
        rows=viewer.requirements()
        self.assertEqual(len({s["name"] for s in rows}),43)
        self.assertEqual(sum(s["size"] for s in rows),117551706)
        self.assertEqual(sum(s["scope"]=="guest" for s in rows),2)

    def test_guest_uses_the_installed_rust_release_in_place(self):
        source=(runtime.HERE/"guest-init").read_text()
        probe=(runtime.HERE/"viewer-qa").read_text()
        self.assertIn('DESKPET_VIRTUAL_OUTPUT=1',source)
        self.assertIn('linux,dummy-virt',source)
        self.assertIn('releases/1.0.4',source)
        self.assertIn('MOMO_VIEWER_RELEASE_MISMATCH',source)
        self.assertNotIn('ExecStart=/opt/deskpet/',source)
        for label in ('MOMO_QA_NATIVE Rust 1.0.4 AF_UNIX','--health','--version','check_momo "$display_uid" panel'):
            self.assertIn(label,probe)
        self.assertFalse(any(line.strip().startswith(('python','/usr/bin/python')) for line in (source+probe).splitlines()))

    def test_published_artifact_names(self):
        self.assertEqual(viewer.RELEASE,"DeskPet-OS-1.0-arm64.img.xz")
        self.assertEqual(viewer.MANIFEST,"DeskPet-OS-1.0.rpi-imager-manifest")

    def test_virtual_mode_limits_and_command_injection_rejected(self):
        self.assertEqual(runtime.DEFAULT_DISPLAY,"800x480")
        for mode,want in [("800x480",(800,480)),("320x240",(320,240)),
                          ("1366 × 768",(1366,768)),("1280X720",(1280,720)),
                          ("5120x1440",(5120,1440)),("1440x5120",(1440,5120)),
                          ("5120x1728",(5120,1728)),("2160x4096",(2160,4096)),("4096x2160",(4096,2160))]:
            self.assertEqual(runtime.dimensions(mode),want)
        for mode in ("319x240","320x239","4096x2161","5121x240","320x5121","5120x1729","1729x5120","5120x2880","0x0",
                     "1280x720,edid=off","1024x768 root=/dev/sda","800x480;cmd",
                     "abc", "1920x1080@60","0800x0480","1 280x720","４００x３００"):
            with self.assertRaises(ValueError):
                runtime.dimensions(mode)

    def test_scale_and_extended_wallpaper_match_the_rust_panel(self):
        for mode,expected in [("800x480",(0,0,800,480)),("1280x720",(40,0,1200,720)),
                             ("1024x768",(0,77,1024,614)),("1920x1080",(60,0,1800,1080)),
                             ("1280x800",(0,16,1280,768)),("480x800",(0,256,480,288))]:
            frame=qa_input.Viewport(mode)
            self.assertEqual((frame.left,frame.top,frame.content_width,frame.content_height),expected)
            self.assertEqual(bool(frame.wallpaper_points()),mode!="800x480")
            for x,y in frame.wallpaper_points():
                self.assertTrue(0<=x<frame.width and 0<=y<frame.height)
                self.assertTrue(x<frame.left or y<frame.top or x>=frame.left+frame.content_width
                                or y>=frame.top+frame.content_height)
            for x,y in [(0,0),(799,479),(744,33),(54,40),(706,40),(245,291),(710,429)]:
                mx,my=frame.axis(x,y)
                self.assertTrue(0<=mx<=32767 and 0<=my<=32767)
                gx=mx*(frame.width-1)/32767
                gy=my*(frame.height-1)/32767
                self.assertLess(abs((gx-frame.offset_x)/frame.scale-x),2)
                self.assertLess(abs((gy-frame.offset_y)/frame.scale-y),2)
            with self.assertRaises(ValueError):
                frame.point(-frame.dx-1,0)
            with self.assertRaises(ValueError):
                frame.point(0,frame.bottom)

    def test_desktop_keyboard_and_tabs_follow_the_actual_panel(self):
        for mode,desktop,keys,note,display,power in [
            ("800x480",[0,0,800,480],[0,0,800,480],(80,292),(80,267),(80,432)),
            ("1280x720",[1,0,1278,720],[1,0,1278,720],(54,292),(54,267),(54,432)),
            ("1024x768",[0,0,1024,768],[0,0,1024,768],(80,268),(80,235),(80,424)),
            ("480x800",[0,0,480,800],[0,428,480,372],(115,861),(682,805),(588,861)),
            ("1024x1024",[0,0,1024,1024],[0,230,1024,794],(115,595),(682,539),(588,595)),
            ("3840x1080",[615,0,2610,1080],[615,0,2610,1080],(-100,292),(-100,267),(-100,432)),
        ]:
            frame=qa_input.Viewport(mode)
            journey=qa_input.Journey(frame)
            self.assertEqual(frame.desktop,desktop,mode)
            self.assertEqual(frame.keyboard,keys,mode)
            self.assertEqual((journey.note_tab,journey.display_tab,journey.system_tab),
                             (note,display,power),mode)
            if frame.portrait:
                self.assertGreater(journey.note_tab[1],frame.bottom-126)
                self.assertLess(journey.display_tab[1],journey.system_tab[1])
            else:
                self.assertLess(journey.note_tab[0],194-frame.dx)
        self.assertEqual(qa_input.Viewport("320x4096").dy,476)

    def test_projected_tablet_and_probes_stay_in_bounds(self):
        for mode in ["800x480","1280x720","1024x768","1366x768","320x240","480x800",
                     "720x1280","1024x1024","2160x4096","4096x240","320x4096","4096x2160",
                     "5120x1440","1440x5120","5120x240","320x5120"]:
            view=qa_input.Viewport(mode)
            path=qa_input.Journey(view)
            targets=[p for p in vars(path).values() if isinstance(p,tuple) and len(p)==2]
            for patches in path.probes.values():
                for x,y,_ in patches:
                    targets.extend([(x-7,y-7),(x+7,y+7)])
            for x,y in targets:
                px,py=view.point(x,y)
                self.assertTrue(0<=px<view.width and 0<=py<view.height,(mode,x,y))
                tx,ty=view.axis(x,y)
                self.assertTrue(0<=tx<=32767 and 0<=ty<=32767)
                # A tablet coordinate is rounded once on the 0..32767 axis.
                # Test half a step with integers and recover the exact target pixel.
                for axis, pixel, span in ((tx,px,view.width-1),(ty,py,view.height-1)):
                    self.assertLessEqual(2*abs(axis*span-pixel*32767),span)
                    self.assertEqual(round(axis*span/32767),pixel)
            left,top,width,height=view.keyboard
            for x,y in [path.letter_m,path.letter_o,path.done]:
                px,py=view.point(x,y)
                self.assertTrue(left<=px<left+width and top<=py<top+height)

    def test_plymouth_samples_follow_scale_cap_and_only_rotate_on_the_native_panel(self):
        for mode, eyes in {
            "800x480": ((312,171),(488,171)),
            "480x800": ((170,312),(170,488)),
            "720x1280": ((281,578),(439,578)),
            "1280x720": ((508,256),(772,256)),
            "2560x1080": ((1104,402),(1456,402)),
            "3840x2160": ((1744,942),(2096,942)),
            "320x240": ((125,92),(195,92)),
        }.items():
            self.assertEqual(qa_input.Viewport(mode).boot_eyes(),eyes,mode)

    def test_power_review_targets_the_centered_enabled_confirm_button(self):
        for size in ("320x240","800x480","1280x720","720x1280","2560x1080","3840x2160"):
            view = qa_input.Viewport(size)
            before = qa_input.Journey(view).probes["power-review"]
            colors = [rgb for _,_,rgb in before]
            self.assertEqual(colors, ["c73841", "c73841", "fbfcfd"])
            # Sample both red edges, outside the white lettering.
            self.assertLess(before[0][0] + 7, 624)
            self.assertGreater(before[1][0] - 7, 679)
            for x, y, _ in before:
                self.assertTrue(370 < y < 410)
                view.point(x, y)

    def test_picker_shade_sample_tracks_the_header_outside_the_centered_sheet(self):
        for size in ("320x240", "800x480", "1024x768", "720x1280", "2560x1080", "2160x4096", "5120x1440", "1440x5120"):
            view = qa_input.Viewport(size)
            patches = qa_input.Journey(view).probes["aspect"]
            # The light interior probes stay on the sheet. Its dimmed surround
            # follows the blank part of the language selector in the header.
            x, y, shade = patches[0]
            self.assertGreater(x - 7, 711)
            self.assertEqual(x - view.dx, 727)
            self.assertEqual(y + view.dy, 35)
            self.assertEqual(shade, "a1a5af")
            self.assertEqual(patches[1:], ((103, 236, "fbfbfd"), (697, 236, "fbfbfd")))

    @unittest.skipUnless(sys.platform == "linux", "the guest uses Bash")
    def test_observer_waits_for_the_last_power_dialog_but_never_reads_during_teardown(self):
        # Replay the actual state checks with a finite input stream, no UNIX
        # socket, shell command from the fixture, virtual machine or signals.
        source=(runtime.HERE/"viewer-qa").read_text(encoding="utf-8")
        loop=source[source.index("previous=\nnoted=no"):]
        script=("set -euo pipefail\nmode=800x480\n"+loop.split("    if ! data=",1)[0]+
                "    IFS= read -r data || exit 17\n    test -n "+loop.split("    test -n ",1)[1])
        script=script.replace("    sleep .4","    :")
        def run(states):
            rows=[]
            for setup,n,pending in states:
                row=dict(simulator=False,version="1.0.4",native="rust",camera=False,mic=False,
                         openai=False,setup=bool(setup),language="ko",embeddedAssistant=True,
                         provider="openbot",items=[dict(kind="note",title="모모")] if n else [],
                         pending=dict(kind=pending) if pending else None,history=[],
                         capabilities=[dict(id="os_control.displayAspect")]+
                                      [dict(id="os_status.test"+chr(97+i//26)+chr(97+i%26)) for i in range(88)])
                rows.append(json.dumps(row,ensure_ascii=False,separators=(",",":")))
            rows.append('{"invalid":"already closing"}')
            return subprocess.run(["bash","-c",script],input="\n".join(rows)+"\n",
                                  text=True,capture_output=True,timeout=8)
        home=(1,1,None)
        power=(1,1,"power")
        fresh=[(0,0,None),(1,0,None),home,power,home]
        self.assertNotEqual(run(fresh).returncode,0)  # Cancel alone is not completion.
        self.assertNotEqual(run([home,(1,1,"unrecognized")]).returncode,0)
        for seq,expected in ((fresh+[power,home],2),([home,power,home],1)):
            result=run(seq)
            self.assertEqual(result.returncode,0,result.stderr)
            self.assertIn(f"MOMO_QA_OBSERVER_DONE {expected}",result.stdout)
            self.assertEqual(result.stdout.count("MOMO_QA_STATE 1 1 power"),expected)

    def test_openbot_probe_reads_fixed_state_without_starting_an_engine(self):
        code=(runtime.HERE/"viewer-qa").read_text(encoding="utf-8")
        self.assertIn('test "$count" = 89',code)
        self.assertIn('"id":"os_control.displayAspect"',code)
        self.assertIn('"embeddedAssistant":true',code)
        self.assertIn('"provider":"openbot"',code)
        self.assertIn('MOMO_QA_MODEL_FILES',code)
        self.assertNotIn("x-openbot-agent-token",code)
        self.assertNotIn("systemctl start",code)
        self.assertNotIn("http://",code)
        self.assertNotIn("https://",code)

    def test_selected_dimensions_reach_only_the_disposable_gpu_and_session(self):
        with patch.object(runtime,"verify_raw"),patch.object(runtime,"initramfs",return_value=(self.work/"vmlinuz",self.work/"initrd")), \
             patch("subprocess.run"),patch("subprocess.check_output") as info,patch("subprocess.Popen") as create:
            info.return_value=json.dumps({"format":"qcow2","full-backing-filename":str(self.image.resolve()),
                                           "backing-filename-format":"raw","virtual-size":runtime.IMAGE_BYTES})
            runtime.boot(self.work,self.image,resolution="1024x768",hidden=True,fullscreen=True)
            args=create.call_args.args[0]
            self.assertIn("virtio-gpu-pci,xres=1024,yres=768,max_outputs=1",args)
            self.assertIn("deskpet.viewport=1024x768",args[args.index("-append")+1])
            self.assertNotIn("full-screen=on",args[args.index("-display")+1])
            self.assertEqual(args[args.index("-nic")+1],"none")
            self.assertEqual(create.call_args.kwargs["env"]["SDL_VIDEODRIVER"],"dummy")
            runtime.boot(self.work,self.image,resolution="1280x720",fullscreen=True)
            args=create.call_args.args[0]
            self.assertIn("full-screen=on",args[args.index("-display")+1])
            self.assertNotIn("-qmp",args)
        self.assertIn("DESKPET_VIRTUAL_MODE=",(runtime.HERE/"guest-init").read_text())


if __name__=="__main__":
    unittest.main()
