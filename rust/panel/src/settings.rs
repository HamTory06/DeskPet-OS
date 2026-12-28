//! First start and system preferences share device-backed controls.
use crate::art::{self, MOODS};
use crate::draw::*;
use crate::model::{Action, Action::*, Json, Page};
use crate::view::View;

pub const SECTIONS: [(&str, &str, &str, Ink); 7] = [
    ("voice", "AI 연결", "waveform", 0x7855dd),
    ("privacy", "개인정보", "shield-check", 0x0c9e67),
    ("wifi", "Wi-Fi", "wifi-high", 0x0080ef),
    ("display", "화면과 소리", "speaker-high", 0xf13c57),
    ("search", "검색 도구", "magnifying-glass", 0x1682eb),
    ("health", "기기 상태", "cpu", 0x6a778e),
    ("system", "관리와 전원", "power", 0xee3f45),
];
pub const MARKS: [(i32, i32); 5] = [(58, 58), (742, 58), (400, 240), (58, 422), (742, 422)];
pub fn target_positions(area: R) -> [(i32, i32); 5] {
    MARKS.map(|(x, y)| {
        (
            if x < W / 2 {
                area.x + x
            } else if x > W / 2 {
                area.right() - (W - x)
            } else {
                area.cx()
            },
            if y < H / 2 {
                area.y + y
            } else if y > H / 2 {
                area.bottom() - (H - y)
            } else {
                area.cy()
            },
        )
    })
}
pub const PROVIDERS: [(&str, &str); 4] = [
    ("auto", "자동"),
    ("tavily", "Tavily"),
    ("exa", "Exa"),
    ("firecrawl", "Firecrawl"),
];
pub fn provider(key: &str) -> &str {
    PROVIDERS
        .iter()
        .find(|item| item.0 == key)
        .map(|p| p.1)
        .unwrap_or(key)
}
impl View<'_> {
    pub fn provision(&mut self) {
        let m = self.m;
        art::wallpaper(self.c, m.solid());
        let panel = r(22, 20, 756, 440);
        self.c.shadow(panel, 25);
        self.c
            .tint(panel, 25, 0xf4f3f6, if m.solid() { 255 } else { 245 });
        self.c.outline(panel, 25, WHITE, 234);
        let wifi = m.page == Page::Wifi;
        let title = if wifi { "Wi-Fi 연결" } else { "AI 연결" };
        self.symbol(r(34, 30, 52, 50), "뒤로", "caret-left", "ghost", Do("back"));
        self.c.left(title, r(92, 30, 210, 50), 23, true, INK);
        if !wifi
            && m.config().yes("embeddedAssistant")
            && !m.ai.edited
            && m.ai.profile.txt("provider") != "openbot"
            && m.config().list("profiles").iter().any(|p| {
                p.txt("provider") == "openbot"
                    && p.txt("base_url") == crate::connection::openbot::LOCAL
            })
        {
            self.enabled(
                r(267, 31, 164, 48),
                "내장 AI",
                "cpu",
                "quiet",
                Do("ai-embedded"),
                !m.connection_busy(),
            );
        }
        self.btn(
            r(448, 31, 147, 48),
            m.locale().name(),
            "caret-down",
            "menu",
            Do("language"),
        );
        if wifi {
            self.btn(
                r(635, 30, 125, 50),
                "다음",
                "arrow-right",
                "primary",
                Do("next"),
            );
        } else {
            self.enabled(
                r(610, 30, 150, 50),
                "시작하기",
                "check",
                "primary",
                Do("offline"),
                !m.waiting("setup") && !m.connection_busy(),
            );
        }
        self.c.tint(r(22, 88, 756, 1), 0, 0x8390a3, 50);
        if wifi {
            self.c.icon("wifi-high", 50, 120, 48, BLUE);
            self.c.left("1 / 2", r(51, 179, 190, 30), 17, true, BLUE);
            let left = if !m.state.txt("wifi").is_empty() {
                m.state.txt("wifi")
            } else if m.state.yes("online") {
                "네트워크 연결됨"
            } else {
                "오프라인"
            };
            self.c.left(left, r(50, 216, 247, 38), 21, true, INK);
            let help = if m.simulator {
                "PC에서는 연결 절차만 연습해요. 실제 네트워크는 바뀌지 않아요."
            } else {
                "이미 연결했거나 나중에 설정하려면 다음을 누르세요."
            };
            self.c
                .lines(help, r(51, 267, 232, 150), 16, 25, false, HINT);
            self.c.tint(r(306, 111, 1, 318), 0, 0x8390a3, 55);
            let region = r(318, 106, 445, 333);
            let scroll = self.scroll(region, "wifi", 124 + m.networks.len() as i32 * 57);
            self.networks(r(329, 113 - scroll, 417, 321));
            self.end_scroll();
        } else {
            self.ai_screen(r(32, 89, 736, 363));
        }
    }
    fn networks(&mut self, b: R) {
        let m = self.m;
        self.enabled(
            r(b.x, b.y, 149, 49),
            "주변 검색",
            "arrows-clockwise",
            "",
            Do("scan"),
            !m.waiting("wifi_scan"),
        );
        self.btn(
            r(b.x + 160, b.y, 146, 49),
            "직접 입력",
            "plus",
            "quiet",
            Do("manual-wifi"),
        );
        let hint = if m.waiting("wifi_scan") {
            "네트워크를 찾고 있어요…"
        } else if !m.wifi_info.is_empty() {
            &m.wifi_info
        } else {
            "목록에 없는 네트워크는 이름을 직접 입력하세요."
        };
        self.c
            .left(hint, r(b.x + 1, b.y + 56, b.w - 4, 30), 16, false, HINT);
        for (i, net) in m.networks.iter().take(40).enumerate() {
            let area = r(b.x, b.y + 93 + i as i32 * 57, b.w, 50);
            if area.clip(self.c.current_clip()).h == 0 {
                continue;
            }
            let id = net.txt("ssid");
            let ico = match net.num("signal") {
                67.. => "wifi-high",
                34.. => "wifi-medium",
                _ => "wifi-low",
            };
            let act = S("network", id.into());
            self.c
                .rect(area, 13, if self.pressed(&act) { LINE } else { GRAY });
            self.c.icon(ico, area.x + 13, area.y + 13, 24, BLUE);
            self.c
                .left(id, r(area.x + 47, area.y, area.w - 121, 50), 17, true, INK);
            if net.yes("secure") {
                self.c
                    .icon("lock", area.right() - 62, area.y + 14, 21, HINT)
            }
            self.c
                .icon("caret-right", area.right() - 32, area.y + 14, 21, HINT);
            self.hit(area, id, act);
        }
    }
    pub fn settings(&mut self) {
        let m = self.m;
        let body = self.window("설정", true);
        let section = SECTIONS
            .iter()
            .find(|v| v.0 == m.tab)
            .map(|v| v.1)
            .unwrap_or("설정");
        let x = self.c.viewport.desktop().x
            + (if m.zoom() { 0 } else { 10 })
            + 182
            + self.c.width("설정", 22, true)
            + 13;
        self.c.icon("caret-right", x, body.y - 39, 17, HINT);
        self.c
            .left(section, r(x + 24, body.y - 57, 230, 53), 17, false, HINT);
        if m.mic() {
            self.symbol(
                r(body.right() - 227, body.y - 54, 47, 48),
                "마이크 끄기",
                "microphone-slash",
                "recording",
                Do("voice-stop"),
            )
        }

        self.btn(
            r(body.right() - 168, body.y - 54, 153, 48),
            m.locale().name(),
            "caret-down",
            "menu",
            Do("language"),
        );
        self.rail(&SECTIONS, m.tab, "tab");
        if m.tab == "voice" {
            self.ai_screen(body);
            return;
        }
        let height = match m.tab {
            "display" => {
                if m.simulator {
                    898
                } else {
                    835
                }
            }
            "search" => 400 + 84 * m.config().list("servers").len() as i32,
            "health" => {
                if m.state.txt("warning").is_empty() {
                    686
                } else {
                    775
                }
            }
            "wifi" => 308 + 57 * m.networks.len() as i32,
            _ => 385,
        };
        let offset = self.scroll(body, "settings", height);
        let frame = r(
            body.x + 15,
            body.y + 12 - offset,
            body.w - if height > body.h { 34 } else { 27 },
            height,
        );
        match m.tab {
            "privacy" => self.privacy(frame),
            "wifi" => self.wifi(frame),
            "display" => self.display(frame),
            "search" => self.search_settings(frame),
            "health" => self.health(frame),
            "system" => self.power(frame),
            _ => self.privacy(frame),
        }
        self.end_scroll();
    }
    fn sep(&mut self, g: R, y: i32) {
        self.c.rect(r(g.x + 15, g.y + y, g.w - 28, 1), 0, LINE)
    }
    fn caption(&mut self, g: R, y: i32, title: &str, note: &str, aside: i32) {
        let b = r(g.x + 15, g.y + y, g.w - 32 - aside, 62);
        if note.is_empty() {
            self.c.left(title, b, 17, true, INK);
        } else {
            self.c.left(title, r(b.x, b.y + 2, b.w, 28), 17, true, INK);
            self.c
                .left(note, r(b.x, b.y + 32, b.w, 26), 15, false, HINT);
        }
    }
    fn control(
        &mut self,
        g: R,
        y: i32,
        title: &str,
        note: &str,
        (text, icon): (&str, &'static str),
        act: Action,
    ) {
        self.caption(g, y, title, note, 151);
        self.btn(
            r(g.right() - 151, g.y + y + 7, 139, 48),
            text,
            icon,
            "",
            act,
        )
    }
    pub(crate) fn switch(&mut self, g: R, y: i32, title: &str, note: &str, key: &'static str) {
        self.caption(g, y, title, note, 71);
        let b = r(g.right() - 74, g.y + y + 7, 62, 48);
        let act = S("toggle", key.into());
        let on = if key == "simulatedOffline" {
            self.m.state.yes(key)
        } else {
            self.m.config().yes(key)
        };
        let mut base = if on { GREEN } else { 0xc7cad2 };
        let pressed = self.pressed(&act);
        if pressed {
            base = mix(base, BLACK, 0.16)
        } else if self.hover(b) {
            base = mix(base, BLACK, 0.05)
        }
        let track = b.inset(6);
        let track = r(track.x, b.cy() - 15, 50, 30);
        self.c.rect(track, 15, base);
        self.c.outline(track, 15, BLACK, 18);
        let extra = if pressed && !self.m.reduce() { 4 } else { 0 };
        let knob = r(
            b.x + if on { 28 - extra } else { 8 },
            b.y + 11,
            26 + extra,
            26,
        );
        self.c.tint(knob.shift(0, 1), 13, 0x161d29, 46);
        self.c.rect(knob, 13, WHITE);
        self.hit(b, title, act);
    }
    fn slider(&mut self, g: R, title: &str, key: &'static str, low: i32) {
        let value = self.m.setting(key).clamp(low, 100);
        let b = r(g.right() - 234, g.y + 6, 222, 48);
        let center = b.x + 14 + (value - low) * (b.w - 28) / (100 - low);
        self.c
            .left(title, r(g.x + 15, b.y, g.w - 332, b.h), 17, true, INK);
        self.c.right(
            &format!("{value}%"),
            r(b.x - 77, b.y, 63, b.h),
            17,
            true,
            INK,
        );
        self.c
            .rect(r(b.x + 10, b.cy() - 3, b.w - 20, 6), 3, 0xd1d5dd);
        self.c
            .rect(r(b.x + 10, b.cy() - 3, center - b.x - 10, 6), 3, BLUE);
        self.c
            .circle(center as f32, b.cy() as f32 + 2., 12., 0x172135, 36);
        let active = self.m.sliding.is_some_and(|(k, _)| k == key);
        self.c.circle(
            center as f32,
            b.cy() as f32,
            12.,
            if active { BLUE } else { 0xb7beca },
            255,
        );
        self.c.circle(
            center as f32,
            b.cy() as f32,
            11.,
            if active { 0xe5f1ff } else { WHITE },
            255,
        );
        self.hit(b, title, Slide(key));
    }
    fn credential(
        &mut self,
        g: R,
        y: i32,
        provider: &'static str,
        title: &str,
        action: &'static str,
    ) {
        let exists = self.m.config().yes(provider);
        self.caption(g, y, title, if exists { "저장됨" } else { "미설정" }, 196);
        self.btn(
            r(
                g.right() - 145 - if exists { 53 } else { 0 },
                g.y + y + 7,
                133,
                48,
            ),
            if exists { "바꾸기" } else { "키 입력" },
            "key",
            "quiet",
            Do(action),
        );
        if exists {
            self.symbol(
                r(g.right() - 59, g.y + y + 7, 48, 48),
                &format!("{title} 삭제"),
                "trash",
                "warn",
                S("key-clear", provider.into()),
            );
        }
    }
    fn meter(&mut self, b: R, value: f64, max: f64) {
        self.c.rect(b, 3, GRAY);
        let f = (value / max.max(1.)).clamp(0., 1.);
        self.c.rect(
            r(b.x, b.y, (f * b.w as f64).round() as i32, b.h),
            3,
            if f >= 0.9 { RED } else { BLUE },
        );
    }
    fn metric(&mut self, g: R, y: i32, key: &str, value: &str) {
        if y + g.y > self.c.current_clip().bottom() || y + g.y + 40 < self.c.current_clip().y {
            return;
        }
        self.c
            .left(key, r(g.x + 15, g.y + y, g.w - 223, 40), 17, false, INK);
        self.c
            .right(value, r(g.right() - 208, g.y + y, 195, 40), 17, true, INK);
    }
    fn privacy(&mut self, b: R) {
        let m = self.m;
        let g = r(b.x, b.y, b.w, 196);
        self.group(g);
        self.switch(g, 4, "마이크 사용 허용", "음성 대화 중에만 켜져요.", "mic");
        self.sep(g, 66);
        self.switch(
            g,
            67,
            "카메라 사용 허용",
            "촬영할 때마다 다시 확인해요.",
            "camera",
        );
        self.sep(g, 129);
        self.caption(
            g,
            130,
            "사진 미리 보기",
            if m.simulator {
                "동의 절차만 시험 · 실제 촬영 없음"
            } else {
                "이 기기 화면에서만 확인"
            },
            154,
        );
        self.enabled(
            r(g.right() - 157, g.y + 137, 145, 48),
            "한 장 촬영",
            "camera",
            "",
            Do("photo"),
            m.config().yes("camera"),
        );
        let g = r(b.x, b.y + 208, b.w, 70);
        self.group(g);
        self.caption(g, 4, "대화 기록", "수첩과 기억은 유지돼요.", 151);
        self.btn(
            r(g.right() - 154, g.y + 11, 142, 48),
            "비우기",
            "trash",
            "warn",
            Do("clear"),
        );
        self.c.lines("수첩 내용과 검색어는 보내기 전에 확인할 수 있어요. API 키와 비밀번호를 대화나 수첩에 넣지 마세요.",
                     r(g.x,g.bottom()+12,g.w,63),16,24,false,HINT);
    }
    fn display_picker(&mut self, g: R, y: i32, key: &'static str, title: &str, note: &str) {
        let saved = self.m.display_choice(key);
        let value = match saved {
            "auto" => "자동".to_owned(),
            "dsi" | "hdmi" => saved.to_ascii_uppercase(),
            _ => saved.replace('x', " × "),
        };
        self.caption(g, y, title, note, 171);
        self.enabled(
            r(g.right() - 171, g.y + y + 7, 159, 48),
            &value,
            "caret-down",
            "menu",
            Do(key),
            saved != "auto" || self.m.display_ids(key).next().is_some(),
        );
    }
    fn monitor(&mut self, g: R) {
        let m = self.m;
        let info = &m.state["displayInfo"];
        let window = m.window_display();
        self.group(g);
        // Keep the live client size separate from the saved preference.
        let (w, h) = (info.num("width"), info.num("height"));
        let dimensions = if w > 0 && h > 0 {
            format!("{w} × {h}")
        } else {
            m.tr("확인 불가").to_owned()
        };
        let name = info.txt("output");
        let rotation = info.num("rotation");
        let mut heading = if window {
            m.tr("현재 창 크기").to_owned()
        } else if !name.is_empty()
            && name.len() <= 28
            && name
                .bytes()
                .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, b'-' | b'_'))
        {
            name.to_owned()
        } else {
            m.tr("현재 화면").to_owned()
        };
        if !window && matches!(rotation, 90 | 270) {
            heading.push_str(&format!("  ·  {rotation}°"));
        }
        let fallback = info.yes("fallback");
        let (ink, shade) = if fallback {
            (0x914600, 0xffefd6)
        } else {
            (0x06665e, 0xe2f6f2)
        };
        let icon = r(g.x + 14, g.y + 10, 36, 36);
        self.c.rect(icon, 11, shade);
        self.c.rect(r(icon.x + 7, icon.y + 8, 22, 16), 3, ink);
        self.c.rect(r(icon.x + 9, icon.y + 10, 18, 12), 1, shade);
        self.c.rect(r(icon.x + 17, icon.y + 23, 2, 5), 1, ink);
        self.c.rect(r(icon.x + 12, icon.y + 27, 12, 2), 1, ink);
        let area = r(g.x + 62, g.y, g.w - 407, 56);
        if fallback {
            self.c
                .left(&heading, r(area.x, area.y + 1, area.w, 28), 17, true, INK);
            self.c.left(
                "자동 설정으로 표시 중",
                r(area.x, area.y + 26, area.w, 26),
                14,
                false,
                ink,
            );
        } else {
            self.c.left(&heading, area, 17, true, INK);
        }
        self.c
            .right(&dimensions, r(g.right() - 337, g.y, 151, 56), 19, true, ink);
        let ratio = deskpet_system::aspect_ratio(w.max(0) as u32, h.max(0) as u32);
        let caption = if ratio.is_empty() {
            m.tr("화면 비율").to_string()
        } else {
            let full = m.fill("비율 {0}", &[&ratio]);
            if self.c.width(&full, 16, true) < 115 {
                full
            } else {
                ratio
            }
        };
        self.enabled(
            r(g.right() - 171, g.y + 5, 159, 46),
            &caption,
            "caret-down",
            "menu",
            Do("displayAspect"),
            m.display_ids("displayMode").next().is_some(),
        );
        self.sep(g, 56);
        if window {
            self.display_picker(g, 57, "displayMode", "창 크기", "창 크기를 바로 바꿔요.");
        } else {
            self.display_picker(
                g,
                57,
                "displayMode",
                "화면 해상도",
                "연결된 화면의 지원 목록에서 선택하세요.",
            );
        }
        self.sep(g, 119);
        if window {
            self.caption(g, 120, "전체 화면", "F11로 전환하고 Esc로 돌아와요.", 155);
            for (x, key) in [(g.right() - 148, "F11"), (g.right() - 78, "Esc")] {
                let cap = r(x, g.y + 135, 60, 33);
                self.c.rect(cap, 8, 0xeff3f8);
                self.c.outline(cap, 8, 0x1c385a, 35);
                self.c.center(key, cap, 15, true, HINT);
            }
        } else {
            self.display_picker(
                g,
                120,
                "displayOutput",
                "화면 출력",
                "출력을 바꾸면 해상도는 자동으로 맞춰져요.",
            );
        }
    }
    fn display(&mut self, b: R) {
        let m = self.m;
        let g = r(b.x, b.y, b.w, 186);
        self.monitor(g);
        let g = g.shift(0, 198);
        self.group(g);
        if m.external_monitor() {
            self.caption(g, 0, "밝기", "모니터에서 조절하세요.", 60);
            self.c.icon("sun", g.right() - 51, g.y + 17, 24, HINT);
            self.sep(g, 56);
            self.caption(g, 57, "가로 방향", "DSI 화면에서만 회전할 수 있어요.", 60);
            self.c
                .icon("arrow-clockwise", g.right() - 51, g.y + 77, 24, HINT);
        } else {
            self.slider(g, "밝기", "brightness", 10);
            self.sep(g, 56);
            self.control(
                g,
                57,
                "가로 방향",
                "DSI 화면의 방향을 선택하세요.",
                (
                    &format!("{}°", m.config().num("rotation")),
                    "arrow-clockwise",
                ),
                Do("rotate"),
            );
        }
        self.sep(g, 119);
        self.control(
            g,
            120,
            "터치 위치 확인",
            "다섯 지점에서 좌표 오차를 확인해요.",
            ("검사", "hand-tap"),
            Do("calibrate"),
        );
        let g = g.shift(0, 198);
        self.group(g);
        self.slider(g, "음량", "volume", 0);
        self.sep(g, 56);
        self.switch(g, 57, "음성 답변", "모모가 소리 내어 답해요.", "audio");
        self.sep(g, 119);
        self.switch(g, 120, "알림 소리", "알림이 올 때 짧게 울려요.", "alerts");
        let g = r(b.x, b.y + 594, b.w, 133);
        self.group(g);
        self.switch(
            g,
            4,
            "동작 줄이기",
            "화면이 바뀔 때 움직임을 줄여요.",
            "reduceMotion",
        );
        self.sep(g, 66);
        self.switch(
            g,
            67,
            "투명도 줄이기",
            "배경을 더 선명하게 구분해요.",
            "reduceTransparency",
        );
        let g = r(b.x, b.y + 739, b.w, if m.simulator { 133 } else { 70 });
        self.group(g);
        self.control(
            g,
            4,
            "표정 미리 보기",
            "얼굴의 움직임을 시험해요.",
            ("보기", "smiley"),
            Do("moods"),
        );
        if m.simulator {
            self.sep(g, 66);
            self.control(
                g,
                67,
                "R3.3 외형 보기",
                "로봇 외형과 표정을 함께 봐요.",
                ("외형 보기", "robot"),
                Do("housing"),
            );
        }
    }
    fn wifi(&mut self, b: R) {
        let m = self.m;
        let ssid = m.state.txt("wifi");
        let online = m.state.yes("online");
        let g = r(b.x, b.y, b.w, if m.simulator { 133 } else { 70 });
        self.group(g);
        self.caption(
            g,
            4,
            if ssid.is_empty() { "Wi-Fi" } else { ssid },
            if online {
                "네트워크에 연결됐어요."
            } else {
                "네트워크 연결이 없어요."
            },
            60,
        );
        self.c.icon(
            if online { "wifi-high" } else { "wifi-slash" },
            g.right() - 44,
            g.y + 21,
            28,
            if online { BLUE } else { HINT },
        );
        if m.simulator {
            self.sep(g, 66);
            self.switch(
                g,
                67,
                "오프라인 시험",
                "PC 네트워크는 바뀌지 않아요.",
                "simulatedOffline",
            )
        }
        let n = r(
            b.x,
            g.bottom() + 12,
            b.w,
            118 + 57 * m.networks.len() as i32,
        );
        self.group(n);
        self.networks(n.inset(13));
    }
    fn search_settings(&mut self, b: R) {
        let m = self.m;
        let cfg = m.config();
        let id = cfg.txt("provider");
        let servers = cfg.list("servers");
        let g = r(b.x, b.y, b.w, 132);
        self.group(g);
        self.control(
            g,
            4,
            "검색 공급자",
            if id == "auto" {
                "Tavily → Exa → Firecrawl"
            } else {
                "선택한 서버만 사용"
            },
            (provider(id), "caret-down"),
            Do("provider"),
        );
        self.sep(g, 66);
        let w = (g.w - 37) / 2;
        self.enabled(
            r(g.x + 15, g.y + 75, w, 49),
            "도구 확인",
            "list-checks",
            "",
            Do("discovery"),
            !m.waiting("discover"),
        );
        self.btn(
            r(g.x + 24 + w, g.y + 75, w, 49),
            "검색 시험",
            "magnifying-glass",
            "quiet",
            Do("try-search"),
        );
        self.c.left(
            "도구 확인은 목록만 조회해요. 검색 시험은 승인 후 실행해요.",
            r(g.x, g.bottom() + 5, g.w, 30),
            16,
            false,
            HINT,
        );
        let g = r(b.x, b.y + 172, b.w, 196 + 84 * servers.len() as i32);
        self.group(g);
        self.credential(g, 4, "tavily", "Tavily API 키", "tavily-key");
        self.sep(g, 66);
        self.credential(g, 67, "exa", "Exa API 키", "exa-key");
        self.sep(g, 129);
        self.control(
            g,
            130,
            "추가 MCP 서버",
            "허용할 검색 도구를 지정해요.",
            ("등록", "plus"),
            Do("server"),
        );
        for (i, server) in servers.iter().enumerate() {
            let y = 192 + i as i32 * 84;
            self.sep(g, y);
            let key = server.txt("name");
            self.c
                .left(key, r(g.x + 15, g.y + y + 5, g.w - 85, 25), 17, true, INK);
            self.c.left(
                server.txt("url"),
                r(g.x + 15, g.y + y + 30, g.w - 85, 22),
                15,
                false,
                HINT,
            );
            let tools = server
                .list("tools")
                .iter()
                .filter_map(|t| t.as_str())
                .collect::<Vec<_>>()
                .join(", ");
            self.c.left(
                &tools,
                r(g.x + 15, g.y + y + 52, g.w - 85, 22),
                15,
                false,
                HINT,
            );
            self.symbol(
                r(g.right() - 61, g.y + y + 15, 49, 49),
                &format!("{key} 삭제"),
                "trash",
                "warn",
                S("remove-server", key.into()),
            );
        }
    }
    fn power(&mut self, b: R) {
        for n in 0..2 {
            let backup = n == 0;
            let g = r(b.x, b.y + n * 158, b.w, 144);
            self.group(g);
            self.c.left(
                if backup {
                    "설정 보관"
                } else {
                    "기기 전원"
                },
                r(g.x + 15, g.y + 8, g.w - 30, 31),
                18,
                true,
                INK,
            );
            let note = if backup {
                "화면과 소리 설정을 백업해요. 복원 시 마이크, 카메라와 OpenAI 전송은 꺼져요."
            } else if self.m.simulator {
                "PC 전원을 변경하지 않는 시험 모드예요."
            } else {
                "기기가 완전히 종료된 후 전원을 분리하세요."
            };
            self.c.lines(
                note,
                r(g.x + 15, g.y + 39, g.w - 30, 44),
                15,
                20,
                false,
                HINT,
            );
            let w = (g.w - 38) / 2;
            self.btn(
                r(g.x + 15, g.y + 81, w, 49),
                if backup { "백업" } else { "재시작" },
                if backup {
                    "download-simple"
                } else {
                    "arrows-clockwise"
                },
                "",
                Do(if backup { "backup" } else { "reboot" }),
            );
            self.btn(
                r(g.x + 23 + w, g.y + 81, w, 49),
                if backup { "복원" } else { "종료" },
                if backup { "upload-simple" } else { "power" },
                if backup { "" } else { "warn" },
                Do(if backup { "restore" } else { "poweroff" }),
            );
        }
    }
    fn health(&mut self, b: R) {
        let m = self.m;
        let h = &m.state["health"];
        let warning = m.state.txt("warning");
        let shift = if warning.is_empty() { 0 } else { 87 };
        if shift > 0 {
            self.c
                .lines(warning, r(b.x, b.y, b.w, 78), 16, 24, false, AMBER)
        }
        let g = r(b.x, b.y + shift, b.w, 316);
        self.group(g);
        self.caption(
            g,
            4,
            "기기 상태",
            &format!("DeskPet OS {}", m.state.txt("version")),
            50,
        );
        self.c.icon("cpu", g.right() - 45, g.y + 20, 29, BLUE);
        let measure = |k: &str, unit: &str| {
            if h[k].is_number() {
                format!("{}{}", h[k], unit)
            } else {
                "확인 불가".into()
            }
        };
        for (i, (title, value)) in [
            (
                "비서 수첩",
                if m.state.yes("notebookAvailable") {
                    "사용 가능"
                } else {
                    "사용 중지"
                }
                .into(),
            ),
            ("메모리 사용률", measure("memory", "%")),
            ("저장공간 사용률", measure("storage", "%")),
            ("CPU 온도", measure("temp", " °C")),
            ("팬 속도", measure("fan", " RPM")),
            (
                "실행 시간",
                m.fill("{0}분", &[&(h.num("uptime") / 60).to_string()]),
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let y = 66 + i as i32 * 41;
            self.sep(g, y);
            self.metric(g, y + 1, title, &value);
            if i == 1 || i == 2 {
                let k = if i == 1 { "memory" } else { "storage" };
                if h[k].is_number() {
                    self.meter(r(g.right() - 242, g.y + y + 18, 160, 6), h.amount(k), 100.)
                }
            }
        }
        let sensor = |k: &str| if h.yes(k) { "감지됨" } else { "미감지" };
        let status = match h["clockSynced"].as_bool() {
            Some(true) => "확인됨",
            Some(false) => "미확인",
            None => "확인 불가",
        };
        let n = r(g.x, g.bottom() + 12, g.w, 254);
        self.group(n);
        for (i, (key, value)) in [
            ("카메라", sensor("camera")),
            ("오디오", sensor("audio")),
            ("터치센서 · BCM17", sensor("gpio")),
            (
                "네트워크",
                if m.state.yes("online") {
                    "연결됨"
                } else {
                    "오프라인"
                },
            ),
            (
                "기기 주소",
                if m.state.txt("ip").is_empty() {
                    "—"
                } else {
                    m.state.txt("ip")
                },
            ),
            ("시계 동기화", status),
        ]
        .into_iter()
        .enumerate()
        {
            let y = 4 + i as i32 * 41;
            if i > 0 {
                self.sep(n, y - 1)
            }
            self.metric(n, y, key, value);
        }
        if m.simulator {
            self.c.left(
                "PC 측정값 또는 모의 상태예요. 실제 Pi의 측정값과 다를 수 있어요.",
                r(n.x, n.bottom() + 5, n.w, 29),
                15,
                false,
                HINT,
            );
            self.btn(
                r(n.x, n.bottom() + 35, n.w, 48),
                "센서 터치 시험",
                "hand-tap",
                "quiet",
                Do("touch"),
            );
        }
    }
    pub fn calibration(&mut self) {
        self.c.begin(BG);
        let samples = &self.m.touches;
        let n = samples.len();
        let mut sum = 0.;
        let mut peak = 0.0f32;
        let view = self.c.viewport;
        let stage = view.surface();
        let targets = target_positions(stage);
        for (i, &(x, y)) in targets.iter().enumerate() {
            let a = x as f32;
            let b = y as f32;
            if i == n {
                self.c.circle(a, b, 37., 0xddebff, 255);
                self.c.circle(a, b, 30., BLUE, 255);
                self.c.circle(a, b, 28., 0xddebff, 255);
                self.c.circle(a, b, 6., BLUE, 255);
                for k in [-1, 1] {
                    self.c.line(x + k * 12, y, x + k * 23, y, 2., BLUE);
                    self.c.line(x, y + k * 12, x, y + k * 23, 2., BLUE);
                }
            } else {
                self.c.circle(a, b, 17., 0x8a95a9, 255);
                self.c.circle(a, b, 15., BG, 255);
                self.c.circle(a, b, 3., 0x8490a6, 255);
            }
            if let Some(&(u, v)) = samples.get(i) {
                let dist = (u - a).hypot(v - b) * view.scale;
                sum += dist;
                peak = peak.max(dist);
                self.c.circle(u, v, 7., AMBER, 255);
                self.c.circle(u, v, 5., 0xe88800, 255);
            }
        }
        if n == 5 {
            self.c.center(
                "터치 검사 결과",
                r(96, stage.y + 34, 608, 40),
                23,
                true,
                INK,
            );
            self.c.center(
                &self.m.fill(
                    "평균 오차 {0} px · 최대 {1} px",
                    &[&format!("{:.1}", sum / 5.), &format!("{peak:.1}")],
                ),
                r(96, stage.y + 106, 608, 40),
                21,
                true,
                BLUE,
            );
            self.c.center(
                "주황색 점이 실제로 누른 위치예요.",
                r(96, stage.bottom() - 188, 608, 40),
                18,
                true,
                INK,
            );
            self.c.center(
                "방향이 맞지 않으면 화면 회전을 확인하세요.",
                r(96, stage.bottom() - 155, 608, 40),
                17,
                false,
                HINT,
            );
        } else {
            self.c.center(
                &self
                    .m
                    .fill("터치 위치 확인    {0} / 5", &[&(n + 1).to_string()]),
                r(96, stage.y + 34, 608, 40),
                22,
                true,
                INK,
            );
            self.c.center(
                "파란 원의 가운데를 눌러 주세요.",
                r(96, stage.y + 97, 608, 40),
                20,
                true,
                BLUE,
            );
            self.c.center(
                &self.m.fill(
                    "{0} × {1} 화면 기준 · 설정은 바뀌지 않아요.",
                    &[&view.width.to_string(), &view.height.to_string()],
                ),
                r(96, stage.bottom() - 148, 608, 40),
                17,
                false,
                HINT,
            );
            self.hit(stage, "터치 위치", Do("point"));
        }
        self.btn(
            r(268, stage.bottom() - 82, 150, 48),
            "다시 검사",
            "arrows-clockwise",
            "",
            Do("calibrate"),
        );
        self.btn(
            r(426, stage.bottom() - 82, 105, 48),
            "닫기",
            "x",
            "primary",
            Do("end-preview"),
        );
    }
    pub fn housing(&mut self) {
        self.c.begin(BG);
        self.c.rect(r(0, 0, 800, 60), 0, 0xfcfcfe);
        self.traffic(44, 30, "닫기", "end-preview", 0xff605b, 0);
        self.c
            .left("R3.3 외형 보기", r(82, 4, 558, 52), 22, true, INK);
        art::enclosure(
            self.c,
            r(18, 71, 374, 394),
            &self.m.motion,
            self.m.reduce(),
            true,
        );
        self.c.left(
            "미리 보기에는 마이크와 카메라를 쓰지 않아요.",
            r(409, 76, 370, 30),
            15,
            false,
            HINT,
        );
        for (i, &(_, title)) in MOODS.iter().enumerate() {
            let b = r(408 + i as i32 % 2 * 190, 120 + i as i32 / 2 * 50, 184, 45);
            self.btn(
                b,
                title,
                "",
                if self.m.preview == i { "primary" } else { "" },
                N("mood", i as i64),
            );
        }
    }
}
