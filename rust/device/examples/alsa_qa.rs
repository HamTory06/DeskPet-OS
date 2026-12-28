//! Optional virtual-only PCM integration probe. The test cannot be enabled on
//! a Raspberry Pi, Windows, or an ordinary Linux host by command-line options.
#![forbid(unsafe_code)]

#[cfg(not(all(target_os = "linux", target_arch = "aarch64")))]
fn main() {
    eprintln!("This check runs only inside the dedicated DeskPet ARM64 QA virtual machine.");
    std::process::exit(2);
}

#[cfg(all(target_os = "linux", target_arch = "aarch64"))]
fn main() {
    if let Err(reason) = guest::run() {
        println!(
            "PCM_QA {}",
            serde_json::json!({"event":"failed","reason":reason})
        );
        std::process::exit(1);
    }
}

#[cfg(all(target_os = "linux", target_arch = "aarch64"))]
mod guest {
    use deskpet_device::audio::{alsa_card, Audio, Command, Feedback, PACKET, RATE};
    use serde_json::{json, Value};
    use std::{
        fs::{self, File},
        io::{Seek, Write},
        os::unix::fs::FileExt,
        path::Path,
        process::{Child, Command as Process, Stdio},
        sync::mpsc::{self, Receiver, RecvTimeoutError},
        thread,
        time::{Duration, Instant},
    };
    type Result<T> = std::result::Result<T, &'static str>;
    const INPUT: [(i16, i16); 8] = [
        (4608, 0),
        (-8448, 0),
        (0, 6144),
        (0, -12288),
        (8192, 8192),
        (-3072, -3072),
        (3072, -3072),
        (4096, 6144),
    ];
    const OUTPUT: [i16; 8] = [4096, -8192, 12288, -16384, 6144, -4096, 8192, -12288];
    const DEVICE_STEP: usize = 1280; // 80 ms at 16 kHz
    const APP_STEP: usize = 1920; // 80 ms at 24 kHz
    const REPS: usize = 4;
    const DURATION_MS: u32 = 2560;
    const PINS: [&str; 4] = ["0c", "0p", "1c", "1p"];
    fn require(valid: bool, reason: &'static str) -> Result<()> {
        if valid {
            Ok(())
        } else {
            Err(reason)
        }
    }
    fn read(file: &str) -> Result<String> {
        fs::read_to_string(file).map_err(|_| "missing_test_file")
    }
    fn emit(v: Value) {
        println!("PCM_QA {v}");
    }

    fn guard() -> Result<()> {
        let cmdline = read("/proc/cmdline")?;
        for token in ["deskpet.alsa_qa=1", "deskpet.alsa_rust=1", "root=/dev/vda2"] {
            require(cmdline.split_whitespace().any(|s| s == token), "wrong_boot")?;
        }
        let dt = read("/sys/firmware/devicetree/base/compatible")?;
        require(
            dt.split('\0').any(|s| s == "linux,dummy-virt"),
            "not_qemu_virt",
        )?;
        require(
            fs::read_dir("/sys/class/net")
                .map_err(|_| "network")?
                .count()
                == 1
                && Path::new("/sys/class/net/lo").exists(),
            "no_network",
        )?;
        let kernel = read("/proc/asound/cards")?;
        require(
            kernel.contains("[ReSpeakerLite")
                && kernel.contains("Loopback")
                && kernel.lines().filter(|line| line.contains('[')).count() == 1,
            "not_aliased_loopback",
        )?;
        require(
            fs::canonicalize("/sys/class/sound/card0/device/driver/module")
                .ok()
                .as_deref()
                == Some(Path::new("/sys/module/snd_aloop")),
            "wrong_driver",
        )?;
        require(
            !Path::new("/sys/class/sound/card1").exists()
                && !Path::new("/proc/asound/card0/usbid").exists()
                && read("/proc/asound/card0/id")?.trim() == "ReSpeakerLite",
            "physical_card_not_permitted",
        )?;
        let passwd = read("/etc/passwd")?;
        let uid = passwd
            .lines()
            .find(|s| s.starts_with("deskpet-display:"))
            .and_then(|s| s.split(':').nth(2))
            .filter(|v| *v != "0")
            .ok_or("display_account_missing")?;
        let status = read("/proc/self/status")?;
        let uids = status
            .lines()
            .find(|l| l.starts_with("Uid:"))
            .ok_or("identity")?;
        require(
            uids.split_whitespace().skip(1).eq([uid, uid, uid, uid]),
            "not_display_account",
        )?;
        require(
            alsa_card().as_deref() == Some("plughw:CARD=ReSpeakerLite,DEV=0"),
            "production_detection",
        )?;
        require(PACKET == 7680 && RATE == 24000, "app_format")?;
        require(
            std::env::var_os("ALSA_CONFIG_PATH").is_none(),
            "test_override",
        )?;
        Ok(())
    }
    fn field(pin: &str, key: &str) -> Result<String> {
        read(&format!("/proc/asound/card0/pcm{pin}/sub0/{key}"))
    }
    fn running(pins: &[&str]) -> bool {
        pins.iter()
            .all(|p| field(p, "status").is_ok_and(|s| s.starts_with("state: RUNNING")))
    }
    fn closed(pins: &[&str]) -> bool {
        pins.iter().all(|p| {
            ["status", "hw_params"]
                .iter()
                .all(|name| field(p, name).is_ok_and(|v| v.trim() == "closed"))
        })
    }
    fn shape(monitor_ms: usize) -> Result<Value> {
        let mut info = json!({});
        for pin in PINS {
            let params = field(pin, "hw_params")?;
            let prop = |key: &str| {
                params
                    .lines()
                    .filter_map(|line| line.split_once(": "))
                    .find(|(k, _)| *k == key)
                    .and_then(|(_, v)| v.split_whitespace().next())
                    .ok_or("hw_params")
            };
            let period = prop("period_size")?.parse::<u32>().map_err(|_| "period")?;
            let buffer = prop("buffer_size")?.parse::<u32>().map_err(|_| "buffer")?;
            require(
                prop("rate")? == "16000"
                    && prop("channels")? == "2"
                    && prop("format")? == "S16_LE"
                    && period
                        == if pin == "1c" && monitor_ms == 16 {
                            64
                        } else {
                            320
                        }
                    && (pin != "1c" || buffer as usize == monitor_ms * 16),
                "kernel_format",
            )?;
            info[pin] = json!({"rate":16000,"channels":2,"format":"S16_LE","period_frames":period,"buffer_frames":buffer});
        }
        Ok(info)
    }
    struct Peer(Child);
    impl Peer {
        fn open(capture: bool, file: &File, monitor_ms: usize) -> Result<Self> {
            let fd = file.try_clone().map_err(|_| "peer_descriptor")?;
            let mut cmd = Process::new(if capture {
                "/usr/bin/arecord"
            } else {
                "/usr/bin/aplay"
            });
            cmd.args([
                "-q",
                "-D",
                "hw:CARD=ReSpeakerLite,DEV=1,SUBDEV=0",
                "-t",
                "raw",
                "-f",
                "S16_LE",
                "-r",
                "16000",
                "-c",
                "2",
            ])
            .arg(if capture && monitor_ms == 16 {
                "--period-time=4000"
            } else {
                "--period-time=20000"
            })
            .arg(format!(
                "--buffer-time={}",
                if capture { monitor_ms * 1000 } else { 160000 }
            ))
            .stderr(Stdio::null());
            if capture {
                cmd.stdin(Stdio::null()).stdout(fd);
            } else {
                cmd.arg("--start-delay=20000")
                    .stdin(fd)
                    .stdout(Stdio::null());
            }
            cmd.spawn().map(Self).map_err(|_| "peer_start")
        }
    }
    impl Drop for Peer {
        fn drop(&mut self) {
            if self.0.try_wait().is_ok_and(|s| s.is_none()) {
                let _ = self.0.kill();
            }
            let _ = self.0.wait();
        }
    }

    #[derive(Default)]
    struct Watch {
        last: Value,
        played: Option<u32>,
        pcm: Vec<i16>,
        max_input: f64,
        max_output: f64,
    }
    impl Watch {
        fn update(&mut self, rx: &Receiver<Feedback>) -> Result<()> {
            match rx.recv_timeout(Duration::from_millis(12)) {
                Ok(Feedback::Capture(packet)) => {
                    require(packet.len() == PACKET, "packet_length")?;
                    self.pcm.extend(
                        packet
                            .as_chunks::<2>()
                            .0
                            .iter()
                            .copied()
                            .map(i16::from_le_bytes),
                    );
                }
                Ok(Feedback::State(state)) => {
                    self.max_input = self
                        .max_input
                        .max(state["input_level"].as_f64().unwrap_or(0.));
                    self.max_output = self
                        .max_output
                        .max(state["output_level"].as_f64().unwrap_or(0.));
                    self.last = state;
                }
                Ok(Feedback::Played(ms)) => self.played = Some(ms),
                Ok(Feedback::Failure(_)) => return Err("native_device_error"),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return Err("worker_gone"),
            }
            Ok(())
        }
        fn until(
            &mut self,
            rx: &Receiver<Feedback>,
            timeout: u64,
            name: &'static str,
            condition: impl Fn(&Watch) -> bool,
        ) -> Result<()> {
            let end = Instant::now() + Duration::from_millis(timeout);
            while !condition(self) {
                require(Instant::now() < end, name)?;
                self.update(rx)?;
            }
            Ok(())
        }
        fn observe(&mut self, rx: &Receiver<Feedback>, ms: u64) -> Result<()> {
            let until = Instant::now() + Duration::from_millis(ms);
            self.until(rx, ms + 200, "observe", |_| Instant::now() >= until)
        }
        fn packets(&self) -> usize {
            self.pcm.len() * 2 / PACKET
        }
    }

    fn analyse_input(samples: &[i16]) -> (bool, Value) {
        let means = INPUT.map(|(l, r)| ((i32::from(l) + i32::from(r)) / 2) as i16);
        let mut runs = Vec::new();
        let mut start = 0;
        for next in 1..=samples.len() {
            if next == samples.len() || samples[start] != samples[next] {
                if next - start >= 16 {
                    runs.push((samples[start], start, next - start));
                }
                start = next;
            }
        }
        // The device may start or stop part way through the first and last plateaus.
        if runs.len() < 20 {
            return (false, json!({"complete_steps":0}));
        }
        let runs = &runs[1..runs.len() - 1];
        let complete = means
            .iter()
            .all(|wanted| runs.iter().any(|r| r.0 == *wanted));
        let ordered = runs.windows(2).all(|p| {
            means
                .iter()
                .position(|x| *x == p[0].0)
                .is_some_and(|j| means[(j + 1) % means.len()] == p[1].0)
        });
        let lengths: Vec<_> = runs.windows(2).map(|p| p[1].1 - p[0].1).collect();
        let stable = runs.iter().map(|r| r.2).min().unwrap_or(0);
        let correct = complete
            && ordered
            && stable >= APP_STEP - 4
            && lengths.iter().all(|n| n.abs_diff(APP_STEP) <= 2);
        (
            correct,
            json!({"source_frames_per_80ms":DEVICE_STEP,"expected_frames_per_80ms":APP_STEP,
                "min_step_frames":lengths.iter().min(),"max_step_frames":lengths.iter().max(),
                "min_stable_frames":stable,"complete_steps":runs.len(),"channel_means":complete,
                "ordered":ordered,"app_frames":samples.len()}),
        )
    }

    fn analyse_output(sink: &File, monitor_ms: usize) -> Result<(bool, Value)> {
        let size = sink.metadata().map_err(|_| "capture_metadata")?.len() as usize;
        require(size % 4 == 0 && size < 4_000_000, "output_size")?;
        let mut bytes = vec![0; size];
        sink.read_exact_at(&mut bytes, 0)
            .map_err(|_| "loopback_data")?;
        let mut frames = Vec::with_capacity(size / 4);
        let mut identical = true;
        for frame in bytes.as_chunks::<4>().0 {
            identical &= frame[0..2] == frame[2..4];
            frames.push(i16::from_le_bytes([frame[0], frame[1]]));
        }
        let first = frames.iter().position(|n| *n != 0).ok_or("no_output")?;
        let expected = REPS * OUTPUT.len() * DEVICE_STEP;
        let scaled = OUTPUT.map(|v| (i32::from(v) * 28 * 8 / 1000) as i16);
        let matched = frames[first..]
            .iter()
            .take(expected)
            .enumerate()
            .filter(|(i, s)| **s == scaled[(i / DEVICE_STEP) % scaled.len()])
            .count();
        // Report the location and character of every mismatch without exporting PCM.
        let diff: Vec<_> = (0..expected)
            .filter(|&i| {
                frames.get(first + i).copied() != Some(scaled[(i / DEVICE_STEP) % scaled.len()])
            })
            .collect();
        let echo = |ring: usize| {
            diff.iter()
                .filter(|i| {
                    let idx = first + **i;
                    let Some(previous) = idx.checked_sub(ring).and_then(|j| frames.get(j)) else {
                        return false;
                    };
                    frames.get(idx).is_some_and(|v| *v != 0 && *v == *previous)
                })
                .count()
        };
        let runs =
            diff.windows(2).filter(|p| p[1] != p[0] + 1).count() + usize::from(!diff.is_empty());
        let errors = json!({"frames":diff.len(),"segments":runs,
            "first":diff.first(),"last":diff.last(),
            "zero_count":diff.iter().filter(|i|frames.get(first+**i)==Some(&0)).count(),
            "nonzero_monitor_repeats":echo(monitor_ms*16),"nonzero_source_repeats":echo(1280),
            "nonzero_span_frames":frames.iter().rposition(|v|*v!=0).map(|last|last+1-first)});
        let tail = frames
            .get(first + expected..)
            .is_some_and(|v| v.iter().all(|s| *s == 0));
        let trailing = frames.get(first + expected..).unwrap_or_default();
        let n = trailing.iter().filter(|v| **v != 0).count();
        let last = trailing.iter().rposition(|v| *v != 0).map_or(0, |i| i + 1);
        let repeated = trailing
            .iter()
            .filter(|v| **v != 0)
            .all(|v| *v == *scaled.last().unwrap());
        let ring_match = |period: usize| {
            trailing
                .iter()
                .enumerate()
                .filter(|(i, v)| **v != 0 && frames[first + expected + *i - period] == **v)
                .count()
        };
        let matching_source_ring = ring_match(1280);
        let matching_monitor_ring = ring_match(monitor_ms * 16);
        let known_markers = trailing
            .iter()
            .filter(|v| **v != 0 && scaled.contains(v))
            .count();
        let distinct = trailing
            .iter()
            .filter(|v| **v != 0)
            .copied()
            .collect::<std::collections::BTreeSet<_>>()
            .len();
        let correct = identical && matched == expected && tail;
        Ok((
            correct,
            json!({"app_frames":REPS*OUTPUT.len()*APP_STEP,"device_frames_expected":expected,
            "device_frames_matched":matched,"mismatch":errors,"stereo_identical":identical,"silence_after":tail,"tail_nonzero_frames":n,"matching_source_ring":matching_source_ring,
             "matching_monitor_ring":matching_monitor_ring,"monitor_buffer_ms":monitor_ms, "tail_matches_known_marker":known_markers,"tail_distinct_levels":distinct,
                "tail_last_nonzero_end":last,"tail_final_value_only":repeated,
                "captured_frames":frames.len(),"first_frame":first}),
        ))
    }

    fn direct_reference(zero_frames: usize, use_hw: bool, monitor_ms: usize) -> Result<bool> {
        guard()?;
        let sink = tempfile::tempfile_in("/tmp").map_err(|_| "anonymous_sink")?;
        let mut source = tempfile::tempfile_in("/tmp").map_err(|_| "anonymous_source")?;
        for _ in 0..REPS {
            for v in OUTPUT {
                let level = (i32::from(v) * 28 * 8 / 1000) as i16;
                source
                    .write_all(&level.to_le_bytes().repeat(if use_hw {
                        DEVICE_STEP * 2
                    } else {
                        APP_STEP
                    }))
                    .map_err(|_| "ref_data")?;
            }
        }
        source
            .write_all(&vec![
                0;
                if use_hw {
                    4 * zero_frames
                } else {
                    2 * zero_frames
                }
            ])
            .map_err(|_| "test_end")?;
        source.rewind().map_err(|_| "ref_rewind")?;
        let monitor = Peer::open(true, &sink, monitor_ms)?;
        let end = Instant::now() + Duration::from_secs(3);
        while !running(&["1c"]) {
            require(Instant::now() < end, "monitor_start")?;
            thread::sleep(Duration::from_millis(10));
        }
        let status = Process::new("/usr/bin/aplay")
            .args([
                "-q",
                "-D",
                if use_hw {
                    "hw:CARD=ReSpeakerLite,DEV=0,SUBDEV=0"
                } else {
                    "plughw:CARD=ReSpeakerLite,DEV=0"
                },
                "-t",
                "raw",
                "-f",
                "S16_LE",
                "-r",
                if use_hw { "16000" } else { "24000" },
                "-c",
                if use_hw { "2" } else { "1" },
                "--period-time=20000",
                "--buffer-time=80000",
            ])
            .stdin(source)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map_err(|_| "reference_failed")?;
        require(status.success(), "reference_exit")?;
        thread::sleep(Duration::from_millis(320));
        let (clean, measured) = analyse_output(&sink, monitor_ms)?;
        drop(monitor);
        require(closed(&PINS), "reference_still_open")?;
        let complete = measured["device_frames_matched"] == measured["device_frames_expected"]
            && measured["stereo_identical"] == true;
        let monitor_repeat = monitor_ms > 16
            && measured["tail_nonzero_frames"] == 64
            && measured["matching_monitor_ring"] == 64
            && measured["matching_source_ring"] == 0;
        let understood = complete && (clean || monitor_repeat);
        emit(
            json!({"event":"reference_aplay","direct_hw":use_hw,"zero_frames":zero_frames,
                   "clean":clean,"monitor_repeat":monitor_repeat,"output":measured}),
        );
        Ok(understood)
    }

    fn cycle(index: u8, monitor_ms: usize, guard_ms: u32) -> Result<bool> {
        guard()?;
        require(closed(&PINS), "already_in_use")?;
        let started = Instant::now();
        // The guest init mounts /tmp as private RAM. The file handles are anonymous.
        let mut source = tempfile::tempfile_in("/tmp").map_err(|_| "anonymous_source")?;
        let sink = tempfile::tempfile_in("/tmp").map_err(|_| "anonymous_sink")?;
        for _ in 0..26 {
            for (l, r) in INPUT {
                let frame = [l.to_le_bytes(), r.to_le_bytes()].concat();
                source
                    .write_all(&frame.repeat(DEVICE_STEP))
                    .map_err(|_| "numerical_pattern")?;
            }
        }
        source.rewind().map_err(|_| "rewind")?;
        let monitor = Peer::open(true, &sink, monitor_ms)?;
        let generator = Peer::open(false, &source, monitor_ms)?;
        let end = Instant::now() + Duration::from_secs(4);
        while !running(&["1c", "1p"]) {
            require(Instant::now() < end, "peer_timeout")?;
            thread::sleep(Duration::from_millis(10));
        }
        let (tx, rx) = mpsc::channel();
        let device = Audio::start(false, move |v| {
            let _ = tx.send(v);
        });
        let mut watcher = Watch::default();
        let send = |msg| device.send(msg).map_err(|_| "worker_command");
        send(Command::Voice(true))?;
        watcher.observe(&rx, 60)?;
        require(
            closed(&["0c", "0p"]) && watcher.pcm.is_empty(),
            "capture_before_permission",
        )?;
        // Supply the application's existing default volume, never touch an OS mixer.
        send(Command::Permissions {
            enabled: true,
            volume: 28,
            sound: true,
        })?;
        send(Command::Voice(true))?;
        watcher.until(&rx, 2500, "mic_start", |w| w.packets() > 0)?;
        let pcm = OUTPUT
            .iter()
            .flat_map(|v| v.to_le_bytes().repeat(APP_STEP))
            .collect::<Vec<_>>()
            .repeat(REPS);
        let padding = guard_ms as usize * usize::try_from(RATE).unwrap() / 1000 * 2;
        let mut with_guard = Vec::with_capacity(pcm.len() + 2 * padding);
        with_guard.resize(padding, 0);
        with_guard.extend_from_slice(&pcm);
        with_guard.resize(pcm.len() + 2 * padding, 0);
        send(Command::Audio(with_guard))?;
        send(Command::Finished)?;
        watcher.until(&rx, 1700, "duplex_start", |w| {
            w.last["playing"] == true && running(&PINS)
        })?;
        let parameters = shape(monitor_ms)?;
        let mark = watcher.packets();
        watcher.observe(&rx, 1520)?;
        require(running(&PINS), "duplex_lost")?;
        let simultaneous = watcher.packets() - mark;
        require(
            simultaneous >= 6 && watcher.max_input > 0. && watcher.max_output > 0.,
            "duplex_signal",
        )?;
        watcher.until(&rx, 4000, "finish_timeout", |w| {
            w.last["playing"] == false && closed(&["0p"])
        })?;
        send(Command::Interrupt)?;
        watcher.until(&rx, 500, "completion_report", |w| w.played.is_some())?;
        require(
            watcher.played.take() == Some(DURATION_MS + 2 * guard_ms),
            "completion_duration",
        )?;
        send(Command::Hold(true))?;
        send(Command::Confirm(true))?;
        watcher.until(&rx, 800, "hold_not_closed", |w| {
            w.last["paused"] == true && closed(&["0c"])
        })?;
        let held = watcher.packets();
        send(Command::Hold(false))?;
        watcher.observe(&rx, 340)?;
        require(
            watcher.packets() == held && closed(&["0c"]),
            "capture_while_confirming",
        )?;
        send(Command::Confirm(false))?;
        watcher.until(&rx, 2000, "reopen", |w| w.packets() >= held + 3)?;
        let (out_ok, output) = analyse_output(&sink, monitor_ms)?;
        send(Command::Audio(pcm))?;
        watcher.until(&rx, 1600, "interrupt_output_not_open", |w| {
            w.last["playing"] == true && running(&PINS)
        })?;
        watcher.observe(&rx, 380)?;
        send(Command::Interrupt)?;
        watcher.until(&rx, 700, "no_interrupt_report", |w| {
            w.played.is_some() && closed(&["0p"])
        })?;
        let interrupted = watcher.played.unwrap_or_default();
        require((100..1500).contains(&interrupted), "interrupt_position")?;
        send(Command::Disconnect)?;
        watcher.until(&rx, 950, "disconnect", |w| {
            w.last["active"] == false && closed(&["0c", "0p"])
        })?;
        drop(device);
        drop(generator);
        drop(monitor);
        require(closed(&PINS), "unreleased_stream")?;
        let pending = read("/proc/thread-self/children")?;
        require(pending.trim().is_empty(), "unreaped_child")?;
        let (in_ok, input) = analyse_input(&watcher.pcm[..held * PACKET / 2]);
        emit(
            json!({"event":if guard_ms==0{"cycle"}else{"guarded_cycle"},"guard_ms_per_side":guard_ms,"iteration":index,"elapsed_ms":started.elapsed().as_millis(),
            "before_permission_packets":0,"overlap_packets":simultaneous,"packet_bytes":PACKET,
            "before_hold_packets":held,"while_confirming":0,"after_resume_packets":watcher.packets()-held,
            "played_ms":DURATION_MS+2*guard_ms,"signal_ms":DURATION_MS,"interrupted_ms":interrupted,"all_streams_closed":true,"children":0,
            "kernel":parameters,"capture":input,"output":output,"verified":in_ok&&out_ok}),
        );
        Ok(in_ok && out_ok)
    }

    pub fn run() -> Result<()> {
        guard()?;
        emit(
            json!({"event":"environment","implementation":"deskpet_device::audio::Audio::start(false)",
            "synthetic_driver":"snd_aloop","virtual_card_id":"ReSpeakerLite","user":"deskpet-display",
            "physical_devices":0,"network_devices":0,"app_rate":RATE,"app_channels":1,"format":"S16_LE"}),
        );
        // The separate listener's capture ring can retain a timer tick of old
        // samples on playback close. Vary only that reference ring and preserve
        // the full unmodified application signal for strict equality checks.
        let comparison = read("/proc/cmdline")?
            .split_whitespace()
            .any(|s| s == "deskpet.alsa_compare=1");
        let mut reference_ok = true;
        for ms in [160, 240, 320, 16] {
            reference_ok = direct_reference(0, true, ms)? && reference_ok;
        }
        reference_ok = direct_reference(0, false, 16)? && reference_ok;
        let mut ok = true;
        for n in 1..=3 {
            ok = cycle(n, 16, 0)? && ok;
        }
        if comparison {
            // Additional, separately scored control. Neither the native app nor
            // the 2,560 ms test pattern changes. The test stream surrounds the
            // same payload with silence so settling happens outside its edges.
            let mut guarded_ok = true;
            for n in 1..=3 {
                guarded_ok = cycle(n, 16, 240)? && guarded_ok;
            }
            emit(
                json!({"event":"diagnosis","references":reference_ok,"ordinary":ok,"guarded":guarded_ok}),
            );
            ok &= guarded_ok;
        }
        require(reference_ok, "unknown_reference_deviation")?;
        require(ok, "digital_conversion")?;
        emit(json!({"event":"passed"}));
        Ok(())
    }
}
