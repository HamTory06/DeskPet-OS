//! Plain-text messages and source inspection. No HTML interpretation or external launch.
use crate::draw::*;
use crate::input::Target;
use crate::model::{Action::*, Dialog, Json, Model};
use crate::view::View;
use serde_json::Value;

fn host(raw: &str) -> Option<&str> {
    if raw.len() > 4096
        || raw.chars().any(|c| {
            c.is_control()
                || c.is_whitespace()
                || c == '\\'
                || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
        })
    {
        return None;
    }
    let rest = raw
        .strip_prefix("https://")
        .or_else(|| raw.strip_prefix("http://"))?;
    let host = rest.split(['/', '?', '#']).next()?;
    if host.is_empty() || host.contains('@') || host.contains('%') || host.starts_with(':') {
        return None;
    }
    Some(host)
}
fn source_line(m: &Model, s: &Value) -> String {
    let domain = host(s.txt("url")).unwrap_or_default();
    let day = s.txt("published");
    let age = match s.txt("freshness") {
        "today" => "오늘",
        "recent" => "7일 이내",
        "older" => "7일보다 오래됨",
        "future" => "미래 날짜",
        _ => "날짜 미확인",
    };
    let age = m.tr(age);
    if day.is_empty() {
        format!("{domain} · {age}")
    } else {
        format!("{domain} · {day} · {age}")
    }
}
impl Model {
    // Use a one-based index into the latest assistant result that has sources.
    // A new result or mismatched URL invalidates an old selection.
    pub(crate) fn latest_source(&self, n: usize, url: &str) -> Option<(usize, usize)> {
        let index = n.checked_sub(1)?;
        let (row, message) = self
            .state
            .list("history")
            .iter()
            .enumerate()
            .rev()
            .find(|(_, m)| m.txt("role") == "assistant" && !m.list("sources").is_empty())?;
        let source = message.list("sources").get(index)?;
        (source.txt("url") == url && host(url).is_some()).then_some((row, index))
    }

    pub fn show_source(&mut self, row: usize, index: usize) {
        let Some(s) = self
            .state
            .list("history")
            .get(row)
            .and_then(|v| v.list("sources").get(index))
        else {
            return;
        };
        let url = s.txt("url");
        let Some(name) = host(url) else {
            self.warning("원문 주소를 확인할 수 없어요.");
            return;
        };
        let domain = match s.txt("domain_type") {
            "government" => "정부 도메인",
            "academic" => "학술 도메인",
            _ => "웹 문서",
        };
        let protocol = if url.starts_with("https:") {
            "HTTPS"
        } else {
            "보안 연결 아님"
        };
        let title = if s.txt("title").is_empty() {
            name
        } else {
            s.txt("title")
        };
        let body = format!(
            "{title}\n{}\n{} · {}\n\n{}\n\n{url}",
            source_line(self, s),
            self.tr(domain),
            self.tr(protocol),
            s.txt("text")
        );
        self.dialog = Some(Dialog::Info {
            title: "검색한 자료".into(),
            body,
            copy: self.simulator.then(|| url.to_owned()),
        });
        self.open_layer();
    }
}
impl View<'_> {
    fn reminder_prompts(&mut self, center: i32, y: i32) {
        let first = if self.m.parked_alerts.len() > 1 {
            ("모두 확인 요청", "os_control.ack_all")
        } else {
            ("알림 확인 요청", "os_control.ack_current")
        };
        for (i, (label, id)) in [first, ("미확인 개수", "os_status.alerts")]
            .into_iter()
            .enumerate()
        {
            if let Some(text) = self.m.command_example(id) {
                self.btn(
                    r(center - 208 + i as i32 * 214, y, 202, 49),
                    label,
                    "",
                    "quiet",
                    S("draft", text.into()),
                );
            }
        }
    }

    pub fn chat(&mut self) {
        let m = self.m;
        let body = self.window("모모와 대화", false);
        let mic = m.mic();
        let busy = m.busy();
        let blocked = m.state["notebookAvailable"].as_bool() == Some(false);
        if !m.parked_alerts.is_empty() {
            self.symbol(
                r(body.right() - 314, body.y - 54, 48, 48),
                "알림 다시 보기",
                "bell",
                "quiet",
                Do("return-alert"),
            );
            self.c.circle(
                (body.right() - 281) as f32,
                (body.y - 40) as f32,
                5.,
                WHITE,
                255,
            );
            self.c.circle(
                (body.right() - 281) as f32,
                (body.y - 40) as f32,
                3.5,
                RED,
                255,
            );
        }
        if mic || busy {
            let status = if mic {
                if m.audio.yes("capturing") {
                    "마이크 켜짐"
                } else {
                    "마이크 일시 정지"
                }
            } else {
                crate::art::mood_name(m.current_mood())
            };
            self.c.right(
                status,
                r(
                    body.right() - 435,
                    body.y - 53,
                    if m.parked_alerts.is_empty() { 176 } else { 114 },
                    46,
                ),
                16,
                true,
                if mic { RED } else { LINK },
            );
        }
        self.enabled(
            r(body.right() - 252, body.y - 54, 176, 48),
            if mic {
                "마이크 끄기"
            } else {
                "음성 대화"
            },
            if mic {
                "microphone-slash"
            } else {
                "microphone"
            },
            if mic { "recording" } else { "quiet" },
            Do(if mic { "voice-stop" } else { "voice" }),
            mic || (!busy && m.active_ai() == "openai"),
        );
        self.symbol(
            r(body.right() - 70, body.y - 54, 49, 48),
            "대화 비우기",
            "trash",
            "ghost",
            Do("clear"),
        );
        let rows = m.state.list("history");
        let offer_alert = !m.parked_alerts.is_empty()
            && !blocked
            && !m.search
            && !busy
            && !mic
            && m.chat.is_empty()
            && m.keyboard.is_none()
            && m.partial.is_empty();
        let prompts = offer_alert && !rows.is_empty();
        let area = r(
            body.x,
            body.y,
            body.w,
            if m.keyboard.is_some() && self.c.viewport.upright() {
                (self.c.viewport.keyboard().y - body.y - 10).max(1)
            } else {
                body.h
                    - if prompts {
                        164
                    } else if m.partial.is_empty() {
                        103
                    } else {
                        135
                    }
            },
        );
        if rows.is_empty() {
            self.c.icon(
                if m.search {
                    "magnifying-glass"
                } else if offer_alert {
                    "bell"
                } else {
                    "chat-circle-text"
                },
                area.cx() - 27,
                area.y + 57,
                55,
                BLUE,
            );
            self.c.center(
                if m.search {
                    "무엇을 찾아볼까요?"
                } else if offer_alert {
                    "알림을 어떻게 처리할까요?"
                } else {
                    "오늘은 무엇을 도와드릴까요?"
                },
                r(body.x, area.y + 120, body.w, 42),
                22,
                true,
                INK,
            );
            if offer_alert {
                self.reminder_prompts(area.cx(), area.y + 182);
            } else if blocked && !m.search {
                self.btn(
                    r(area.cx() - 97, area.y + 183, 194, 49),
                    "직접 검색",
                    "magnifying-glass",
                    "quiet",
                    Do("search-mode"),
                );
            } else {
                let picks = if m.search {
                    ["오늘 주요 뉴스", "내일 성남 날씨"]
                } else {
                    ["오늘 일정 알려줘", "5분 타이머 맞춰줘"]
                };
                for (i, p) in picks.into_iter().enumerate() {
                    self.btn(
                        r(area.cx() - 208 + i as i32 * 214, area.y + 182, 202, 49),
                        p,
                        "",
                        "",
                        S("suggest", p.into()),
                    );
                }
            }
        } else {
            let mut boxes = Vec::with_capacity(rows.len());
            let mut height = 15;
            self.c.literal = true;
            for (index, row) in rows.iter().enumerate() {
                let source: Vec<_> = row
                    .list("sources")
                    .iter()
                    .enumerate()
                    .filter(|(_, v)| host(v.txt("url")).is_some())
                    .collect();
                let text = row.txt("text");
                let maximum = 658.min(body.w - 60);
                let width = text
                    .lines()
                    .map(|s| self.c.width(s, 18, false))
                    .max()
                    .unwrap_or(0)
                    .saturating_add(36)
                    .clamp(if source.is_empty() { 100 } else { 590 }, maximum);
                let lines = self.c.wrap(text, 18, false, width - 32);
                let h = (lines.len().max(1) as i32) * 27
                    + 23
                    + if source.is_empty() {
                        0
                    } else {
                        36 + 54 * source.len() as i32
                    };
                boxes.push((
                    index,
                    row.txt("role") == "user",
                    width,
                    height,
                    h,
                    lines,
                    source,
                ));
                height += h + 11;
            }
            self.c.literal = false;
            let offset = self.scroll(area, "chat", height);
            for (index, mine, width, top, h, lines, source) in boxes {
                let b = r(
                    if mine {
                        body.right() - width - 20
                    } else {
                        body.x + 58
                    },
                    area.y + top - offset,
                    width,
                    h,
                );
                if b.clip(area).h == 0 {
                    continue;
                }
                if mine {
                    self.c.gradient(b, 17, 0x1476e8, 0x0965d4);
                    self.c.outline(b, 17, 0x134276, 40);
                } else {
                    let avatar = r(body.x + 15, b.y + 6, 34, 34);
                    self.c.gradient(avatar, 11, 0x202d40, 0x0c121b);
                    self.c
                        .rect(r(avatar.x + 8, avatar.y + 8, 4, 9), 2, 0x69f5de);
                    self.c
                        .rect(r(avatar.x + 22, avatar.y + 8, 4, 9), 2, 0x69f5de);
                    let mut smile = tiny_skia::PathBuilder::new();
                    let cx = avatar.cx() as f32;
                    let cy = avatar.cy() as f32;
                    smile.move_to(cx - 5., cy + 5.);
                    smile.quad_to(cx, cy + 10., cx + 5., cy + 5.);
                    self.c.stroke(
                        &smile.finish().unwrap(),
                        0x69f5de,
                        2.,
                        255,
                        tiny_skia::Transform::identity(),
                    );
                    self.c.tint(b.shift(0, 1), 17, 0x233057, 13);
                    self.c.rect(b, 17, WHITE);
                    self.c.outline(b, 17, 0x475978, 40);
                }
                self.c.literal = true;
                for (n, s) in lines.iter().enumerate() {
                    let y = b.y + 10 + 27 * n as i32;
                    if y >= area.bottom() {
                        break;
                    }
                    self.c.left(
                        s,
                        r(b.x + 16, y, b.w - 32, 27),
                        18,
                        false,
                        if mine { WHITE } else { INK },
                    );
                }
                self.c.literal = false;
                if !source.is_empty() {
                    let y = b.y + 15 + lines.len() as i32 * 27;
                    self.c.left(
                        &m.fill("검색 출처 · {0}건", &[&source.len().to_string()]),
                        r(b.x + 16, y, b.w - 32, 29),
                        17,
                        true,
                        if mine { WHITE } else { LINK },
                    );
                    for (i, (source_index, item)) in source.iter().enumerate() {
                        let a = r(b.x + 16, y + 35 + i as i32 * 54, b.w - 32, 47);
                        let label = m.fill("출처 {0}", &[host(item.txt("url")).unwrap()]);
                        self.btn(
                            a,
                            &source_line(m, item),
                            "caret-right",
                            "quiet",
                            Source(index, *source_index),
                        );
                        if let Some(target) = self.l.hits.last_mut() {
                            if target.act == Source(index, *source_index) {
                                target.label = label
                            }
                        }
                    }
                }
            }
            self.end_scroll();
            if prompts {
                self.reminder_prompts(area.cx(), area.bottom() + 6);
            }
        }
        if !m.partial.is_empty() {
            self.c.left(
                &m.partial,
                r(body.x + 20, area.bottom(), body.w - 40, 31),
                17,
                true,
                LINK,
            )
        }
        let cfg = m.config();
        let key = cfg.txt("provider");
        let hint = if m.search {
            let provider = if key == "auto" {
                "Tavily → Exa → Firecrawl"
            } else {
                crate::settings::provider(key)
            };
            m.fill("직접 검색 · {0} · 검색어 전송 전 확인", &[provider])
        } else if blocked {
            "수첩 사용 중지 · 직접 검색에서 공개 자료를 조회할 수 있어요.".into()
        } else if m.embedded_chat() {
            m.tr(if m.busy() {
                "내장 AI · 처음 답할 때는 모델을 불러오는 시간이 필요해요."
            } else {
                "내장 AI · 이 기기에서 대화해요. 외부 검색은 따로 확인해요."
            })
            .to_owned()
        } else if cfg.yes("share") {
            format!(
                "{} · {}",
                crate::connection::display_provider(m.active_ai()),
                m.tr("선택한 AI에 대화 요청을 보내요.")
            )
        } else {
            "기기 내 대화 · 수첩, 알림, 타이머를 쓸 수 있어요.".into()
        };
        self.c.tint(
            r(body.x + 19, body.bottom() - 102, body.w - 38, 1),
            0,
            0x425571,
            34,
        );
        self.c.icon(
            if m.search {
                "magnifying-glass"
            } else if m.embedded_chat() {
                "cpu"
            } else if cfg.yes("share") {
                "waveform"
            } else {
                "shield-check"
            },
            body.x + 21,
            body.bottom() - 92,
            18,
            if cfg.yes("share") { LINK } else { 0x16735b },
        );
        let size = (13..=15)
            .rev()
            .find(|&n| self.c.width(&hint, n, false) <= body.w - 68)
            .unwrap_or(13);
        self.c.left(
            &hint,
            r(body.x + 47, body.bottom() - 101, body.w - 68, 36),
            size,
            false,
            HINT,
        );
        let y = body.bottom() - 65;
        let ready = !m.waiting("chat") && !m.waiting("search");
        self.enabled(
            r(body.x + 20, y, 108, 49),
            "검색",
            "magnifying-glass",
            if m.search { "primary" } else { "quiet" },
            Do("search-mode"),
            !mic && !busy && ready,
        );
        let message = r(body.x + 136, y, body.w - 294, 49);
        self.group(message);
        let placeholder = if mic {
            "음성 대화 중"
        } else if m.search {
            "공개 정보 검색"
        } else {
            "메시지를 입력하세요"
        };
        self.c.literal = !m.chat.is_empty();
        self.c.left(
            if m.chat.is_empty() {
                placeholder
            } else {
                &m.chat
            },
            r(message.x + 12, message.y + 4, message.w - 71, message.h - 8),
            17,
            false,
            if m.chat.is_empty() { HINT } else { INK },
        );
        self.c.literal = false;
        if !mic && !busy && ready {
            self.hit(
                r(message.x, message.y, message.w - 54, message.h),
                "메시지",
                Entry(Target::Chat),
            );
            self.symbol(
                r(message.right() - 53, y, 51, 49),
                "메시지 터치 키보드",
                "keyboard",
                "ghost",
                Entry(Target::Chat),
            );
        }
        self.enabled(
            r(body.right() - 146, y, 126, 49),
            if busy {
                "중지"
            } else if m.search {
                "검색하기"
            } else {
                "보내기"
            },
            if busy { "stop" } else { "arrow-up" },
            if busy { "recording" } else { "primary" },
            Do(if busy { "stop" } else { "send" }),
            busy || (!mic && ready),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn addresses_are_text_only_and_hide_credentials() {
        for u in [
            "file:///etc/passwd",
            "javascript:void(0)",
            "https://other.example@a.test/news",
            "https://@a.test/",
            "https://a.test\\x",
            "https://a.test\nnext",
        ] {
            assert!(host(u).is_none())
        }
        assert_eq!(host("https://example.org/help"), Some("example.org"));
    }
}
