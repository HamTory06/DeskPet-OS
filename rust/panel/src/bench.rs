//! Headless microbenchmark of the production idle face, excluding GUI and all I/O.
use crate::{
    art::{face, Motion},
    draw::{Canvas, BLACK},
};
use serde_json::{json, Value};
use std::{hint::black_box, time::Instant};

#[cfg(windows)]
fn cpu_ns() -> u64 {
    use windows_sys::Win32::{
        Foundation::FILETIME,
        System::Threading::{GetCurrentThread, GetThreadTimes},
    };
    let mut created = FILETIME::default();
    let mut exit = FILETIME::default();
    let mut kernel = FILETIME::default();
    let mut user = FILETIME::default();
    // SAFETY: all four structures are local, writable, and live for the duration of the call.
    let success = unsafe {
        GetThreadTimes(
            GetCurrentThread(),
            &mut created,
            &mut exit,
            &mut kernel,
            &mut user,
        )
    };
    assert_ne!(success, 0);
    let value = |v: FILETIME| ((v.dwHighDateTime as u64) << 32) | v.dwLowDateTime as u64;
    (value(kernel) + value(user)) * 100
}
#[cfg(target_os = "linux")]
fn cpu_ns() -> u64 {
    let mut t = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: t is writable. This clock reports CPU time of this thread only.
    let result = unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &mut t) };
    assert_eq!(result, 0);
    t.tv_sec as u64 * 1_000_000_000 + t.tv_nsec as u64
}

pub fn benchmark_idle_face() -> Result<Value, String> {
    let mut canvas = Canvas::new()?;
    let mut motion = Motion::default();
    motion.mode = "idle".into();
    motion.last = 99_983;
    motion.next_glance = u64::MAX;
    motion.next_blink = u64::MAX;
    let mut render = |i: u64| {
        motion.advance(100_000 + 17 * i, "idle", 0., false);
        canvas.begin(BLACK);
        face(
            &mut canvas,
            &motion,
            false,
            tiny_skia::Transform::identity(),
        );
        black_box(canvas.image.data());
    };
    for i in 0..30 {
        render(i)
    }
    let cpu = cpu_ns();
    let begin = Instant::now();
    for i in 30..330 {
        render(i)
    }
    let wall_ns = begin.elapsed().as_nanos() as u64;
    let cpu_ns = cpu_ns() - cpu;
    let pixels = canvas.image.data().as_chunks::<4>().0.iter();
    let mut green = 0u64;
    let mut lit = 0;
    let mut bounds = [800, 480, 0, 0];
    for (i, p) in pixels.enumerate() {
        green += p[1] as u64;
        if p[1] > 180 && p[2] > 150 && p[0] < 160 {
            let (x, y) = (i % 800, i / 800);
            bounds[0] = bounds[0].min(x);
            bounds[1] = bounds[1].min(y);
            bounds[2] = bounds[2].max(x);
            bounds[3] = bounds[3].max(y);
            lit += 1;
        }
    }
    if !(24500..=29500).contains(&lit) {
        return Err("Idle eye geometry check failed".into());
    }
    Ok(
        json!({"renderer":"Rust","width":800,"height":480,"warmup":30,"frames":300,
        "thread_cpu_ns":cpu_ns,"wall_ns":wall_ns,"lit":lit,"green_sum":green,
        "bounds":bounds,"clock":"100000+17*i ms","target":std::env::consts::ARCH}),
    )
}
