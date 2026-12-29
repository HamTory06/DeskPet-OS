//! Offline render adapter. Fixtures stay isolated from service sessions and on-device storage.
use crate::book::{Draft, Picker};
use crate::draw::Canvas;
use crate::input::{Editor, Lang, Target};
use crate::model::{Json, Layout, Model, Page};
use crate::view::View;
use chrono::{DateTime, NaiveDate};
use serde_json::{json, Value};
use std::path::Path;

pub(crate) fn data(simulator: bool) -> Value {
    json!({
        "version":"1.0","simulator":simulator,"setup":true,"online":true,"phase":"idle",
        "voice":false,"busy":false,"cameraActive":false,"notebookAvailable":true,
        "config":{"volume":28,"brightness":80,"audio":true,"alerts":true,"rotation":90,
                  "mic":false,"camera":false,"share":false,"openai":false,"provider":"auto",
                  "reduceMotion":false,"reduceTransparency":false,"servers":[]},
        "health":{"memory":34,"storage":18,"uptime":900},
        "history":[
            {"role":"user","text":"내일 오후 3시에 거래처 미팅 등록해줘."},
            {"role":"assistant","text":"내일 오후 3시 거래처 미팅을 등록했어요."},
            {"role":"user","text":"그거 30분 전에 알려줘."},
            {"role":"assistant","text":"내일 오후 3시 거래처 미팅 · 일정 수정했어요. 내일 오후 2시 30분에 알려드릴게요."}
        ],
        "items":[
            {"kind":"event","id":1,"rev":1,"title":"오전 회의","at":"2026-12-28T10:30","lead":10,"repeat":"none","done":false},
            {"kind":"task","id":2,"rev":1,"title":"회의 자료 검토","at":"2026-12-28T14:00","lead":-1,"repeat":"none","done":false},
            {"kind":"alarm","id":3,"rev":1,"title":"산책할 시간","at":"2026-12-28T18:00","lead":0,"repeat":"daily","done":false},
            {"kind":"event","id":4,"rev":2,"title":"거래처 미팅","at":"2026-12-29T15:00","lead":30,"repeat":"none","done":false},
            {"kind":"note","id":5,"rev":1,"title":"주말에 읽을 책","at":"","lead":-1,"repeat":"none","done":false}
        ],
        "alerts":[],"pending":null,
    })
}
pub(crate) fn scene(name: &str, simulator: bool) -> Result<Model, String> {
    let mut m = Model::new(simulator);
    m.state = data(simulator);
    let (name, tag) = ["zh-CN", "en", "ja", "ko"]
        .into_iter()
        .find_map(|tag| name.strip_suffix(&format!("-{tag}")).map(|n| (n, tag)))
        .unwrap_or((name, "ko"));
    m.state["config"]["language"] = json!(tag);
    m.state["capabilities"] = deskpet_system::catalog(tag);

    if tag != "ko" {
        let (items, chat) = match tag {
            "en" => (
                [
                    "Morning meeting",
                    "Review meeting notes",
                    "Time for a walk",
                    "Client meeting",
                    "Reading list",
                ],
                [
                    "Schedule a client meeting tomorrow at 3 pm.",
                    "Client meeting saved for tomorrow at 3 pm.",
                    "Remind me 30 minutes before.",
                    "I updated the meeting. Your reminder is set for 2:30 pm.",
                ],
            ),
            "ja" => (
                [
                    "朝の会議",
                    "会議資料の確認",
                    "散歩の時間",
                    "取引先との打ち合わせ",
                    "週末の読書リスト",
                ],
                [
                    "明日の午後3時に打ち合わせを登録して。",
                    "明日の午後3時に打ち合わせを登録しました。",
                    "30分前に知らせて。",
                    "予定を更新しました。午後2時30分にお知らせします。",
                ],
            ),
            _ => (
                ["早会", "核对会议资料", "散步时间", "客户会议", "周末书单"],
                [
                    "明天下午3点安排客户会议。",
                    "已添加明天下午3点的客户会议。",
                    "提前30分钟提醒我。",
                    "已更新会议，明天下午2点30分提醒你。",
                ],
            ),
        };
        for (i, text) in items.iter().enumerate() {
            m.state["items"][i]["title"] = json!(text)
        }
        for (i, text) in chat.iter().enumerate() {
            m.state["history"][i]["text"] = json!(text)
        }
    }
    m.time = DateTime::parse_from_rfc3339("2026-12-28T09:41:00+09:00").unwrap();
    let profile = match name {
        "oauth" | "gateway" | "headers" => "gateway",
        "ai-openbot" | "openbot" | "ai-local" | "ai-local-ready" | "local-home" | "local-chat" | "local-wait" => "openbot",
        "claude" | "gemini" | "lmstudio" | "ollama" => name,
        _ => "openai",
    };
    let presets:Vec<Value>=crate::connection::PROFILES.iter().map(|(key,_)|{
        let (id,url,kind,header)=match *key{
            "claude"=>("claude-sonnet-5-6","https://api.anthropic.com/v1","api_key","x-api-key"),
            "gemini"=>("gemini-helium","https://generativelanguage.googleapis.com/v1beta/openai","api_key","bearer"),
            "lmstudio"=>("","http://127.0.0.1:1234/v1","none","bearer"),
            "ollama"=>("","http://127.0.0.1:11434/v1","none","bearer"),
            "openbot"=>("auto",crate::connection::openbot::LOCAL,"api_key",crate::connection::openbot::HEADER),
            "gateway"=>("","",if name=="oauth"{"oauth"}else{"api_key"},"bearer"),
            _=>("gpt-realtime-2.1-mini","https://api.openai.com/v1","api_key","bearer"),
        };
        json!({"provider":key,"model":id,"base_url":url,"auth":kind,"header":header,"key_set":false,
               "headers":[],"client_id":"","device_url":"","token_url":"","scope":"","oauth_connected":false})
    }).collect();
    let selected = presets
        .iter()
        .find(|p| p.txt("provider") == profile)
        .unwrap()
        .clone();
    m.state["config"]["profiles"] = json!(presets);
    m.state["config"]["ai"] = selected;
    if matches!(name, "ai-local" | "ai-local-ready" | "local-home" | "local-chat" | "local-wait") {
        m.state["config"]["embeddedAssistant"] = json!(true);
        let ready = name != "ai-local";
        if name.starts_with("local-") {
            m.state["online"] = json!(false);
            m.state["history"] = json!([]);
            m.state["busy"] = json!(name == "local-wait");
            m.state["phase"] = json!(if name == "local-wait" { "thinking" } else { "idle" });
        }
        m.state["config"]["ai"]["on_device"] = json!(ready);
        m.state["config"]["ai"]["key_set"] = json!(ready);
        m.state["config"]["share"] = json!(ready);
        m.state["config"]["profiles"][6] = m.state["config"]["ai"].clone();
    }
    m.ai.sync(&m.state["config"]);
    if name == "headers" {
        m.ai.headers.push(crate::connection::CustomHeader {
            name: "X-Client".into(),
            ..Default::default()
        });
        m.scroll.insert("ai", i32::MAX / 2);
    }
    if name == "oauth" {
        m.scroll.insert("ai", i32::MAX / 2);
    }
    m.now = 1000;
    m.page = match name {
        "control_center" | "control" => Page::Control,
        "capabilities" | "abilities" => Page::Abilities,
        "welcome" | "start" => Page::Welcome,
        "face" | "idle" => Page::Face,
        "dock" | "local-home" => {
            m.set_dock(true);
            Page::Face
        }
        "settings" | "display" | "aspect" => {
            m.tab = "display";
            Page::Settings
        }
        "privacy" => {
            m.tab = "privacy";
            Page::Settings
        }
        "voice" | "connections" | "search" | "health" | "system" | "gateway" | "headers"
        | "claude" | "gemini" | "oauth" | "lmstudio" | "ollama" | "ai-openbot" | "openbot"
        | "ai-local" | "ai-local-ready" => {
            m.tab = match name {
                "search" => "search",
                "health" => "health",
                "system" => "system",
                _ => "voice",
            };
            Page::Settings
        }
        "wifi" => Page::Wifi,
        "api" => Page::Api,
        "book" => Page::Book,
        "editor" | "calendar" => {
            let mut record = Draft::blank("event", &m);
            record.day = Some(NaiveDate::from_ymd_opt(2026, 12, 29).unwrap());
            record.title = m.state["items"][3].txt("title").into();
            record.minutes = Some(900);
            record.lead = 30;
            m.book.draft = Some(record);
            if name == "calendar" {
                m.book.picker = Some(Picker::Calendar(
                    NaiveDate::from_ymd_opt(2026, 12, 1).unwrap(),
                ))
            }
            Page::Book
        }
        "chat" | "local-chat" | "local-wait" => Page::Chat,
        "keyboard" => {
            let (value, mode) = match tag {
                "en" => ("Momo", Lang::Latin),
                "ja" => ("もも", Lang::Hiragana),
                "zh-CN" => ("", Lang::Pinyin),
                _ => ("모모야", Lang::Korean),
            };
            let mut editor = Editor::new(Target::Title, "수첩 내용", value, 240, mode, false);
            if tag == "zh-CN" {
                for ch in "nihao".chars() {
                    editor.perform(crate::input::Key::Char(ch));
                }
            }
            m.keyboard = Some(editor);
            Page::Book
        }
        "permissions" | "confirm" => {
            let (title,detail)=match tag{
                "en"=>("Allow this change?","Alarm · Bring an umbrella · 2026-12-29 08:00\nBased on the current check. No automatic recheck.\n\nSample · Rain forecast for Seongnam\nSend the displayed item, result and reference to OpenAI."),
                "ja"=>("手帳の変更を許可しますか？","アラーム · 傘を持つ · 2026-12-29 08:00\n現在の予報に基づきます。自動再検索は行いません。\n\nテスト資料 · 城南の降雨予報\n表示した項目、処理結果、番号をOpenAIに送ります。"),
                "zh-CN"=>("允许修改记事本吗？","闹钟 · 带伞 · 2026-12-29 08:00\n基于当前预报。不会自动再次查询。\n\n模拟资料 · 城南降雨预报\n将向 OpenAI 发送所示项目、结果和编号。"),
                _=>("수첩 변경을 허용할까요?","알람 · 우산 챙기기 · 2026-12-29 08:00 · 정각\n지금 조회한 자료 기준이며 이후 자동 재검색은 없어요.\n\n모의 자료 · 내일 성남시 비 예보\n화면에 표시한 항목과 처리 결과, 번호를 OpenAI에 보내요."),
            };
            m.pending = Some(
                json!({"id":"fixture","title":title,"kind":"write","detail":detail,
                  "expires":m.time.timestamp()+89}),
            );
            Page::Chat
        }
        "alert" => {
            m.alert = Some(
                json!({"id":"alarm-test","title":m.state["items"][3]["title"],"at":"2026-12-29T15:00"}),
            );
            Page::Face
        }
        "housing" => {
            m.preview = 2;
            Page::Housing
        }
        "touch" => Page::Check,
        key => {
            let Some(n) = crate::art::MOODS.iter().position(|p| p.0 == key) else {
                return Err("알 수 없는 미리 보기 화면이에요.".into());
            };
            m.preview = n;
            Page::Preview
        }
    };
    m.now = 1600;
    let mood = m.current_mood().to_owned();
    m.motion.advance(1000, &mood, 0.5, false);
    m.motion.advance(m.now, &mood, 0.5, false);
    Ok(m)
}
/// Render a named, credential-free sample without constructing a native window.
pub fn render_png(scene_name: &str, path: &Path, simulator: bool) -> Result<(), String> {
    render_sized(scene_name, path, simulator, 800, 480)
}
/// Use the same physical pixel rasterizer as a Wayland or Win32 window.
pub fn render_sized(
    scene_name: &str,
    path: &Path,
    simulator: bool,
    width: u32,
    height: u32,
) -> Result<(), String> {
    if !deskpet_system::valid_mode(&format!("{width}x{height}")) {
        return Err("해상도를 확인해 주세요.".into());
    }
    let mut c = Canvas::new()?;
    c.resize(width, height)?;
    let mut m = scene(scene_name, simulator)?;
    m.state["displayInfo"] = json!({"width":width,"height":height,
        "output":if simulator {"Window"}else if (width,height)==(800,480){"DSI-1"}else{"HDMI-A-1"},
        "kind":if simulator {"window"}else if (width,height)==(800,480){"dsi"}else{"hdmi"},
        "fallback":false,"modes":["800x480","1024x600","1280x720","1920x1080","1024x768","1280x800","1280x1024","1920x800","480x800","720x1280","1024x1024"],"outputs":["dsi","hdmi"]});
    m.state["config"]["displayMode"] = json!("auto");
    m.state["config"]["displayOutput"] = json!("auto");
    if scene_name.split('-').next() == Some("aspect") {
        m.dispatch(crate::model::Action::Do("displayAspect"));
        m.now += 500;
    }
    let mut l = Layout::default();
    View {
        m: &m,
        c: &mut c,
        l: &mut l,
    }
    .paint();
    c.image
        .save_png(path)
        .map_err(|_| "화면 미리 보기를 저장하지 못했어요.".into())
}
