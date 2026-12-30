//! A native control center. Commands only fill an editable draft.
use crate::draw::*;
use crate::model::{Action::*, Json, Model};
use crate::view::View;
use serde_json::Value;

const SHORTCUTS: [(&str, &str, &str, Ink); 5] = [
    ("오늘", "os_control.open.today", "calendar-blank", 0xde4455),
    ("할 일", "os_control.open.tasks", "check-circle", 0x13876f),
    ("기기 상태", "os_status.health", "pulse", 0x7051c4),
    ("메모", "os_control.open.notes", "note", 0xc07a08),
    ("알림", "os_status.alerts", "bell", 0x0871d8),
];

const GROUPS: [&str; 6] = [
    "전체",
    "상태",
    "화면",
    "사용자 전용",
    "수첩·검색",
    "기기 동작",
];
const POSITIONS: [&str; 6] = [
    "apps-all",
    "apps-status",
    "apps-screen",
    "apps-options",
    "apps-book",
    "apps-admin",
];
fn category(row: &Value) -> usize {
    if local_only(row) {
        return 3;
    }
    let id = row.txt("id");
    match row.txt("operation") {
        "os_status" => 1,
        "planner" | "search" => 4,
        _ if id.starts_with("os_control.open.") => 2,
        _ => match id.strip_prefix("os_control.").unwrap_or_default() {
            "new_entry" | "view_entry" | "view_day" | "find_entries" | "copy_source"
            | "show_source" => 4,
            "find_capability" | "maximize" | "minimize" | "restore_window" | "close_window"
            | "scroll_up" | "scroll_down" => 2,
            _ => 5,
        },
    }
}
fn group(id: &str) -> (&'static str, Ink) {
    let which = id
        .strip_prefix("os_control.open.")
        .or_else(|| id.strip_prefix("os_control."))
        .or_else(|| id.strip_prefix("os_status."))
        .or_else(|| id.strip_prefix("local."))
        .unwrap_or(id);
    let id = which.split(['.', '_', '-']).next().unwrap_or_default();
    match id {
        "network" | "wifi" => ("wifi-high", 0x166cc2),
        "calendar" | "event" | "events" | "today" | "planner" | "book" | "tasks" | "notes"
        | "memory" | "new" | "done" | "view" => ("calendar-blank", 0xde4455),
        "timer" | "timers" | "briefings" | "alert" | "alarm" | "alarms" | "alerts"
        | "notifications" | "ack" | "reminder" => ("alarm", 0xc96b0a),
        "privacy" | "camera" | "photo" | "mic" | "oauth" | "api" | "share" => {
            ("shield-check", 0x178367)
        }
        "volume" | "audio" | "voice" => ("speaker-high", 0x7451b6),
        "display" | "displayMode" | "displayOutput" | "brightness" | "screen" | "rotation" => {
            ("sun", 0xcb7806)
        }
        "health" | "status" | "diagnostics" | "overview" => ("pulse", 0x0c8c69),
        "clock" => ("clock", 0x356fb8),
        "search" | "mcp" | "find" | "show" | "copy" => ("magnifying-glass", 0x096dd4),
        "power" | "restart" | "reboot" | "poweroff" | "shutdown" | "system" => ("power", 0xcd4245),
        "chat" | "ai" | "capabilities" | "mood" => ("waveform", 0x7051c4),
        _ => ("gear", 0x5d6d86),
    }
}

fn sample(row: &Value) -> &str {
    if !row.txt("example").is_empty() {
        row.txt("example")
    } else {
        row.txt("draft")
    }
}
fn local_only(row: &Value) -> bool {
    let id = row.txt("id");
    row.txt("operation") == "local_only"
        || row.txt("permission") == "local_only"
        || id
            .strip_prefix("os_control.open.")
            .is_some_and(|s| !deskpet_system::agent_screen(s))
        || (id.starts_with("os_control.")
            && !id.starts_with("os_control.open.")
            && !deskpet_system::agent_control(id.trim_start_matches("os_control.")))
}
fn local_tip(row: &Value) -> &'static str {
    if row.txt("id").starts_with("local.") {
        "민감한 값은 이 기기에서 직접 입력하세요."
    } else {
        "이 설정은 사용자가 직접 변경할 수 있어요."
    }
}
fn permission(row: &Value) -> &str {
    if local_only(row) {
        return "사용자 전용";
    }
    if row["available"] == false {
        return "사용할 수 없음";
    }
    match row.txt("permission") {
        "user" => "사용자 요청",
        "confirm" | "approval" | "requires_confirmation" | "physical" | "confirmation" => {
            "사용자 확인 필요"
        }
        "read" => "기기에서 처리",
        _ => "기능과 권한",
    }
}
fn operation(row: &Value) -> &'static str {
    if row.txt("id").starts_with("os_control.open.") {
        return "화면 이동";
    }
    match row.txt("operation") {
        "os_status" => "기기 상태 조회",
        "local_only" => "기기에서 직접 입력",
        "planner" => "수첩",
        "search" => "검색 도구",
        _ => "기기 동작",
    }
}
fn local_route(id: &str) -> Option<&str> {
    match id {
        "local.api_key" | "local.ai_endpoint" | "os_control.ai_provider" | "os_control.model" => {
            Some("ai")
        }
        "os_control.language" => Some("language"),
        "os_control.provider" => Some("search"),
        "local.wifi_password" => Some("wifi"),
        "local.oauth_signin" => Some("oauth"),
        "local.mcp_registration" => Some("search"),
        "planner.desk_edit" | "planner.desk_action" => Some("planner"),
        "os_control.restore"
        | "os_control.backup"
        | "os_control.poweroff"
        | "os_control.reboot" => Some("system"),
        "os_control.photo" | "os_control.mic" | "os_control.camera" | "os_control.share" => {
            Some("privacy")
        }
        "os_control.wifi_connect" => Some("wifi"),
        "os_control.audio"
        | "os_control.alerts"
        | "os_control.volume"
        | "os_control.brightness"
        | "os_control.displayAspect"
        | "os_control.displayMode"
        | "os_control.displayOutput"
        | "os_control.rotation"
        | "os_control.reduceMotion"
        | "os_control.reduceTransparency" => Some("display"),
        _ => id.strip_prefix("os_control.open."),
    }
}
fn fold(key: &str) -> String {
    key.to_lowercase()
        .chars()
        .filter(|c| !c.is_whitespace() && !matches!(c, '-' | '_'))
        .collect()
}
impl Model {
    pub(crate) fn command_example(&self, id: &str) -> Option<&str> {
        let row = self
            .state
            .list("capabilities")
            .iter()
            .find(|v| v.txt("id") == id)?;
        let phrase = sample(row);
        (!local_only(row) && row["available"] != false && !phrase.is_empty()).then_some(phrase)
    }

    pub(crate) fn ability_scroll_name(&self) -> &'static str {
        if self.capability_query.is_empty() {
            POSITIONS[self.capability_group]
        } else {
            "apps-search"
        }
    }

    pub fn ability_rows(&self) -> Vec<&Value> {
        let query = fold(&self.capability_query);
        self.state
            .list("capabilities")
            .iter()
            .filter(|row| {
                if self.capability_group != 0 && self.capability_group != category(row) {
                    return false;
                }
                query.is_empty()
                    || [
                        row.txt("title"),
                        sample(row),
                        row.txt("id"),
                        self.tr(operation(row)),
                        self.tr(permission(row)),
                    ]
                    .iter()
                    .any(|s| fold(s).contains(&query))
            })
            .collect()
    }
    pub fn change_capability_query(&mut self, query: String) {
        self.capability_query = query;
        self.scroll.remove("apps-search");
    }
    pub fn show_capability(&mut self, id: &str) {
        if self
            .state
            .list("capabilities")
            .iter()
            .any(|r| r.txt("id") == id)
        {
            self.dialog = Some(crate::model::Dialog::Capability(id.into()));
            self.open_layer()
        }
    }
    pub fn capability_action(&mut self, id: &str, open: bool) {
        if !matches!(&self.dialog,Some(crate::model::Dialog::Capability(active)) if active==id) {
            return;
        }
        let Some(row) = self
            .state
            .list("capabilities")
            .iter()
            .find(|x| x.txt("id") == id)
        else {
            return;
        };
        let allowed = row["available"] != false;
        if open {
            if !allowed && !local_only(row) {
                return;
            }
            let Some(destination) = local_route(id) else {
                return;
            };
            self.dialog = None;
            self.focus = None;
            let focus = if id == "local.wifi_password" {
                "connect"
            } else {
                ""
            };
            let profile = if id == "local.ai_endpoint" {
                "gateway"
            } else {
                ""
            };
            if !self.open_manual_destination(destination, focus, profile) {
                self.warning("화면을 열기 전에 편집을 마쳐 주세요.");
                return;
            }
            if id == "local.mcp_registration" {
                self.mcp_form()
            }
            if id == "local.api_key" {
                if self.ai.profile.txt("auth") != "api_key" {
                    self.ai_select("ai-select", "openai");
                }
                self.scroll.insert("ai", 80);
            }
        } else {
            let draft = sample(row).to_string();
            if !allowed || local_only(row) || draft.is_empty() {
                return;
            }
            self.dialog = None;
            self.focus = None;
            if !self.open_command_draft(&draft) {
                self.warning("다른 대화 초안이 있어요. 먼저 확인해 주세요.")
            }
        }
    }
}

impl View<'_> {
    pub fn control_icon(&mut self, b: R, col: Ink, inside: Ink) {
        let x = b.cx();
        let y = b.cy();
        for (j, offset) in [(-6, -6), (6, 6)] {
            let box_ = r(x - 13, y + j - 4, 26, 9);
            self.c.rect(box_, 5, col);
            self.c
                .circle((x + offset) as f32, (y + j) as f32 + 0.5, 3.2, inside, 255);
        }
    }
    pub fn control_button(&mut self) {
        let stage = self.c.viewport.desktop();
        let b = r(stage.right() - 85, stage.y + 10, 58, 46);
        let act = Do("control-center");
        let pressed = self.pressed(&act);
        self.c.gradient(
            b.inset(1),
            16,
            if pressed {
                0x556170
            } else if self.hover(b) {
                0x49505b
            } else {
                0x33373f
            },
            if pressed { 0x32383c } else { 0x18191e },
        );
        self.c.outline(b.inset(1), 16, WHITE, 58);
        self.control_icon(b, 0xf7f8fa, 0x23272d);
        self.hit(b, "제어 센터", act);
    }
    fn module(&mut self, b: R) {
        self.c.tint(b.shift(0, 2), 20, 0x243663, 13);
        self.c
            .tint(b, 20, WHITE, if self.m.solid() { 255 } else { 221 });
        self.c.outline(b, 20, WHITE, 240);
    }
    pub fn control_center(&mut self) {
        let m = self.m;
        art_back(self.c, m.solid());
        let narrow = self.c.viewport.upright();
        let panel = if narrow {
            r(30, -115, 740, 710)
        } else {
            r(30, 23, 740, 434)
        };
        self.frost(panel, 30);
        self.control_icon(r(52, panel.y + 12, 33, 44), 0x313e57, WHITE);
        self.c
            .left("제어 센터", r(97, panel.y + 8, 410, 51), 24, true, INK);
        self.c.right(
            &m.time.format("%H:%M").to_string(),
            r(511, panel.y + 11, 163, 45),
            17,
            true,
            HINT,
        );
        self.symbol(
            r(693, panel.y + 10, 52, 48),
            "닫기",
            "x",
            "ghost",
            Do("back"),
        );
        let (left, right, guide, footer) = if narrow {
            (
                r(51, -44, 698, 188),
                r(51, 157, 698, 180),
                r(51, 350, 698, 84),
                r(51, 447, 698, 126),
            )
        } else {
            (
                r(51, 94, 291, 165),
                r(354, 94, 395, 165),
                r(51, 272, 698, 84),
                r(51, 369, 698, 65),
            )
        };
        self.module(left);
        self.module(right);
        self.module(guide);
        self.module(footer);
        let online = m.state.yes("online");
        let wifi = m.state.txt("wifi");
        let net_text = if !online {
            "네트워크 없음"
        } else if wifi.is_empty() {
            "연결됨"
        } else {
            wifi
        };
        let privacy = if m.camera {
            "카메라 사용 중"
        } else if m.mic() {
            "마이크 사용 중"
        } else {
            match (m.config().yes("mic"), m.config().yes("camera")) {
                (true, true) => "마이크·카메라 허용됨",
                (true, false) => "마이크 허용됨",
                (false, true) => "카메라 허용됨",
                _ => "마이크 및 카메라 꺼짐",
            }
        };
        let options = [
            (
                "Wi-Fi",
                net_text,
                if online { "wifi-high" } else { "wifi-slash" },
                if online { 0x0878e7 } else { 0x697891 },
                "wifi",
            ),
            ("개인정보", privacy, "shield-check", 0x11865e, "privacy"),
        ];
        for (i, (title, detail, icon, accent, tab)) in options.into_iter().enumerate() {
            let step = if narrow { 90 } else { 79 };
            let area = r(
                left.x + 3,
                left.y + 5 + i as i32 * step,
                left.w - 6,
                step - 3,
            );
            let act = S("control-tab", tab.into());
            if self.pressed(&act) || self.hover(area) {
                self.c.tint(area.inset(2), 15, accent, 20)
            }
            let x = area.x + 33;
            let y = area.cy();
            self.c.circle(x as f32, y as f32, 21., accent, 255);
            self.c.icon(icon, x - 12, y - 12, 24, WHITE);
            self.c.left(
                title,
                r(area.x + 66, y - 28, area.w - 102, 28),
                17,
                true,
                INK,
            );
            self.c.literal = i == 0 && !wifi.is_empty() && online;
            self.c.left(
                detail,
                r(area.x + 66, y + 1, area.w - 98, 23),
                14,
                false,
                HINT,
            );
            self.c.literal = false;
            self.c
                .icon("caret-right", area.right() - 29, y - 9, 17, HINT);
            self.hit(area, title, act)
        }
        self.c
            .tint(r(left.x + 65, left.cy(), left.w - 83, 1), 0, 0xa6b1c1, 92);
        for (i, (id, label, icon, low)) in [
            ("brightness", "밝기", "sun", 10),
            ("volume", "음량", "speaker-high", 0),
        ]
        .into_iter()
        .enumerate()
        {
            let y = right.y
                + if narrow {
                    10 + i as i32 * 84
                } else {
                    6 + i as i32 * 77
                };
            if id == "brightness" && m.external_monitor() {
                self.c
                    .left(label, r(right.x + 21, y, 217, 30), 16, true, INK);
                let inside = r(right.x + 16, y + 36, right.w - 32, 30);
                self.c.rect(inside, 12, 0xe6edf6);
                self.c.icon(icon, inside.x + 9, inside.y + 6, 18, HINT);
                self.c.left(
                    "모니터에서 조절하세요.",
                    r(inside.x + 36, inside.y, inside.w - 41, 30),
                    14,
                    false,
                    HINT,
                );
                continue;
            }
            let value = m.setting(id).clamp(low, 100);
            self.c
                .left(label, r(right.x + 21, y, 217, 30), 16, true, INK);
            self.c.right(
                &format!("{value}%"),
                r(right.right() - 108, y, 88, 30),
                15,
                true,
                HINT,
            );
            let bar = r(right.x + 13, y + 27, right.w - 26, 48);
            let inside = r(bar.x + 3, bar.cy() - 14, bar.w - 6, 28);
            let x = bar.x + 14 + (value - low) * (bar.w - 28) / (100 - low);
            self.c.rect(inside, 14, 0xd7dfea);
            self.c.outline(inside, 14, 0x173355, 22);
            self.c.rect(
                r(inside.x, inside.y, (x - inside.x).max(13) + 9, 28),
                14,
                if i == 0 { 0xf7ca65 } else { 0x6c92e2 },
            );
            let ink = if i == 0 { 0x825000 } else { 0x173a78 };
            if x > bar.x + 54 {
                self.c.icon(icon, bar.x + 14, bar.cy() - 10, 20, ink)
            }
            self.c
                .circle(x as f32, bar.cy() as f32 + 2., 14., 0x263453, 46);
            self.c.circle(x as f32, bar.cy() as f32, 14., 0x263453, 38);
            self.c.circle(
                x as f32,
                bar.cy() as f32,
                13.,
                if m.sliding.is_some_and(|(k, _)| k == id) {
                    0xeef4ff
                } else {
                    WHITE
                },
                255,
            );
            self.hit(bar, label, Slide(id));
        }
        let button = Do("abilities");
        if self.pressed(&button) || self.hover(guide) {
            self.c.tint(guide, 20, 0x4063bc, 16)
        }
        self.c
            .gradient(r(70, guide.y + 15, 54, 54), 16, 0x202d40, 0x0c121b);
        self.c.rect(r(82, guide.y + 29, 7, 14), 4, 0x69f5de);
        self.c.rect(r(104, guide.y + 29, 7, 14), 4, 0x69f5de);
        let mut path = tiny_skia::PathBuilder::new();
        path.move_to(90., (guide.y + 50) as f32);
        path.quad_to(97., (guide.y + 57) as f32, 104., (guide.y + 50) as f32);
        self.c.stroke(
            &path.finish().unwrap(),
            0x69f5de,
            3.,
            255,
            tiny_skia::Transform::identity(),
        );
        self.c.left(
            "모모가 할 수 있는 일",
            r(142, guide.y + 10, 531, 33),
            20,
            true,
            INK,
        );
        self.c.left(
            "명령을 고르면 대화창에 초안이 열려요.",
            r(142, guide.y + 43, 536, 27),
            15,
            false,
            HINT,
        );
        self.c.circle(711., guide.cy() as f32, 17., 0xeff3f9, 255);
        self.c.icon("arrow-right", 700, guide.cy() - 11, 22, INK);
        self.hit(guide, "모모가 할 수 있는 일", button);
        for (i, (title, icon, col, act)) in [
            ("잠자기", "moon", 0x6c52bb, Do("sleep")),
            ("설정", "gear", 0x3d4c68, Do("settings")),
            ("전원", "power", 0xcc3c3e, S("control-tab", "system".into())),
            ("글로 대화", "chat-circle-text", 0x097451, Do("chat")),
        ]
        .into_iter()
        .enumerate()
        {
            let a = if narrow {
                r(
                    footer.x + (i as i32 % 2) * 348 + 3,
                    footer.y + 5 + (i as i32 / 2) * 61,
                    342,
                    55,
                )
            } else {
                r(footer.x + i as i32 * 174 + 3, footer.y + 5, 170, 55)
            };
            if i > 0 && (!narrow || i % 2 == 1) {
                self.c.rect(r(a.x - 3, a.y + 12, 1, 31), 0, LINE)
            }
            if self.pressed(&act) || self.hover(a) {
                self.c.tint(a, 15, col, 20)
            }
            let size = (13..=17)
                .rev()
                .find(|&n| self.c.width(title, n, true) <= 123)
                .unwrap_or(13);
            let span = self.c.width(title, size, true).min(123);
            self.c
                .icon(icon, a.cx() - (span + 32) / 2, a.cy() - 12, 24, col);
            self.c.left(
                title,
                r(a.cx() - (span + 32) / 2 + 32, a.y, span + 1, a.h),
                size,
                true,
                INK,
            );
            self.hit(a, title, act);
        }
    }

    pub fn abilities(&mut self) {
        let m = self.m;
        art_back(self.c, m.solid());
        let stage = self.c.viewport.desktop();
        self.frost(
            r(stage.x + 22, stage.y + 18, stage.w - 44, stage.h - 36),
            28,
        );
        self.symbol(
            r(stage.x + 34, stage.y + 26, 48, 47),
            "뒤로",
            "caret-left",
            "ghost",
            Do("back"),
        );
        let title_width = if m.mic() { 283 } else { 335 };
        let size = (16..=22)
            .rev()
            .find(|&size| self.c.width("모모가 할 수 있는 일", size, true) < title_width)
            .unwrap_or(16);
        self.c.left(
            "모모가 할 수 있는 일",
            r(stage.x + 89, stage.y + 24, title_width, 51),
            size,
            true,
            INK,
        );
        self.symbol(
            r(stage.right() - 89, stage.y + 26, 48, 47),
            "닫기",
            "x",
            "ghost",
            Do("close"),
        );
        let find = r(stage.right() - 369, stage.y + 28, 271, 45);
        self.c.tint(find, 12, WHITE, 224);
        self.c.outline(find, 12, 0x122136, 39);
        self.c
            .icon("magnifying-glass", find.x + 12, find.y + 12, 21, HINT);
        let searching = !m.capability_query.is_empty();
        self.c.literal = searching;
        self.c.left(
            if searching {
                &m.capability_query
            } else {
                "제목이나 명령어 검색"
            },
            r(
                find.x + 41,
                find.y + 1,
                if searching { 184 } else { 220 },
                43,
            ),
            15,
            false,
            if searching { INK } else { HINT },
        );
        self.c.literal = false;
        self.hit(
            r(
                find.x,
                find.y,
                find.w - if searching { 45 } else { 0 },
                find.h,
            ),
            "기능 검색",
            Entry(crate::input::Target::Capability),
        );
        if searching {
            self.symbol(
                r(find.right() - 45, find.y, 45, 45),
                "검색 지우기",
                "x-circle",
                "ghost",
                Do("abilities-clear"),
            )
        }
        let query = if searching { 80 } else { 0 };
        if !searching {
            for (i, &(label, id, icon, tint)) in SHORTCUTS.iter().enumerate() {
                let Some(phrase) = m.command_example(id) else {
                    continue;
                };
                let step = (stage.w - 80) / 5;
                let b = r(stage.x + 44 + i as i32 * step, stage.y + 86, step - 8, 74);
                let act = S("draft", phrase.into());
                self.c.tint(b.shift(0, 1), 15, 0x17294e, 23);
                self.c.tint(b, 15, WHITE, if m.solid() { 255 } else { 226 });
                if self.pressed(&act) || self.hover(b) {
                    self.c.tint(b, 15, tint, 27)
                }
                self.c.icon(icon, b.cx() - 12, b.y + 10, 24, tint);
                let size = (13..=16)
                    .rev()
                    .find(|&size| self.c.width(label, size, true) <= 126)
                    .unwrap_or(13);
                self.c
                    .center(label, r(b.x + 5, b.y + 39, b.w - 10, 27), size, true, INK);
                self.hit(b, label, act)
            }
        }
        self.c.tint(
            r(stage.x + 44, stage.y + 172 - query, stage.w - 88, 44),
            12,
            0x273c57,
            18,
        );
        for (i, &name) in GROUPS.iter().enumerate() {
            let step = (stage.w - 90) / 6;
            let cell = r(
                stage.x + 45 + i as i32 * step,
                stage.y + 172 - query,
                step,
                44,
            );
            let act = N("cap-group", i as i64);
            let selected = m.capability_group == i;
            if selected {
                self.c.tint(cell.inset(3).shift(0, 1), 10, 0x151f36, 38);
                self.c.rect(cell.inset(3), 10, WHITE)
            } else if self.hover(cell) || self.pressed(&act) {
                self.c.tint(cell.inset(2), 10, WHITE, 95)
            }
            let sz = (13..=16)
                .rev()
                .find(|&s| self.c.width(name, s, true) < 104)
                .unwrap_or(13);
            self.c
                .center(name, cell, sz, selected, if selected { LINK } else { INK });
            self.hit(cell, name, act)
        }
        let items = m.ability_rows();
        let b = r(
            stage.x + 44,
            stage.y + 227 - query,
            stage.w - 88,
            stage.h - 290 + query,
        );
        self.module(b);
        let tip = if m.capability_group == 3 {
            "사용자 전용 설정은 이 기기에서 직접 변경하세요."
        } else if m.capability_group == 0 && !searching {
            "모모에게 요청할 수 있는 기능과 사용자 전용 설정을 확인하세요."
        } else {
            "보내기 전에 대화창에서 확인하세요."
        };
        self.c.left(
            tip,
            r(stage.x + 51, stage.bottom() - 59, stage.w - 266, 30),
            14,
            false,
            HINT,
        );
        self.c.right(
            &m.fill("{0}건", &[&items.len().to_string()]),
            r(stage.right() - 216, stage.bottom() - 59, 167, 30),
            14,
            true,
            HINT,
        );
        if items.is_empty() {
            let blank = if searching {
                "입력한 문구로 검색한 항목이 없어요."
            } else {
                "기능을 준비하고 있어요."
            };
            self.c.center(blank, b, 16, false, HINT);
            return;
        }
        let current = m.ability_scroll_name();
        let viewport = b.inset(4);
        let offset = self.scroll(viewport, current, items.len() as i32 * 61);
        for (i, row) in items.iter().enumerate().skip((offset / 61) as usize) {
            let area = r(
                viewport.x,
                viewport.y + i as i32 * 61 - offset,
                viewport.w - 8,
                61,
            );
            if area.y >= viewport.bottom() {
                break;
            }
            let id = row.txt("id");
            let title = row.txt("title");
            let command = S("capability", id.to_owned());
            let (icon, tint) = group(id);
            if self.pressed(&command) || self.hover(area) {
                self.c.tint(area, 12, tint, 15)
            }
            let ico = r(area.x + 12, area.y + 13, 34, 34);
            self.c.rect(ico, 10, mix(tint, WHITE, 0.88));
            self.c.icon(icon, ico.x + 6, ico.y + 6, 22, tint);
            let title_size = (13..=17)
                .rev()
                .find(|&s| self.c.width(title, s, true) <= 432)
                .unwrap_or(13);
            self.c.left(
                title,
                r(ico.right() + 12, area.y + 2, 432, 28),
                title_size,
                true,
                INK,
            );
            let example = sample(row);
            let detail = if local_only(row) {
                local_tip(row)
            } else if example.is_empty() {
                operation(row)
            } else {
                example
            };
            let size = (12..=14)
                .rev()
                .find(|&s| self.c.width(detail, s, false) < 590)
                .unwrap_or(12);
            self.c.left(
                detail,
                r(ico.right() + 12, area.y + 29, 590, 25),
                size,
                false,
                HINT,
            );
            let tint = if local_only(row) {
                0x6f4ba8
            } else if row["available"] == false {
                AMBER
            } else if row["permission"] == "confirm" {
                0x966010
            } else {
                0x3b6d62
            };
            let access = permission(row);
            let size = (12..=14)
                .rev()
                .find(|&s| self.c.width(access, s, true) <= 161)
                .unwrap_or(12);
            self.c.right(
                access,
                r(area.right() - 201, area.y + 4, 161, 26),
                size,
                true,
                tint,
            );
            let glyph = if local_only(row) {
                "lock"
            } else {
                "caret-right"
            };
            self.c
                .icon(glyph, area.right() - 28, area.cy() - 9, 18, HINT);
            if i + 1 < items.len() {
                self.c
                    .rect(r(area.x + 58, area.bottom() - 1, area.w - 70, 1), 0, LINE)
            }
            self.hit(area, title, command)
        }
        self.end_scroll();
    }

    pub fn capability_sheet(&mut self, id: &str) {
        let m = self.m;
        let Some(row) = m
            .state
            .list("capabilities")
            .iter()
            .find(|x| x.txt("id") == id)
        else {
            let b = self.sheet(540, 168);
            self.sheet_title(b, "사용할 수 없음", true);
            return;
        };
        let b = self.sheet(644, 324);
        self.sheet_title(b, row.txt("title"), true);
        let (ico, shade) = group(id);
        self.c
            .rect(r(b.x + 21, b.y + 71, 44, 44), 13, mix(shade, WHITE, 0.86));
        self.c.icon(ico, b.x + 30, b.y + 80, 26, shade);
        if local_only(row) {
            self.c.left(
                permission(row),
                r(b.x + 80, b.y + 70, b.w - 120, 45),
                18,
                true,
                INK,
            );
        } else {
            self.c.left(
                operation(row),
                r(b.x + 80, b.y + 62, b.w - 120, 32),
                18,
                true,
                INK,
            );
            self.c.left(
                permission(row),
                r(b.x + 80, b.y + 95, b.w - 120, 26),
                15,
                false,
                HINT,
            );
        }
        let available = row["available"] != false;
        let example = sample(row);
        let tip = if local_only(row) {
            local_tip(row)
        } else if !available {
            "사용할 수 없음"
        } else if !example.is_empty() {
            example
        } else {
            "기능과 권한"
        };
        self.c
            .rect(r(b.x + 21, b.y + 137, b.w - 42, 94), 13, 0xf2f5fa);
        self.c.lines(
            tip,
            r(b.x + 36, b.y + 143, b.w - 72, 79),
            17,
            25,
            false,
            INK,
        );
        let route = local_route(id).is_some() && (local_only(row) || available);
        if route {
            self.btn(
                r(b.x + 19, b.bottom() - 64, 191, 48),
                if local_only(row) {
                    "직접 설정하기"
                } else {
                    "화면 열기"
                },
                "arrow-right",
                "quiet",
                S("cap-open", id.into()),
            )
        }
        if available && !example.is_empty() && !local_only(row) {
            self.btn(
                r(b.right() - 238, b.bottom() - 64, 218, 48),
                "대화에 넣기",
                "chat-text",
                "primary",
                S("cap-draft", id.into()),
            );
        } else {
            self.btn(
                r(b.right() - 161, b.bottom() - 64, 141, 48),
                "닫기",
                "",
                "",
                Do("back"),
            )
        }
    }

    pub fn frost(&mut self, b: R, radius: i32) {
        let alpha = if self.m.solid() { 255 } else { 215 };
        self.c.shadow(b, radius);
        if !self.m.solid() {
            self.c.blur_wall(b, radius)
        }
        self.c.gradient_path(
            &rounded(
                b.x as f32,
                b.y as f32,
                b.w as f32,
                b.h as f32,
                radius as f32,
            ),
            (b.x as f32, b.y as f32),
            (b.right() as f32, b.bottom() as f32),
            &[
                (0., 0xf7faff, alpha),
                (0.47, 0xffffff, alpha.saturating_add(22)),
                (1., 0xf7f9ff, alpha),
            ],
            tiny_skia::Transform::identity(),
        );
        self.c.outline(b, radius, WHITE, 209);
        self.c.outline(b.inset(1), radius - 1, WHITE, 93);
    }
}
fn art_back(c: &mut Canvas, solid: bool) {
    crate::art::wallpaper(c, solid)
}
