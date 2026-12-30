//! A single transform shared by hardware touch, desktop input and native drawing.
//! Keep one uniform scale. Expand the app frame, not the aspect of text or the face.
use crate::draw::{r, H, R, W};
use tiny_skia::Transform;

pub const MAX_PIXELS: u64 = deskpet_system::MAX_DISPLAY_PIXELS;

#[derive(Clone, Copy, Debug)]
pub(crate) struct Viewport {
    pub width: u32,
    pub height: u32,
    pub scale: f32,
    pub left: f32,
    pub top: f32,
}

impl Default for Viewport {
    fn default() -> Self {
        Self::fit(W as u32, H as u32)
    }
}

impl Viewport {
    pub fn fit(width: u32, height: u32) -> Self {
        let w = width.max(1);
        let h = height.max(1);
        let scale = (w as f32 / W as f32).min(h as f32 / H as f32);
        Self {
            width: w,
            height: h,
            scale,
            left: ((w as f32 - W as f32 * scale) * 0.5).max(0.),
            top: ((h as f32 - H as f32 * scale) * 0.5).max(0.),
        }
    }

    /// Larger desktop windows can still be shown, while transient glyph and
    /// mask allocations are bounded to a 4K-class pixel budget.
    pub fn raster(width: u32, height: u32) -> Self {
        let pixels = u64::from(width) * u64::from(height);
        let f = (MAX_PIXELS as f64 / pixels.max(1) as f64).sqrt().min(1.);
        Self::fit((width as f64 * f) as u32, (height as f64 * f) as u32)
    }

    /// Physical edges in logical coordinates, used by touch diagnostics.
    pub fn surface(&self) -> R {
        let pad = |n: f32| ((n / self.scale + 0.0001).floor() as i32).max(0);
        let x = pad(self.left);
        let y = pad(self.top);
        r(-x, -y, W + x * 2, H + y * 2)
    }
    /// Windows can use the space around the original 5:3 panel. Limit line
    /// lengths on very wide displays and keep the dock within comfortable reach.
    pub fn desktop(&self) -> R {
        let full = self.surface();
        let x = (-full.x).min(180);
        let y = (-full.y).min(476);
        r(-x, -y, W + x * 2, H + y * 2)
    }
    pub fn upright(&self) -> bool {
        self.height >= self.width
    }
    pub fn portrait(&self) -> Option<R> {
        self.upright().then(|| self.desktop())
    }
    /// The IME, editing controls and hit map use this same lower panel.
    pub fn keyboard(&self) -> R {
        let stage = self.desktop();
        let height = stage.h.min(620);
        r(stage.x, stage.bottom() - height, stage.w, height)
    }
    pub fn key_rect(&self, b: R) -> R {
        let k = self.keyboard();
        let px = |x: i32| k.x + (x * k.w + W / 2) / W;
        let py = |y: i32| k.y + (y * k.h + H / 2) / H;
        r(
            px(b.x),
            py(b.y),
            px(b.right()) - px(b.x),
            py(b.bottom()) - py(b.y),
        )
    }
    pub fn original(&self) -> bool {
        self.width == W as u32 && self.height == H as u32
    }
    pub fn matrix(&self) -> Transform {
        Transform::from_row(self.scale, 0., 0., self.scale, self.left, self.top)
    }
    pub fn compose(&self, local: Transform) -> Transform {
        if self.original() {
            local
        } else {
            local.post_concat(self.matrix())
        }
    }

    /// Local transform for center-cropping only the abstract background.
    pub fn wallpaper(&self) -> Transform {
        let s = ((self.width as f32 / W as f32).max(self.height as f32 / H as f32)) / self.scale;
        Transform::from_row(
            s,
            0.,
            0.,
            s,
            W as f32 * (1. - s) * 0.5,
            H as f32 * (1. - s) * 0.5,
        )
    }

    pub fn physical(&self, area: R) -> R {
        let x = |p: i32| {
            (self.left + p as f32 * self.scale)
                .round()
                .clamp(0., self.width as f32) as i32
        };
        let y = |p: i32| {
            (self.top + p as f32 * self.scale)
                .round()
                .clamp(0., self.height as f32) as i32
        };
        let (l, t) = (x(area.x), y(area.y));
        r(
            l,
            t,
            (x(area.right()) - l).max(0),
            (y(area.bottom()) - t).max(0),
        )
    }

    pub fn point(&self, px: f64, py: f64) -> (f32, f32) {
        (
            ((px - self.left as f64) / self.scale as f64) as f32,
            ((py - self.top as f64) / self.scale as f64) as f32,
        )
    }

    pub fn inside((x, y): (f32, f32)) -> bool {
        (0.0..W as f32).contains(&x) && (0.0..H as f32).contains(&y)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn render_and_hit_maps_share_a_pixel_exact_transform() {
        for (w, h) in [
            (320, 240),
            (640, 480),
            (800, 480),
            (1024, 600),
            (1024, 768),
            (1280, 720),
            (1280, 800),
            (1366, 768),
            (1920, 1080),
            (1920, 1200),
            (2560, 1440),
            (3440, 1440),
            (3840, 2160),
            (4096, 2160),
            (5120, 1440),
            (1440, 5120),
            (5120, 1728),
            (1728, 5120),
            (480, 800),
            (1080, 1920),
            (2160, 4096),
            (1191, 593),
        ] {
            let v = Viewport::fit(w, h);
            let box_ = v.physical(crate::draw::FULL);
            assert!(box_.right() <= w as i32 && box_.bottom() <= h as i32);
            assert!(box_.w == w as i32 || box_.h == h as i32);
            assert!((box_.w as f32 - box_.h as f32 * 5. / 3.).abs() < 2.);
            for (x, y) in [
                (0.5, 0.5),
                (799.5, 479.5),
                (578., 270.),
                (399.5, 239.5),
                (55., 45.),
            ] {
                let mut p = tiny_skia::Point::from_xy(x, y);
                v.matrix().map_point(&mut p);
                let point = v.point(p.x as f64, p.y as f64);
                assert!(Viewport::inside(point));
                assert!((point.0 - x).abs() < 0.001 && (point.1 - y).abs() < 0.001);
            }
            if v.left > 1. || v.top > 1. {
                assert!(!Viewport::inside(v.point(0., 0.)))
            }
        }
        assert!(!Viewport::inside((f32::NAN, 0.)));
        assert!(!Viewport::inside((800., 480.)));
        let eight_k = Viewport::raster(7680, 4320);
        assert!(u64::from(eight_k.width) * u64::from(eight_k.height) <= MAX_PIXELS);
    }
}

#[cfg(test)]
mod resize_tests {
    use super::*;
    use crate::engine::Engine;
    use crate::model::{Action, Action::Do, Page};
    use serde_json::json;

    fn paint(e: &mut Engine, name: &str, width: u32, height: u32) {
        e.model = crate::demo::scene(name, true).unwrap();
        e.model.connected = true;
        e.model.state["displayInfo"] = json!({"width":width,"height":height,
            "modes":["800x480","1024x600","1280x720"],"kind":"window","output":"Window","fallback":false});
        e.canvas.resize(width, height).unwrap();
        e.draw();
        assert_eq!(e.canvas.image.width(), width);
        assert_eq!(e.canvas.image.height(), height);
    }

    // Drive actual layout and pointer dispatch through the very same physical
    // transform as the native window. A stale hit map is especially visible
    // after alternating between a portrait panel and a wide HDMI screen.
    fn press(e: &mut Engine, action: Action) {
        let vp = e.canvas.viewport;
        let hit = e
            .layout
            .hits
            .iter()
            .find(|h| h.act == action)
            .unwrap_or_else(|| panic!("{action:?} missing on {}×{}", vp.width, vp.height));
        let bounds = vp.physical(hit.area);
        assert!(bounds.w >= 8 && bounds.h >= 8, "{action:?} collapsed");
        let p = vp.point(bounds.cx() as f64 + 0.5, bounds.cy() as f64 + 0.5);
        let (x, y) = (p.0.floor() as i32, p.1.floor() as i32);
        assert_eq!(e.layout.at(x, y).map(|h| &h.act), Some(&action));
        e.pointer_down(x, y);
        e.pointer_end(Some(p));
    }

    #[test]
    fn physical_contact_at_all_five_points_after_aspect_changes() {
        let mut e = Engine::new(true).unwrap();
        for (w, h) in [
            (800, 480),
            (1024, 768),
            (1080, 1920),
            (1920, 800),
            (3440, 1440),
            (640, 384),
            (800, 480),
        ] {
            paint(&mut e, "touch", w, h);
            let view = e.canvas.viewport;
            let inset = f64::from(view.scale) * 58.;
            let (x, y) = (w as f64, h as f64);
            for target in [
                (inset, inset),
                (x - inset, inset),
                (x / 2., y / 2.),
                (inset, y - inset),
                (x - inset, y - inset),
            ] {
                let p = view.point(target.0, target.1);
                e.pointer_down(p.0.floor() as i32, p.1.floor() as i32);
                e.pointer_end(Some(p));
            }
            assert_eq!(e.model.touches.len(), 5);
            let marks = crate::settings::target_positions(view.surface());
            for ((tx, ty), &(px, py)) in marks.into_iter().zip(&e.model.touches) {
                assert!((tx as f32 - px).hypot(ty as f32 - py) < 1.01);
            }
            e.draw();
            assert!(!e.layout.hits.iter().any(|h| h.act == Do("point")));
            press(&mut e, Do("calibrate"));
            assert!(e.model.touches.is_empty());
        }
    }

    #[test]
    fn calendar_keyboard_rail_and_control_center_expand_without_stretched_input() {
        let mut e = Engine::new(true).unwrap();
        for (w, h) in [
            (800, 480),
            (480, 800),
            (600, 600),
            (640, 480),
            (1280, 720),
            (1280, 1024),
            (1920, 800),
        ] {
            paint(&mut e, "calendar", w, h);
            let view = e.canvas.viewport;
            let calendar: Vec<_> = e
                .layout
                .hits
                .iter()
                .filter(|hit| matches!(hit.act, Action::N("day", _)))
                .collect();
            assert_eq!(calendar.len(), 42);
            for day in calendar {
                let real = view.physical(day.area);
                let (x, y) = view.point(real.cx() as f64, real.cy() as f64);
                assert!(real.h > 16 && real.w > 16);
                assert_eq!(
                    e.layout.at(x.floor() as i32, y.floor() as i32).unwrap().act,
                    day.act
                );
            }
            paint(&mut e, "keyboard", w, h);
            let original = e.model.keyboard.as_ref().unwrap().value.clone();
            press(&mut e, Action::Key(crate::input::Key::Char('1')));
            assert_eq!(e.model.keyboard.as_ref().unwrap().value, original + "1");
            assert_eq!(view.keyboard().bottom(), view.desktop().bottom());
            paint(&mut e, "settings", w, h);
            press(&mut e, Action::S("tab", "privacy".to_owned()));
            assert_eq!(e.model.tab, "privacy");
            paint(&mut e, "control", w, h);
            press(&mut e, Do("abilities"));
            assert_eq!(e.model.page, Page::Abilities);
        }
    }

    #[test]
    fn aspect_picker_only_applies_the_mode_that_was_shown() {
        let mut e = Engine::new(true).unwrap();
        paint(&mut e, "settings", 1024, 768);
        press(&mut e, Do("displayAspect"));
        e.draw();
        press(&mut e, Action::S("displayAspect", "1280x720".into()));
        let q = e.model.outgoing.back().unwrap();
        assert_eq!(q["body"]["values"], json!({"displayMode":"1280x720"}));
        paint(&mut e, "settings", 480, 800);
        press(&mut e, Do("displayAspect"));
        e.draw();
        e.model.state["displayInfo"]["modes"] = json!(["480x800", "1920x1080"]);
        press(&mut e, Action::S("displayAspect", "1280x720".into()));
        assert!(!e
            .model
            .outgoing
            .iter()
            .any(|q| q["body"]["action"] == "settings"));
    }

    #[test]
    fn native_size_change_preserves_touch_targets_and_ignores_wallpaper() {
        let mut e = Engine::new(true).unwrap();
        for (w, h) in [
            (800, 480),
            (1024, 768),
            (480, 800),
            (1366, 768),
            (720, 1280),
            (320, 240),
            (1920, 1080),
            (720, 720),
            (1127, 677),
            (3440, 1440),
            (3840, 2160),
            (800, 480),
        ] {
            paint(&mut e, "welcome", w, h);
            let margin = e.canvas.viewport.point(0., 0.);
            assert!(e
                .layout
                .at(margin.0.floor() as i32, margin.1.floor() as i32)
                .is_none());
            press(&mut e, Do("offline"));
            assert!(e
                .model
                .outgoing
                .iter()
                .any(|v| v["body"]["action"] == "setup"));
            paint(&mut e, "dock", w, h);
            press(&mut e, Do("settings"));
            assert_eq!(e.model.page, Page::Settings);
            paint(&mut e, "dock", w, h);
            press(&mut e, Do("control-center"));
            assert_eq!(e.model.page, Page::Control);
        }
    }

    #[test]
    fn setup_and_settings_survive_repeated_layout_changes_without_stale_hitboxes() {
        let mut e = Engine::new(true).unwrap();
        for (w, h) in [(480, 800), (640, 480), (1280, 720), (800, 480)] {
            paint(&mut e, "welcome", w, h);
            let face = e
                .layout
                .hits
                .iter()
                .find(|h| h.act == Do("greet"))
                .unwrap()
                .area;
            let offline = e
                .layout
                .hits
                .iter()
                .find(|h| h.act == Do("offline"))
                .unwrap()
                .area;
            if w < h {
                assert!(face.bottom() <= offline.y && offline.y > H);
            } else {
                assert!(face.right() <= offline.x);
            }
            press(&mut e, Do("start"));
            assert_eq!(e.model.page, Page::Wifi);
            paint(&mut e, "settings", w, h);
            press(&mut e, Do("displayMode"));
            assert!(e.model.dialog.is_some());
            e.draw();
            press(&mut e, Action::S("displayMode", "1280x720".into()));
            assert!(e
                .model
                .outgoing
                .iter()
                .any(|v| v["body"]["values"]["displayMode"] == "1280x720"));
        }
    }
}
