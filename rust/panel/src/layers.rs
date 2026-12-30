//! Local overlays. Remote consent always has exclusive, expiring, one-shot controls.
use crate::draw::*;
use crate::input::{Editor, Key as K, Lang, Target};
use crate::model::{coord_id, Action::*, Dialog, Form, Json, Page};
use crate::view::View;
use serde_json::Value;

impl View<'_> {
    pub fn overlays(&mut self) {
        let m = self.m;
        if let Some(form) = &m.form {
            self.form_sheet(form)
        }
        if let Some(dialog) = &m.dialog {
            self.dialog_sheet(dialog)
        }
        if let Some(edit) = &m.keyboard {
            self.editor(edit)
        }
        if let Some(login) = &m.ai.login {
            self.login_screen(login)
        }
        if let Some(photo) = &m.photo {
            self.l.reset();
            self.c.begin(BLACK);
            let w = photo.value.width() as i32;
            let h = photo.value.height() as i32;
            let stage = self.c.viewport.surface();
            let scale = (stage.w as f32 / w as f32).min(stage.h as f32 / h as f32);
            let (width, height) = ((w as f32 * scale) as i32, (h as f32 * scale) as i32);
            self.c.blit(
                &photo.value,
                r((W - width) / 2, (H - height) / 2, width, height),
                1.,
            );
            self.c
                .tint(r(stage.x + 14, stage.y + 15, 252, 43), 20, BLACK, 210);
            let duration = photo.until.saturating_sub(m.now).div_ceil(1000);
            self.c.center(
                &m.fill("사진 미리 보기  ·  {0}초", &[&duration.to_string()]),
                r(stage.x + 14, stage.y + 15, 252, 43),
                17,
                true,
                WHITE,
            );
            self.btn(
                r(stage.right() - 153, stage.y + 14, 138, 50),
                "닫기",
                "x",
                "ink",
                Do("hide-photo"),
            );
        }
        if m.camera {
            let panel = self.sheet(530, 187);
            self.c.icon("camera", panel.x + 45, panel.y + 56, 66, RED);
            self.c.left(
                "카메라 켜짐",
                r(panel.x + 133, panel.y + 50, 340, 40),
                24,
                true,
                RED,
            );
            self.c.left(
                "사진 한 장을 찍고 있어요.",
                r(panel.x + 133, panel.y + 99, 340, 33),
                18,
                false,
                INK,
            );
        }
        if let Some(item) = &m.alert {
            if m.pending.is_none() && !m.camera {
                self.alert(item)
            }
        }
        if let Some(pending) = &m.pending {
            self.remote_vote(pending)
        }
        // Voice can navigate beyond Chat. Keep an explicit, reachable end-call
        // affordance there as well, without weakening exclusive approval prompts.
        if m.mic() && m.pending.is_none() && m.alert.is_none() && !m.camera && m.photo.is_none() {
            let stop = if m.keyboard.is_some() {
                Some(self.c.viewport.key_rect(r(110, 16, 48, 52)))
            } else if m.has_layer() {
                Some(r(3, 8, 46, 48))
            } else {
                match m.page {
                    Page::Book
                        if matches!(m.book.picker, Some(crate::book::Picker::Calendar(_))) =>
                    {
                        Some(r(402, self.c.viewport.desktop().y + 6, 48, 48))
                    }
                    Page::Book if m.book.draft.is_some() || m.book.picker.is_some() => {
                        Some(r(402, 6, 48, 48))
                    }
                    Page::Book => Some(r(
                        398,
                        self.c.viewport.desktop().y + if m.zoom() { 6 } else { 16 },
                        48,
                        48,
                    )),
                    Page::Control => Some(r(
                        490,
                        if self.c.viewport.upright() { -105 } else { 33 },
                        48,
                        48,
                    )),
                    Page::Abilities => Some(r(
                        self.c.viewport.desktop().x + 375,
                        self.c.viewport.desktop().y + 26,
                        48,
                        48,
                    )),
                    Page::Check => Some(r(594, self.c.viewport.surface().bottom() - 82, 48, 48)),
                    Page::Housing | Page::Preview => Some(r(689, 6, 48, 48)),
                    _ => None,
                }
            };
            if let Some(area) = stop {
                self.symbol(
                    area,
                    "마이크 끄기",
                    "microphone-slash",
                    "recording",
                    Do("voice-stop"),
                )
            }
        }
        if !m.connected {
            self.c.tint(r(130, 11, 540, 43), 20, 0x792727, 248);
            self.c.center(
                "비서 서비스와 다시 연결하고 있어요.",
                r(141, 11, 518, 43),
                16,
                true,
                WHITE,
            );
        } else if let Some(t) = &m.toast {
            if t.until > m.now && m.pending.is_none() && !m.camera {
                let width = (self.c.width(&t.text, 17, true) + 48).clamp(160, 708);
                let rows = self.c.wrap(&t.text, 17, true, width - 34);
                let b = r(
                    (800 - width) / 2,
                    10,
                    width,
                    20 + rows.len().clamp(1, 3) as i32 * 26,
                );
                self.c.shadow(b, 17);
                self.c
                    .rect(b, 17, if t.error { 0xffe7e4 } else { 0xe5efff });
                self.c
                    .outline(b, 17, if t.error { 0xeab9af } else { 0xc5dbfc }, 255);
                for (i, row) in rows.iter().take(3).enumerate() {
                    self.c.center(
                        row,
                        r(b.x + 15, 20 + i as i32 * 26, b.w - 30, 26),
                        17,
                        true,
                        if t.error { 0x952f22 } else { LINK },
                    )
                }
            }
        }
    }

    pub(crate) fn sheet(&mut self, w: i32, h: i32) -> R {
        self.l.reset();
        let card = r((800 - w) / 2, (480 - h) / 2, w, h);
        self.c
            .tint(FULL, 0, 0x172037, if self.m.solid() { 164 } else { 103 });
        self.c.shadow(card, 21);
        self.c.gradient(card, 22, WHITE, 0xf9fafc);
        self.c.outline(card, 22, WHITE, 240);
        self.c
            .tint(r(card.x + 19, card.y + 58, card.w - 38, 1), 0, 0x33476b, 25);
        card
    }
    pub(crate) fn sheet_title(&mut self, b: R, title: &str, closable: bool) {
        let available = b.w - if closable { 90 } else { 40 };
        let title_size = (14..=21)
            .rev()
            .find(|&v| self.c.width(title, v, true) <= available)
            .unwrap_or(14);
        self.c.left(
            title,
            r(b.x + 20, b.y + 9, available, 46),
            title_size,
            true,
            INK,
        );
        if closable {
            self.symbol(
                r(b.right() - 66, b.y + 10, 48, 48),
                "닫기",
                "x",
                "ghost",
                Do("back"),
            )
        }
    }
    pub(crate) fn detail(&mut self, b: R, text: &str, id: &'static str) {
        let lines = self.c.wrap(text, 18, false, b.w - 15);
        let offset = self.scroll(b, id, lines.len() as i32 * 27 + 3);
        for (i, line) in lines.iter().enumerate().skip((offset / 27) as usize) {
            let y = b.y + i as i32 * 27 - offset;
            if y >= b.bottom() {
                break;
            }
            self.c.left(line, r(b.x, y, b.w - 12, 27), 18, false, INK);
        }
        self.end_scroll();
    }
    fn remote_vote(&mut self, p: &Value) {
        let m = self.m;
        let b = self.sheet(664, 382);
        let danger = matches!(p.txt("kind"), "delete" | "restore" | "power")
            || p.txt("detail").contains("삭제");
        let accent = if danger { RED } else { 0x14725c };
        let glyph = match p.txt("kind") {
            "power" => "power",
            "delete" => "trash",
            "photo" => "camera",
            "search" => "magnifying-glass",
            "ai" => "waveform",
            _ => "shield-check",
        };
        let icon = r(b.x + 21, b.y + 15, 36, 36);
        self.c.rect(icon, 11, mix(WHITE, accent, 0.10));
        self.c.icon(glyph, icon.x + 6, icon.y + 6, 24, accent);
        let title = p.txt("title");
        let size = (15..=21)
            .rev()
            .find(|&n| self.c.width(title, n, true) <= b.w - 100)
            .unwrap_or(15);
        self.c
            .left(title, r(b.x + 70, b.y + 9, b.w - 100, 49), size, true, INK);
        let area = r(
            b.x + 20,
            b.y + 68,
            b.w - 40,
            if m.mic() { 191 } else { 218 },
        );
        self.c.rect(area, 14, 0xf0f3f7);
        self.c.outline(area, 14, 0x2b4560, 23);
        self.detail(area.inset(13), p.txt("detail"), "approval");
        if m.mic() {
            self.c.left(
                "기다리는 동안 마이크를 멈췄어요.",
                r(area.x, b.bottom() - 125, area.w, 36),
                16,
                true,
                HINT,
            )
        }
        let remaining = p.num("expires") - m.time.timestamp();
        let expired = remaining <= 0 && p.num("expires") > 0;
        let desc = if expired {
            "시간이 지났어요.".into()
        } else if p.num("expires") == 0 {
            String::new()
        } else {
            m.fill("{0}초 후 만료", &[&remaining.to_string()])
        };
        if !desc.is_empty() {
            self.c.icon("clock", b.x + 25, b.bottom() - 50, 19, HINT);
            self.c.left(
                &desc,
                r(b.x + 53, b.bottom() - 65, 288, 47),
                16,
                false,
                HINT,
            );
        }
        let id = coord_id(&p["id"]);
        let y = b.bottom() - 65;
        self.enabled(
            r(b.right() - 276, y, 124, 48),
            "취소",
            "",
            "",
            Vote(id.clone(), false),
            !m.waiting("confirm"),
        );
        self.enabled(
            r(b.right() - 144, y, 124, 48),
            "확인",
            "check",
            if danger { "danger" } else { "primary" },
            Vote(id, true),
            !expired
                && m.connected
                && !m.waiting("confirm")
                && m.now.saturating_sub(m.pending_at) >= 360,
        );
    }
    fn alert(&mut self, item: &Value) {
        let m = self.m;
        let b = self.sheet(632, 320);
        let n = m.state.list("alerts").len();
        let title = if n > 1 {
            m.fill("모모의 알림 · {0}건", &[&n.to_string()])
        } else {
            "모모의 알림".into()
        };
        self.sheet_title(b, &title, false);
        self.c.icon("bell", b.x + 22, b.y + 96, 46, BLUE);
        let mut body = item.txt("title").to_string();
        if item.txt("message") != body && !item.txt("message").is_empty() {
            body.push('\n');
            body.push_str(item.txt("message"));
        }
        if !item.txt("at").is_empty() {
            body.push_str(&m.fill("\n{0} · 한국 시간", &[&item.txt("at").replace('T', " ")]))
        }
        self.detail(r(b.x + 84, b.y + 76, b.w - 104, 155), &body, "alert");
        self.enabled(
            r(b.x + 20, b.bottom() - 66, 222, 49),
            "모모에게 요청",
            "chat-circle-text",
            "quiet",
            S("ask-alert", coord_id(&item["id"])),
            m.can_ask_about_alert(),
        );
        self.enabled(
            r(b.right() - 195, b.bottom() - 66, 175, 49),
            "알림 확인",
            "check",
            "primary",
            S("ack", coord_id(&item["id"])),
            !m.waiting("ack") && m.now.saturating_sub(m.alert_at) >= 350,
        )
    }
    fn dialog_sheet(&mut self, dialog: &Dialog) {
        match dialog {
            Dialog::Capability(id) => self.capability_sheet(id),
            Dialog::Info { title, body, copy } => {
                let b = self.sheet(710, 438);
                self.sheet_title(b, title, true);
                self.detail(r(b.x + 22, b.y + 69, b.w - 44, b.h - 147), body, "sheet");
                if copy.is_some() {
                    self.btn(
                        r(b.right() - 321, b.bottom() - 65, 178, 49),
                        "원문 주소 복사",
                        "",
                        "quiet",
                        Do("copy-source"),
                    )
                }
                self.btn(
                    r(b.right() - 135, b.bottom() - 65, 114, 49),
                    "닫기",
                    "",
                    "primary",
                    Do("back"),
                );
            }
            Dialog::Confirm {
                title,
                body,
                yes,
                danger,
                ..
            } => {
                let b = self.sheet(628, 314);
                self.sheet_title(b, title, false);
                self.detail(r(b.x + 22, b.y + 72, b.w - 44, b.h - 148), body, "sheet");
                self.btn(
                    r(b.right() - 320, b.bottom() - 66, 123, 49),
                    "취소",
                    "",
                    "",
                    Do("back"),
                );
                self.enabled(
                    r(b.right() - 188, b.bottom() - 66, 168, 49),
                    yes,
                    "",
                    if *danger { "danger" } else { "primary" },
                    Do("accept"),
                    self.m.now.saturating_sub(self.m.dialog_opened) >= 230,
                )
            }
            Dialog::Choice {
                title,
                key,
                items,
                selected,
            } => {
                let rows = items.len().div_ceil(2) as i32;
                let b = self.sheet(622, (91 + rows * 61).clamp(173, 444));
                self.sheet_title(b, title, true);
                let area = r(b.x + 18, b.y + 68, b.w - 36, b.h - 85);
                let offset = self.scroll(area, "sheet", rows * 61);
                for (i, (value, label)) in items.iter().enumerate() {
                    let item = r(
                        area.x + i as i32 % 2 * 292,
                        area.y + i as i32 / 2 * 61 - offset,
                        283,
                        53,
                    );
                    if item.clip(area).h == 0 {
                        continue;
                    }
                    self.btn(
                        item,
                        label,
                        "",
                        if value == selected { "primary" } else { "" },
                        S(key, value.clone()),
                    );
                }
                self.end_scroll();
            }
        }
    }
    fn form_sheet(&mut self, form: &Form) {
        let h = match form.fields.len() {
            1 => 288,
            2 => 345,
            _ => 433,
        };
        let b = self.sheet(670, h);
        self.sheet_title(b, &form.title, true);
        let mut y = b.y + 69;
        for (i, f) in form.fields.iter().enumerate() {
            let input = r(b.x + 20, y, b.w - 102, 49);
            self.c.rect(input, 12, 0xfafcff);
            self.c.outline(input, 12, LINE, 255);
            let content = if f.value.is_empty() {
                &f.hint
            } else {
                &f.value
            };
            let display = if f.secret && !f.value.is_empty() {
                "•".repeat(f.value.chars().count())
            } else {
                content.clone()
            };
            self.c.literal = !f.value.is_empty();
            self.c.left(
                &display,
                r(input.x + 12, y + 3, input.w - 24, 43),
                17,
                false,
                if f.value.is_empty() { HINT } else { INK },
            );
            self.c.literal = false;
            self.hit(input, &f.title, Entry(Target::Form(i)));
            self.symbol(
                r(input.right() + 7, y, 56, 49),
                &format!("{} 터치 키보드", f.title),
                "keyboard",
                "quiet",
                Entry(Target::Form(i)),
            );
            y += 60;
        }
        self.c.lines(
            &form.note,
            r(b.x + 23, y + 1, b.w - 46, b.bottom() - y - 75),
            16,
            23,
            false,
            HINT,
        );
        self.btn(
            r(b.right() - 292, b.bottom() - 65, 111, 48),
            "취소",
            "",
            "",
            Do("back"),
        );
        self.enabled(
            r(b.right() - 170, b.bottom() - 65, 150, 48),
            &form.submit,
            "check",
            "primary",
            Do("form-submit"),
            !["key", "wifi", "mcp_add"].iter().any(|q| self.m.waiting(q)),
        );
    }
    fn editor(&mut self, e: &Editor) {
        self.l.reset();
        let view = self.c.viewport;
        let surface = view.surface();
        let keys = view.keyboard();
        if !view.upright() || e.secret {
            self.c.begin(0xcdd5e3);
            self.c.gradient(surface, 0, 0xf4f6fa, 0xc5cedd);
            if view.upright() && e.secret {
                let y = (surface.y + keys.y) / 2;
                self.c.icon("lock", 381, y - 56, 38, HINT);
                self.c.center(&e.name, r(22, y - 8, 756, 51), 22, true, INK);
            }
        } else {
            self.c.tint(FULL, 0, 0x182847, 45);
        }
        if view.upright() {
            self.c.shadow(keys, 18);
            self.c.gradient(
                r(keys.x, keys.y, keys.w, surface.bottom() - keys.y),
                0,
                0xf4f6fa,
                0xc5cedd,
            );
            self.c.rect(r(keys.x, keys.y, keys.w, 1), 0, LINE);
        }
        let key_rect = |x, y, w, h| view.key_rect(r(x, y, w, h));
        self.btn(key_rect(20, 15, 87, 54), "취소", "", "", Do("back"));
        let input = if self.m.mic() {
            key_rect(165, 14, 507, 55)
        } else {
            key_rect(116, 14, 556, 55)
        };
        self.c.rect(input, 13, WHITE);
        self.c.outline(input, 13, 0x3287ff, 255);
        self.c.outline(input.inset(1), 12, 0x3287ff, 255);
        let visible = e.displayed();
        let px = 20;
        let caret = e.shown_offset(e.cursor);
        let mut preedit = if e.secret {
            "•".repeat(e.preedit.chars().count())
        } else {
            e.preedit.clone()
        };
        if !e.phonetic.letters.is_empty() {
            if e.secret {
                preedit.push_str(&"•".repeat(e.phonetic.letters.len()))
            } else {
                preedit.push_str(&e.phonetic.letters)
            }
        }
        self.c.literal = true;
        let prefix = self.c.width(&visible[..caret], px, false);
        let ime = self.c.width(&preedit, px, false);
        let clip = input.inset(11);
        let scroll = (prefix + ime - clip.w + 4).max(0);
        let x = clip.x - scroll;
        self.c.clip(clip, 0);
        let (a, b) = e.selection();
        if a < b {
            let start = self.c.width(&visible[..e.shown_offset(a)], px, false);
            let len = self
                .c
                .width(&visible[e.shown_offset(a)..e.shown_offset(b)], px, false);
            self.c.rect(r(x + start, clip.y, len, clip.h), 4, 0xb7d7ff)
        }
        if visible.is_empty() && preedit.is_empty() {
            self.c.literal = false;
            self.c.left(&e.name, clip, px, false, HINT);
        } else {
            self.c.left(
                &visible[..caret],
                r(x, clip.y, prefix + 2, clip.h),
                px,
                false,
                INK,
            );
            if !preedit.is_empty() {
                self.c.left(
                    &preedit,
                    r(x + prefix, clip.y, ime + 2, clip.h),
                    px,
                    false,
                    BLUE,
                );
                self.c
                    .rect(r(x + prefix, clip.bottom() - 1, ime, 1), 0, BLUE);
            }
            self.c.left(
                &visible[caret..],
                r(x + prefix + ime, clip.y, clip.w + 2, clip.h),
                px,
                false,
                INK,
            );
        }
        self.c
            .rect(r(x + prefix + ime, clip.y + 2, 2, clip.h - 4), 1, BLUE);
        self.c.literal = false;
        self.c.clear_clip();
        self.hit(input, "편집 위치", Do("cursor"));
        self.btn(
            key_rect(691, 15, 89, 54),
            "완료",
            "",
            "primary",
            Key(K::Done),
        );
        if e.lang == Lang::Pinyin && !e.phonetic.letters.is_empty() {
            let first = e.phonetic.page * 7;
            self.enabled(
                key_rect(20, 79, 50, 46),
                "",
                "caret-left",
                "quiet",
                Key(K::Page(-1)),
                first > 0,
            );
            for (index, (word, _)) in e.phonetic.results.iter().enumerate().skip(first).take(7) {
                self.btn(
                    key_rect(76 + (index - first) as i32 * 93, 79, 88, 46),
                    word,
                    "",
                    "key",
                    Key(K::Candidate(index)),
                )
            }
            self.enabled(
                key_rect(730, 79, 50, 46),
                "",
                "caret-right",
                "quiet",
                Key(K::Page(1)),
                first + 7 < e.phonetic.results.len(),
            );
        } else {
            self.c
                .left(&e.name, key_rect(21, 79, 228, 45), 17, true, INK);
            self.c.right(
                &format!("{} / {}", e.value.chars().count(), e.limit),
                key_rect(255, 79, 119, 45),
                15,
                false,
                HINT,
            );
            self.btn(key_rect(400, 79, 99, 46), "전체 선택", "", "", Key(K::All));
            for (i, (name, icon, d)) in [
                ("처음", "caret-double-left", -2),
                ("이전 글자", "caret-left", -1),
                ("다음 글자", "caret-right", 1),
                ("끝", "caret-double-right", 2),
            ]
            .into_iter()
            .enumerate()
            {
                self.symbol(
                    key_rect(506 + i as i32 * 69, 79, 64, 46),
                    name,
                    icon,
                    "quiet",
                    Key(K::Move(d)),
                );
            }
        }
        if matches!(e.lang, Lang::Hiragana | Lang::Katakana) {
            for (i, row) in crate::ime::KANA.into_iter().enumerate() {
                for (j, letter) in row.chars().enumerate() {
                    let ch = if e.lang == Lang::Katakana {
                        crate::ime::katakana(letter)
                    } else {
                        letter
                    };
                    let modifier = matches!(ch, '小' | '゜' | '゛');
                    let b = key_rect(20 + j as i32 * 76, 133 + i as i32 * 53, 71, 49);
                    self.btn(
                        b,
                        &ch.to_string(),
                        "",
                        if modifier { "modifier" } else { "key" },
                        Key(K::Char(ch)),
                    );
                }
            }
            let hira = e.lang == Lang::Hiragana;
            self.btn(
                key_rect(20, 402, 103, 59),
                if hira { "カタカナ" } else { "ひらがな" },
                "",
                "primary",
                Key(K::Layout(if hira {
                    Lang::Katakana
                } else {
                    Lang::Hiragana
                })),
            );
            self.btn(
                key_rect(128, 402, 83, 59),
                "ABC",
                "",
                "modifier",
                Key(K::Layout(Lang::Latin)),
            );
            self.btn(
                key_rect(216, 402, 83, 59),
                "!?#",
                "",
                "modifier",
                Key(K::Layout(Lang::Symbols)),
            );
            self.btn(
                key_rect(304, 402, 72, 59),
                "、",
                "",
                "key",
                Key(K::Char('、')),
            );
            self.btn(
                key_rect(381, 402, 212, 59),
                "띄어쓰기",
                "",
                "quiet",
                Key(K::Char(' ')),
            );
            self.btn(
                key_rect(598, 402, 72, 59),
                "。",
                "",
                "key",
                Key(K::Char('。')),
            );
            self.symbol(
                key_rect(675, 402, 105, 59),
                "지우기",
                "backspace",
                "modifier",
                Key(K::Erase),
            );
            return;
        }
        let rows = e.rows();
        for (i, row) in ["1234567890", rows[0], rows[1], rows[2]]
            .into_iter()
            .enumerate()
        {
            let n = row.chars().count() as i32;
            let last = i == 3;
            let y = 134 + i as i32 * 67;
            let leading = if last && e.lang != Lang::Symbols {
                105
            } else {
                0
            };
            let trailing = if last { 105 } else { 0 };
            if leading != 0 && e.lang == Lang::Pinyin {
                self.btn(
                    key_rect(20, y, 99, 60),
                    "，",
                    "",
                    "modifier",
                    Key(K::Char('，')),
                );
            } else if leading != 0 {
                self.symbol(
                    key_rect(20, y, 99, 60),
                    "올림",
                    "arrow-up",
                    if e.shift { "primary" } else { "modifier" },
                    Key(K::Shift),
                );
            }
            if last {
                self.symbol(
                    key_rect(681, y, 99, 60),
                    "지우기",
                    "backspace",
                    "modifier",
                    Key(K::Erase),
                )
            }
            let span = 766 - leading - trailing;
            for (col, ch) in row.chars().enumerate() {
                let a = col as i32 * span / n;
                let b = (col as i32 + 1) * span / n;
                self.btn(
                    key_rect(20 + leading + a, y, b - a - 6, 60),
                    &ch.to_string(),
                    "",
                    "key",
                    Key(K::Char(ch)),
                );
            }
        }
        let first = match self.m.locale() {
            crate::locale::Locale::Ja => (Lang::Hiragana, "あいう"),
            crate::locale::Locale::Zh => (Lang::Pinyin, "拼音"),
            _ => (Lang::Korean, "한글"),
        };
        for (i, (mode, name)) in [first, (Lang::Latin, "ABC"), (Lang::Symbols, "!?#")]
            .into_iter()
            .enumerate()
        {
            self.btn(
                key_rect(20 + i as i32 * 89, 403, 83, 58),
                name,
                "",
                if e.lang == mode {
                    "primary"
                } else {
                    "modifier"
                },
                Key(K::Layout(mode)),
            );
        }
        for (x, w, ch) in [
            (287, 66, '-'),
            (359, 66, '_'),
            (431, 206, ' '),
            (643, 65, '.'),
            (714, 66, '@'),
        ] {
            self.btn(
                key_rect(x, 403, w, 58),
                if ch == ' ' {
                    "띄어쓰기"
                } else {
                    match ch {
                        '-' => "-",
                        '_' => "_",
                        '.' => ".",
                        _ => "@",
                    }
                },
                "",
                if ch == ' ' { "quiet" } else { "key" },
                Key(K::Char(ch)),
            );
        }
    }
}
