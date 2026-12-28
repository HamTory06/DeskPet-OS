//! Logical layout, native-resolution vector graphics, masks and local font rasterization.
use crate::viewport::Viewport;
use ab_glyph::{point, Font, FontArc, FontVec, GlyphId};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::OnceLock;
use svgtypes::{SimplePathSegment, SimplifyingPathParser};
use tiny_skia::{
    Color, FillRule, GradientStop, LineCap, LineJoin, LinearGradient, Mask, Paint, Path,
    PathBuilder, Pixmap, PixmapPaint, Point, RadialGradient, SpreadMode, Stroke, Transform,
};

use crate::icons::ICONS;
use crate::locale::Locale;

pub const W: i32 = 800;
pub const H: i32 = 480;
pub type Ink = u32;
pub const BG: Ink = 0xf5f6fa;
pub const WHITE: Ink = 0xffffff;
pub const BLACK: Ink = 0;
pub const INK: Ink = 0x1d2331;
pub const HINT: Ink = 0x576276;
pub const GRAY: Ink = 0xe6e9f0;
pub const LINE: Ink = 0xd9dee8;
pub const BLUE: Ink = 0x0065dd;
pub const LINK: Ink = 0x0054c2;
pub const LIGHT: Ink = 0xdfebff;
pub const RED: Ink = 0xc82f39;
pub const AMBER: Ink = 0x8a4c00;
pub const GREEN: Ink = 0x27b75a;

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct R {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}
pub const fn r(x: i32, y: i32, w: i32, h: i32) -> R {
    R { x, y, w, h }
}
pub const FULL: R = r(0, 0, W, H);
impl R {
    pub fn right(self) -> i32 {
        self.x + self.w
    }
    pub fn bottom(self) -> i32 {
        self.y + self.h
    }
    pub fn cx(self) -> i32 {
        self.x + self.w / 2
    }
    pub fn cy(self) -> i32 {
        self.y + self.h / 2
    }
    pub fn inset(self, n: i32) -> Self {
        r(self.x + n, self.y + n, self.w - 2 * n, self.h - 2 * n)
    }
    pub fn shift(self, x: i32, y: i32) -> Self {
        r(self.x + x, self.y + y, self.w, self.h)
    }
    pub fn has(self, x: i32, y: i32) -> bool {
        x >= self.x && x < self.right() && y >= self.y && y < self.bottom()
    }
    pub fn clip(self, b: R) -> Self {
        let x = self.x.max(b.x);
        let y = self.y.max(b.y);
        r(
            x,
            y,
            (self.right().min(b.right()) - x).max(0),
            (self.bottom().min(b.bottom()) - y).max(0),
        )
    }
}

pub fn color(rgb: Ink, a: u8) -> Color {
    Color::from_rgba8((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8, a)
}
pub fn mix(a: Ink, b: Ink, t: f32) -> Ink {
    let v = |n: u32| {
        let x = ((a >> n) & 255) as f32;
        let y = ((b >> n) & 255) as f32;
        (x + (y - x) * t.clamp(0., 1.)).round() as u32
    };
    (v(16) << 16) | (v(8) << 8) | v(0)
}
fn paint(rgb: Ink, alpha: u8) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color(color(rgb, alpha));
    p.anti_alias = true;
    p
}

pub fn rounded(x: f32, y: f32, w: f32, h: f32, radius: f32) -> Path {
    let rad = radius.min(w * 0.5).min(h * 0.5).max(0.);
    let k = rad * 0.5522848;
    let right = x + w;
    let bottom = y + h;
    let mut path = PathBuilder::new();
    path.move_to(x + rad, y);
    path.line_to(right - rad, y);
    path.cubic_to(right - rad + k, y, right, y + rad - k, right, y + rad);
    path.line_to(right, bottom - rad);
    path.cubic_to(
        right,
        bottom - rad + k,
        right - rad + k,
        bottom,
        right - rad,
        bottom,
    );
    path.line_to(x + rad, bottom);
    path.cubic_to(x + rad - k, bottom, x, bottom - rad + k, x, bottom - rad);
    path.line_to(x, y + rad);
    path.cubic_to(x, y + rad - k, x + rad - k, y, x + rad, y);
    path.close();
    path.finish().expect("finite rounded path")
}
fn box_path(b: R, radius: i32) -> Path {
    rounded(
        b.x as f32,
        b.y as f32,
        b.w as f32,
        b.h as f32,
        radius as f32,
    )
}
pub fn path_data(s: &str) -> Option<Path> {
    let mut p = PathBuilder::new();
    for entry in SimplifyingPathParser::from(s) {
        match entry.ok()? {
            SimplePathSegment::MoveTo { x, y } => p.move_to(x as f32, y as f32),
            SimplePathSegment::LineTo { x, y } => p.line_to(x as f32, y as f32),
            SimplePathSegment::CurveTo {
                x1,
                y1,
                x2,
                y2,
                x,
                y,
            } => p.cubic_to(
                x1 as f32, y1 as f32, x2 as f32, y2 as f32, x as f32, y as f32,
            ),
            SimplePathSegment::Quadratic { x1, y1, x, y } => {
                p.quad_to(x1 as f32, y1 as f32, x as f32, y as f32)
            }
            SimplePathSegment::ClosePath => p.close(),
        }
    }
    p.finish()
}

struct Face {
    font: FontArc,
    units: f32,
    height: f32,
    baseline: f32,
}
impl Face {
    fn load(bold: bool, language: Locale) -> Result<Self, String> {
        let weight = if bold { "Bold" } else { "Regular" };
        let mut candidates = Vec::new();
        #[cfg(target_os = "linux")]
        {
            let index = match language {
                Locale::Ja => 0,
                Locale::Zh => 2,
                _ => 1,
            };
            candidates.push((
                PathBuf::from(format!(
                    "/usr/share/fonts/opentype/noto/NotoSansCJK-{weight}.ttc"
                )),
                index,
            ));
            candidates.push((
                PathBuf::from(format!(
                    "/usr/share/fonts/truetype/noto/NotoSansKR-{weight}.ttf"
                )),
                0,
            ));
            candidates.push((
                PathBuf::from(format!(
                    "/usr/share/fonts/truetype/nanum/NanumGothic{}.ttf",
                    if bold { "Bold" } else { "" }
                )),
                0,
            ));
        }
        #[cfg(any(windows, target_os = "linux"))]
        {
            #[cfg(windows)]
            let path =
                PathBuf::from(std::env::var_os("WINDIR").unwrap_or_else(|| "C:\\Windows".into()))
                    .join("Fonts");
            #[cfg(target_os = "linux")]
            let path = PathBuf::from("/mnt/c/Windows/Fonts");
            match language {
                Locale::Zh => {
                    candidates.push((path.join(if bold { "msyhbd.ttc" } else { "msyh.ttc" }), 0));
                    candidates.push((path.join("simsun.ttc"), 0));
                }
                Locale::Ja => {
                    candidates.push((
                        path.join(if bold { "YuGothB.ttc" } else { "YuGothM.ttc" }),
                        0,
                    ));
                    candidates.push((path.join("msgothic.ttc"), 0));
                }
                Locale::En => candidates.push((
                    path.join(if bold { "seguisb.ttf" } else { "segoeui.ttf" }),
                    0,
                )),
                _ => {}
            }
            candidates.push((path.join(format!("NotoSansKR-{weight}.ttf")), 0));
            candidates.push((
                path.join(if bold { "malgunbd.ttf" } else { "malgun.ttf" }),
                0,
            ));
        }
        for (path, index) in candidates {
            let Ok(data) = std::fs::read(path) else {
                continue;
            };
            let Ok(vec) = FontVec::try_from_vec_and_index(data, index) else {
                continue;
            };
            let font = FontArc::new(vec);
            let units = font.units_per_em().unwrap_or(1000.).max(1.);
            let height = font.height_unscaled() / units;
            let sample = match language {
                Locale::Ko => '모',
                Locale::En => 'M',
                Locale::Zh => '你',
                Locale::Ja => 'あ',
            };
            if font.glyph_id(sample) == GlyphId(0)
                || font
                    .outline_glyph(font.glyph_id(sample).with_scale(22. * height))
                    .is_none()
            {
                continue;
            }
            let baseline = (font.ascent_unscaled() + font.descent_unscaled()) / (2. * units);
            return Ok(Self {
                font,
                units,
                height,
                baseline,
            });
        }
        Err("한글 글꼴이 필요합니다. Noto Sans CJK KR 또는 맑은 고딕을 확인하세요.".into())
    }

    fn advance(&self, ch: char, px: i32) -> f32 {
        self.font.h_advance_unscaled(self.font.glyph_id(ch)) * px as f32 / self.units
    }
    fn glyph(&self, ch: char, px: i32) -> Raster {
        let id = self.font.glyph_id(ch);
        let shape = id.with_scale_and_position(px as f32 * self.height, point(0., 0.));
        let Some(outline) = self.font.outline_glyph(shape) else {
            return Raster::default();
        };
        let bounds = outline.px_bounds();
        let w = bounds.width() as usize;
        let h = bounds.height() as usize;
        if w > 672 || h > 672 {
            return Raster::default();
        }
        let mut alpha = vec![0; w * h];
        outline.draw(|x, y, a| alpha[y as usize * w + x as usize] = (a * 255.).round() as u8);
        Raster {
            x: bounds.min.x as i32,
            y: bounds.min.y as i32,
            w: w as i32,
            h: h as i32,
            alpha,
        }
    }
}
#[derive(Default)]
struct Raster {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    alpha: Vec<u8>,
}
#[derive(Default)]
struct Fallbacks {
    zh: [OnceLock<Option<Face>>; 2],
    ja: [OnceLock<Option<Face>>; 2],
}
impl Fallbacks {
    fn for_char<'a>(
        &'a self,
        main: &'a [Face; 2],
        alternate: Option<&'a [Face; 2]>,
        ch: char,
        bold: bool,
    ) -> &'a Face {
        let i = bold as usize;
        if let Some(font) = alternate {
            if font[i].font.glyph_id(ch) != GlyphId(0) {
                return &font[i];
            }
        }
        if main[i].font.glyph_id(ch) != GlyphId(0) {
            return &main[i];
        }
        // Windows Korean fonts may omit simplified ideographs, including the
        // language selector itself. Keep fallbacks lazy and never bundle fonts.
        for (locale, storage) in [(Locale::Zh, &self.zh), (Locale::Ja, &self.ja)] {
            if let Some(face) = storage[i].get_or_init(|| Face::load(bold, locale).ok()) {
                if face.font.glyph_id(ch) != GlyphId(0) {
                    return face;
                }
            }
        }
        &main[i]
    }
}
pub struct Canvas {
    pub image: Pixmap,
    pub(crate) viewport: Viewport,
    faces: [Face; 2],
    alternate: Option<[Face; 2]>,
    fallback: Fallbacks,
    pub face_parts: HashMap<(u8, u8, u8), Pixmap>,
    pub locale: Locale,
    pub literal: bool,
    icons: HashMap<&'static str, Path>,
    letters: HashMap<(char, i32, bool), Raster>,
    masks: HashMap<(R, i32), Mask>,
    active: Option<(R, i32)>,
    pub backdrop: Option<Pixmap>,
    pub mist: Option<Pixmap>,
    pub welcome_base: Option<(bool, Pixmap)>,
    pub tiles: HashMap<usize, Pixmap>,
    #[cfg(test)]
    pub labels: Vec<String>,
}
impl Canvas {
    pub fn new() -> Result<Self, String> {
        let regular = Face::load(false, Locale::Ko)?;
        let bold = Face::load(true, Locale::Ko).unwrap_or_else(|_| Face {
            font: regular.font.clone(),
            units: regular.units,
            height: regular.height,
            baseline: regular.baseline,
        });
        Ok(Self {
            image: Pixmap::new(W as u32, H as u32).ok_or("화면 메모리가 부족합니다.")?,
            viewport: Viewport::default(),
            faces: [regular, bold],
            alternate: None,
            locale: Locale::Ko,
            literal: false,
            icons: HashMap::new(),
            letters: HashMap::new(),
            masks: HashMap::new(),
            fallback: Fallbacks::default(),
            face_parts: HashMap::new(),
            active: None,
            backdrop: None,
            mist: None,
            welcome_base: None,
            tiles: HashMap::new(),
            #[cfg(test)]
            labels: vec![],
        })
    }
    /// Keep font handles and path data when moving between displays. Every
    /// bitmap, mask and glyph cache depends on the size and must be retired.
    pub fn resize(&mut self, width: u32, height: u32) -> Result<bool, String> {
        let next = Viewport::raster(width, height);
        if next.width == self.viewport.width && next.height == self.viewport.height {
            return Ok(false);
        }
        self.active = None;
        self.backdrop = None;
        self.welcome_base = None;
        self.mist = None;
        self.tiles.clear();
        self.face_parts.clear();
        self.masks.clear();
        self.letters.clear();
        self.image = Pixmap::new(next.width, next.height).ok_or("화면 메모리가 부족합니다.")?;
        self.viewport = next;
        Ok(true)
    }
    fn mask_cap(&self) -> usize {
        let px = self.viewport.width as usize * self.viewport.height as usize;
        ((28 * 1024 * 1024) / px.max(1)).clamp(3, 9)
    }
    pub fn end_window_animation(&mut self, original: &Pixmap, inset: i32, opacity: f32) {
        if self.viewport.original() {
            self.blit(original, FULL.inset(inset), opacity);
            return;
        }
        let scale = 1. - 2. * inset as f32 / H as f32;
        let t = Transform::from_row(
            scale,
            0.,
            0.,
            scale,
            original.width() as f32 * (1. - scale) * 0.5,
            original.height() as f32 * (1. - scale) * 0.5,
        );
        self.image.draw_pixmap(
            0,
            0,
            original.as_ref(),
            &PixmapPaint {
                opacity,
                quality: tiny_skia::FilterQuality::Bilinear,
                ..Default::default()
            },
            t,
            None,
        );
    }
    pub fn set_locale(&mut self, locale: Locale) {
        self.literal = false;
        if locale == self.locale {
            return;
        }
        self.locale = locale;
        self.letters.clear();
        self.alternate = None;
        if self.locale != Locale::Ko {
            if let (Ok(normal), Ok(bold)) = (Face::load(false, locale), Face::load(true, locale)) {
                self.alternate = Some([normal, bold]);
            }
        }
    }
    pub fn local<'a>(&self, data: &'a str) -> &'a str {
        if self.literal || data == "한국어" {
            data
        } else {
            self.locale.text(data)
        }
    }
    fn font(&self, ch: char, bold: bool) -> &Face {
        self.fallback
            .for_char(&self.faces, self.alternate.as_ref(), ch, bold)
    }
    pub fn begin(&mut self, rgb: Ink) {
        #[cfg(test)]
        self.labels.clear();
        self.active = None;
        self.image.fill(color(rgb, 255));
        if self.letters.len() > (5100. / self.viewport.scale.max(1.)).round() as usize {
            self.letters.clear()
        }
        if self.masks.len() > self.mask_cap() {
            self.masks.clear()
        }
    }
    pub fn clip(&mut self, b: R, radius: i32) {
        self.active = Some((b, radius));
        if self.masks.len() >= self.mask_cap() && !self.masks.contains_key(&(b, radius)) {
            self.masks.clear();
        }
        let view = self.viewport;
        self.masks.entry((b, radius)).or_insert_with(|| {
            let mut mask = Mask::new(view.width, view.height).expect("display mask");
            if b.w > 0 && b.h > 0 {
                mask.fill_path(
                    &box_path(b, radius),
                    FillRule::Winding,
                    radius != 0,
                    view.matrix(),
                );
            }
            mask
        });
    }
    pub fn clear_clip(&mut self) {
        self.active = None
    }
    pub fn current_clip(&self) -> R {
        self.active.map(|(b, _)| b).unwrap_or(FULL)
    }
    pub fn layout_clip(&self) -> R {
        let stage = self.viewport.surface();
        self.active.map(|(b, _)| b.clip(stage)).unwrap_or(stage)
    }
    pub fn path(&mut self, path: &Path, col: Ink, a: u8, t: Transform) {
        self.image.fill_path(
            path,
            &paint(col, a),
            FillRule::Winding,
            self.viewport.compose(t),
            self.active.and_then(|id| self.masks.get(&id)),
        );
    }
    pub fn stroke(&mut self, path: &Path, col: Ink, width: f32, a: u8, t: Transform) {
        let stroke = Stroke {
            width,
            line_cap: LineCap::Round,
            line_join: LineJoin::Round,
            ..Default::default()
        };
        self.image.stroke_path(
            path,
            &paint(col, a),
            &stroke,
            self.viewport.compose(t),
            self.active.and_then(|id| self.masks.get(&id)),
        );
    }
    pub fn outline(&mut self, b: R, radius: i32, col: Ink, alpha: u8) {
        if b.w < 2 || b.h < 2 {
            return;
        }
        let p = rounded(
            b.x as f32 + 0.5,
            b.y as f32 + 0.5,
            b.w as f32 - 1.,
            b.h as f32 - 1.,
            radius as f32,
        );
        self.stroke(&p, col, 1., alpha, Transform::identity());
    }
    pub fn rect(&mut self, b: R, radius: i32, col: Ink) {
        self.tint(b, radius, col, 255)
    }
    pub fn tint(&mut self, b: R, radius: i32, col: Ink, a: u8) {
        if b.w < 1 || b.h < 1 || a == 0 {
            return;
        }
        if radius == 0 {
            if b == FULL && self.active.is_none() && !self.viewport.original() {
                if let Some(rect) = tiny_skia::Rect::from_xywh(
                    0.,
                    0.,
                    self.viewport.width as f32,
                    self.viewport.height as f32,
                ) {
                    self.image
                        .fill_rect(rect, &paint(col, a), Transform::identity(), None);
                }
                return;
            }
            if let Some(rec) =
                tiny_skia::Rect::from_xywh(b.x as f32, b.y as f32, b.w as f32, b.h as f32)
            {
                self.image.fill_rect(
                    rec,
                    &paint(col, a),
                    self.viewport.matrix(),
                    self.active.and_then(|id| self.masks.get(&id)),
                );
            }
        } else {
            self.path(&box_path(b, radius), col, a, Transform::identity());
        }
    }
    pub fn circle(&mut self, x: f32, y: f32, radius: f32, col: Ink, a: u8) {
        if let Some(path) = PathBuilder::from_circle(x, y, radius) {
            self.path(&path, col, a, Transform::identity())
        }
    }
    pub fn line(&mut self, x: i32, y: i32, x2: i32, y2: i32, width: f32, col: Ink) {
        let mut p = PathBuilder::new();
        p.move_to(x as f32, y as f32);
        p.line_to(x2 as f32, y2 as f32);
        if let Some(path) = p.finish() {
            self.stroke(&path, col, width, 255, Transform::identity())
        }
    }
    pub fn gradient_path(
        &mut self,
        path: &Path,
        start: (f32, f32),
        end: (f32, f32),
        stops: &[(f32, Ink, u8)],
        t: Transform,
    ) {
        let stops = stops
            .iter()
            .map(|(pos, c, a)| GradientStop::new(*pos, color(*c, *a)))
            .collect();
        let Some(shader) = LinearGradient::new(
            Point::from_xy(start.0, start.1),
            Point::from_xy(end.0, end.1),
            stops,
            SpreadMode::Pad,
            Transform::identity(),
        ) else {
            return;
        };
        let brush = Paint {
            shader,
            anti_alias: true,
            ..Default::default()
        };
        self.image.fill_path(
            path,
            &brush,
            FillRule::Winding,
            self.viewport.compose(t),
            self.active.and_then(|id| self.masks.get(&id)),
        );
    }
    pub fn radial(
        &mut self,
        path: &Path,
        x: f32,
        y: f32,
        radius: f32,
        stops: &[(f32, Ink, u8)],
        t: Transform,
    ) {
        let stops = stops
            .iter()
            .map(|(pos, c, a)| GradientStop::new(*pos, color(*c, *a)))
            .collect();
        let at = Point::from_xy(x, y);
        let Some(shader) = RadialGradient::new(
            at,
            at,
            radius,
            stops,
            SpreadMode::Pad,
            Transform::identity(),
        ) else {
            return;
        };
        let brush = Paint {
            shader,
            anti_alias: true,
            ..Default::default()
        };
        self.image.fill_path(
            path,
            &brush,
            FillRule::Winding,
            self.viewport.compose(t),
            self.active.and_then(|id| self.masks.get(&id)),
        );
    }
    pub fn gradient(&mut self, b: R, radius: i32, top: Ink, bottom: Ink) {
        self.gradient_path(
            &box_path(b, radius),
            (b.x as f32, b.y as f32),
            (b.x as f32, b.bottom() as f32),
            &[(0., top, 255), (1., bottom, 255)],
            Transform::identity(),
        );
    }
    pub fn shadow(&mut self, b: R, radius: i32) {
        for (spread, y, a) in [(10, 4, 4), (7, 4, 5), (5, 3, 8), (3, 2, 9), (1, 1, 14)] {
            self.tint(b.inset(-spread).shift(0, y), radius + spread, 0x131d37, a)
        }
    }
    pub fn icon(&mut self, name: &'static str, x: i32, y: i32, size: i32, col: Ink) {
        if name.is_empty() || size <= 0 {
            return;
        }
        if !self.icons.contains_key(name) {
            let Some((_, raw)) = ICONS.iter().find(|(n, _)| *n == name) else {
                return;
            };
            if let Some(path) = path_data(raw) {
                self.icons.insert(name, path);
            }
        }
        if let Some(path) = self.icons.get(name) {
            let scale = size as f32 / 256.;
            self.image.fill_path(
                path,
                &paint(col, 255),
                FillRule::Winding,
                self.viewport.compose(Transform::from_row(
                    scale, 0., 0., scale, x as f32, y as f32,
                )),
                self.active.and_then(|id| self.masks.get(&id)),
            );
        }
    }
    pub fn blur_wall(&mut self, b: R, radius: i32) {
        if self.mist.is_none() {
            let Some(original) = self.backdrop.as_ref() else {
                return;
            };
            let mut tiny = Pixmap::new(40, 24).expect("compact backdrop");
            let (w, h) = (original.width(), original.height());
            let mut out = Pixmap::new(w, h).expect("backdrop");
            let filter = PixmapPaint {
                quality: tiny_skia::FilterQuality::Bilinear,
                ..Default::default()
            };
            tiny.draw_pixmap(
                0,
                0,
                original.as_ref(),
                &filter,
                Transform::from_scale(40. / w as f32, 24. / h as f32),
                None,
            );
            out.draw_pixmap(
                0,
                0,
                tiny.as_ref(),
                &filter,
                Transform::from_scale(w as f32 / 40., h as f32 / 24.),
                None,
            );
            self.mist = Some(out);
        }
        self.clip(b, radius);
        let blur = self.mist.as_ref().unwrap();
        self.image.draw_pixmap(
            0,
            0,
            blur.as_ref(),
            &PixmapPaint::default(),
            Transform::identity(),
            self.active.and_then(|id| self.masks.get(&id)),
        );
        self.clear_clip();
    }
    pub fn blit(&mut self, pix: &Pixmap, b: R, opacity: f32) {
        let t = Transform::from_row(
            b.w as f32 / pix.width() as f32,
            0.,
            0.,
            b.h as f32 / pix.height() as f32,
            b.x as f32,
            b.y as f32,
        );
        let paint = PixmapPaint {
            opacity,
            quality: tiny_skia::FilterQuality::Bilinear,
            ..Default::default()
        };
        self.image.draw_pixmap(
            0,
            0,
            pix.as_ref(),
            &paint,
            self.viewport.compose(t),
            self.active.and_then(|id| self.masks.get(&id)),
        );
    }
}

#[derive(Clone, Copy)]
pub enum Align {
    Left,
    Center,
    Right,
}

impl Canvas {
    pub fn width(&self, text: &str, size: i32, bold: bool) -> i32 {
        self.local(text)
            .chars()
            .map(|ch| self.font(ch, bold).advance(ch, size))
            .sum::<f32>()
            .ceil() as i32
    }
    pub fn fit<'a>(
        &self,
        text: &'a str,
        size: i32,
        bold: bool,
        limit: i32,
    ) -> std::borrow::Cow<'a, str> {
        let text = self.local(text);
        let mut used = 0.;
        let mut clip = 0;
        let dots = self.font('…', bold).advance('…', size);
        for (i, ch) in text.char_indices() {
            used += self.font(ch, bold).advance(ch, size);
            if used > limit as f32 {
                return std::borrow::Cow::Owned(if dots > limit as f32 {
                    String::new()
                } else {
                    format!("{}…", &text[..clip])
                });
            }
            if used + dots <= limit as f32 {
                clip = i + ch.len_utf8()
            }
        }
        std::borrow::Cow::Borrowed(text)
    }
    pub fn wrap(&self, text: &str, size: i32, bold: bool, limit: i32) -> Vec<String> {
        let text = self.local(text);
        let mut lines = Vec::new();
        for mut part in text.split('\n') {
            part = part.trim_end();
            if part.is_empty() {
                lines.push(String::new());
                continue;
            }
            while !part.is_empty() {
                let mut used = 0.;
                let mut soft = 0usize;
                let mut hard = 0usize;
                for (i, ch) in part.char_indices() {
                    let width = self.font(ch, bold).advance(ch, size);
                    if used + width > limit as f32 && i > 0 {
                        break;
                    }
                    hard = i + ch.len_utf8();
                    if ch.is_whitespace() {
                        soft = hard
                    }
                    used += width;
                }
                if hard >= part.len() {
                    lines.push(part.to_string());
                    break;
                }
                let cut = if soft > 0 && soft >= hard / 3 {
                    soft
                } else {
                    hard
                };
                lines.push(part[..cut].trim_end().into());
                part = part[cut..].trim_start();
            }
        }
        lines
    }
    pub fn left(&mut self, text: &str, b: R, size: i32, bold: bool, ink: Ink) {
        self.text(text, b, size, bold, ink, Align::Left)
    }
    pub fn center(&mut self, text: &str, b: R, size: i32, bold: bool, ink: Ink) {
        self.text(text, b, size, bold, ink, Align::Center)
    }
    pub fn right(&mut self, text: &str, b: R, size: i32, bold: bool, ink: Ink) {
        self.text(text, b, size, bold, ink, Align::Right)
    }
    pub fn lines(&mut self, text: &str, b: R, size: i32, step: i32, bold: bool, ink: Ink) {
        let lines = self.wrap(text, size, bold, b.w);
        let n = (b.h / step).max(1) as usize;
        for (i, line) in lines.iter().take(n).enumerate() {
            let more = i + 1 == n && lines.len() > n;
            let txt = if more {
                format!("{}…", line)
            } else {
                line.to_string()
            };
            self.left(
                &txt,
                r(b.x, b.y + i as i32 * step, b.w, step),
                size,
                bold,
                ink,
            );
        }
    }
    pub fn text(&mut self, text: &str, b: R, size: i32, bold: bool, ink: Ink, align: Align) {
        let area = b.clip(self.layout_clip());
        if text.is_empty() || area.w <= 0 || area.h <= 0 {
            return;
        }
        let text = self.fit(text, size, bold, b.w);
        #[cfg(test)]
        if !self.literal {
            self.labels.push(text.to_string())
        }
        let face = self
            .alternate
            .as_ref()
            .unwrap_or(&self.faces)
            .get(bold as usize)
            .unwrap();
        let view = self.viewport;
        let area = view.physical(area);
        let raster_size = (size as f32 * view.scale).round().max(1.) as i32;
        let baseline =
            (view.top + b.cy() as f32 * view.scale + size as f32 * view.scale * face.baseline)
                .round() as i32;
        let mut pos = match align {
            Align::Left => b.x,
            Align::Center => b.cx() - self.width(&text, size, bold) / 2,
            Align::Right => b.right() - self.width(&text, size, bold),
        } as f32;
        let rgb = [(ink >> 16) & 255, (ink >> 8) & 255, ink & 255];
        let pixels = self.image.data_mut();
        for ch in text.chars() {
            let face = self
                .fallback
                .for_char(&self.faces, self.alternate.as_ref(), ch, bold);
            if !ch.is_whitespace() {
                let map = self
                    .letters
                    .entry((ch, raster_size, bold))
                    .or_insert_with(|| face.glyph(ch, raster_size));
                let left = (view.left + pos * view.scale).round() as i32 + map.x;
                let top = baseline + map.y;
                let glyph = r(left, top, map.w, map.h).clip(area);
                for y in glyph.y..glyph.bottom() {
                    let row_start = ((y * view.width as i32 + glyph.x) * 4) as usize;
                    let src_start = ((y - top) * map.w + glyph.x - left) as usize;
                    for (dx, src) in (src_start..src_start + glyph.w as usize).enumerate() {
                        let dest = row_start + dx * 4;
                        let alpha = map.alpha[src] as u32;
                        if alpha != 0 {
                            let rest = 255 - alpha;
                            for k in 0..3 {
                                pixels[dest + k] =
                                    ((rgb[k] * alpha + pixels[dest + k] as u32 * rest + 127) / 255)
                                        as u8;
                            }
                            pixels[dest + 3] = 255;
                        }
                    }
                }
            }
            pos += face.advance(ch, size);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn all_original_paths_parse() {
        assert!(ICONS.len() >= 85);
        for &(name, d) in ICONS {
            assert!(path_data(d).is_some(), "{name}")
        }
    }
    #[test]
    fn each_language_selector_is_readable_before_and_after_switching() {
        let mut c = Canvas::new().unwrap();
        for language in [Locale::Ko, Locale::En, Locale::Ja, Locale::Zh] {
            c.set_locale(language);
            for (_, caption) in crate::locale::LANGUAGES {
                for ch in caption.chars() {
                    let face = c.font(ch, true);
                    assert_ne!(
                        face.font.glyph_id(ch),
                        GlyphId(0),
                        "{language:?} missing {ch}"
                    );
                    assert!(face.glyph(ch, 18).alpha.iter().any(|&a| a > 90));
                }
            }
        }
    }

    #[test]
    fn hangul_glyphs_wrap_without_growing_buffer() {
        let mut c = Canvas::new().unwrap();
        c.begin(BG);
        for face in &c.faces {
            assert_ne!(face.font.glyph_id('모'), GlyphId(0));
            assert!(face.glyph('모', 22).alpha.iter().any(|&v| v > 128));
        }
        let rows = c.wrap(
            "오늘 오후 3시 예정인 회의예요.\n두 번째 행입니다.",
            18,
            false,
            150,
        );
        assert!(rows.len() >= 3);
        for line in rows {
            assert!(c.width(&line, 18, false) <= 150)
        }
        c.left("모모야", r(-10, 12, 210, 42), 20, true, INK);
        assert_eq!(c.image.data().len(), 800 * 480 * 4);
    }
}
