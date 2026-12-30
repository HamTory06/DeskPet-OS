//! Agent tools are projected from the same allowlist enforced by the service.
use super::{catalog::SECTIONS, policy, Language, MAX_ID, MOODS};
use serde_json::{json, Value};
pub fn tools(language: &str) -> Value {
    let lang = Language::select(language);
    let sections = SECTIONS.iter().map(|e| e.name).collect::<Vec<_>>();
    let actions = policy::controls().map(|e| e.name).collect::<Vec<_>>();
    let screens = policy::screens().map(|e| e.name).collect::<Vec<_>>();
    let status=lang.text([
        "모모 기기에서 요청한 상태 한 항목만 읽습니다. capabilities는 모모가 할 수 있는 일, alerts는 미확인 건수와 숫자 ID만 최대 20개 반환합니다. ack에는 해당 ID 하나만 쓰세요. IP·SSID·키·알림 본문·수첩 내용은 비공개입니다. 일정·메모 조회와 공개 검색은 전용 도구를 사용하세요.",
        "Read only the requested device section. Use capabilities for available actions and alerts for the pending count and up to 20 numeric IDs only. Pass one current ID to ack. Never disclose IPs, SSIDs, keys, reminder text or notebook contents. Use separate planner and search tools.",
        "依頼された端末情報のみを照会します。capabilities は機能一覧、alerts は未確認件数と数値IDのみ最大20件です。ack には対象のIDを1件だけ指定します。IP、SSID、鍵、通知本文や手帳内容は開示禁止です。手帳と公開検索には専用ツールを使います。",
        "仅查询指定的设备状态。capabilities 列出功能，alerts 只返回未确认数量和最多20个数字 ID。ack 仅使用当前一个 ID。不披露 IP、SSID、密钥、提醒正文或记事本内容。日程和公开搜索请使用专用工具。",
    ]);
    let status = format!(
        "{status} {}",
        lang.text([
            "display에서 현재 해상도와 화면 비율, 지원 목록을 조회합니다.",
            "Use display for the current resolution, aspect ratio and supported modes.",
            "display で現在の解像度、縦横比、対応モードを確認します。",
            "使用 display 查询当前分辨率、宽高比和支持的模式。",
        ])
    );
    let control=lang.text([
        "사용자가 직접 요청한 일상 작업 한 건만 수행합니다. 설정 화면, 저장되는 설정, 자격 증명과 승인은 사용자 전용입니다. 조회는 os_status, 수첩의 실제 저장과 수정은 전용 수첩 도구를 사용하세요. 창을 여는 것과 저장은 다릅니다. 기기의 결과를 받기 전에 완료로 말하지 마세요.",
        "Perform one explicitly requested everyday action. Settings pages, saved preferences, credentials and approvals are user-only. Use os_status to read state and notebook tools for writes. Opening an editor does not save anything. Wait for the device receipt.",
        "本人が依頼した日常操作を1件だけ実行します。設定画面、設定の変更、認証情報と承認は本人専用です。状態はos_statusで、保存や編集は手帳ツールで行い、結果を待ってください。編集画面を開いても保存されません。",
        "仅执行用户明确要求的一项日常操作。设置页面、保存的设置、凭据和审批仅限本人。查询用os_status，写入用记事本工具。打开编辑器不会保存记录。等待设备返回结果。"
    ]);
    let value = lang.text([
        "아래 목록에 없는 작업에는 value를 생략하고 비밀 값, 주소, 명령을 보내지 마세요.",
        "Omit value for other actions. Never send secrets, URLs or commands.",
        "以下以外の操作ではvalueを省略し、機密情報やURLを送らないでください。",
        "其他操作不传value，不要发送密钥、网址或命令。",
    ]);
    let desc=format!("{value}\nopen: {}\nmood: {}\nnew_entry: event | task | note | memory | alarm | timer | briefing\nview_entry, ack: ID 1-{MAX_ID}; ack_current: only if one pending; ack_all: all pending with approval\nview_day: YYYY-MM-DD | today | tomorrow | yesterday\nfind_entries, find_capability: query (1-80)\nmaximize, minimize, restore_window, close_window: chat | planner\nscroll_up, scroll_down: chat | planner | capabilities\nshow_source, copy_source: 1-based source number 1-20, never a URL",screens.join(", "),MOODS.join(", "));
    json!([
        {"type":"function","name":"os_status","description":status,"parameters":{
            "type":"object","additionalProperties":false,"required":["section"],
            "properties":{"section":{"type":"string","enum":sections}}}},
        {"type":"function","name":"os_control","description":control,"parameters":{
            "type":"object","additionalProperties":false,"required":["action"],
            "properties":{"action":{"type":"string","enum":actions},"value":{"description":desc,"anyOf":[
                {"type":"integer","minimum":0,"maximum":MAX_ID},
                {"type":"string","minLength":1,"maxLength":80}
            ]}}
        }}
    ])
}
