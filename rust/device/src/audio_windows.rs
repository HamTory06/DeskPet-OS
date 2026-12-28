//! Windows default audio endpoints. Memory is fixed until the driver unprepares it.
use super::{convert, Endpoint, FRAMES, RATE};
use std::{
    cell::UnsafeCell,
    collections::VecDeque,
    ffi::c_void,
    mem::{size_of, zeroed},
    ptr::{self, addr_of},
    thread,
    time::Duration,
};
use windows_sys::Win32::Media::Audio::*;

const FAILURE: &str =
    "Windows 오디오 장치를 열지 못했어요. 마이크 권한과 기본 장치를 확인해 주세요.";
const LOST: &str = "오디오 장치 연결이 끊겼어요.";
const HS: u32 = size_of::<WAVEHDR>() as u32;

#[repr(align(8))]
struct WaveMem(UnsafeCell<WAVEHDR>);

struct Block {
    header: Box<WaveMem>,
    data: Box<[u8]>,
}

impl Block {
    fn new(n: usize) -> Self {
        let mut data = vec![0u8; n].into_boxed_slice();
        let h = WAVEHDR {
            lpData: data.as_mut_ptr(),
            dwBufferLength: n as u32,
            ..Default::default()
        };
        Self {
            header: Box::new(WaveMem(UnsafeCell::new(h))),
            data,
        }
    }
    fn ptr(&self) -> *mut WAVEHDR {
        self.header.0.get()
    }
    fn done(&self) -> bool {
        // The header has packed layout; dwFlags is always on a DWORD boundary
        // inside the explicitly aligned allocation. Only the driver writes it.
        unsafe { ptr::read_volatile(addr_of!((*self.ptr()).dwFlags)) & WHDR_DONE != 0 }
    }
    fn recorded(&self) -> u32 {
        unsafe { ptr::read_volatile(addr_of!((*self.ptr()).dwBytesRecorded)) }
    }
}

pub struct WinAudio {
    handle: *mut c_void,
    capture: bool,
    rate: u32,
    channels: usize,
    held: VecDeque<Block>,
    played: u64,
}

impl WinAudio {
    pub fn open(capture: bool) -> Result<Box<dyn Endpoint>, String> {
        for (rate, channels) in [
            (RATE, 1),
            (48000, 1),
            (48000, 2),
            (44100, 2),
            (16000, 1),
            (16000, 2),
        ] {
            let format = WAVEFORMATEX {
                wFormatTag: WAVE_FORMAT_PCM as u16,
                nChannels: channels as u16,
                nSamplesPerSec: rate,
                nAvgBytesPerSec: rate * channels as u32 * 2,
                nBlockAlign: channels as u16 * 2,
                wBitsPerSample: 16,
                cbSize: 0,
            };
            let mut handle = ptr::null_mut();
            let ok = unsafe {
                if capture {
                    waveInOpen(&mut handle, WAVE_MAPPER, &format, 0, 0, 0)
                } else {
                    waveOutOpen(&mut handle, WAVE_MAPPER, &format, 0, 0, 0)
                }
            };
            if ok != 0 || handle.is_null() {
                continue;
            }
            let mut dev = Self {
                handle,
                capture,
                rate,
                channels,
                held: VecDeque::new(),
                played: 0,
            };
            if capture {
                for _ in 0..6 {
                    dev.queue(None)?
                }
                if unsafe { waveInStart(handle) } != 0 {
                    return Err(FAILURE.into());
                }
            }
            return Ok(Box::new(dev));
        }
        Err(FAILURE.into())
    }
    fn queue(&mut self, bytes: Option<&[u8]>) -> Result<(), String> {
        let mut b = Block::new(self.rate as usize / 50 * self.channels * 2);
        if let Some(bytes) = bytes {
            let dest = convert(bytes, RATE, 1, self.rate, self.channels)?;
            if dest.len() != b.data.len() {
                return Err(LOST.into());
            }
            b.data.copy_from_slice(&dest)
        }
        let p = b.ptr();
        let prepared = unsafe {
            if self.capture {
                waveInPrepareHeader(self.handle, p, HS)
            } else {
                waveOutPrepareHeader(self.handle, p, HS)
            }
        };
        if prepared != 0 {
            return Err(LOST.into());
        }
        self.held.push_back(b);
        let rc = unsafe {
            if self.capture {
                waveInAddBuffer(self.handle, p, HS)
            } else {
                waveOutWrite(self.handle, p, HS)
            }
        };
        if rc == 0 {
            Ok(())
        } else {
            Err(LOST.into())
        }
    }
    fn release_first(&mut self) -> Result<Block, String> {
        let h = self.held.front().ok_or(LOST)?.ptr();
        let rc = unsafe {
            if self.capture {
                waveInUnprepareHeader(self.handle, h, HS)
            } else {
                waveOutUnprepareHeader(self.handle, h, HS)
            }
        };
        if rc != 0 {
            return Err(LOST.into());
        }
        self.held.pop_front().ok_or_else(|| LOST.into())
    }
    fn reap(&mut self) -> Result<(), String> {
        while !self.capture && self.held.front().is_some_and(Block::done) {
            self.release_first()?;
            self.played += FRAMES as u64;
        }
        Ok(())
    }
}
impl Endpoint for WinAudio {
    fn read(&mut self) -> Result<Vec<u8>, String> {
        if !self.held.front().is_some_and(Block::done) {
            return Ok(Vec::new());
        }
        let block = self.release_first()?;
        if block.recorded() as usize != block.data.len() {
            return Err(LOST.into());
        }
        self.queue(None)?;
        convert(&block.data, self.rate, self.channels, RATE, 1)
    }
    fn write(&mut self, pcm: &[u8]) -> Result<bool, String> {
        self.reap()?;
        if self.held.len() >= 4 {
            return Ok(false);
        }
        self.queue(Some(pcm))?;
        Ok(true)
    }
    fn position(&mut self) -> Option<u64> {
        use windows_sys::Win32::Media::{MMTIME, TIME_BYTES, TIME_MS, TIME_SAMPLES};
        let _ = self.reap();
        let mut t: MMTIME = unsafe { zeroed() };
        t.wType = TIME_SAMPLES;
        if unsafe { waveOutGetPosition(self.handle, &mut t, size_of::<MMTIME>() as u32) } != 0 {
            return Some(self.played);
        }
        let position = unsafe {
            match t.wType {
                TIME_MS => (t.u.ms as u64) * RATE as u64 / 1000,
                TIME_BYTES => {
                    (t.u.cb as u64) * RATE as u64 / (2 * self.channels as u64 * self.rate as u64)
                }
                TIME_SAMPLES => (t.u.sample as u64) * RATE as u64 / self.rate as u64,
                _ => self.played,
            }
        };
        Some(position.max(self.played))
    }
}
impl Drop for WinAudio {
    fn drop(&mut self) {
        unsafe {
            if self.capture {
                waveInReset(self.handle);
            } else {
                waveOutReset(self.handle);
            }
        }
        for _ in 0..12 {
            while !self.held.is_empty() && self.release_first().is_ok() {}
            if self.held.is_empty() {
                break;
            }
            thread::sleep(Duration::from_millis(4));
        }
        // If a broken driver still owns a block, never turn that into a UAF.
        for b in self.held.drain(..) {
            std::mem::forget(b)
        }
        unsafe {
            if self.capture {
                waveInClose(self.handle);
            } else {
                waveOutClose(self.handle);
            }
        }
    }
}
