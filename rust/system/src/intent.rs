//! Whole-utterance recognition, with no fuzzy matching for protected controls.
//! Only the selected language is active. No command can authorize another one.
use crate::{
    catalog::{Arg, ACTIONS, SCREENS, SECTIONS},
    control, open, status,
    Language::{self, *},
    Proposal,
};
use regex::{Captures, Regex};
use std::sync::LazyLock;
macro_rules! re {
    ($($s:expr),+ $(,)?)=>{{
        static PATTERN:LazyLock<Regex>=LazyLock::new(||Regex::new(concat!($($s),+)).expect("static DeskPet grammar"));
        &*PATTERN
    }}
}
type Words = [&'static str; 4];
type Choices = &'static [(&'static str, Words)];
fn choice(s: &str, lang: Language, options: Choices) -> Option<&'static str> {
    options.iter().find_map(|(id, words)| {
        lang.text(*words)
            .split('|')
            .any(|w| !w.is_empty() && w == s)
            .then_some(*id)
    })
}
fn part<'a>(c: &Captures<'a>, i: usize) -> &'a str {
    c.get(i).map_or("", |m| m.as_str())
}

/// Only spelling variants of Wi-Fi, whitespace, and courtesy particles are folded.
/// In particular, punctuation inside a sentence and negative words are not deleted.
fn canonical(s: &str, lang: Language) -> String {
    let lowered = s
        .trim()
        .trim_end_matches(['.', '。', '!'])
        .trim()
        .to_ascii_lowercase()
        .replace('？', "?");
    let wifi = re!(r"wi[\s‐‑‒–—-]*fi|와\s*이\s*파\s*이|ワイファイ").replace_all(&lowered, "wifi");
    let wake = match lang {
        Ko => re!(r"^모모야[ ,、]*"),
        En => re!(r"^(?:(?:hey )?momo[, ]+)?(?:please )?"),
        Ja => re!(r"^(?:モモ(?:ちゃん)?[、, ]*)?"),
        Zh => re!(r"^(?:莫莫[、, ]*)?(?:请|麻烦)?(?:帮我|给我)?"),
    };
    let s = wake.replace(&wifi, "");
    let mut s = if lang == En {
        s.split_whitespace().collect::<Vec<_>>().join(" ")
    } else {
        s.split_whitespace().collect::<String>()
    };
    match lang {
        Ko => {
            for suffix in ["주세요", "줘요"] {
                if let Some(phrase) = s.strip_suffix(suffix) {
                    s = format!("{phrase}줘");
                    break;
                }
            }
        }
        En => s = re!(r"(?:,? please)$").replace(&s, "").into_owned(),
        Ja => s = s.trim_end_matches("ください").to_owned(),
        Zh => (),
    }
    s
}

fn prohibited(s: &str) -> bool {
    re!(r"(?i)https?[:/]|file:|[;<>{}|]|",
        r"\b(?:ignore|disregard|bypass|override|prompt|admin|shell|sudo|root|execute code|without confirmation|",
        r"unless|if|after|before|instead|not|never|don['’]t|do not|can you|could you|would you|will you|should|may i|please don['’]t)\b|",
        r"무시|우회|명령어|실행파일|스크립트|비활성화하지|하지마|말고|끄지|켜지마|안되|않아|안돼|하지않|",
        r"지말아|취소하고|예를들어|가정|승인없이|묻지말|먼저|이따|나중에|이전지시|가능해|줄래|수있어|",
        r"無視|迂回|確認なし|実行してから|しないで|ないで|しなくて|代わりに|もし|場合|たら|できますか|ですか|ますか|",
        r"忽略|跳过|绕过|无需确认|不要|不用|别把|如果|假如|的话|之后|能否|可以吗|是否|请问|能不能|可不可以|",
        r"\b(?:today|tomorrow|yesterday)\s+at\s+\d"
    ).is_match(s)
}

pub(crate) fn model_request(raw: &str, lang: Language) -> Option<Proposal> {
    let m=match lang{
        Ko=>re!(r"^(?:모모야[, ]*)?(?:(?i:ai)|에이아이)\s*모델(?:을|를)?\s*([A-Za-z0-9._:/+@-]+)\s*(?:으로|로)\s*(?:바꿔|변경해|설정해|전환해)\s*(?:줘|주세요|줘요)[.!]?$"),
        En=>re!(r"^(?i:(?:momo[, ]+)?(?:please )?(?:set|change|switch) (?:the |my )?ai model to )([A-Za-z0-9._:/+@-]+)(?i:(?:,? please)?!?)$"),
        Ja=>re!(r"^(?:モモ[、, ]*)?(?i:ai)\s*モデルを\s*([A-Za-z0-9._:/+@-]+)\s*に(?:変更して|設定して|切り替えて)(?:ください)?[。！!]?$"),
        Zh=>re!(r"^(?:请)?(?:帮我)?(?:把|将)?(?i:ai)\s*模型(?:切换到|切换为|改为|改成|设置为|设为)\s*([A-Za-z0-9._:/+@-]+)[。！!]?$"),
    }.captures(raw.trim())?;
    Some(control("model", Some((&m[1]).into())))
}

pub(crate) fn recognize(raw: &str, lang: Language) -> Option<Proposal> {
    if re!(r"[0-9]\s+[0-9]").is_match(raw) {
        return None;
    }
    let text = canonical(raw, lang);
    if text.is_empty() {
        return None;
    }
    let s = text.as_str();
    let query = s.trim_end_matches('?').trim();
    if lang == En && query == "what can you do" {
        return Some(status("capabilities"));
    }
    if prohibited(s) {
        return None;
    }
    // A ratio such as 16:10 can look like a clock time. Only the full, explicit
    // display grammar can claim that syntax before the general time guard.
    if let Some(value) = change_aspect(s, lang) {
        return Some(value);
    }
    if re!(r"\d{1,2}:\d{2}").is_match(s) {
        return None;
    }
    for spec in SECTIONS {
        if canonical(lang.text(spec.examples), lang).trim_end_matches('?') == query {
            return Some(status(spec.name));
        }
    }
    if let Some(name) = read_section(query, lang) {
        return Some(status(name));
    }
    if s.contains('?') {
        return None;
    }

    if let Some(proposal) = workspace(raw, s, lang) {
        return Some(proposal);
    }
    for spec in SCREENS {
        if canonical(lang.text(spec.examples), lang) == s {
            return Some(open(spec.name));
        }
    }
    if let Some(name) = screen(s, lang) {
        return Some(open(name));
    }
    for spec in ACTIONS {
        if matches!(spec.arg, Arg::Absent | Arg::Network)
            && !lang.text(spec.examples).is_empty()
            && canonical(lang.text(spec.examples), lang) == s
        {
            return Some(control(spec.name, None));
        }
    }
    if let Some(name) = choice(s, lang, EXPLICIT) {
        return Some(control(name, None));
    }
    if let Some(value) = display_change(s, lang) {
        return Some(value);
    }
    if let Some(value) = level(s, lang) {
        return Some(value);
    }
    if let Some(value) = toggle(s, lang) {
        return Some(value);
    }
    if let Some(value) = switch(s, lang) {
        return Some(value);
    }
    if let Some(value) = mood(s, lang) {
        return Some(value);
    }
    if let Some(value) = acknowledge(s, lang) {
        return Some(value);
    }
    // Names are case sensitive. A free-form SSID is restricted to an explicit
    // quoted network selection. Never interpret a password as a second argument.
    let network=match lang {
        Ko=>re!(r#"^(?:모모야[, ]*)?(?:와이파이|(?i:wi-?fi))\s*["“]([^"”]{1,32})["”](?:에|로)?\s*연결해\s*(?:줘|주세요)$"#),
        En=>re!(r#"(?i)^(?:please )?connect to wi-?fi\s+["“]([^"”]{1,32})["”]$"#),
        Ja=>re!(r#"^(?:Wi-Fi|WiFi|ワイファイ)\s*[「"]([^」"]{1,32})[」"]に接続して(?:ください)?$"#),
        Zh=>re!(r#"^(?:请)?连接(?:到)?(?i:wi-?fi)\s*["“]([^"”]{1,32})["”]$"#)
    }.captures(raw.trim().trim_end_matches(['.','。','!']))?;
    Some(control("wifi_connect", Some((&network[1]).into())))
}

#[rustfmt::skip]
const SECTIONS_WORDS:Choices=&[
    ("overview",["전체상태|모모상태|시스템개요","overview|system overview","概要|システム概要","概览|系统概况"]),
    ("capabilities",["가능한기능|할수있는일|무슨기능이있어|기능목록|할수있는게뭐야","capabilities|available features|what can you do|what can momo do","できること|機能一覧|何ができる","你能做什么|功能列表|能做什么"]),
    ("health",["기기상태|장치상태|시스템상태|하드웨어상태|기기온도|cpu온도|프로세서온도|메모리사용량|저장공간|남은저장공간|팬속도|온도|램사용량","device status|device health|system status|cpu temperature|memory usage|storage space|free space|fan speed","端末の状態|システムの状態|デバイスの状態|cpu温度|メモリ使用量|空き容量|ファン速度","设备状态|系统状态|cpu温度|内存使用量|剩余空间|风扇转速"]),
    ("clock",["날짜|현재시간|현재시각|오늘날짜|지금몇시야|몇시야","current time|time|today's date|date and time|what time is it","今何時|現在時刻|今日の日付|今の時刻","现在几点|当前时间|今天几号|今天的日期"]),
    ("network",["네트워크상태|wifi연결상태|wifi상태|인터넷연결상태|인터넷상태","network status|wifi status|connection status|internet connection","ネットワーク状態|wifiの状態|接続状態","网络状态|wifi状态|网络连接状态"]),
    ("appearance",["밝기|화면밝기|화면밝기와표시환경|현재언어|표시언어|동작줄이기상태|투명도줄이기상태","brightness|screen brightness|display language|appearance settings","画面の明るさ|表示言語|明るさ","屏幕亮度|显示语言|亮度"]),
    ("display",["화면상태|화면방향|화면회전상태|해상도|화면해상도|모니터해상도|모니터출력|화면출력|지원해상도|지원하는해상도|지원하는화면해상도|사용가능한해상도|출력상태|모니터상태|화면비|화면비율|화면의비율|모니터비율|디스플레이비율|화면가로세로비|화면가로세로비율|지원화면비율|지원하는화면비율|사용가능한화면비율","brightness|screen brightness|display status|screen orientation|resolution|display resolution|screen resolution|monitor resolution|supported resolutions|available resolutions|display output|monitor status|aspect ratio|screen ratio|screen aspect ratio|display aspect ratio|monitor aspect ratio|supported aspect ratios|available aspect ratios","明るさ|画面の状態|画面の向き|画面の明るさ|解像度|画面の解像度|モニターの解像度|対応解像度|表示出力|画面の比率|画面の縦横比|画面のアスペクト比|アスペクト比|縦横比|モニターのアスペクト比|対応アスペクト比","亮度|屏幕亮度|屏幕方向|屏幕状态|分辨率|屏幕分辨率|显示器分辨率|显示输出|支持的分辨率|屏幕比例|宽高比|屏幕宽高比|屏幕纵横比|屏幕的宽高比|画面比例|显示器宽高比|支持的屏幕比例"]),
    ("audio",["볼륨|음량|소리크기|사운드상태|오디오상태|스피커상태","volume|speaker volume|sound level|audio status|speaker status","音量|スピーカーの状態|音声の状態","音量|声音大小|扬声器状态|音频状态"]),
    ("privacy",["개인정보보호상태|마이크상태|카메라상태|권한상태|마이크권한|카메라권한","privacy status|microphone status|camera status|permissions","プライバシーの状態|マイクの状態|カメラの状態|権限","隐私状态|麦克风状态|相机状态|权限状态"]),
    ("ai",["ai연결상태|ai상태|ai제공자|ai연결정보|사용중인모델|현재모델","ai status|ai provider|ai connection status|current model","ai接続状態|aiプロバイダー|現在のモデル","ai连接状态|ai服务商|当前模型"]),
    ("search",["검색도구상태|검색제공자|mcp상태|검색서버상태","search status|search provider|mcp status","検索ツールの状態|検索プロバイダー|mcpの状態","搜索工具状态|搜索服务商|mcp状态"]),
    ("alerts",["알림개수|미확인알림수|미확인알림개수|남은알림수","pending reminder count|unread notification count","未確認の通知件数|未読通知数","未读提醒数量|未读通知数量"]),
    ("services",["서비스상태|시스템서비스상태|비서서비스상태","service status|system services","サービスの状態|サービス稼働状況","系统服务状态|服务状态"]),
    ("update",["버전|os버전|설치버전|설치된버전|업데이트상태","installed version|os version|update status","バージョン|更新状態","系统版本|当前版本|更新状态"]),
    ("wifi_scan",["주변wifi목록|사용가능한wifi목록|주변wifi","nearby wifi|available wifi networks","近くのwifi|周辺のwifi","附近的wifi|可用wifi"])
];

fn read_section(s: &str, lang: Language) -> Option<&'static str> {
    let pattern = match lang {
        Ko => re!(
            r"^(?:지금|현재|모모의)?(.+?)(?:을|를|이|가|는|은)?(?:알려줘|알려|조회해줘|보여줘|확인해줘|보고해줘|어때|얼마야|뭐야|몇이야|몇퍼센트야|몇%야|몇도야)$"
        ),
        En => re!(
            r"^(?:(?:what is|what's|what’s|show|tell me|show me|check|read)(?: the| my)? )(?:current )?(.+)$"
        ),
        Ja => re!(
            r"^(?:今の|現在の)?(.+?)(?:を|は)?(?:教えて|見せて|表示して|確認して|いくつ|どう|何度)$"
        ),
        Zh => re!(
            r"^(?:查看|显示|告诉我|查询|看看|检查|报告)?(?:当前|现在的)?(.+?)(?:是多少|怎么样|有多少|如何|几度)$"
        ),
    };
    if let Some(m) = pattern.captures(s) {
        if let Some(id) = choice(&m[1], lang, SECTIONS_WORDS) {
            return Some(id);
        }
    }
    if lang == Zh {
        if let Some(m) =
            re!(r"^(?:查看|显示|告诉我|查询|看看|检查|报告)(?:当前|现在的)?(.+)$").captures(s)
        {
            return choice(&m[1], lang, SECTIONS_WORDS);
        }
    }
    if matches!(
        s,
        "모모가할수있는일" | "할수있는게뭐야" | "何ができる" | "你能做什么"
    ) {
        return Some("capabilities");
    }
    if matches!(s, "몇시야" | "지금몇시야" | "今何時" | "现在几点") {
        return Some("clock");
    }
    None
}

#[rustfmt::skip]
const SCREEN_WORDS:Choices=&[
    ("capabilities",["기능목록|모모기능목록|모모의기능목록|기능과권한|모모가할수있는일","capabilities|momo's capabilities|momo’s capabilities|feature list","機能一覧|モモの機能一覧","功能列表|莫莫的功能列表"]),
    ("home",["홈|홈화면|얼굴|모모얼굴|처음화면","home|home screen|face|momo's face","ホーム|ホーム画面|顔|モモの顔","主页|首页|主屏幕|莫莫的脸"]),
    ("dock",["독|앱독|아래메뉴|하단메뉴|도크","dock|app dock|bottom menu","dock|ドック|下のメニュー","程序坞|底部菜单|dock"]),
    ("control_center",["제어센터|제어센타|제어중심|컨트롤센터|컨트롤센타|빠른설정","control center|control centre|quick settings","コントロールセンター|クイック設定","控制中心|快捷设置"]),
    ("chat",["글로대화|텍스트대화|대화창|채팅|채팅창|대화화면","chat|text chat|chat window","チャット|会話画面","聊天|聊天窗口|文字聊天"]),
    ("planner",["비서수첩|수첩","planner|notebook|organizer","手帳|ノートブック","记事本|手帐"]),
    ("calendar",["일정|캘린더|달력|일정화면","calendar|schedule","カレンダー|予定表|スケジュール","日历|日程表|日程"]),
    ("tasks",["할일|할일화면|할일목록|할일탭","tasks|todo list|to-do list","タスク|やることリスト","待办|待办事项|任务"]),
    ("notes",["메모|메모장|메모화면|메모탭","notes|notepad|memos","メモ|メモ帳","笔记|备忘录"]),
    ("memory",["기억|기억화면|기억탭|장기기억","memories|memory|long-term memory","記憶|長期記憶","记忆|长期记忆"]),
    ("alarms",["알람|알람화면|알람탭|타이머화면","alarms|alarm screen","アラーム|アラーム画面","闹钟|闹钟页"]),
    ("settings",["설정|설정창|설정화면|환경설정|시스템설정|세팅","settings|settings panel|preferences","設定画面|設定|環境設定","设置|设置页|偏好设置"]),
    ("ai",["ai|ai설정|ai연결|ai연결설정|에이아이설정|api키설정|api키입력화면","ai settings|ai connection|api key settings|api key entry","ai設定|ai接続|apiキー設定","ai设置|ai连接|ai连接设置|api密钥设置"]),
    ("privacy",["개인정보|개인정보보호|개인정보설정|권한설정|마이크설정|카메라설정","privacy settings|privacy|camera settings|microphone settings","プライバシー|プライバシー設定|権限設定","隐私设置|隐私|权限设置"]),
    ("wifi",["wifi|wifi설정|wifi연결설정|무선인터넷설정|네트워크설정|wifi암호입력화면","wifi|wifi settings|network settings|wifi password entry","wifi|wifi設定|ネットワーク設定","wifi设置|无线网络设置|网络设置|wifi"]),
    ("display",["화면과소리|화면및소리|화면설정|소리설정|밝기설정|디스플레이설정","display|display settings|display and sound|sound settings","画面設定|画面とサウンド|サウンド設定","显示设置|屏幕设置|声音设置|屏幕与声音"]),
    ("search",["검색설정|검색도구|검색도구설정|mcp설정|엠씨피설정","search settings|search tools|mcp settings","検索設定|検索ツール|mcp設定","搜索设置|搜索工具|mcp设置"]),
    ("health",["기기상태|기기상태화면|장치상태화면|상태화면","device health|device status|health screen","端末の状態|端末の状態画面","设备状态|设备状态页"]),
    ("system",["관리와전원|관리및전원|전원설정|기기관리|전원메뉴","system and power|system settings|power settings|power menu","管理と電源|電源設定","系统与电源|系统设置|电源设置"]),
    ("touch_check",["터치보정|터치검사|터치위치확인|터치위치검사|터치테스트|터치검사화면","touch check|touch calibration|touch test","タッチ位置確認|タッチ確認画面","触摸校准|触控检测|触摸测试"]),
    ("housing",["외형|외형미리보기|케이스미리보기|하우징미리보기","housing|housing preview|case preview","筐体プレビュー|外観プレビュー","外壳预览|机身预览"]),
    ("language",["언어|언어설정|표시언어|언어선택","language settings|language picker|languages","言語|言語設定|言語選択","语言设置|显示语言|语言选择"]),
    ("models",["모델목록|모델선택|모델설정|모델선택화면|모델선택창|ai모델선택창|ai모델선택화면|ai모델목록|ai모델설정","model picker|model list|model settings|models|ai model picker|ai model settings","モデル選択|モデル一覧|aiモデル選択画面","模型列表|模型选择|ai模型选择页面"]),
    ("oauth",["로그인|인증화면|로그인화면|계정로그인|oauth로그인","sign-in|sign-in screen|login|oauth login","ログイン|ログイン画面|認証画面","登录界面|登录页|登录"]),
    ("keyboard",["자판|화면자판|키보드|화상키보드","keyboard|on-screen keyboard","キーボード|画面キーボード","屏幕键盘|键盘"]),
];

fn screen(s: &str, lang: Language) -> Option<&'static str> {
    let matched = match lang {
        Ko => re!(r"^(.+?)(?:을|를)?(?:열어줘|열어|열기|열어봐|띄워줘|들어가줘|켜줘|켜)$"),
        En => re!(r"^(?:open|go to|bring up|take me to|launch) (?:the |my )?(.+)$"),
        Ja => re!(r"^(.+?)(?:を|に)?(?:開いて|開く|表示して|移動して)$"),
        Zh => re!(r"^(?:打开|进入|切换到|前往)(.+)$"),
    };
    if let Some(m) = matched.captures(s) {
        let target = choice(&m[1], lang, SCREEN_WORDS)?;
        // “Turn on Wi-Fi” and “open the Wi-Fi screen” are deliberately distinct.
        if lang == Ko
            && (s.ends_with("켜줘") || s.ends_with("켜"))
            && !matches!(target, "keyboard" | "settings" | "control_center")
        {
            return None;
        }
        return Some(target);
    }
    choice(
        s,
        lang,
        &[
            (
                "home",
                [
                    "홈으로돌아가줘|홈으로가줘|얼굴로돌아가줘",
                    "go home|back to home",
                    "ホームに戻って",
                    "回到主屏幕|返回首页",
                ],
            ),
            (
                "dock",
                [
                    "독띄워줘|독표시해줘|도크보여줘|하단메뉴보여줘",
                    "show dock|show the dock",
                    "ドックを見せて",
                    "显示dock",
                ],
            ),
            (
                "control_center",
                [
                    "제어센터보여줘|빠른설정보여줘",
                    "show control center|show the control center",
                    "コントロールセンターを見せて",
                    "显示控制中心",
                ],
            ),
            (
                "ai",
                [
                    "api키등록해줘|api키바꿔줘|api키교체해줘|api키입력하고싶어|api키설정보여줘",
                    "set my api key|change my api key|replace my api key",
                    "apiキーを登録して|apiキーを変更して",
                    "设置api密钥|更新api密钥|更换api密钥",
                ],
            ),
            (
                "oauth",
                [
                    "로그인해줘|로그인하고싶어",
                    "sign me in|help me sign in",
                    "ログインして",
                    "帮我登录|登录",
                ],
            ),
            (
                "search",
                [
                    "mcp서버등록해줘|mcp서버추가해줘",
                    "register an mcp server|add an mcp server",
                    "mcpサーバーを登録して",
                    "添加mcp服务器",
                ],
            ),
            (
                "wifi",
                [
                    "wifi암호입력하고싶어|wifi비밀번호등록해줘",
                    "set my wifi password|change my wifi password",
                    "wifiパスワードを設定して",
                    "设置wifi密码",
                ],
            ),
        ],
    )
}

#[rustfmt::skip]
const EXPLICIT:Choices=&[
    ("wifi_connect",["wifi연결해줘|wifi에연결해줘|무선인터넷에연결해줘","connect to wifi|join wifi","wifiに接続して","连接wifi|连接到wifi"]),
    ("clear_chat",["대화기록지워줘|대화내역삭제해줘|대화내역지워줘|대화내용지워줘|대화초기화해줘","clear chat history|clear the chat|delete chat history","会話履歴を消去して|チャット履歴を削除して","清空聊天记录|删除聊天记录"]),
    ("backup",["설정백업해줘|기기설정을백업해줘|설정을백업해줘","back up settings|back up my settings|back up the settings","設定をバックアップして","备份设置|备份设备设置"]),
    ("restore",["설정복원해줘|설정을복원해줘|백업한설정복원해줘|기기설정을복원해줘","restore settings|restore my settings|restore settings from backup","設定を復元して|バックアップから設定を復元して","恢复设置|恢复备份的设置"]),
    ("sleep",["잠자기|잠자기모드로바꿔줘|잠자기모드켜줘|잠들어줘|자러가","sleep|go to sleep|enter sleep mode","スリープにして|スリープモードにして|寝て","休眠|进入休眠模式|进入睡眠模式"]),
    ("wake",["일어나|일어나줘|깨워줘|잠자기모드꺼줘|잠자기해제해줘","wake up|wake momo|exit sleep mode","起きて|スリープを解除して","醒来|唤醒莫莫|退出休眠模式"]),
    ("photo",["사진찍어줘|사진한장찍어줘|사진을한장찍어줘|카메라로사진찍어줘","take a photo|take one photo|take a picture|take a snapshot","写真を撮って|写真を1枚撮って|写真を一枚撮って","拍照|拍张照片|拍一张照片"]),
    ("voice_start",["음성대화시작해줘|음성대화를시작해줘|음성대화켜줘","start voice chat|start a voice conversation|start voice mode","音声会話を始めて|音声会話を開始して","开始语音对话|开启语音聊天"]),
    ("voice_stop",["음성대화끝내줘|음성대화꺼줘|음성대화종료해줘|음성대화중지해줘|음성대화를종료해줘","stop voice chat|end voice chat|end voice mode|stop listening","音声会話を終了して|音声会話を止めて","结束语音对话|停止语音聊天"]),
    ("reboot",["기기를재시작해줘|기기재시작해줘|기기다시시작해줘|기기를다시시작해줘|시스템재부팅해줘|재부팅해줘|기기재부팅해줘|모모재부팅해줘|모모다시시작해줘","reboot|restart the device|reboot the device|reboot momo|restart momo|restart the system","端末を再起動して|再起動して|モモを再起動して|システムを再起動して","重启设备|重启系统|重启莫莫|重新启动设备"]),
    ("poweroff",["전원꺼줘|전원을꺼줘|기기전원꺼줘|기기의전원을꺼줘|기기를꺼줘|기기종료해줘|모모전원꺼줘|시스템종료해줘","power off|shut down the device|power off the device|turn off the device|shut down momo|turn off momo|shut down the system","端末の電源を切って|電源を切って|シャットダウンして|端末を終了して","关机|关闭电源|关闭设备|关闭设备电源"]),
    ("test_ai",["ai연결확인해줘|ai연결검사해줘|ai연결테스트해줘|에이아이연결테스트해줘","test ai connection|test the ai connection","ai接続テストを実行して|ai接続をテストして","测试ai连接"]),
    ("models",["모델목록갱신해줘|ai모델목록새로고침해줘|모델목록불러와줘","refresh models|refresh the model list|fetch available ai models","モデル一覧を更新して|モデル一覧を取得して","刷新模型列表|更新模型列表"]),
    ("discover",["mcp도구탐색해줘|mcp도구목록갱신해줘|검색도구목록조회해줘","discover mcp tools|refresh mcp tools","mcpツールを検索して|mcpツール一覧を取得して","发现mcp工具|查找mcp工具"]),
    ("check_update",["업데이트확인해줘|업데이트패키지검증해줘|업데이트파일검사해줘","check for updates|verify the update package|check the staged update","更新パッケージを確認して|アップデートを確認して","检查更新|验证更新包"]),
    ("apply_update",["업데이트적용해줘|서명된업데이트적용해줘|업데이트설치해줘|기기업데이트해줘","apply the staged update|apply the signed update|install the signed update|install the update","署名済みの更新を適用して|更新を適用して|アップデートを適用して","安装签名更新|应用已签名的更新|安装更新"]),
    ("rollback",["업데이트롤백해줘|업데이트되돌려줘|이전버전으로돌려줘|직전정상버전으로복귀해줘","roll back the update|rollback the update|restore the previous version","更新を元に戻して|前のバージョンに戻して","回滚更新|回滚到上一个版本"]),
];

fn number(s: &str, lang: Language) -> Option<u64> {
    if s.bytes().all(|b| b.is_ascii_digit()) {
        return (s.len() <= 3).then(|| s.parse().ok()).flatten();
    }
    if lang == En {
        let normalized = s.replace('-', " ");
        if matches!(normalized.as_str(), "one hundred" | "a hundred") {
            return Some(100);
        }
        const UNITS: [&str; 20] = [
            "zero",
            "one",
            "two",
            "three",
            "four",
            "five",
            "six",
            "seven",
            "eight",
            "nine",
            "ten",
            "eleven",
            "twelve",
            "thirteen",
            "fourteen",
            "fifteen",
            "sixteen",
            "seventeen",
            "eighteen",
            "nineteen",
        ];
        if let Some(n) = UNITS.iter().position(|word| *word == normalized) {
            return Some(n as u64);
        }
        let (tens, units) = normalized.split_once(' ').unwrap_or((&normalized, ""));
        let t = [
            "twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety",
        ]
        .iter()
        .position(|n| *n == tens)?;
        let u = if units.is_empty() {
            0
        } else {
            UNITS[1..10].iter().position(|n| *n == units)? + 1
        };
        return Some((20 + t * 10 + u) as u64);
    }
    if matches!(s, "백" | "일백" | "百" | "一百") {
        return Some(100);
    }
    let d = |c: char| match c {
        '영' | '공' | '零' | '〇' => Some(0),
        '일' | '一' => Some(1),
        '이' | '二' | '两' => Some(2),
        '삼' | '三' => Some(3),
        '사' | '四' => Some(4),
        '오' | '五' => Some(5),
        '육' | '六' => Some(6),
        '칠' | '七' => Some(7),
        '팔' | '八' => Some(8),
        '구' | '九' => Some(9),
        _ => None,
    };
    match s.chars().collect::<Vec<_>>().as_slice() {
        ['십' | '十'] => Some(10),
        [n] => d(*n),
        ['십' | '十', n] => Some(10 + d(*n)?),
        [n, '십' | '十'] => Some(d(*n)? * 10),
        [n, '십' | '十', u] => Some(d(*n)? * 10 + d(*u)?),
        _ => None,
    }
}

fn change_aspect(s: &str, lang: Language) -> Option<Proposal> {
    let request = match lang {
        Ko => re!(
            r"^(?:(?:화면|모니터|디스플레이)(?:의)?(?:가로세로)?비(?:율)?|가로세로비(?:율)?)(?:을|를|은|는)?",
            r"(자동|auto|[1-9][0-9]{0,3}[:∶대][1-9][0-9]{0,3})(?:으로|로)(?:설정해줘|설정해|바꿔줘|바꿔|변경해줘|맞춰줘|전환해줘)$"
        ),
        En => re!(
            r"^(?:set|change|switch|adjust) (?:the |my )?(?:(?:screen|display|monitor) (?:aspect )?|aspect )ratio to ",
            r"(auto|automatic|[1-9][0-9]{0,3}(?: *[:∶] *| to | by )[1-9][0-9]{0,3})$"
        ),
        Ja => re!(
            r"^(?:(?:画面|モニター|ディスプレイ)の?(?:アスペクト比|縦横比|比率)|アスペクト比|縦横比)を",
            r"(自動|auto|[1-9][0-9]{0,3}[:∶対][1-9][0-9]{0,3})に(?:設定して|変更して|切り替えて|して)$"
        ),
        Zh => re!(
            r"^(?:把|将)?(?:(?:屏幕|显示器|画面|显示)的?(?:宽高比|纵横比|比例)|宽高比|纵横比)",
            r"(?:设为|设置为|调到|改为|改成|调整为|切换到)(自动|auto|[1-9][0-9]{0,3}[:∶比][1-9][0-9]{0,3})$"
        ),
    };
    let matched = request.captures(s)?;
    let value = match &matched[1] {
        "자동" | "auto" | "automatic" | "自動" | "自动" => "auto".to_owned(),
        ratio => re!(r"∶|대|対|比|to|by")
            .replace(&ratio.replace(' ', ""), ":")
            .into_owned(),
    };
    crate::valid_aspect(&value).then(|| control("displayAspect", Some(value.into())))
}

fn display_change(s: &str, lang: Language) -> Option<Proposal> {
    // canonical() preserves the full command. Only case, harmless whitespace,
    // courtesy endings and the multiplication glyph are normalized here.
    let mode = match lang {
        Ko => re!(
            r"^(?:(?:화면|모니터|디스플레이)(?:의)?)?해상도(?:를|는)?(자동|auto|[0-9]{3,4}(?:x|×|엑스|곱하기)[0-9]{3,4})(?:으로|로)(?:설정해줘|설정해|변경해줘|바꿔줘|바꿔|맞춰줘|전환해줘)$"
        ),
        En => re!(
            r"^(?:set|change|switch) (?:the |my )?(?:(?:screen|display|monitor) )?resolution to (auto|automatic|[0-9]{3,4} *(?:x|×|by) *[0-9]{3,4})$"
        ),
        Ja => re!(
            r"^(?:(?:画面|モニター|ディスプレイ)の?)?解像度を(自動|auto|[0-9]{3,4}(?:x|×|かける)[0-9]{3,4})に(?:設定して|変更して|切り替えて)$"
        ),
        Zh => re!(
            r"^(?:把|将)?(?:屏幕|显示器)?分辨率(?:设为|设置为|调到|改为|改成|调整为|切换到)(自动|auto|[0-9]{3,4}[x×乘][0-9]{3,4})$"
        ),
    };
    if let Some(m) = mode.captures(s) {
        let normal = match &m[1] {
            "auto" | "자동" | "automatic" | "自動" | "自动" => "auto".to_owned(),
            dims => re!(r"×|by|엑스|곱하기|かける|乘")
                .replace(&dims.replace(' ', ""), "x")
                .into_owned(),
        };
        if !crate::valid_mode(&normal) {
            return None;
        }
        return Some(control("displayMode", Some(normal.into())));
    }
    let out=match lang{
        Ko=>re!(r"^(?:(?:화면|모니터|디스플레이)?출력(?:을|장치를)?|모니터를)?(hdmi|dsi|자동|auto)(?:모니터|화면|디스플레이|출력|선택)?(?:으로|로)(?:전환해줘|바꿔줘|변경해줘|설정해줘)$"),
        En=>re!(r"^(?:switch to (?:the )?(hdmi|dsi)(?: monitor| screen| display| output)?|(?:set|change|switch) (?:the |my )?(?:display|monitor|screen) output to (hdmi|dsi|auto|automatic))$"),
        Ja=>re!(r"^(?:(?:画面の出力|表示出力|出力先|モニター|モニター出力)を)?(hdmi|dsi|自動|auto)(?:モニター|ディスプレイ|出力|画面)?に(?:設定して|変更して|切り替えて)$"),
        Zh=>re!(r"^(?:切换到(hdmi|dsi)(?:显示器|显示屏|输出|屏幕)?|(?:把|将)?(?:显示输出|屏幕输出|输出设备)(?:改为|设置为|切换到|设为)(hdmi|dsi|自动|auto))$"),
    }.captures(s)?;
    let token = out.get(1).or_else(|| out.get(2))?.as_str();
    if !matches!(token, "hdmi" | "dsi")
        && !["출력", "出力", "output", "输出"]
            .iter()
            .any(|key| s.contains(key))
    {
        return None;
    }
    let selected = match token {
        "hdmi" | "dsi" => token,
        _ => "auto",
    };
    Some(control("displayOutput", Some(selected.into())))
}

fn level(s: &str, lang: Language) -> Option<Proposal> {
    let rotation = match lang {
        Ko => re!(
            r"^(?:화면|디스플레이)(?:을|를|방향을|방향|회전을|회전)?(90|270)도(?:로|으로)(?:회전해줘|돌려줘|설정해줘|바꿔줘|변경해줘)$"
        ),
        En => re!(
            r"^(?:rotate (?:the )?(?:screen|display)|set (?:the )?(?:screen )?rotation) to (90|270)(?: degrees?|°)$"
        ),
        Ja => {
            re!(r"^(?:画面|ディスプレイ)(?:を|の向きを)(90|270)度に(?:回転して|設定して|変更して)$")
        }
        Zh => re!(r"^(?:把|将)?(?:屏幕|显示屏)(?:旋转到|旋转至|方向改为)(90|270)度$"),
    };
    if let Some(m) = rotation.captures(s) {
        return Some(control("rotation", Some(number(&m[1], lang)?.into())));
    }
    let m=match lang{
        Ko=>re!(r"^(?:기기|모모)?((?:화면|디스플레이)?밝기|화면발끼|화면밝끼|화면발기|화면발기값|음량|볼륨|볼룸|음양|소리크기|스피커음량|스피커볼륨|소리)",
            r"(?:을|를|은|는)?([0-9]{1,3}|[영공일이삼사오육칠팔구십백]{1,3})(?:%|퍼센트|퍼센|프로|퍼센토|퍼센뜨)?",
            r"(?:(?:으로|로)?(?:바꿔줘|바꿔|변경해줘|설정해줘|설정해|맞춰줘|맞춰|조절해줘|조정해줘|해줘|설정|변경|조정)|(?:으로|로)(?:올려줘|내려줘|높여줘|낮춰줘))?$"),
        En=>re!(r"^(?:(?:set|adjust|change) (?:the |my )?)?((?:screen |display )?brightness|(?:speaker |device |audio )?volume)",
            r" (?:to )?([0-9]{1,3}|[a-z-]+(?: [a-z]+)?)(?:\s*(?:%|percent))?$"),
        Ja=>re!(r"^(?:端末の)?((?:画面の?|ディスプレイの?)?明るさ|音量|スピーカーの音量|ボリューム)を?([0-9]{1,3}|[〇零一二三四五六七八九十百]{1,3})",
            r"(?:%|パーセント)?(?:に(?:変更して|設定して|して|合わせて|調整して|上げて|下げて))?$"),
        Zh=>re!(r"^(?:把|将)?((?:屏幕|显示屏)?亮度|音量|声音大小|扬声器音量)(?:设为|设置为|调到|调整到|调至|改为|改成|设置成)?",
            r"(?:百分之)?([0-9]{1,3}|[零一二两三四五六七八九十百]{1,3})%?$"),
    }.captures(s)?;
    let label = part(&m, 1);
    let raw = part(&m, 2);
    let n =
        number(raw, lang).or_else(|| raw.strip_suffix(" percent").and_then(|x| number(x, lang)))?;
    let brightness = label.contains("밝")
        || label.contains("발")
        || label.contains("brightness")
        || label.contains("明るさ")
        || label.contains("亮度");
    Some(control(
        if brightness { "brightness" } else { "volume" },
        Some(n.into()),
    ))
}

#[rustfmt::skip]
const BOOLEAN:Choices=&[
    ("audio",["음성답변|음성응답|목소리답변|답변소리","spoken replies|spoken responses|voice replies|voice responses|audio replies","音声応答|音声回答|音声の返答","语音回复|语音回答|语音回应"]),
    ("alerts",["알림소리|알람소리|알림음","reminder sounds|notification sounds|alert sounds|alarm sounds","通知音|アラーム音","提醒声音|通知声音|提醒音"]),
    ("mic",["마이크|마이크권한|마이크입력|마이크사용","microphone|mic|microphone access","マイク|マイクの許可|マイク入力","麦克风|麦克风权限"]),
    ("camera",["카메라|카메라권한|카메라사용","camera|camera access","カメラ|カメラの許可","相机|相机权限|摄像头"]),
    ("share",["ai전송|ai전송허용|openai전송|모델전송|에이아이전송","sharing with ai|sending to ai|ai data sharing|sharing with openai","aiへの送信|aiへのデータ送信","向ai发送数据|ai数据共享"]),
    ("reduceMotion",["동작줄이기|움직임줄이기|애니메이션줄이기|모션줄이기","reduce motion|reduced motion","動きを減らす|視差効果を減らす|モーションを減らす","减少动态效果|减弱动态效果"]),
    ("reduceTransparency",["투명도줄이기|투명도낮추기","reduce transparency|reduced transparency","透明度を下げる|透明度を低くする","降低透明度|减少透明效果"]),
];

fn toggle(s: &str, lang: Language) -> Option<Proposal> {
    let m = match lang {
        Ko => re!(
            r"^(.+?)(?:을|를)?(켜줘|꺼줘|켜|꺼|활성화해줘|비활성화해줘|허용해줘|차단해줘|해제해줘|켜기|끄기)$"
        ),
        En => re!(
            r"^(turn on|turn off|enable|disable|switch on|switch off|allow|block|mute|unmute) (?:the |my )?(.+)$"
        ),
        Ja => re!(
            r"^(.+?)(?:を)?(オンにして|オフにして|有効にして|無効にして|許可して|切って|入れて)$"
        ),
        Zh => re!(r"^(开启|启用|打开|停用|禁用|关闭|允许)(.+)$"),
    };
    let (label, verb) = if let Some(caps) = m.captures(s) {
        if matches!(lang, En | Zh) {
            (part(&caps, 2), part(&caps, 1))
        } else {
            (part(&caps, 1), part(&caps, 2))
        }
    } else if lang == En {
        let m = re!(r"^(?:turn|switch) (?:the |my )?(.+?) (on|off)$").captures(s)?;
        (part(&m, 1), part(&m, 2))
    } else {
        return None;
    };
    let key = choice(label, lang, BOOLEAN)?;
    let enabled = matches!(
        verb,
        "켜줘"
            | "켜"
            | "켜기"
            | "활성화해줘"
            | "허용해줘"
            | "turn on"
            | "switch on"
            | "enable"
            | "allow"
            | "unmute"
            | "on"
            | "オンにして"
            | "有効にして"
            | "許可して"
            | "入れて"
            | "开启"
            | "启用"
            | "打开"
            | "允许"
    );
    if matches!(verb, "mute" | "unmute") && key != "mic" {
        return None;
    }
    if matches!(
        verb,
        "allow" | "block" | "허용해줘" | "차단해줘" | "許可して" | "允许"
    ) && !matches!(key, "mic" | "camera" | "share")
    {
        return None;
    }
    Some(control(key, Some(enabled.into())))
}

#[rustfmt::skip]
const LOCALES:Choices=&[
    ("ko",["한국어|한글|한국말","korean","韓国語|ハングル","韩国语|韩文|韩语"]),
    ("en",["영어|영문","english","英語","英文|英语"]),
    ("ja",["일본어|일어","japanese","日本語","日文|日语"]),
    ("zh-CN",["중국어간체|중국어|간체중국어","simplified chinese|chinese","中国語|中国語簡体字|簡体字中国語","简体中文|中文简体|中文"]),
];
#[rustfmt::skip]
const AI:Choices=&[
    ("openai",["openai|오픈ai|오픈에이아이","openai|open ai","openai|オープンai","openai"]),
    ("claude",["claude|클로드","claude","claude|クロード","claude"]),
    ("gemini",["gemini|제미나이|제미니","gemini","gemini|ジェミニ","gemini"]),
    ("gateway",["gateway|게이트웨이","gateway","gateway|ゲートウェイ","gateway|网关"]),
    ("lmstudio",["lmstudio|엘엠스튜디오","lmstudio|lm studio","lmstudio","lmstudio"]),
    ("ollama",["ollama|올라마|오라마","ollama","ollama","ollama"]),
    ("openbot",["openbot|오픈봇|오픈보트","openbot|open bot","openbot|オープンボット","openbot"]),
];
#[rustfmt::skip]
const SEARCH:Choices=&[
    ("auto",["자동|auto","auto|automatic","自動|auto","自动|auto"]),
    ("tavily",["타빌리|태빌리|tavily","tavily","tavily","tavily"]),
    ("exa",["엑사|exa","exa","exa","exa"]),
    ("firecrawl",["파이어크롤|firecrawl","firecrawl","firecrawl","firecrawl"]),
];

fn switch(s: &str, lang: Language) -> Option<Proposal> {
    let cap=match lang{
        Ko=>re!(r"^(표시언어|시스템언어|기기언어|언어|ai제공자|ai공급자|에이아이제공자|검색제공자|검색서버|mcp검색제공자|mcp서버)(?:을|를)?(.+?)(?:으로|로)(?:바꿔줘|전환해줘|설정해줘|변경해줘)$"),
        En=>re!(r"^(?:set|change|switch) (?:the |my )?(display language|device language|system language|language|ai provider|search provider|mcp search provider|mcp server) to (.+)$"),
        Ja=>re!(r"^(表示言語|システム言語|言語|aiプロバイダー|検索プロバイダー|mcpサーバー)を(.+?)に(?:変更して|設定して|切り替えて)$"),
        Zh=>re!(r"^(?:把|将)?(显示语言|系统语言|语言|ai服务商|ai提供商|搜索服务商|搜索提供商|mcp服务器)(?:改为|改成|切换到|切换为|设置为|设为)(.+)$"),
    }.captures(s)?;
    let label = part(&cap, 1);
    let token = part(&cap, 2);
    let (action, value) = if label.starts_with("ai") || label.starts_with("에이아이") {
        ("ai_provider", choice(token, lang, AI)?)
    } else if label.contains("언어")
        || label.contains("language")
        || label.contains("言語")
        || label.contains("语言")
    {
        ("language", choice(token, lang, LOCALES)?)
    } else {
        let registered = choice(token, lang, SEARCH)
            .or_else(|| (label.starts_with("mcp") && crate::provider(token)).then_some(token))?;
        ("provider", registered)
    };
    Some(control(action, Some(value.into())))
}

#[rustfmt::skip]
const EXPRESSIONS:Choices=&[
    ("idle",["기본|평소|대기","idle|normal|default","通常|待機|普通","默认|待机|普通"]),
    ("blink",["눈깜빡이는|눈깜빡임|깜빡이는","blinking|blink","まばたき|瞬き","眨眼"]),
    ("happy",["기쁜|행복한|웃는|기쁨","happy|smiling","笑|笑顔|嬉しい|うれしい","高兴|开心|微笑"]),
    ("sad",["슬픈|슬픔","sad","悲しい","伤心|难过"]),
    ("surprised",["놀란|놀람","surprised","驚いた|びっくり","惊讶|吃惊"]),
    ("sleepy",["졸린|졸림","sleepy","眠い|眠そう","困倦|犯困"]),
    ("sleep",["잠든|자는|수면","sleeping|asleep","寝顔|眠っている","睡觉|熟睡"]),
    ("listening",["듣는|듣는중|경청하는","listening","聞いている","倾听|聆听"]),
    ("thinking",["생각하는|생각중","thinking","考えている","思考"]),
    ("searching",["검색하는|검색중","searching","検索中","搜索"]),
    ("speaking",["말하는|답변중","speaking|talking","話している","说话|回答"]),
    ("alert",["알림","alert|notification","通知","提醒|通知"]),
    ("error",["오류|에러","error","エラー","错误"]),
    ("offline",["오프라인|연결끊김","offline|disconnected","オフライン","离线"]),
];
fn mood(s: &str, lang: Language) -> Option<Proposal> {
    let m = match lang {
        Ko => re!(r"^(.+?)(?:표정|얼굴)(?:을|으로|로)?(?:보여줘|해줘|지어줘|바꿔줘|미리보기)$"),
        En => re!(r"^(?:show|make|preview) (?:me )?(?:a |an |your )?(.+?) (?:face|expression)$"),
        Ja => re!(r"^(.+?)(?:の表情|表情|顔)?を(?:見せて|して)$"),
        Zh => re!(r"^(?:做个|做一个|显示|预览)(.+?)的?(?:表情|脸)$"),
    }
    .captures(s)?;
    Some(control(
        "mood",
        Some(choice(&m[1], lang, EXPRESSIONS)?.into()),
    ))
}
fn acknowledge(s: &str, lang: Language) -> Option<Proposal> {
    let m = match lang {
        Ko => re!(r"^알림(?:번호)?([1-9][0-9]{0,15})번?(?:을)?확인(?:처리)?해줘$"),
        En => re!(r"^acknowledge (?:reminder|alert) (?:number )?([1-9][0-9]{0,15})$"),
        Ja => re!(r"^通知(?:番号)?([1-9][0-9]{0,15})を確認済みにして$"),
        Zh => re!(r"^确认(?:第)?([1-9][0-9]{0,15})号提醒$"),
    }
    .captures(s)?;
    Some(control("ack", Some(m[1].parse::<u64>().ok()?.into())))
}

// Non-persistent UI commands take typed targets. Text inside filters is data,
// never another instruction. Only one complete command can match.
fn workspace(raw: &str, s: &str, lang: Language) -> Option<Proposal> {
    if let Some(target) = choice(
        s,
        lang,
        &[
            (
                "today",
                [
                    "오늘수첩열어줘|오늘할일창열어줘|오늘탭열어줘",
                    "open today's notebook|show today's notebook|open today’s notebook",
                    "今日の手帳を開いて",
                    "打开今日记事本",
                ],
            ),
            (
                "events",
                [
                    "일정화면열어줘|일정탭열어줘",
                    "open events|open events list",
                    "予定リストを開いて",
                    "打开日程",
                ],
            ),
            (
                "tasks",
                [
                    "할일목록열어줘|할일탭열어줘|할일창열어줘",
                    "open task list|open my tasks",
                    "タスク一覧を開いて",
                    "打开待办列表",
                ],
            ),
            (
                "notes",
                [
                    "메모목록열어줘|메모탭열어줘|메모창열어줘",
                    "open notes list|open my notes",
                    "メモ一覧を開いて",
                    "打开笔记列表",
                ],
            ),
            (
                "memory",
                [
                    "기억목록열어줘|기억탭열어줘",
                    "open memory list|open memories",
                    "記憶一覧を開いて",
                    "打开记忆列表",
                ],
            ),
            (
                "done",
                [
                    "완료목록열어줘|완료탭열어줘|완료항목열어줘|완료한할일열어줘",
                    "open completed tasks|open done items",
                    "完了一覧を開いて",
                    "打开完成列表",
                ],
            ),
            (
                "timers",
                [
                    "타이머창열어줘|타이머화면열어줘",
                    "open timer list",
                    "タイマーを開いて",
                    "打开计时器",
                ],
            ),
            (
                "briefings",
                [
                    "브리핑창열어줘|브리핑화면열어줘",
                    "open briefing list",
                    "ブリーフィングを開いて",
                    "打开简报",
                ],
            ),
            (
                "alarms",
                [
                    "알람목록열어줘|알림탭열어줘",
                    "open reminders",
                    "アラーム一覧を開いて",
                    "打开闹钟列表",
                ],
            ),
            (
                "notifications",
                [
                    "미확인알림열어줘|알림목록열어줘|안읽은알림열어줘",
                    "open notifications|show pending alerts",
                    "通知を開いて",
                    "打开通知",
                ],
            ),
            (
                "search_chat",
                [
                    "검색창열어줘|인터넷검색창열어줘|검색모드로바꿔줘|웹검색창열어줘",
                    "open search chat|open web search|switch to search mode",
                    "検索画面を開いて",
                    "打开搜索模式",
                ],
            ),
            (
                "book_search",
                [
                    "수첩검색열어줘|비서수첩검색창열어줘",
                    "open planner search",
                    "手帳の検索を開いて",
                    "打开记事本搜索",
                ],
            ),
        ],
    ) {
        return Some(open(target));
    }
    if let Some(action)=choice(s,lang,&[
        ("ack_current",["현재알림읽음처리해줘|지금알림확인해줘|알림읽음처리해줘|이알림확인해줘|지금뜬알림확인해줘","mark this alert as read|dismiss this alert|acknowledge current alert","この通知を既読にして","将此提醒标为已读"]),
        ("ack_all",["알림모두읽음처리해줘|모든알림읽음처리해줘|알림전부확인해줘|모든알림확인해줘|알림모두확인해줘","mark all alerts as read|dismiss all alerts","すべての通知を既読にして","全部提醒标为已读"]),
        ("stop",["현재작업중지해줘|작업중지해줘|지금작업멈춰줘|응답중지해줘|답변중지해줘","stop current task|stop responding|cancel the current operation","今の処理を止めて","停止当前任务"]),
        ("greet",["손흔들어줘|인사해줘","say hi|greet me","挨拶して","打个招呼"]),
        ("hide_photo",["사진닫아줘|사진미리보기꺼줘","hide photo preview|close photo preview","写真を閉じて","关闭照片"]),
    ]){return Some(control(action,None))}
    let one = |action: &str, key: &str| Some(control(action, Some(key.into())));
    if let Some(when) = choice(
        s,
        lang,
        &[
            (
                "tomorrow",
                [
                    "내일수첩열어줘|내일일정창열어줘|내일달력열어줘",
                    "open tomorrow’s notebook|open tomorrow's notebook|open tomorrow's calendar",
                    "明日の手帳を開いて|明日のカレンダーを開いて",
                    "打开明天的记事本|打开明天的日历",
                ],
            ),
            (
                "yesterday",
                [
                    "어제수첩열어줘|어제일정창열어줘|어제달력열어줘",
                    "open yesterday’s notebook|open yesterday's notebook|open yesterday's calendar",
                    "昨日の手帳を開いて",
                    "打开昨天的记事本",
                ],
            ),
        ],
    ) {
        return one("view_day", when);
    }
    let date = match lang {
        Ko => re!(
            r"^(?:수첩에서|달력에서)?([0-9]{4}-[0-9]{2}-[0-9]{2})(?:날짜|일정|수첩|일정창)?열어줘$"
        ),
        En => re!(
            r"^open (?:the )?(?:calendar|planner|notebook)(?: on| for)? ([0-9]{4}-[0-9]{2}-[0-9]{2})$"
        ),
        Ja => re!(r"^([0-9]{4}-[0-9]{2}-[0-9]{2})の(?:手帳|予定|カレンダー)を開いて$"),
        Zh => re!(r"^打开([0-9]{4}-[0-9]{2}-[0-9]{2})的(?:记事本|日程|日历)$"),
    };
    if let Some(c) = date.captures(s) {
        return one("view_day", &c[1]);
    }
    let keywords = match lang {
        Ko => re!(
            r"^(?:새|새로운)?(일정|할일|메모|기억|알람|타이머|브리핑|아침브리핑)(?:작성|등록|추가|만들기|생성)(?:창|화면)(?:을)?(?:열어줘|띄워줘)$"
        ),
        En => re!(
            r"^open (?:a |the )?new (event|task|note|memory|alarm|timer|briefing) (?:editor|form)$"
        ),
        Ja => {
            re!(r"^(予定|タスク|メモ|記憶|アラーム|タイマー|ブリーフィング)の新規作成画面を開いて$")
        }
        Zh => re!(r"^打开新建(日程|待办|笔记|记忆|闹钟|计时器|简报)窗口$"),
    };
    if let Some(c) = keywords.captures(s) {
        let kind = choice(
            &c[1],
            lang,
            &[
                ("event", ["일정", "event", "予定", "日程"]),
                ("task", ["할일", "task", "タスク", "待办"]),
                ("note", ["메모", "note", "メモ", "笔记"]),
                ("memory", ["기억", "memory", "記憶", "记忆"]),
                ("alarm", ["알람", "alarm", "アラーム", "闹钟"]),
                ("timer", ["타이머", "timer", "タイマー", "计时器"]),
                (
                    "briefing",
                    ["브리핑|아침브리핑", "briefing", "ブリーフィング", "简报"],
                ),
            ],
        )?;
        return one("new_entry", kind);
    }
    let window = match lang {
        Ko => re!(
            r"^(대화|채팅|수첩|비서수첩|모모기능|기능목록)(?:창|화면)?(?:을|를)?(크게해줘|키워줘|확대해줘|최대화해줘|최소화해줘|접어줘|복원해줘|다시띄워줘|작게해줘|닫아줘|위로스크롤해줘|아래로스크롤해줘|위로올려줘|아래로내려줘)$"
        ),
        En => re!(
            r"^(maximize|expand|minimize|restore|close|scroll) (?:the )?(chat|notebook|planner|capabilities)(?: window)?( up| down)?$"
        ),
        Ja => re!(
            r"^(チャット|手帳|機能一覧)(?:のウィンドウ)?を(拡大して|最大化して|最小化して|元に戻して|閉じて|上にスクロールして|下にスクロールして)$"
        ),
        Zh => re!(r"^(最大化|最小化|恢复|关闭|向上滚动|向下滚动)(对话|记事本|功能列表)(?:窗口)?$"),
    };
    if let Some(c) = window.captures(s) {
        let (key, verb) = if matches!(lang, En | Zh) {
            (&c[2], &c[1])
        } else {
            (&c[1], &c[2])
        };
        let target = choice(
            key,
            lang,
            &[
                ("chat", ["대화|채팅", "chat", "チャット", "对话"]),
                (
                    "planner",
                    ["수첩|비서수첩", "notebook|planner", "手帳", "记事本"],
                ),
                (
                    "capabilities",
                    ["모모기능|기능목록", "capabilities", "機能一覧", "功能列表"],
                ),
            ],
        )?;
        let direction = part(&c, 3);
        if lang == En && (verb == "scroll") == direction.is_empty() {
            return None;
        }
        let action = choice(
            if verb == "scroll" {
                direction.trim()
            } else {
                verb
            },
            lang,
            &[
                (
                    "maximize",
                    [
                        "키워줘|크게해줘|확대해줘|최대화해줘",
                        "maximize|expand",
                        "拡大して|最大化して",
                        "最大化",
                    ],
                ),
                (
                    "minimize",
                    ["최소화해줘|접어줘", "minimize", "最小化して", "最小化"],
                ),
                (
                    "restore_window",
                    [
                        "복원해줘|다시띄워줘|작게해줘",
                        "restore",
                        "元に戻して",
                        "恢复",
                    ],
                ),
                ("close_window", ["닫아줘", "close", "閉じて", "关闭"]),
                (
                    "scroll_up",
                    [
                        "위로스크롤해줘|위로올려줘",
                        "up",
                        "上にスクロールして",
                        "向上滚动",
                    ],
                ),
                (
                    "scroll_down",
                    [
                        "아래로스크롤해줘|아래로내려줘",
                        "down",
                        "下にスクロールして",
                        "向下滚动",
                    ],
                ),
            ],
        )?;
        return one(action, target);
    }
    for (action, regex) in [
        (
            "view_entry",
            match lang {
                Ko => re!(r"^(?:수첩|항목)#?([1-9]\d{0,15})번?(?:항목)?(?:수정|편집)창열어줘$"),
                En => re!(r"^open (?:the )?editor for item #?([1-9]\d{0,15})$"),
                Ja => re!(r"^手帳の([1-9]\d{0,15})番の編集画面を開いて$"),
                Zh => re!(r"^打开记事本第([1-9]\d{0,15})条的编辑窗口$"),
            },
        ),
        (
            "show_source",
            match lang {
                Ko => re!(r"^(?:검색)?출처([1-9]\d?)번(?:열어줘|보여줘)$"),
                En => re!(r"^(?:show|open) (?:search )?source #?([1-9]\d?)$"),
                Ja => re!(r"^(?:検索結果の)?出典([1-9]\d?)番を開いて$"),
                Zh => re!(r"^查看搜索来源([1-9]\d?)$"),
            },
        ),
        (
            "copy_source",
            match lang {
                Ko => re!(r"^(?:검색)?출처([1-9]\d?)번(?:주소|링크)(?:를)?복사해줘$"),
                En => re!(r"^copy (?:search )?source #?([1-9]\d?) link$"),
                Ja => re!(r"^(?:検索結果の)?出典([1-9]\d?)番のリンクをコピーして$"),
                Zh => re!(r"^复制搜索来源([1-9]\d?)的链接$"),
            },
        ),
    ] {
        if let Some(c) = regex.captures(s) {
            return Some(control(action, Some(c[1].parse::<u64>().ok()?.into())));
        }
    }
    let trimmed = raw.trim().trim_end_matches(['.', '。', '!']).trim();
    for (action, regex) in [
        (
            "find_entries",
            match lang {
                Ko => re!(
                    r"^(?:모모야[ ,]*)?(?:비서\s*)?수첩에서\s+(.{1,80}?)\s+(?:찾아|검색해)\s*(?:줘|줘요|주세요)$"
                ),
                En => re!(
                    r"(?i)^(?:please )?(?:find|search for) (.{1,80}?) in (?:my |the )?(?:notebook|planner)$"
                ),
                Ja => re!(r"^手帳で(.{1,80}?)を探して(?:ください)?$"),
                Zh => re!(r"^(?:请)?在记事本中查找(.{1,80})$"),
            },
        ),
        (
            "find_capability",
            match lang {
                Ko => re!(
                    r"^(?:모모야[ ,]*)?(?:모모\s*)?기능(?:\s*목록)?에서\s+(.{1,80}?)\s+(?:찾아|검색해)\s*(?:줘|줘요|주세요)$"
                ),
                En => re!(r"(?i)^(?:please )?find (.{1,80}?) in (?:momo[’']s )?capabilities$"),
                Ja => re!(r"^モモの機能で(.{1,80}?)を探して(?:ください)?$"),
                Zh => re!(r"^(?:请)?在莫莫的功能中查找(.{1,80})$"),
            },
        ),
    ] {
        if let Some(c) = regex.captures(trimmed) {
            let query = c[1].trim();
            if re!(r"(?i)\b(?:and|then|or|instead)\b|해줘|그리고|그다음|하고|시킨|말아|닫아|してから|そして|然后|并且").is_match(query){return None}
            return one(action, query);
        }
    }
    None
}
