//! Local, bounded PCM pump. An inactive device owns no microphone and no speaker.
//! The voice stream is mono 24 kHz signed 16-bit little-endian in both directions.
use serde_json::{json, Value};
use std::{
    collections::VecDeque,
    sync::mpsc::{self, RecvTimeoutError, SyncSender},
    thread,
    time::{Duration, Instant},
};

#[cfg(target_os = "linux")]
#[path = "audio_linux.rs"]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::alsa_card;
#[cfg(windows)]
#[path = "audio_windows.rs"]
mod windows;

pub const RATE: u32 = 24_000;
pub const FRAMES: usize = 480;
const BLOCK: usize = FRAMES * 2;
pub const PACKET: usize = BLOCK * 8;
const MAX_OUTPUT: usize = RATE as usize * 2 * 70;
type Result<T> = std::result::Result<T, String>;

trait Endpoint {
    fn read(&mut self) -> Result<Vec<u8>>;
    fn write(&mut self, bytes: &[u8]) -> Result<bool>;
    fn position(&mut self) -> Option<u64> {
        None
    }
    fn interrupt(&mut self) {}
}

struct Muted(Instant);
impl Endpoint for Muted {
    fn read(&mut self) -> Result<Vec<u8>> {
        if self.0.elapsed() < Duration::from_millis(20) {
            return Ok(vec![]);
        }
        self.0 = Instant::now();
        Ok(vec![0u8; BLOCK])
    }
    fn write(&mut self, _: &[u8]) -> Result<bool> {
        Ok(true)
    }
}
fn endpoint(mute: bool, input: bool) -> Result<Box<dyn Endpoint>> {
    if mute {
        return Ok(Box::new(Muted(Instant::now())));
    }
    #[cfg(windows)]
    return windows::WinAudio::open(input);
    #[cfg(target_os = "linux")]
    return linux::Alsa::open(input);
}

fn level(pcm: &[u8], factor: f64) -> f64 {
    if pcm.len() < 2 {
        return 0.;
    }
    let power = pcm
        .as_chunks::<2>()
        .0
        .iter()
        .map(|s| f64::from(i16::from_le_bytes([s[0], s[1]])).powi(2))
        .sum::<f64>();
    (factor * (power / (pcm.len() / 2) as f64).sqrt() / 32768.).min(1.)
}

#[cfg(any(windows, test))]
fn convert(
    bytes: &[u8],
    source: u32,
    channels: usize,
    target: u32,
    outputs: usize,
) -> Result<Vec<u8>> {
    if !matches!(channels, 1 | 2)
        || !matches!(outputs, 1 | 2)
        || source == 0
        || target == 0
        || source % 50 != 0
        || target % 50 != 0
        || bytes.len() != source as usize / 50 * channels * 2
    {
        return Err("오디오 형식이 맞지 않아요.".into());
    }
    if source == target && channels == outputs && channels == 1 {
        return Ok(bytes.to_vec());
    }
    let a = source as usize / 50;
    let b = target as usize / 50;
    let mut mono = Vec::with_capacity(a);
    for frame in bytes.chunks_exact(2 * channels) {
        let mut sum = 0_i32;
        for s in frame.as_chunks::<2>().0 {
            sum += i32::from(i16::from_le_bytes([s[0], s[1]]))
        }
        mono.push(f64::from(sum) / channels as f64)
    }
    let mut result = Vec::with_capacity(b * outputs * 2);
    for i in 0..b {
        let start = i * a;
        let v = if a > b {
            let end = start + a;
            let mut sum = 0.;
            for (k, sample) in mono
                .iter()
                .enumerate()
                .take(end.div_ceil(b))
                .skip(start / b)
            {
                let span = ((k + 1) * b).min(end) - (k * b).max(start);
                sum += span as f64 * sample;
            }
            sum / a as f64
        } else {
            let index = start / b;
            let t = (start % b) as f64 / b as f64;
            mono[index] * (1. - t) + mono[(index + 1).min(a - 1)] * t
        };
        for _ in 0..outputs {
            result.extend_from_slice(&(v.round() as i16).to_le_bytes())
        }
    }
    Ok(result)
}

#[derive(Debug, Clone)]
pub enum Command {
    Permissions {
        enabled: bool,
        volume: u8,
        sound: bool,
    },
    Voice(bool),
    Hold(bool),
    Confirm(bool),
    Audio(Vec<u8>),
    Interrupt,
    Finished,
    Bell,
    Disconnect,
    Quit,
}
#[derive(Debug)]
pub enum Feedback {
    State(Value),
    Capture(Vec<u8>),
    Played(u32),
    Failure(String),
}

pub struct Audio {
    tx: SyncSender<Command>,
    thread: Option<thread::JoinHandle<()>>,
}
impl Audio {
    pub fn start(mock: bool, notify: impl Fn(Feedback) + Send + 'static) -> Self {
        let (tx, rx) = mpsc::sync_channel(72);
        let thread = thread::Builder::new()
            .name("momo-pcm".into())
            .spawn(move || {
                let mut pump = Pump::new(mock);
                let mut next = Instant::now();
                let mut previous = Value::Null;
                loop {
                    let delay = if pump.voice || pump.output.is_some() || !pump.queue.is_empty() {
                        6
                    } else {
                        500
                    };
                    match rx.recv_timeout(Duration::from_millis(delay)) {
                        Ok(Command::Quit) | Err(RecvTimeoutError::Disconnected) => break,
                        Ok(msg) => {
                            if let Err(problem) = pump.handle(msg, &notify) {
                                pump.abort();
                                notify(Feedback::Failure(problem));
                            }
                        }
                        Err(RecvTimeoutError::Timeout) => {}
                    }
                    if let Err(problem) = pump.poll(&notify) {
                        pump.abort();
                        notify(Feedback::Failure(problem));
                    }
                    let now = Instant::now();
                    if now >= next || pump.changed {
                        let value = pump.state();
                        if value != previous {
                            notify(Feedback::State(value.clone()));
                            previous = value;
                        }
                        next = now + Duration::from_millis(42);
                        pump.changed = false;
                    }
                }
                pump.abort();
            })
            .expect("audio thread");
        Self {
            tx,
            thread: Some(thread),
        }
    }
    pub fn send(&self, msg: Command) -> Result<()> {
        if let Err(err) = self.tx.try_send(msg) {
            match err {
                mpsc::TrySendError::Full(msg) if !matches!(msg, Command::Audio(_)) => self
                    .tx
                    .send(msg)
                    .map_err(|_| "오디오 연결이 닫혔어요.".to_string()),
                _ => Err("오디오 처리가 지연되고 있어요.".into()),
            }
        } else {
            Ok(())
        }
    }
}
impl Drop for Audio {
    fn drop(&mut self) {
        let _ = self.tx.send(Command::Quit);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

struct Pump {
    mock: bool,
    allowed: bool,
    voice: bool,
    hold: bool,
    pending: bool,
    sound: bool,
    changed: bool,
    volume: u8,
    input: Option<Box<dyn Endpoint>>,
    output: Option<Box<dyn Endpoint>>,
    mic: Vec<u8>,
    queue: VecDeque<u8>,
    recorded: Instant,
    started: Instant,
    last_byte: Instant,
    ended: bool,
    signal: bool,
    input_level: f64,
    output_level: f64,
    written: u64,
    cursor: u64,
    last_played: u64,
    queued_at: Instant,
}
impl Pump {
    fn new(mock: bool) -> Self {
        let now = Instant::now();
        Self {
            mock,
            allowed: false,
            voice: false,
            hold: false,
            pending: false,
            sound: true,
            changed: true,
            volume: 28,
            input: None,
            output: None,
            mic: Vec::with_capacity(PACKET + BLOCK),
            queue: VecDeque::new(),
            recorded: now,
            started: now,
            last_byte: now,
            ended: false,
            signal: false,
            input_level: 0.,
            output_level: 0.,
            written: 0,
            cursor: 0,
            last_played: 0,
            queued_at: now,
        }
    }
    fn state(&self) -> Value {
        json!({"type":"device_audio","active":self.voice,"capturing":self.input.is_some(),
               "paused":self.voice &&(self.pending||self.hold),"playing":!self.signal&&(self.output.is_some()||!self.queue.is_empty()),
               "input_level":self.input_level,"output_level":self.output_level})
    }
    fn close_input(&mut self) {
        if self.input.take().is_some() {
            self.changed = true
        }
        self.mic.clear();
        self.input_level = 0.;
    }
    fn stop_output(&mut self, abrupt: bool) -> u32 {
        if let Some(mut out) = self.output.take() {
            if abrupt {
                out.interrupt()
            }
            if !self.signal {
                self.last_played += self.cursor.min(self.written);
            }
        }
        let heard = ((self.last_played * 1000 / u64::from(RATE)).min(70_000)) as u32;
        if abrupt {
            self.last_played = 0;
        }
        self.changed = true;
        self.output_level = 0.;
        self.written = 0;
        self.cursor = 0;
        self.queue.clear();
        self.signal = false;
        self.ended = false;
        heard
    }
    fn abort(&mut self) {
        self.voice = false;
        self.close_input();
        self.stop_output(true);
    }
    fn handle(&mut self, command: Command, notify: &impl Fn(Feedback)) -> Result<()> {
        match command {
            Command::Permissions {
                enabled,
                volume,
                sound,
            } => {
                self.allowed = enabled;
                self.volume = volume.min(100);
                self.sound = sound;
                if !enabled {
                    self.voice = false;
                }
                if self.volume == 0 || (!self.signal && !sound) {
                    self.stop_output(true);
                }
            }
            Command::Voice(active) => {
                self.voice = active && self.allowed;
                if !active {
                    self.hold = false;
                    self.close_input();
                }
            }
            Command::Confirm(v) => self.pending = v,
            Command::Hold(v) => self.hold = v,
            Command::Audio(bytes) => {
                if !self.sound || self.volume == 0 {
                    return Ok(());
                }
                if bytes.is_empty()
                    || bytes.len() % 2 != 0
                    || bytes.len() > RATE as usize * 60
                    || self.queue.len() + bytes.len() > MAX_OUTPUT
                {
                    return Err("음성 출력 범위를 확인해 주세요.".into());
                }
                if self.signal {
                    self.stop_output(true);
                }
                if self.output.is_none() && self.queue.is_empty() && self.ended {
                    self.last_played = 0;
                }
                self.ended = false;
                self.queue.extend(bytes);
                self.last_byte = Instant::now();
            }
            Command::Finished => self.ended = true,
            Command::Interrupt => {
                let ms = self.stop_output(true);
                notify(Feedback::Played(ms));
            }
            Command::Bell if self.volume > 0 => {
                self.stop_output(true);
                self.signal = true;
                // A single short, nonmusical alert, with quiet onset and release.
                for i in 0..4800 {
                    let x = i as f64;
                    let y = 6900.
                        * (std::f64::consts::TAU * 780. * x / f64::from(RATE)).sin()
                        * (x / 240.).min(1.)
                        * ((4799. - x) / 1440.).min(1.);
                    self.queue.extend((y as i16).to_le_bytes());
                }
                self.ended = true;
            }
            Command::Disconnect | Command::Quit => {
                self.abort();
                self.hold = false;
                self.pending = false;
            }
            _ => {}
        }
        self.changed = true;
        if !(self.allowed && self.voice && !self.pending && !self.hold) {
            self.close_input();
        }
        Ok(())
    }
    fn poll(&mut self, notify: &impl Fn(Feedback)) -> Result<()> {
        let now = Instant::now();
        if self.allowed && self.voice && !self.pending && !self.hold {
            if self.input.is_none() {
                self.input = Some(endpoint(self.mock, true)?);
                self.recorded = now;
                self.changed = true;
            }
            let source = self.input.as_mut().unwrap();
            for _ in 0..3 {
                let data = source.read()?;
                if data.is_empty() {
                    break;
                }
                self.recorded = now;
                self.input_level = level(&data, 6.0);
                self.mic.extend(data);
                if self.mic.len() >= PACKET {
                    notify(Feedback::Capture(self.mic.drain(..PACKET).collect()));
                }
            }
            if self.recorded.elapsed() > Duration::from_secs(3) {
                return Err("마이크에서 소리를 받지 못했어요.".into());
            }
        }
        if !self.queue.is_empty() && self.output.is_none() {
            self.output = Some(endpoint(self.mock, false)?);
            self.started = now + Duration::from_millis(20);
            self.queued_at = now;
            self.changed = true;
        }
        if let Some(out) = self.output.as_mut() {
            let elapsed = now.saturating_duration_since(self.started).as_secs_f64();
            let estimate = (elapsed * f64::from(RATE)) as u64;
            let cursor = out.position().unwrap_or(estimate).min(self.written);
            if cursor > self.cursor {
                self.queued_at = now;
                self.cursor = cursor;
            }
            if now.saturating_duration_since(self.queued_at) > Duration::from_secs(3)
                && self.cursor < self.written
            {
                return Err("스피커의 응답이 늦어요.".into());
            }
            while !self.queue.is_empty() && self.written - self.cursor <= (FRAMES * 2) as u64 {
                if self.queue.len() < BLOCK
                    && !self.ended
                    && self.last_byte.elapsed() < Duration::from_millis(70)
                {
                    break;
                }
                let size = BLOCK.min(self.queue.len());
                let mut data = [0u8; BLOCK];
                for (to, from) in data[..size].iter_mut().zip(self.queue.iter()) {
                    *to = *from;
                }
                for frame in data.as_chunks_mut::<2>().0 {
                    let s = i16::from_le_bytes([frame[0], frame[1]]);
                    let scaled = (i32::from(s) * i32::from(self.volume) * 8 / 1000) as i16;
                    frame.copy_from_slice(&scaled.to_le_bytes());
                }
                if !out.write(&data)? {
                    break;
                }
                if self.cursor == self.written && estimate > self.written {
                    self.started = now + Duration::from_millis(20)
                        - Duration::from_secs_f64(self.written as f64 / f64::from(RATE));
                }
                self.output_level = level(&data, 12.);
                self.queue.drain(..size);
                self.written += FRAMES as u64;
            }
            if self.queue.is_empty()
                && self.cursor == self.written
                && (self.ended || self.last_byte.elapsed() > Duration::from_millis(180))
            {
                let end = self.ended;
                self.stop_output(false);
                self.ended = end;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    #[test]
    fn rate_conversion() {
        for (rate, channels) in [(16_000, 2), (48_000, 2), (44_100, 1), (24_000, 1)] {
            let raw = convert(
                &12_000i16.to_le_bytes().repeat(FRAMES),
                RATE,
                1,
                rate,
                channels,
            )
            .unwrap();
            assert_eq!(raw.len(), rate as usize / 50 * channels * 2);
            assert_eq!(
                convert(&raw, rate, channels, RATE, 1).unwrap(),
                12_000i16.to_le_bytes().repeat(FRAMES)
            );
        }
        let stereo = [0x00, 0x40, 0x00, 0xC0].repeat(320);
        assert_eq!(convert(&stereo, 16_000, 2, RATE, 1).unwrap(), [0u8; BLOCK]);
    }
    #[test]
    fn approval_closes_input_and_drops_partial_audio() {
        let feedback = RefCell::new(vec![]);
        let out = |v| feedback.borrow_mut().push(v);
        let mut p = Pump::new(true);
        p.handle(Command::Voice(true), &out).unwrap();
        p.poll(&out).unwrap();
        assert!(p.input.is_none());
        p.handle(
            Command::Permissions {
                enabled: true,
                volume: 22,
                sound: true,
            },
            &out,
        )
        .unwrap();
        p.handle(Command::Voice(true), &out).unwrap();
        p.poll(&out).unwrap();
        p.mic.extend([42; BLOCK]);
        p.handle(Command::Confirm(true), &out).unwrap();
        assert!(p.input.is_none() && p.mic.is_empty());
        p.handle(Command::Hold(true), &out).unwrap();
        p.handle(Command::Confirm(false), &out).unwrap();
        p.poll(&out).unwrap();
        assert!(p.input.is_none());
        p.handle(Command::Hold(false), &out).unwrap();
        p.poll(&out).unwrap();
        assert!(p.input.is_some());
        p.handle(Command::Disconnect, &out).unwrap();
        assert!(p.input.is_none());
    }
    #[test]
    fn real_time_muted_io() {
        let (tx, rx) = mpsc::channel();
        let a = Audio::start(true, move |v| {
            let _ = tx.send(v);
        });
        a.send(Command::Permissions {
            enabled: true,
            volume: 60,
            sound: true,
        })
        .unwrap();
        a.send(Command::Voice(true)).unwrap();
        a.send(Command::Audio(4000i16.to_le_bytes().repeat(RATE as usize)))
            .unwrap();
        thread::sleep(Duration::from_millis(350));
        a.send(Command::Hold(true)).unwrap();
        a.send(Command::Interrupt).unwrap();
        let mut packets = 0;
        let mut played = 0;
        for _ in 0..100 {
            match rx.recv_timeout(Duration::from_secs(1)).unwrap() {
                Feedback::Capture(p) => {
                    assert_eq!(p.len(), PACKET);
                    packets += 1
                }
                Feedback::Played(ms) => {
                    played = ms;
                    break;
                }
                Feedback::Failure(m) => panic!("{m}"),
                _ => {}
            }
        }
        assert!(packets >= 1);
        assert!(played > 100 && played < 900, "{played}");
        thread::sleep(Duration::from_millis(200));
        assert!(!rx.try_iter().any(|evt| matches!(evt, Feedback::Capture(_))));
    }
}
