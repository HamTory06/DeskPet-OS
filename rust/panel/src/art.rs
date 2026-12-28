//! Procedural artwork in panel coordinates. No downloaded bitmaps or web fonts.
use crate::draw::*;
use tiny_skia::{PathBuilder, Transform};

pub const MOODS: [(&str, &str); 14] = [
    ("idle", "대기"),
    ("blink", "눈 깜빡임"),
    ("happy", "기쁨"),
    ("sad", "슬픔"),
    ("surprised", "놀람"),
    ("sleepy", "졸림"),
    ("sleep", "수면"),
    ("listening", "듣는 중"),
    ("thinking", "생각 중"),
    ("searching", "검색 중"),
    ("speaking", "답변 중"),
    ("alert", "알림"),
    ("error", "오류"),
    ("offline", "연결 끊김"),
];
pub fn mood_name(id: &str) -> &'static str {
    MOODS
        .iter()
        .find(|m| m.0 == id)
        .map(|m| m.1)
        .unwrap_or("대기")
}

pub fn wallpaper(c: &mut Canvas, solid: bool) {
    c.clear_clip();
    if solid {
        c.begin(0x364460);
        return;
    }
    if let Some(surface) = &c.backdrop {
        c.image.data_mut().copy_from_slice(surface.data());
        return;
    }
    let whole = rounded(0., 0., 800., 480., 0.);
    let origin = c.viewport.wallpaper();
    c.gradient_path(
        &whole,
        (42., -36.),
        (566., 340.),
        &[
            (0., 0x172e7b, 255),
            (0.27, 0x4753b4, 255),
            (0.60, 0xb28ed6, 255),
            (0.88, 0xffbca0, 255),
            (1., 0xffdaac, 255),
        ],
        origin,
    );
    c.radial(
        &whole,
        712.,
        107.,
        388.,
        &[
            (0., 0xfff6bb, 239),
            (0.51, 0xffd7aa, 128),
            (1., 0xffc8b4, 0),
        ],
        origin,
    );
    c.radial(
        &whole,
        188.,
        210.,
        303.,
        &[
            (0., 0xb8efff, 210),
            (0.58, 0x55c5f1, 112),
            (1., 0x6fbbe9, 0),
        ],
        origin,
    );

    // Soft intersecting bands; each is lit across its own curved upper edge.
    let ribbons = [
        (
            "M-14 107 C132 155 212 311 388 267 C577 219 665 23 820 83 L820 500 H-14 Z",
            (55., 104.),
            (688., 393.),
            0x51bde6,
            0x917de5,
            0xee8ea9,
        ),
        (
            "M-14 128 C183 166 149 390 399 240 C599 114 623 111 820 185 L820 500 H-14 Z",
            (31., 336.),
            (695., 211.),
            0x346cdb,
            0x7442c1,
            0xc7519a,
        ),
        (
            "M-14 169 C151 188 219 326 392 337 C556 347 639 177 820 138 L820 500 H-14 Z",
            (20., 162.),
            (743., 350.),
            0x189bdc,
            0x3557b6,
            0x773f9e,
        ),
        (
            "M-14 285 C170 385 279 308 408 309 C615 300 596 448 820 292 L820 500 H-14 Z",
            (8., 304.),
            (642., 480.),
            0x56ccda,
            0x247ac3,
            0x353a93,
        ),
        (
            "M-14 354 C219 244 211 510 498 377 C650 306 665 263 820 250 L820 500 H-14 Z",
            (11., 359.),
            (712., 441.),
            0x23669f,
            0x18448f,
            0x392979,
        ),
        (
            "M-14 444 C161 500 244 292 466 372 C609 415 681 470 820 408 L820 500 H-14 Z",
            (15., 390.),
            (630., 508.),
            0x124e79,
            0x143870,
            0x171d52,
        ),
    ];
    for (geometry, a, b, x, y, z) in ribbons {
        let path = path_data(geometry).expect("wallpaper curve");
        c.gradient_path(
            &path,
            a,
            b,
            &[(0., x, 255), (0.52, y, 255), (1., z, 255)],
            origin,
        );
        c.stroke(&path, WHITE, 1., 39, origin);
    }
    c.radial(
        &whole,
        174.,
        214.,
        233.,
        &[(0., 0xbee3ff, 117), (0.62, 0x8abbff, 49), (1., 0x599ffd, 0)],
        origin,
    );
    c.radial(
        &whole,
        374.,
        501.,
        405.,
        &[(0., 0x0e1f52, 97), (1., 0x120f63, 0)],
        origin,
    );
    c.backdrop = Some(c.image.clone());
}

#[derive(Default)]
pub struct Motion {
    pub mode: String,
    pub started: u64,
    pub look: (f32, f32),
    pub desired: (f32, f32),
    pub amp: f32,
    pub next_glance: u64,
    pub next_blink: u64,
    pub last: u64,
    seed: u32,
}
impl Motion {
    fn random(&mut self) -> f32 {
        self.seed = self.seed.wrapping_mul(1664525).wrapping_add(1013904223);
        (self.seed >> 8) as f32 / 16777216.
    }
    pub fn gaze(&mut self, x: i32, y: i32, now: u64) {
        self.desired = (
            ((x - 400) as f32 * 0.145).clamp(-57., 57.),
            ((y - 240) as f32 * 0.14).clamp(-34., 34.),
        );
        self.next_glance = now + 950;
    }
    pub fn advance(&mut self, now: u64, mode: &str, level: f32, still: bool) {
        if self.mode != mode {
            self.started = now;
            self.mode = mode.into()
        }
        let dt = (now.saturating_sub(self.last).min(120) as f32) / 1000.;
        self.last = now;
        if now >= self.next_glance {
            self.desired = if self.next_glance == 0 || self.random() < 0.42 {
                (0., 0.)
            } else {
                (self.random() * 54. - 27., self.random() * 15. - 8.)
            };
            self.next_glance = now + 2100 + (self.random() * 3500.) as u64;
        }
        if now > self.next_blink + 210 || self.next_blink == 0 {
            let quick = self.next_blink > 0 && self.random() < 0.12;
            self.next_blink = now
                + if quick {
                    220
                } else {
                    2700 + (self.random() * 3450.) as u64
                };
        }
        let (x, y) = self.desired;
        let (dx, dy) = match mode {
            "thinking" => (35., -23.),
            "searching" => ((now as f32 * 0.0034).sin() * 45., -10.),
            "listening" => (x * 0.3, y * 0.25),
            "sleep" | "sleepy" => (0., 12.),
            "sad" | "error" => (0., 17.),
            "alert" | "surprised" => (0., -6.),
            _ => (x, y),
        };
        self.look.0 += (dx - self.look.0) * (1. - (-16. * dt).exp());
        self.look.1 += (dy - self.look.1) * (1. - (-13. * dt).exp());
        if still {
            self.look = (0., 0.)
        }
        let level = if level.is_finite() {
            level.clamp(0., 1.)
        } else {
            0.
        };
        let rate = if level > self.amp { 35. } else { 13. };
        self.amp += (level - self.amp) * (1. - (-rate * dt).exp());
    }
    pub fn interval(&self, now: u64, still: bool) -> u64 {
        if still && !matches!(self.mode.as_str(), "speaking" | "listening" | "blink") {
            return 1000;
        }
        if self.mode == "sleep" {
            return 125;
        }
        if self.next_blink.abs_diff(now) < 230
            || (self.desired.0 - self.look.0).abs() > 1.
            || !matches!(self.mode.as_str(), "idle" | "offline")
        {
            34
        } else {
            60
        }
    }
}

struct Pen<'a> {
    c: &'a mut Canvas,
    transform: Transform,
    ink: Ink,
}
impl Pen<'_> {
    /// An idle eye and smile translate over a black plane but retain their shape.
    /// Keep separate 1/8-pixel phases so motion is continuous without stroking
    /// five halos for every frame. Blink, scaling and expression changes fall
    /// through to the exact same vector paths. At most 64 tiles per shape.
    fn stamp(&mut self, shape: u8, x: f32, y: f32) -> bool {
        let t = self.transform;
        if t.sx != 1.
            || t.sy != 1.
            || t.kx != 0.
            || t.ky != 0.
            || self.ink != 0x61f8e7
            || self.c.current_clip() != FULL
        {
            return false;
        }
        let v = self.c.viewport;
        let s = v.scale;
        let (half_w, half_h) = if shape == 0 { (64., 110.) } else { (76., 52.) };
        let (w, h) = (
            2 * (half_w * s).ceil() as i32,
            2 * (half_h * s).ceil() as i32,
        );
        let phases = if s > 3. {
            2
        } else if s > 1.5 {
            4
        } else {
            8
        };
        let xx = ((v.left + (x + t.tx) * s) * phases as f32).round() as i32;
        let yy = ((v.top + (y + t.ty) * s) * phases as f32).round() as i32;
        let left = xx / phases - w / 2;
        let top = yy / phases - h / 2;
        if left < 0 || top < 0 || left + w > v.width as i32 || top + h > v.height as i32 {
            return false;
        }
        let key = (shape, (xx % phases) as u8, (yy % phases) as u8);
        let tile = self.c.face_parts.entry(key).or_insert_with(|| {
            use tiny_skia::{LineCap, LineJoin, Paint, Pixmap, Stroke};
            let mut tile = Pixmap::new(w as u32, h as u32).unwrap();
            tile.fill(color(BLACK, 255));
            let cx = (w / 2) as f32 + key.1 as f32 / phases as f32;
            let cy = (h / 2) as f32 + key.2 as f32 / phases as f32;
            let mut path = PathBuilder::new();
            let width = if shape == 0 {
                path.move_to(cx, cy - 46.5 * s);
                path.line_to(cx, cy + 46.5 * s);
                82.
            } else {
                path.move_to(cx - 49. * s, cy);
                path.quad_to(cx, cy + 48. * s, cx + 49. * s, cy);
                13.
            };
            let path = path.finish().unwrap();
            for (extra, a) in [(35., 4), (23., 7), (14., 10), (7., 12), (0., 255)] {
                let mut pen = Paint {
                    anti_alias: true,
                    ..Default::default()
                };
                pen.set_color(color(0x61f8e7, a));
                let size = Stroke {
                    width: (width + extra) * s,
                    line_cap: LineCap::Round,
                    line_join: LineJoin::Round,
                    ..Default::default()
                };
                tile.stroke_path(&path, &pen, &size, Transform::identity(), None)
            }
            tile
        });
        let start = (top * v.width as i32 + left) as usize * 4;
        let width = w as usize * 4;
        let target = &mut self.c.image.data_mut()[start..];
        for (dst, src) in target
            .chunks_mut(v.width as usize * 4)
            .zip(tile.data().chunks_exact(width))
        {
            dst[..width].copy_from_slice(src);
        }
        true
    }
    fn trace(&mut self, path: PathBuilder, w: f32) {
        if let Some(path) = path.finish() {
            for (extra, alpha) in [(35., 4), (23., 7), (14., 10), (7., 12), (0., 255)] {
                self.c
                    .stroke(&path, self.ink, w + extra, alpha, self.transform)
            }
        }
    }
    fn pill(&mut self, x: f32, y: f32, w: f32, h: f32) {
        if w == 82. && h == 175. && self.stamp(0, x, y) {
            return;
        }
        let mut p = PathBuilder::new();
        if h >= w {
            let d = ((h - w) / 2.).max(0.01);
            p.move_to(x, y - d);
            p.line_to(x, y + d)
        } else {
            let d = ((w - h) / 2.).max(0.01);
            p.move_to(x - d, y);
            p.line_to(x + d, y)
        }
        self.trace(p, w.min(h).max(0.5));
    }
    fn arc(&mut self, x: f32, y: f32, w: f32, curve: f32, stroke: f32, angle: f32) {
        if w == 49. && curve == 48. && stroke == 13. && angle == 0. && self.stamp(1, x, y) {
            return;
        }
        let mut p = PathBuilder::new();
        p.move_to(x - w, y - angle);
        p.quad_to(x, y + curve, x + w, y + angle);
        self.trace(p, stroke)
    }
}
pub fn face(c: &mut Canvas, m: &Motion, still: bool, t: Transform) {
    let mode = m.mode.as_str();
    let mut time = m.last as f32 / 1000.;
    let age = m.last.saturating_sub(m.started) as f32 / 1000.;
    let bounce = if !still && age < 0.4 {
        (age * std::f32::consts::PI * 2.5).sin() * (1. - age / 0.4)
    } else {
        0.
    };
    let (dx, dy) = if still {
        if !matches!(mode, "listening" | "speaking") {
            time = 0.
        };
        (0., 0.)
    } else {
        (m.look.0, m.look.1 + (time * 2.2).sin() * 3. - bounce * 11.)
    };
    let z = if mode == "blink" {
        if still {
            0.5
        } else {
            age % 1.1 / 0.32
        }
    } else if still || m.last < m.next_blink {
        2.
    } else {
        (m.last - m.next_blink) as f32 / 210.
    };
    let k = (2. * z - 1.).abs().min(1.);
    let lid = 0.055 + 0.945 * k * k * (3. - 2. * k);
    let ink = match mode {
        "sleep" => 0x286c65,
        "error" => 0xffc092,
        "alert" => 0xffe299,
        "sleepy" => 0x55cebc,
        "offline" => 0x87d7cc,
        _ => 0x61f8e7,
    };
    let mut p = Pen {
        c,
        transform: t,
        ink,
    };
    for s in [-1., 1.] {
        let x = 400. + s * 210. + dx;
        let y = 188. + dy;
        match mode {
            "happy" => p.arc(x, y + 16., 54., -78. + (time * 6.).sin() * 4., 23., 0.),
            "sleep" => p.arc(x, y + 14., 52., 22. + (time * 1.5).sin() * 7., 16., 0.),
            "sad" | "error" => p.arc(x, y - 5., 53., 27., 21., s * 14.),
            _ => {
                let h = match mode {
                    "listening" => 198.,
                    "surprised" => 216.,
                    "alert" => 196.,
                    "sleepy" => 52. + (time * 2.).cos() * 22.,
                    "offline" => 87.,
                    "searching" => 132.,
                    "thinking" if s > 0. => 147.,
                    _ => 175.,
                };
                let h = (h + bounce * 5.) * lid;
                p.pill(x, y, if mode == "surprised" { 100. } else { 82. }, h);
                if h > 78. {
                    let spot = PathBuilder::from_circle(
                        x - 13. + dx * 0.1,
                        y - h / 2. + 30. + dy * 0.04,
                        6.5,
                    )
                    .unwrap();
                    p.c.path(&spot, WHITE, 255, t);
                }
                if mode == "alert" {
                    p.pill(x + s * 81., y - 86., 12., 30. + (time * 7.).cos() * 8.);
                    p.pill(x + s * 81., y - 49., 12., 12.)
                }
            }
        }
    }
    let x = 400. + dx * 0.42;
    let y = 307. + dy * 0.63;
    match mode {
        "speaking" if m.amp > 0.035 => p.pill(x, y + 13., 79. - 25. * m.amp, 12. + 72. * m.amp),
        "listening" => {
            for i in -4..=4 {
                let i = i as f32;
                let b = 0.26 + 0.74 * (time * 8. + i * 0.85).cos().abs();
                p.pill(x + i * 18., y + 14., 10., 10. + m.amp * 61. * b)
            }
        }
        "thinking" | "searching" => {
            for i in [0., 1., 2.] {
                p.pill(
                    x - 39. + i * 39.,
                    y + 11. + (time * 7. + i * 1.1).sin() * 10.,
                    18.,
                    18.,
                )
            }
        }
        "sad" | "error" | "offline" => p.arc(x, y + 18., 43., -36., 12., 0.),
        "surprised" | "alert" => p.pill(x, y + 8., 42., 51.),
        "sleepy" => p.pill(x, y + 9., 45., 11. + 8. * (time * 2.).cos()),
        "sleep" => {
            for (cx, cy, size) in [
                (547., 129. + time.sin() * 6., 0.75),
                (583., 97. + time.cos() * 7., 1.),
            ] {
                let z = path_data("M0 -21H16L0 0H16").unwrap();
                p.c.stroke(
                    &z,
                    ink,
                    3.8,
                    255,
                    t.pre_translate(cx, cy).pre_scale(size, size),
                );
            }
        }
        "speaking" => p.arc(x, y, 44., 39., 12., 0.),
        "happy" => p.arc(x, y, 63., 69., 13., 0.),
        _ => p.arc(x, y, 49., 48., 13., 0.),
    }
}

pub fn enclosure(c: &mut Canvas, b: R, m: &Motion, still: bool, card: bool) {
    if card {
        c.radial(
            &rounded(b.x as f32, b.y as f32, b.w as f32, b.h as f32, 17.),
            b.cx() as f32,
            (b.y + b.h / 3) as f32,
            b.h as f32 * 0.84,
            &[(0., WHITE, 255), (1., 0xdfe8f6, 255)],
            Transform::identity(),
        );
        c.outline(b, 17, LINE, 255);
    }
    let s = (b.w as f32 / 378.).min(b.h as f32 / 386.);
    let t = Transform::from_row(
        s,
        0.,
        0.,
        s,
        b.cx() as f32 - 189. * s,
        b.cy() as f32 - 193. * s,
    );
    let shade = PathBuilder::from_circle(0., 0., 133.).unwrap();
    c.radial(
        &shade,
        0.,
        0.,
        133.,
        &[(0., 0x362a20, 108), (1., 0x362a20, 0)],
        t.pre_translate(189., 349.).pre_scale(1., 0.12),
    );
    let body = path_data(
        "M79 328 C70 239 96 223 179 209 C264 185 309 241 298 328 C292 354 85 354 79 328 Z",
    )
    .unwrap();
    c.radial(
        &body,
        147.,
        243.,
        171.,
        &[
            (0., 0xfffef8, 255),
            (0.64, 0xe9e4dc, 255),
            (0.92, 0xbcb2a6, 255),
            (1., 0xa99e90, 255),
        ],
        t,
    );
    // Soft contact shade under the tilted head, with light returning at the base.
    c.gradient_path(
        &body,
        (196., 224.),
        (207., 337.),
        &[
            (0., 0x352034, 108),
            (0.19, 0x4c3d56, 46),
            (0.37, 0x624450, 0),
            (0.86, 0xffe6c9, 11),
            (1., 0x7e87ba, 42),
        ],
        t,
    );
    c.stroke(&body, 0xfffcf1, 0.9, 107, t);
    let head = t
        .pre_translate(190., 138.)
        .pre_concat(Transform::from_rotate(-6.));
    c.gradient_path(
        &rounded(-136., -101., 272., 202., 58.),
        (0., -100.),
        (0., 119.),
        &[
            (0., 0xfffef8, 255),
            (0.25, 0xdcd7cc, 255),
            (0.67, 0xf4f1eb, 255),
            (0.91, 0xbdb3a4, 255),
            (1., 0x918576, 255),
        ],
        head,
    );
    c.stroke(
        &rounded(-136., -101., 272., 202., 58.),
        0xfffefa,
        1.4,
        163,
        head,
    );
    let glass = head.pre_translate(-101., -86.);
    let mask = rounded(0., 0., 224., 164., 47.);
    c.path(&mask, BLACK, 255, glass);
    c.stroke(&mask, 0x696661, 1.2, 255, glass);
    let lens = PathBuilder::from_circle(112., 16., 4.5).unwrap();
    c.path(&lens, 0x090b0c, 255, glass);
    c.stroke(&lens, 0x32363a, 1.7, 255, glass);
    c.path(
        &PathBuilder::from_circle(110.5, 14.7, 1.2).unwrap(),
        0x7eabe0,
        148,
        glass,
    );
    // The black aperture follows the supplied 119×87 mm R3.3 mask.
    let screen = glass
        .pre_translate(224. * 15.4 / 119., 164. * 27.05 / 87.)
        .pre_scale(224. * 88.2 / 119. / 800., 164. * 53.6 / 87. / 480.);
    face(c, m, still, screen);
    let skew = glass.pre_concat(Transform::from_row(1., 0., 0.09, 1., 0., 0.));
    for i in 0..2 {
        for j in 0..2 {
            c.path(
                &rounded((14 + i * 15) as f32, (10 + j * 22) as f32, 12., 19., 1.8),
                0xb1d8f5,
                if j == 0 { 46 } else { 20 },
                skew,
            );
        }
    }
    c.gradient_path(
        &mask,
        (0., 0.),
        (120., 173.),
        &[(0., WHITE, 29), (0.52, WHITE, 3), (1., WHITE, 8)],
        glass,
    );
}

pub fn tile(c: &mut Canvas, key: usize, x: i32, y: i32) {
    if !c.viewport.original() {
        draw_tile(c, key, x, y);
        return;
    }
    if !c.tiles.contains_key(&key) {
        let tile = tiny_skia::Pixmap::new(66, 66).expect("dock tile");
        let base = std::mem::replace(&mut c.image, tile);
        draw_tile(c, key, 33, 32);
        let tile = std::mem::replace(&mut c.image, base);
        c.tiles.insert(key, tile);
    }
    let sprite = c.tiles[&key].as_ref();
    c.image.draw_pixmap(
        x - 33,
        y - 32,
        sprite,
        &tiny_skia::PixmapPaint::default(),
        Transform::identity(),
        None,
    );
}
fn draw_tile(c: &mut Canvas, key: usize, x: i32, y: i32) {
    let colors = [
        (0x51bcff, 0x1c51dc),
        (0x64e581, 0x0eae57),
        (0xffdb6e, 0xff9d21),
        (0xa38afa, 0x523fca),
        (0xf9fbfc, 0x9199a9),
    ];
    let (top, bottom) = colors[key];
    let box_ = r(x - 27, y - 27, 54, 54);
    c.tint(box_.inset(-2).shift(0, 3), 17, BLACK, 42);
    c.tint(box_.shift(0, 2), 15, BLACK, 80);
    c.gradient(box_, 15, top, bottom);
    c.outline(box_, 15, WHITE, 120);
    c.outline(box_.inset(1), 14, WHITE, 42);
    match key {
        0 => {
            for (index, h) in [8, 18, 30, 19, 35, 24, 13].into_iter().enumerate() {
                c.rect(r(x - 20 + index as i32 * 6, y - h / 2, 4, h), 2, WHITE);
            }
        }
        1 => {
            c.rect(r(x - 18, y - 16, 37, 29), 14, WHITE);
            c.path(
                &path_data("M-10 8 C-10 12 -11 15 -14 18 C-8 17 -3 14 -1 10 Z").unwrap(),
                WHITE,
                255,
                Transform::from_translate(x as f32, y as f32),
            );
            for dx in [-8, 0, 8] {
                c.circle((x + dx) as f32, y as f32 - 1., 2.2, 0x27ba62, 255)
            }
        }
        2 => {
            c.tint(r(x - 19, y - 15, 38, 35), 6, 0x753605, 50);
            c.rect(r(x - 19, y - 17, 38, 35), 6, WHITE);
            for dy in [-6, 1, 8] {
                c.line(x - 13, y + dy, x + 13, y + dy, 1., 0xffe2b7)
            }
            for dx in [-11, 0, 11] {
                c.line(x + dx, y - 19, x + dx, y - 14, 2.6, 0x6e4610)
            }
            c.line(x - 11, y - 6, x + 7, y - 6, 2.6, 0xe9790b);
            c.line(x - 11, y + 1, x + 1, y + 1, 2.6, 0xe9790b);
        }
        3 => {
            let t = Transform::from_translate(x as f32, y as f32);
            c.path(
                &path_data("M2 -16 A16.5 16.5 0 1 0 15 5 C3 10 -8 -4 2 -16Z").unwrap(),
                WHITE,
                255,
                t,
            );
            let star = path_data("M0 -1 L0.3 -0.3 L1 0 L0.3 0.3 L0 1 L-0.3 0.3 L-1 0 L-0.3 -0.3Z")
                .unwrap();
            for (xx, yy, size) in [(6., -10., 4.5), (15., -1., 2.5), (-4., -17., 1.4)] {
                c.path(
                    &star,
                    WHITE,
                    255,
                    t.pre_translate(xx, yy).pre_scale(size, size),
                )
            }
        }
        _ => {
            c.circle(x as f32, y as f32, 21., 0xf8faff, 255);
            c.gradient(r(x - 20, y - 20, 40, 40), 20, 0x566580, 0x29374a);
            c.icon("gear", x - 19, y - 19, 38, WHITE);
        }
    }
}
