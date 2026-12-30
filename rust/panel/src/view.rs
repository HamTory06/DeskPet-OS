//! Touch targets are rebuilt from exactly the same rectangles used to paint the frame.
use crate::art;
use crate::draw::*;
use crate::model::{dow, Action, Action::*, Hit, Json, Layout, Model, Page, Scroll};
use chrono::Datelike;
use tiny_skia::Transform;

pub struct View<'a> {
    pub c: &'a mut Canvas,
    pub m: &'a Model,
    pub l: &'a mut Layout,
}

pub fn ease(t: f32) -> f32 {
    // cubic-bezier(0.23,1,0.32,1), solved in x before evaluating y
    let x = t.clamp(0., 1.);
    let mut u = x;
    for _ in 0..4 {
        let f = 0.55 * u * u * u - 0.42 * u * u + 0.69 * u;
        u = (u - (f - x) / (1.65 * u * u - 0.84 * u + 0.69)).clamp(0., 1.);
    }
    1. - (1. - u).powi(3)
}

impl View<'_> {
    pub fn paint(&mut self) {
        self.c.set_locale(self.m.locale());
        self.l.reset();
        self.c.begin(BLACK);
        match self.m.page {
            Page::Starting => {
                art::face(self.c, &self.m.motion, false, Transform::identity());
                self.c.center(
                    if self.m.connected {
                        "모모를 깨우고 있어요…"
                    } else {
                        "기기 서비스와 연결하고 있어요."
                    },
                    r(60, 398, 680, 48),
                    19,
                    true,
                    0x77f2dd,
                );
            }
            Page::Welcome => self.welcome(),
            Page::Wifi | Page::Api => self.provision(),
            Page::Face | Page::Preview => self.home(),
            Page::Control => self.control_center(),
            Page::Abilities => self.abilities(),
            Page::Check => self.calibration(),
            Page::Settings => self.settings(),
            Page::Housing => self.housing(),
            Page::Chat => self.chat(),
            Page::Book => self.notebook(),
        }
        self.overlays();
    }

    pub fn hit(&mut self, b: R, label: &str, act: Action) {
        let area = b.clip(self.c.layout_clip());
        if area.w < 1 || area.h < 1 {
            return;
        }
        let index = self.l.hits.len();
        if self.m.focus == Some(index) {
            self.c.outline(area.inset(1), 12, 0x3185ff, 255);
            self.c.outline(area.inset(2), 11, 0x3185ff, 255);
        }
        self.l.hits.push(Hit {
            area,
            label: label.to_string(),
            act,
        })
    }
    pub fn pressed(&self, a: &Action) -> bool {
        self.m.pointer.as_ref().is_some_and(|p| {
            p.act.as_ref() == Some(a) && !p.dragged && p.hit_area.has(p.pos.0, p.pos.1)
        })
    }
    pub fn hover(&self, b: R) -> bool {
        self.m.hover.is_some_and(|(x, y)| b.has(x, y))
    }
    pub fn enabled(
        &mut self,
        b: R,
        title: &str,
        icon: &'static str,
        style: &str,
        act: Action,
        enabled: bool,
    ) {
        let down = enabled && self.pressed(&act);
        let hover = enabled && !down && self.hover(b);
        let key = matches!(style, "key" | "modifier");
        let flat = matches!(style, "warn" | "ghost" | "flat");
        let menu =
            style == "menu" || (icon == "caret-down" && !title.is_empty() && style != "primary");
        let emphatic = matches!(style, "primary" | "entry" | "danger");
        let mut bg = match style {
            "primary" | "entry" => BLUE,
            "danger" => RED,
            "recording" => 0xfbe0df,
            "ink" => 0x303342,
            "key" => WHITE,
            "modifier" => 0xbec7d8,
            "tint" => 0xe1edff,
            _ if menu => 0xffffff,
            _ => 0xfafbfd,
        };
        let mut fg = match style {
            "primary" | "entry" | "danger" | "ink" => WHITE,
            "recording" | "warn" => RED,
            "ghost" | "tint" => LINK,
            _ => INK,
        };
        if !enabled {
            fg = mix(fg, if emphatic { WHITE } else { 0xf8f9fc }, 0.44);
            bg = mix(bg, if emphatic { 0xf4f6f8 } else { 0xe4e8ee }, 0.49);
        } else if down {
            bg = mix(bg, 0x13294b, 0.15)
        } else if hover {
            bg = mix(bg, if emphatic { WHITE } else { 0x4c6d94 }, 0.07)
        }
        let strength = if down {
            1.
        } else {
            self.m
                .last_release
                .as_ref()
                .filter(|(action, _)| action == &act)
                .map(|(_, at)| 1. - ease(self.m.now.saturating_sub(*at) as f32 / 100.))
                .unwrap_or(0.)
        };
        let inset = if self.m.reduce() || key {
            0
        } else {
            (strength * 1.1).round() as i32
        };
        let visual = if key || style == "entry" {
            b.inset(1 + inset)
        } else {
            r(b.x + 2, b.y + 4, b.w - 4, b.h - 8).inset(inset)
        };
        let radius = match style {
            "entry" => 14,
            "key" | "modifier" => 9,
            "primary" | "danger" => 11,
            _ => 10,
        };
        if !flat {
            if style == "entry" && enabled {
                self.c.tint(visual.inset(-2).shift(0, 3), 16, 0x046dd3, 11);
                self.c.tint(visual.shift(0, 4), 14, 0x1454be, 24)
            }
            self.c.tint(
                visual.shift(0, 1),
                radius,
                0x142644,
                if key {
                    68
                } else if emphatic {
                    45
                } else {
                    23
                },
            );
            if emphatic {
                self.c
                    .gradient(visual, radius, mix(bg, WHITE, 0.09), mix(bg, BLACK, 0.04));
                self.c.outline(visual, radius, 0x07235a, 34);
                self.c.outline(visual.inset(1), radius - 1, WHITE, 32);
            } else if key {
                self.c.rect(visual, radius, bg);
                self.c.outline(visual, radius, 0x1b365a, 15);
            } else {
                self.c.gradient(visual, radius, mix(bg, WHITE, 0.16), bg);
                self.c.outline(visual, radius, 0x213d67, 46);
            }
        } else if down || hover {
            self.c.tint(visual, radius, fg, if down { 37 } else { 16 })
        }
        let y = if down && !self.m.reduce() { 1 } else { 0 };
        let nominal = match style {
            "entry" if b.h >= 62 => 28,
            "menu" | "ghost" if b.h >= 58 => 24,
            "entry" => 19,
            "key" => 21,
            "primary" | "danger" => 17,
            "compact" => 15,
            _ => 16,
        };
        let icon_color = if enabled && style == "quiet" {
            LINK
        } else {
            fg
        };
        let font_bold = style != "key" && !menu;
        if menu || style == "entry" {
            let available = b.w - 54;
            let sz = (13..=nominal)
                .rev()
                .find(|&px| self.c.width(title, px, font_bold) <= available)
                .unwrap_or(13);
            self.c.left(
                title,
                r(b.x + 15, b.y + y, available, b.h),
                sz,
                font_bold,
                fg,
            );
            if menu {
                let box_ = r(b.right() - 31, b.cy() - 10 + y, 20, 20);
                self.c.rect(box_, 6, if enabled { 0xe9edf2 } else { GRAY });
                self.c.icon(
                    "caret-down",
                    box_.x + 3,
                    box_.y + 3,
                    14,
                    if enabled { INK } else { HINT },
                )
            } else {
                self.c
                    .icon("arrow-right", b.right() - 43, b.cy() - 12 + y, 24, WHITE)
            }
        } else {
            let size = if icon.is_empty() {
                0
            } else if title.is_empty() {
                21
            } else {
                20
            };
            let gap = if size == 0 || title.is_empty() { 0 } else { 7 };
            let available = (b.w - size - gap - 14).max(0);
            let sz = (13..=nominal)
                .rev()
                .find(|&px| self.c.width(title, px, font_bold) <= available)
                .unwrap_or(13);
            let text = self.c.fit(title, sz, font_bold, available);
            let width = self.c.width(&text, sz, font_bold).min(available);
            let x = b.cx() - (size + gap + width) / 2;
            if size > 0 {
                self.c
                    .icon(icon, x, b.cy() - size / 2 + y, size, icon_color)
            }
            self.c.left(
                &text,
                r(x + size + gap, b.y + y, width + 1, b.h),
                sz,
                font_bold,
                fg,
            );
        }
        if enabled {
            self.hit(b, if title.is_empty() { icon } else { title }, act)
        }
    }

    pub fn btn(&mut self, b: R, title: &str, icon: &'static str, style: &str, act: Action) {
        self.enabled(b, title, icon, style, act, true);
    }
    pub fn symbol(&mut self, b: R, label: &str, icon: &'static str, style: &str, act: Action) {
        let count = self.l.hits.len();
        self.btn(b, "", icon, style, act);
        if self.l.hits.len() > count {
            self.l.hits.last_mut().unwrap().label = label.into()
        }
    }
    pub fn group(&mut self, b: R) {
        self.c.tint(b.shift(0, 1), 14, 0x1a314c, 12);
        self.c.rect(b, 14, WHITE);
        self.c.outline(b, 14, 0x2b4267, 32);
    }
    pub fn scroll(&mut self, b: R, name: &'static str, total: i32) -> i32 {
        let maximum = (total - b.h).max(0);
        let offset = self.m.viewport_offset(name, maximum, b.h);
        self.l.scrolls.push(Scroll {
            area: b,
            name,
            maximum,
            offset,
        });
        self.c.clip(b, 0);
        offset
    }
    pub fn end_scroll(&mut self) {
        self.c.clear_clip();
        if let Some(s) = self.l.scrolls.last() {
            if s.maximum > 0 {
                let b = s.area;
                let h = ((b.h as i64 * b.h as i64 / (s.maximum + b.h) as i64) as i32).max(27);
                let top = ((b.h - h) as i64 * s.offset as i64 / s.maximum as i64) as i32;
                self.c
                    .tint(r(b.right() - 7, b.y + top, 6, h), 3, 0x33425c, 95)
            }
        }
    }
    pub fn window(&mut self, title: &str, rail: bool) -> R {
        let m = self.m;
        let zoom = m.zoom();
        let vp = self.c.viewport;
        let stage = vp.desktop();
        let frame = if zoom { stage } else { stage.inset(10) };
        let bottom_tabs = rail && !zoom && vp.upright();
        if !zoom || stage != vp.surface() {
            art::wallpaper(self.c, m.solid());
        } else {
            self.c.begin(BG);
        }
        if !zoom {
            self.c.shadow(frame, 20);
            self.c.clip(frame, 20);
        }
        self.c.rect(frame, 0, BG);
        self.c
            .gradient(r(frame.x, frame.y, frame.w, 60), 0, 0xffffff, 0xf8f9fb);
        self.c
            .tint(r(frame.x, frame.y + 59, frame.w, 1), 0, 0x52617f, 37);
        if bottom_tabs {
            let nav = r(frame.x, frame.bottom() - 126, frame.w, 126);
            self.c.gradient(nav, 0, 0xf0f3fa, 0xe8edf6);
            self.c.tint(r(nav.x, nav.y, nav.w, 1), 0, 0x52617f, 37);
        } else if rail && !zoom {
            let left = r(frame.x, frame.y + 60, 184, frame.h - 60);
            self.c.gradient(left, 0, 0xedf0f7, 0xe8eaf1);
            self.c
                .tint(r(left.right() - 1, left.y, 1, left.h), 0, 0x50647c, 27)
        }
        self.c.clear_clip();
        if !zoom {
            self.c.outline(frame, 20, 0x152038, 27)
        }
        for (i, (name, key, ink)) in [
            ("닫기", "close", 0xff605b),
            ("최소화", "minimise", 0xffbe3c),
            ("확대 및 복원", "expand", 0x34c759),
        ]
        .into_iter()
        .enumerate()
        {
            let x = frame.x + 44 + i as i32 * 50;
            let y = frame.y + 30;
            self.traffic(x, y, name, key, ink, i);
        }
        self.c
            .left(title, r(frame.x + 182, frame.y, 233, 59), 22, true, INK);
        let side = if rail && !zoom && !bottom_tabs {
            184
        } else {
            0
        };
        r(
            frame.x + side,
            frame.y + 60,
            frame.w - side,
            frame.h - 60 - if bottom_tabs { 126 } else { 0 },
        )
    }
    pub fn traffic(
        &mut self,
        x: i32,
        y: i32,
        name: &str,
        key: &'static str,
        ink: Ink,
        index: usize,
    ) {
        let b = r(x - 22, y - 23, 44, 46);
        let down = self.pressed(&Do(key));
        let color = if down { mix(ink, BLACK, 0.24) } else { ink };
        self.c
            .circle(x as f32, y as f32, 10.4, mix(color, BLACK, 0.12), 255);
        self.c.circle(x as f32, y as f32, 10., color, 255);
        let fg = if self.hover(b) || down {
            0x171922
        } else {
            mix(ink, INK, 0.65)
        };
        match index {
            0 => {
                self.c.line(x - 3, y - 3, x + 3, y + 3, 1.65, fg);
                self.c.line(x - 3, y + 3, x + 3, y - 3, 1.65, fg)
            }
            1 => self.c.line(x - 4, y, x + 4, y, 1.65, fg),
            _ => {
                for step in [-1, 1] {
                    self.c
                        .line(x + step * 4, y + step * 4, x + step, y + step * 4, 1.6, fg);
                    self.c
                        .line(x + step * 4, y + step * 4, x + step * 4, y + step, 1.6, fg);
                }
            }
        }
        self.hit(b, name, Do(key));
    }
    pub fn rail(
        &mut self,
        rows: &[(&'static str, &'static str, &'static str, Ink)],
        current: &str,
        action: &'static str,
    ) {
        if self.m.zoom() {
            return;
        }
        let stage = self.c.viewport.desktop();
        let tabs = self.c.viewport.upright();
        let n = rows.len() as i32;
        let extra = ((stage.h - H) / n.max(1)).clamp(0, 8);
        let h = if n >= 8 { 46 } else { 50 } + extra;
        let gap = if n >= 8 { 2 } else { 5 };
        for (i, &(id, title, icon, ink)) in rows.iter().enumerate() {
            let b = if tabs {
                let columns = 4;
                let row = i as i32 / columns;
                let col = i as i32 % columns;
                let row_len = (n - row * columns).min(columns);
                let span = (stage.w - 44) / columns;
                r(
                    stage.cx() - (span * row_len) / 2 + col * span,
                    stage.bottom() - 128 + row * 56,
                    span - 3,
                    54,
                )
            } else {
                r(stage.x + 20, stage.y + 77 + i as i32 * (h + gap), 164, h)
            };
            let act = S(action, id.into());
            let active = id == current;
            if active {
                self.c.gradient(
                    r(b.x + 1, b.y + 2, b.w - 2, b.h - 4),
                    10,
                    0x1475e6,
                    0x0a64ce,
                );
            } else if self.pressed(&act) || self.hover(b) {
                self.c.tint(
                    b.inset(1),
                    12,
                    0x314975,
                    if self.pressed(&act) { 38 } else { 20 },
                );
            }
            let icon_box = r(b.x + 11, b.cy() - 14, 29, 29);
            if active {
                self.c.tint(icon_box, 8, WHITE, 36);
            } else {
                self.c.gradient(icon_box, 8, mix(ink, WHITE, 0.15), ink);
            }
            self.c.outline(icon_box, 8, WHITE, 80);
            self.c.icon(icon, icon_box.x + 4, icon_box.y + 4, 21, WHITE);
            let sz = (12..=17)
                .rev()
                .find(|&size| self.c.width(title, size, true) <= b.w - 54)
                .unwrap_or(12);
            self.c.left(
                title,
                r(b.x + 48, b.y, b.w - 54, b.h),
                sz,
                true,
                if active { WHITE } else { INK },
            );
            self.hit(b, title, act);
        }
    }
    fn portrait_welcome(&mut self, stage: R) {
        let m = self.m;
        let solid = m.solid();
        let card_h = (stage.h * 43 / 100).clamp(395, 530);
        let bottom = stage.bottom() - 44;
        let card = r(48, bottom - card_h, 704, card_h);
        let header = stage.y + 38;
        if let Some((_, cached)) = self
            .c
            .welcome_base
            .as_ref()
            .filter(|(flat, _)| *flat == solid)
        {
            self.c.image.data_mut().copy_from_slice(cached.data());
        } else {
            art::wallpaper(self.c, solid);
            if !solid {
                self.c.radial(
                    &rounded(-40., stage.y as f32 - 60., 880., stage.h as f32 + 120., 0.),
                    400.,
                    (header + card.y) as f32 * 0.5,
                    430.,
                    &[(0., 0xe5f8ff, 115), (1., 0xe2ebff, 0)],
                    Transform::identity(),
                );
            }
            self.frost(card, 36);
            self.c.welcome_base = Some((solid, self.c.image.clone()));
        }
        self.c.tint(r(48, header + 6, 54, 54), 16, WHITE, 235);
        self.c.icon("robot", 57, header + 15, 36, 0x294886);
        self.c
            .left("DeskPet OS 1.0", r(120, header, 350, 66), 28, true, WHITE);
        self.btn(
            r(512, header, 240, 66),
            m.locale().name(),
            "caret-down",
            "menu",
            Do("language"),
        );
        let pet = r(121, header + 81, 558, card.y - header - 97);
        art::enclosure(self.c, pet, &m.motion, m.reduce(), false);
        self.hit(pet, "모모", Do("greet"));
        let title = m.tr("안녕, 저는 모모예요.");
        let font = (27..=44)
            .rev()
            .find(|&v| self.c.width(title, v, true) <= 628)
            .unwrap_or(26);
        let at = |pct: i32| card.y + card.h * pct / 100;
        self.c
            .center(title, r(84, at(5), 632, card.h * 15 / 100), font, true, INK);
        let intro = [
            m.tr("일정과 할 일을 챙겨 드릴게요."),
            m.tr("수첩과 알림은 오프라인에서도 쓸 수 있어요."),
        ];
        let fs = (18..=26)
            .rev()
            .find(|&v| intro.iter().all(|s| self.c.width(s, v, false) < 640))
            .unwrap_or(17);
        for (i, text) in intro.iter().enumerate() {
            self.c.center(
                text,
                r(74, at(21 + 8 * i as i32), 652, card.h * 8 / 100),
                fs,
                false,
                HINT,
            );
        }
        self.btn(
            r(94, at(43), 612, card.h * 17 / 100),
            "설정 시작",
            "arrow-right",
            "entry",
            Do("start"),
        );
        self.enabled(
            r(94, at(63), 612, card.h * 15 / 100),
            "오프라인으로 시작",
            "",
            "ghost",
            Do("offline"),
            !m.waiting("setup"),
        );
        self.c.tint(r(91, at(82), 618, 1), 0, 0x596784, 40);
        let zone = m
            .tr("한국어   ·   서울 시간")
            .rsplit('·')
            .next()
            .unwrap_or("KST")
            .trim();
        let w = self.c.width(zone, 21, false);
        self.c
            .icon("clock", 400 - w / 2 - 19, at(90) - 12, 24, HINT);
        self.c.left(
            zone,
            r(400 - w / 2 + 13, at(90) - 23, w + 5, 46),
            21,
            false,
            HINT,
        );
    }

    fn welcome(&mut self) {
        if let Some(stage) = self.c.viewport.portrait() {
            self.portrait_welcome(stage);
            return;
        }
        let m = self.m;
        let solid = m.solid();
        let card = r(340, 46, 414, 388);
        if let Some((_, base)) = self
            .c
            .welcome_base
            .as_ref()
            .filter(|(old, _)| *old == solid)
        {
            self.c.image.data_mut().copy_from_slice(base.data());
        } else {
            art::wallpaper(self.c, solid);
            if !solid {
                let light = rounded(-120., -42., 585., 602., 0.);
                self.c.radial(
                    &light,
                    174.,
                    256.,
                    261.,
                    &[(0., 0xb4ecf8, 122), (0.64, 0xe3e4ff, 69), (1., 0xfffaff, 0)],
                    Transform::identity(),
                );
            }
            self.frost(card, 30);
            self.c
                .tint(r(card.x + 33, 371, card.w - 66, 1), 0, 0x536580, 33);
            self.c.welcome_base = Some((solid, self.c.image.clone()))
        }
        let brand = r(37, 38, 37, 37);
        self.c.tint(brand, 11, WHITE, if solid { 255 } else { 235 });
        self.c.outline(brand, 11, WHITE, 245);
        self.c.icon("robot", 43, 44, 25, 0x294886);
        self.c
            .left("DeskPet OS 1.0", r(87, 35, 239, 43), 19, true, WHITE);

        let pet = r(14, 88, 322, 329);
        art::enclosure(self.c, pet, &m.motion, m.reduce(), false);
        self.hit(pet, "모모", Do("greet"));

        self.btn(
            r(553, 61, 171, 46),
            m.locale().name(),
            "caret-down",
            "menu",
            Do("language"),
        );
        let greeting = m.tr("안녕, 저는 모모예요.");
        let size = (24..=34)
            .rev()
            .find(|&px| self.c.width(greeting, px, true) <= 348)
            .unwrap_or(24);
        self.c
            .left(greeting, r(373, 120, 354, 50), size, true, 0x152033);
        let intro = format!(
            "{}\n{}",
            m.tr("일정과 할 일을 챙겨 드릴게요."),
            m.tr("수첩과 알림은 오프라인에서도 쓸 수 있어요.")
        );
        let sz = (14..=17)
            .rev()
            .find(|&px| self.c.wrap(&intro, px, false, 347).len() <= 3)
            .unwrap_or(14);
        self.c
            .lines(&intro, r(375, 176, 347, 69), sz, 23, false, 0x455269);
        self.btn(
            r(373, 251, 348, 53),
            "설정 시작",
            "arrow-right",
            "entry",
            Do("start"),
        );
        self.enabled(
            r(373, 311, 348, 49),
            "오프라인으로 시작",
            "",
            "ghost",
            Do("offline"),
            !m.waiting("setup"),
        );
        let zone = m
            .tr("한국어   ·   서울 시간")
            .rsplit('·')
            .next()
            .unwrap_or("KST")
            .trim();
        let text = self.c.width(zone, 15, false);
        self.c
            .icon("clock", card.cx() - text / 2 - 14, 392, 19, HINT);
        self.c.left(
            zone,
            r(card.cx() - text / 2 + 11, 383, text + 4, 36),
            15,
            false,
            HINT,
        );
    }

    fn home(&mut self) {
        let m = self.m;
        let dock = m.dock() && m.page == Page::Face;
        let stage = self.c.viewport.desktop();
        art::face(
            self.c,
            &m.motion,
            m.reduce(),
            Transform::from_translate(0., if dock { -18. } else { 0. }),
        );
        self.hit(stage, "모모 얼굴", Do("face"));
        if m.page == Page::Preview {
            let title = m.fill("{0} 미리 보기", &[m.tr(art::MOODS[m.preview].1)]);
            self.btn(
                r(275, stage.bottom() - 69, 250, 52),
                &title,
                "x",
                "quiet",
                Do("end-preview"),
            );
            return;
        }
        let mic = m.mic();
        let busy = m.busy();
        if dock || mic || busy {
            let online = m.state.yes("online");
            let caption = if mic {
                if m.held || m.audio.yes("paused") {
                    "마이크 일시 정지".to_owned()
                } else if m.audio.yes("capturing") {
                    "마이크 켜짐".into()
                } else {
                    "음성 연결 중".into()
                }
            } else {
                let d = m.time;
                m.fill(
                    "{0}월 {1}일 ({2})  {3}{4}",
                    &[
                        &d.month().to_string(),
                        &d.day().to_string(),
                        m.tr(dow(d.weekday().num_days_from_monday())),
                        &d.format("%H:%M").to_string(),
                        if m.embedded_chat() {
                            if online {
                                m.tr("  ·  내장 AI")
                            } else {
                                m.tr("  ·  내장 AI  ·  인터넷 없음")
                            }
                        } else if online {
                            ""
                        } else {
                            m.tr("  ·  오프라인")
                        },
                    ],
                )
            };
            let status = if mic { 0xffaf9d } else { 0xf8faff };
            self.c.icon(
                if mic {
                    "microphone"
                } else if online {
                    "wifi-high"
                } else {
                    "wifi-slash"
                },
                stage.x + 30,
                stage.y + 20,
                23,
                status,
            );
            self.c.left(
                &caption,
                r(stage.x + 61, stage.y + 10, stage.w - 168, 44),
                16,
                true,
                status,
            );
        }
        if dock {
            self.control_button()
        }
        if (busy || mic) && !dock {
            let count = if busy && mic { 3 } else { 2 };
            let x = (800 - (count * 165 + (count - 1) * 10)) / 2;
            self.btn(
                r(x, stage.bottom() - 69, 165, 54),
                "대화 보기",
                "chat-circle-text",
                "",
                Do("chat"),
            );
            if busy {
                self.btn(
                    r(x + 175, stage.bottom() - 69, 165, 54),
                    "답변 중지",
                    "stop",
                    "",
                    Do("stop"),
                )
            }
            if mic {
                self.btn(
                    r(x + 175 * (count - 1), stage.bottom() - 69, 165, 54),
                    "마이크 끄기",
                    "microphone-slash",
                    "recording",
                    Do("voice-stop"),
                )
            }
            if !m.partial.is_empty() {
                self.c.center(
                    &m.partial,
                    r(24, stage.bottom() - 119, 752, 37),
                    18,
                    true,
                    WHITE,
                )
            }
        } else if dock
            || m.dock_closed
                .is_some_and(|at| m.now.saturating_sub(at) < 150 && !m.reduce())
        {
            self.dock(dock);
        }
    }
    fn dock(&mut self, visible: bool) {
        let m = self.m;
        let lift = if m.reduce() {
            1.
        } else if visible {
            ease(m.now.saturating_sub(m.dock_at) as f32 / 200.)
        } else {
            1. - ease(m.now.saturating_sub(m.dock_closed.unwrap_or(0)) as f32 / 150.)
        };
        let stage = self.c.viewport.desktop();
        let y = stage.bottom() - if self.c.viewport.upright() { 141 } else { 119 }
            + ((1. - lift) * 12.).round() as i32;
        let tray = r(126, y, 548, 106);
        self.c.gradient(
            tray,
            31,
            if m.solid() { 0x373b44 } else { 0x252a36 },
            0x161a22,
        );
        if !m.solid() {
            self.c.clip(tray, 31);
            for (x, ink) in [
                (195., 0x45b1fb),
                (295., 0x46fc89),
                (395., 0xf5a632),
                (505., 0x9a72ff),
                (605., 0xcdd4eb),
            ] {
                let glow = tiny_skia::PathBuilder::from_circle(x, (y + 48) as f32, 79.).unwrap();
                self.c.radial(
                    &glow,
                    x,
                    (y + 48) as f32,
                    79.,
                    &[(0., ink, 87), (0.7, ink, 20), (1., ink, 0)],
                    Transform::identity(),
                );
            }
            self.c.clear_clip()
        }
        self.c.outline(tray, 31, WHITE, 99);
        self.c.outline(tray.inset(1), 30, WHITE, 41);
        self.c.tint(r(449, y + 17, 1, 67), 0, WHITE, 52);
        for (i, (label, id, page)) in [
            ("음성 대화", "voice", None),
            ("글로 대화", "chat", Some(0)),
            ("수첩", "book", Some(1)),
            ("잠자기", "sleep", None),
            ("설정", "settings", Some(2)),
        ]
        .into_iter()
        .enumerate()
        {
            let x = 195 + 100 * i as i32 + if i >= 3 { 10 } else { 0 };
            let b = r(x - 49, y + 7, 98, 94);
            let down = self.pressed(&Do(id));
            let dy = if down {
                1
            } else if self.hover(b) && !m.reduce() {
                -2
            } else {
                0
            };
            art::tile(self.c, i, x, y + 38 + dy);
            if down {
                self.c.tint(r(x - 27, y + 12, 54, 54), 15, BLACK, 47)
            }
            let size = (12..=15)
                .rev()
                .find(|&size| self.c.width(label, size, true) <= 96)
                .unwrap_or(12);
            self.c
                .center(label, r(x - 48, y + 69, 96, 24), size, true, WHITE);
            if i == 0 && m.active_ai() != "openai" {
                self.c.tint(r(x - 27, y + 11, 54, 54), 15, BLACK, 112);
                self.c
                    .circle((x + 22) as f32, (y + 58) as f32, 11., 0x3b4050, 255);
                self.c.icon("lock", x + 14, y + 50, 16, WHITE);
                continue;
            }
            if page.is_some_and(|p| m.minimised[p]) {
                self.c.circle(x as f32, (y + 97) as f32, 2.2, 0xb7e7ff, 255)
            }
            if visible {
                self.hit(b, label, Do(id))
            }
        }
        if lift < 1. {
            self.c.tint(tray, 32, BLACK, ((1. - lift) * 255.) as u8)
        }
    }
}
