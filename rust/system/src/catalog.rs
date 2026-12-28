//! One inventory supplies the capability display, field enums and local grammar.
use crate::Language;
use serde_json::{json, Value};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Arg {
    Absent,
    Bool,
    Level(u64),
    Rotation,
    DisplayMode,
    DisplayAspect,
    DisplayOutput,
    Identifier,
    Locale,
    Search,
    Ai,
    Model,
    Mood,
    Screen,
    Network,
}
use Arg::*;
type Text = [&'static str; 4];
const EMPTY: Text = [""; 4];

pub(crate) struct Spec {
    pub name: &'static str,
    pub arg: Arg,
    pub title: Text,
    pub examples: Text,
}

#[rustfmt::skip]
pub(crate) const SECTIONS: &[Spec]=&[
    Spec { name:"overview", arg:Absent,
        title:["모모 한눈에 보기","Overview","概要","设备概览"],
        examples:["모모 상태 요약해줘","Show the system overview","システムの概要を見せて","查看系统概览"] },
    Spec { name:"capabilities", arg:Absent,
        title:["모모가 할 수 있는 일","What Momo can do","モモにできること","莫莫的功能"],
        examples:["모모가 할 수 있는 일 알려줘","What can Momo do?","モモにできることを教えて","莫莫能做什么？"] },
    Spec { name:"health", arg:Absent,
        title:["기기 상태","Device health","端末の状態","设备状态"],
        examples:["기기 상태 알려줘","Show device status","端末の状態を教えて","查看设备状态"] },
    Spec { name:"clock", arg:Absent,
        title:["날짜와 현재 시각","Date and time","日付と時刻","日期和时间"],
        examples:["지금 몇 시야?","What time is it?","今何時？","现在几点？"] },
    Spec { name:"network", arg:Absent,
        title:["네트워크 상태","Network status","ネットワークの状態","网络状态"],
        examples:["인터넷 연결 상태 알려줘","Show network status","ネットワークの状態を教えて","查看网络状态"] },
    Spec { name:"display", arg:Absent,
        title:["화면 해상도와 비율","Resolution and aspect ratio","画面の解像度と縦横比","屏幕分辨率与宽高比"],
        examples:["현재 화면 비율 알려줘","What is the screen aspect ratio?","現在の画面の縦横比を教えて","查看当前屏幕宽高比"] },
    Spec { name:"audio", arg:Absent,
        title:["음량과 소리","Sound and volume","音量とサウンド","音量和声音"],
        examples:["현재 음량 알려줘","What is the current volume?","今の音量を教えて","查看当前音量"] },
    Spec { name:"privacy", arg:Absent,
        title:["개인정보 보호 상태","Privacy status","プライバシーの状態","隐私状态"],
        examples:["개인정보 보호 상태 알려줘","Show privacy status","プライバシーの状態を教えて","查看隐私状态"] },
    Spec { name:"ai", arg:Absent,
        title:["AI 연결 상태","AI connection","AIの接続状態","AI 连接状态"],
        examples:["AI 연결 상태 알려줘","Show AI connection status","AIの接続状態を教えて","查看AI连接状态"] },
    Spec { name:"search", arg:Absent,
        title:["검색 도구 상태","Search tool status","検索ツールの状態","搜索工具状态"],
        examples:["검색 도구 상태 알려줘","Show search tool status","検索ツールの状態を教えて","查看搜索工具状态"] },
    Spec { name:"alerts", arg:Absent,
        title:["미확인 알림 수와 번호","Pending reminder count and IDs","未確認通知の件数と番号","未确认提醒数量和编号"],
        examples:["미확인 알림 몇 개야?","How many reminders are pending?","未確認の通知は何件？","有几条未读提醒？"] },
    Spec { name:"services", arg:Absent,
        title:["시스템 서비스 상태","Service status","サービスの状態","服务状态"],
        examples:["시스템 서비스 상태 알려줘","Show service status","サービスの状態を教えて","查看系统服务状态"] },
    Spec { name:"update", arg:Absent,
        title:["설치된 버전과 업데이트","Installed version and update","バージョンと更新状態","版本和更新状态"],
        examples:["설치된 버전 알려줘","Show installed version","現在のバージョンを教えて","查看当前版本"] },
    Spec { name:"wifi_scan", arg:Absent,
        title:["주변 Wi-Fi 검색","Nearby Wi-Fi scan","周辺のWi-Fi検索","附近的 Wi-Fi"],
        examples:["주변 와이파이 찾아줘","Scan for nearby Wi-Fi","周辺のWi-Fiを探して","扫描附近的Wi-Fi"] },
];

#[rustfmt::skip]
pub(crate) const ACTIONS: &[Spec]=&[
    Spec { name:"volume", arg:Level(0),
        title:["음량 조절","Adjust volume","音量の変更","调节音量"],
        examples:["음량 30%로 설정해줘","Set volume to 30%","音量を30%に設定して","把音量设置为30%"] },
    Spec { name:"brightness", arg:Level(10),
        title:["밝기 조절","Adjust brightness","明るさの変更","调节亮度"],
        examples:["화면 밝기 60%로 바꿔줘","Set screen brightness to 60%","画面の明るさを60%に変更して","把屏幕亮度调到60%"] },
    Spec { name:"rotation", arg:Rotation,
        title:["화면 회전","Screen rotation","画面の回転","屏幕旋转"],
        examples:["화면을 90도로 회전해줘","Rotate the screen to 90 degrees","画面を90度に回転して","把屏幕旋转到90度"] },
    Spec { name:"displayMode",arg:DisplayMode,
        title:["화면 해상도 변경","Change screen resolution","画面の解像度を変更","更改屏幕分辨率"],
        examples:["화면 해상도를 1280×720으로 설정해줘","Set screen resolution to 1280×720","画面の解像度を1280×720に設定して","把屏幕分辨率设置为1280×720"] },
    Spec { name:"displayAspect",arg:DisplayAspect,
        title:["화면 비율 변경","Change aspect ratio","画面の縦横比を変更","更改屏幕宽高比"],
        examples:["화면 비율을 16:9로 바꿔줘","Set the screen aspect ratio to 16:9","画面の縦横比を16:9に設定して","把屏幕宽高比设置为16:9"] },
    Spec { name:"displayOutput",arg:DisplayOutput,
        title:["모니터 출력 전환","Switch display output","表示出力を切り替え","切换显示输出"],
        examples:["HDMI 모니터로 전환해줘","Switch to the HDMI monitor","HDMIモニターに切り替えて","切换到HDMI显示器"] },
    Spec { name:"audio", arg:Bool,
        title:["음성 답변","Spoken replies","音声応答","语音回复"],
        examples:["음성 답변 켜줘","Turn on spoken replies","音声応答をオンにして","开启语音回复"] },
    Spec { name:"alerts", arg:Bool,
        title:["알림 소리","Reminder sounds","通知音","提醒声音"],
        examples:["알림 소리 켜줘","Turn on reminder sounds","通知音をオンにして","开启提醒声音"] },
    Spec { name:"mic", arg:Bool,
        title:["마이크 허용","Microphone access","マイクの許可","麦克风权限"],
        examples:["마이크 꺼줘","Turn off the microphone","マイクをオフにして","关闭麦克风"] },
    Spec { name:"camera", arg:Bool,
        title:["카메라 허용","Camera access","カメラの許可","相机权限"],
        examples:["카메라 꺼줘","Turn off the camera","カメラをオフにして","关闭相机"] },
    Spec { name:"share", arg:Bool,
        title:["AI 전송 허용","Sharing with AI","AIへの送信","向 AI 发送数据"],
        examples:["AI 전송 꺼줘","Turn off sharing with AI","AIへの送信をオフにして","关闭向AI发送数据"] },
    Spec { name:"reduceMotion", arg:Bool,
        title:["동작 줄이기","Reduce motion","動きを減らす","减少动态效果"],
        examples:["동작 줄이기 켜줘","Turn on reduce motion","動きを減らすをオンにして","开启减少动态效果"] },
    Spec { name:"reduceTransparency", arg:Bool,
        title:["투명도 줄이기","Reduce transparency","透明度を下げる","降低透明度"],
        examples:["투명도 줄이기 켜줘","Turn on reduce transparency","透明度を下げるをオンにして","开启降低透明度"] },
    Spec { name:"language", arg:Locale,
        title:["표시 언어 변경","Change display language","表示言語の変更","切换显示语言"],
        examples:["표시 언어를 영어로 바꿔줘","Set the display language to Korean","表示言語を英語に変更して","把显示语言改为英语"] },
    Spec { name:"provider", arg:Search,
        title:["MCP 검색 제공자","MCP search provider","MCP検索プロバイダー","MCP 搜索服务商"],
        examples:["검색 제공자를 자동으로 바꿔줘","Set search provider to auto","検索プロバイダーを自動に変更して","把搜索服务商设置为自动"] },
    Spec { name:"ai_provider", arg:Ai,
        title:["AI 제공자 변경","Change AI provider","AIプロバイダーの変更","切换 AI 服务商"],
        examples:["AI 제공자를 OpenAI로 바꿔줘","Set AI provider to OpenAI","AIプロバイダーをOpenAIに変更して","把AI服务商切换到OpenAI"] },
    Spec { name:"model", arg:Model,
        title:["AI 모델 변경","Change AI model","AIモデルの変更","切换 AI 模型"],
        examples:EMPTY },
    Spec { name:"mood", arg:Mood,
        title:["표정 미리보기","Expression preview","表情プレビュー","表情预览"],
        examples:["기쁜 표정 보여줘","Show a happy face","笑顔を見せて","做个开心的表情"] },
    Spec { name:"open", arg:Screen,
        title:["화면 열기","Open a screen","画面を開く","打开页面"],
        examples:["설정 열어줘","Open settings","設定を開いて","打开设置"] },
    Spec { name:"wifi_connect", arg:Network,
        title:["Wi-Fi 연결","Join Wi-Fi","Wi-Fi接続","连接 Wi-Fi"],
        examples:["와이파이에 연결해줘","Connect to Wi-Fi","Wi-Fiに接続して","连接Wi-Fi"] },
    Spec { name:"clear_chat", arg:Absent,
        title:["대화 내역 지우기","Clear chat history","会話履歴を消去","清空聊天记录"],
        examples:EMPTY },
    Spec { name:"backup", arg:Absent,
        title:["설정 백업","Back up settings","設定のバックアップ","备份设置"],
        examples:["설정 백업해줘","Back up settings","設定をバックアップして","备份设置"] },
    Spec { name:"restore", arg:Absent,
        title:["설정 복원","Restore settings","設定の復元","恢复设置"],
        examples:EMPTY },
    Spec { name:"sleep", arg:Absent,
        title:["잠자기","Sleep","スリープ","休眠"],
        examples:["모모 잠자기 모드로 바꿔줘","Go to sleep","スリープにして","进入休眠模式"] },
    Spec { name:"wake", arg:Absent,
        title:["깨우기","Wake up","スリープ解除","唤醒"],
        examples:["모모 일어나","Wake up","起きて","醒来"] },
    Spec { name:"photo", arg:Absent,
        title:["한 번 촬영","Take one photo","写真を1枚撮影","拍一张照片"],
        examples:EMPTY },
    Spec { name:"voice_start", arg:Absent,
        title:["음성 대화 시작","Start voice chat","音声会話を開始","开始语音对话"],
        examples:EMPTY },
    Spec { name:"voice_stop", arg:Absent,
        title:["음성 대화 종료","End voice chat","音声会話を終了","结束语音对话"],
        examples:["음성 대화 종료해줘","End voice chat","音声会話を終了して","结束语音对话"] },
    Spec { name:"reboot", arg:Absent,
        title:["기기 재시작","Restart device","端末の再起動","重启设备"],
        examples:EMPTY },
    Spec { name:"poweroff", arg:Absent,
        title:["기기 종료","Shut down device","端末の電源を切る","设备关机"],
        examples:EMPTY },
    Spec { name:"test_ai", arg:Absent,
        title:["AI 연결 검사","Test AI connection","AI接続テスト","测试 AI 连接"],
        examples:["AI 연결 테스트해줘","Test the AI connection","AI接続をテストして","测试AI连接"] },
    Spec { name:"models", arg:Absent,
        title:["모델 목록 새로고침","Refresh model list","モデル一覧を更新","刷新模型列表"],
        examples:["모델 목록 새로고침해줘","Refresh the model list","モデル一覧を更新して","刷新模型列表"] },
    Spec { name:"discover", arg:Absent,
        title:["MCP 도구 탐색","Discover MCP tools","MCPツールを取得","发现 MCP 工具"],
        examples:["MCP 도구 목록 조회해줘","Discover MCP tools","MCPツールを取得して","查找MCP工具"] },
    Spec { name:"check_update", arg:Absent,
        title:["서명 패키지 검사","Verify staged update","配置済み更新の検証","验证本地更新包"],
        examples:["업데이트 파일 확인해줘","Check the staged update","更新ファイルを確認して","检查本地更新包"] },
    Spec { name:"apply_update", arg:Absent,
        title:["서명된 업데이트 적용","Apply signed update","署名済み更新を適用","安装已签名更新"],
        examples:EMPTY },
    Spec { name:"rollback", arg:Absent,
        title:["직전 정상 버전 복귀","Restore prior release","前の正常版に戻す","回滚到上一正常版本"],
        examples:EMPTY },
    Spec { name:"ack", arg:Identifier,
        title:["알림 한 건 확인","Acknowledge one reminder","通知1件を確認","确认单条提醒"],
        examples:EMPTY },
];
#[rustfmt::skip]
pub(crate) const SCREENS: &[Spec]=&[
    Spec { name:"capabilities",arg:Absent,
        title:["모모 기능 목록","Momo’s capabilities","モモの機能一覧","莫莫的功能列表"],
        examples:["모모 기능 목록 열어줘","Open Momo's capabilities","モモの機能一覧を開いて","打开莫莫的功能列表"] },
    Spec { name:"home", arg:Absent,
        title:["모모 얼굴","Face","モモの顔","莫莫的脸"],
        examples:["홈 화면 열어줘","Open home","ホーム画面を開いて","打开主屏幕"] },
    Spec { name:"dock", arg:Absent,
        title:["독","Dock","Dock","程序坞"],
        examples:["독 보여줘","Show the Dock","Dockを表示して","显示程序坞"] },
    Spec { name:"control_center", arg:Absent,
        title:["제어센터","Control Center","コントロールセンター","控制中心"],
        examples:["제어센터 열어줘","Open Control Center","コントロールセンターを開いて","打开控制中心"] },
    Spec { name:"chat", arg:Absent,
        title:["대화 창","Chat","チャット","聊天"],
        examples:["채팅 열어줘","Open chat","チャットを開いて","打开聊天"] },
    Spec { name:"planner", arg:Absent,
        title:["비서 수첩","Planner","手帳","记事本"],
        examples:["수첩 열어줘","Open planner","手帳を開いて","打开记事本"] },
    Spec { name:"calendar", arg:Absent,
        title:["달력","Calendar","カレンダー","日历"],
        examples:["달력 열어줘","Open calendar","カレンダーを開いて","打开日历"] },
    Spec { name:"tasks", arg:Absent,
        title:["할 일 탭","Tasks","タスク一覧","待办事项"],
        examples:["할 일 화면 열어줘","Open tasks","タスク画面を開いて","打开待办事项"] },
    Spec { name:"notes", arg:Absent,
        title:["메모 탭","Notes","メモ一覧","笔记"],
        examples:["메모 화면 열어줘","Open notes","メモ画面を開いて","打开笔记"] },
    Spec { name:"memory", arg:Absent,
        title:["기억 탭","Memories","記憶一覧","记忆"],
        examples:["기억 화면 열어줘","Open memories","記憶画面を開いて","打开记忆"] },
    Spec { name:"alarms", arg:Absent,
        title:["알람 탭","Alarms","アラーム一覧","闹钟"],
        examples:["알람 화면 열어줘","Open alarms","アラーム画面を開いて","打开闹钟"] },
    Spec { name:"settings", arg:Absent,
        title:["설정","Settings","設定","设置"],
        examples:["설정 열어줘","Open settings","設定を開いて","打开设置"] },
    Spec { name:"ai", arg:Absent,
        title:["AI 연결 설정","AI settings","AI接続設定","AI 连接设置"],
        examples:["AI 연결 설정 열어줘","Open AI settings","AI接続設定を開いて","打开AI连接设置"] },
    Spec { name:"privacy", arg:Absent,
        title:["개인정보 보호 설정","Privacy settings","プライバシー設定","隐私设置"],
        examples:["개인정보 설정 열어줘","Open privacy settings","プライバシー設定を開いて","打开隐私设置"] },
    Spec { name:"wifi", arg:Absent,
        title:["Wi-Fi 설정","Wi-Fi settings","Wi-Fi設定","Wi-Fi 设置"],
        examples:["와이파이 설정 열어줘","Open Wi-Fi settings","Wi-Fi設定を開いて","打开Wi-Fi设置"] },
    Spec { name:"display", arg:Absent,
        title:["화면과 소리 설정","Display and sound","画面とサウンド","屏幕与声音"],
        examples:["화면 설정 열어줘","Open display settings","画面設定を開いて","打开屏幕设置"] },
    Spec { name:"search", arg:Absent,
        title:["검색 도구 설정","Search settings","検索ツール設定","搜索设置"],
        examples:["검색 도구 설정 열어줘","Open search settings","検索設定を開いて","打开搜索设置"] },
    Spec { name:"health", arg:Absent,
        title:["기기 상태 화면","Device health screen","端末の状態画面","设备状态页"],
        examples:["기기 상태 화면 열어줘","Open device health","端末の状態画面を開いて","打开设备状态页"] },
    Spec { name:"system", arg:Absent,
        title:["관리와 전원","System and power","管理と電源","系统与电源"],
        examples:["관리와 전원 열어줘","Open system settings","管理と電源を開いて","打开系统设置"] },
    Spec { name:"touch_check", arg:Absent,
        title:["터치 위치 검사","Touch check","タッチ位置の確認","触控位置检测"],
        examples:["터치 검사 화면 열어줘","Open touch check","タッチ確認画面を開いて","打开触控检测"] },
    Spec { name:"housing", arg:Absent,
        title:["외형 미리보기","Housing preview","筐体プレビュー","外壳预览"],
        examples:["외형 미리보기 열어줘","Open housing preview","筐体プレビューを開いて","打开外壳预览"] },
    Spec { name:"language", arg:Absent,
        title:["언어 선택","Language picker","言語選択","语言选择"],
        examples:["언어 설정 열어줘","Open language settings","言語設定を開いて","打开语言设置"] },
    Spec { name:"models", arg:Absent,
        title:["모델 선택","Model picker","モデル選択","模型选择"],
        examples:["모델 선택 화면 열어줘","Open model picker","モデル選択を開いて","打开模型选择"] },
    Spec { name:"oauth", arg:Absent,
        title:["로그인 화면","Sign-in screen","ログイン画面","登录页"],
        examples:["로그인 화면 열어줘","Open sign-in screen","ログイン画面を開いて","打开登录页"] },
    Spec { name:"keyboard", arg:Absent,
        title:["화면 자판","On-screen keyboard","画面キーボード","屏幕键盘"],
        examples:["화면 자판 열어줘","Open keyboard","キーボードを開いて","打开屏幕键盘"] },
];

#[rustfmt::skip]
pub(crate) const PROTECTED: &[Spec]=&[
    Spec { name:"api_key", arg:Absent,
        title:["API 키 입력·교체","Enter or replace an API key","APIキーの入力・変更","输入或更换 API 密钥"],
        examples:EMPTY },
    Spec { name:"wifi_password", arg:Absent,
        title:["Wi-Fi 암호 입력","Enter a Wi-Fi password","Wi-Fiパスワードの入力","输入 Wi-Fi 密码"],
        examples:EMPTY },
    Spec { name:"oauth_signin", arg:Absent,
        title:["계정 로그인과 인증","Authorize sign-in","本人によるログイン認証","本人登录授权"],
        examples:EMPTY },
    Spec { name:"ai_endpoint", arg:Absent,
        title:["AI 주소와 인증 정보 편집","Edit AI endpoint and credentials","AI接続先と認証情報の編集","编辑 AI 地址和身份验证"],
        examples:EMPTY },
    Spec { name:"mcp_registration", arg:Absent,
        title:["MCP 서버 등록과 키 관리","Register MCP server and manage keys","MCPサーバー登録とキー管理","注册 MCP 服务器并管理密钥"],
        examples:EMPTY },
];

fn row(lang: Language, id: String, spec: &Spec, operation: &str, permission: &str) -> Value {
    json!({"id":id,"title":lang.text(spec.title),"operation":operation,"permission":permission,
           "available":permission!="local_only","example":lang.text(spec.examples)})
}

/// A static map of supported intents. Runtime device and service availability
/// must be evaluated by the assistant before any action is offered.
pub fn catalog(language: &str) -> Value {
    let lang = Language::select(language);
    let mut list = Vec::with_capacity(
        SECTIONS.len()
            + ACTIONS.len()
            + SCREENS.len()
            + PROTECTED.len()
            + PLANNER.len()
            + SEARCH_REF.len(),
    );
    for spec in SECTIONS {
        list.push(row(
            lang,
            format!("os_status.{}", spec.name),
            spec,
            "os_status",
            "read",
        ));
    }
    for spec in ACTIONS {
        list.push(row(
            lang,
            format!("os_control.{}", spec.name),
            spec,
            "os_control",
            crate::permission(spec.name),
        ));
    }
    for spec in SCREENS {
        list.push(row(
            lang,
            format!("os_control.open.{}", spec.name),
            spec,
            "os_control",
            crate::permission("open"),
        ));
    }
    // References to existing planner and MCP operations, never aliases for arbitrary OS control.
    for spec in PLANNER {
        let access = if matches!(spec.name, "desk_list" | "briefing") {
            "read"
        } else {
            "confirm"
        };
        list.push(row(
            lang,
            format!("planner.{}", spec.name),
            spec,
            "planner",
            access,
        ));
    }
    for spec in SEARCH_REF {
        list.push(row(
            lang,
            format!("search.{}", spec.name),
            spec,
            "search",
            "confirm",
        ));
    }
    for spec in PROTECTED {
        list.push(row(
            lang,
            format!("local.{}", spec.name),
            spec,
            "local_only",
            "local_only",
        ));
    }
    Value::Array(list)
}
#[rustfmt::skip]
pub(crate) const PLANNER: &[Spec]=&[
    Spec { name:"desk_list", arg:Absent,
        title:["오늘 일정 확인","Today's events","今日の予定","今日日程"],
        examples:["오늘 일정 알려줘","Show my schedule for today","今日の予定を教えて","今天有什么日程？"] },
    Spec { name:"desk_add", arg:Absent,
        title:["미팅·할 일·메모·기억 등록","Save an event, task, note or memory","予定・タスク・メモ・記憶を追加","添加日程、待办、笔记或记忆"],
        examples:["내일 오후 3시에 거래처 미팅 등록해줘","Schedule a client meeting for tomorrow at 3 PM","明日の午後3時に取引先との打ち合わせを登録して","帮我安排明天下午三点的客户会议"] },
    Spec { name:"desk_edit", arg:Absent,
        title:["선택한 일정·선알림 수정","Change a selected entry or reminder","選択した予定や事前通知を変更","修改选中的日程或提前提醒"],
        examples:EMPTY },
    Spec { name:"desk_action", arg:Absent,
        title:["항목 완료·재개·삭제","Complete, reopen or delete an item","項目を完了・再開・削除","完成、重新打开或删除记录"],
        examples:EMPTY },
    Spec { name:"timer", arg:Absent,
        title:["타이머 시작","Start a timer","タイマーを開始","启动计时器"],
        examples:["3분 타이머","Set a timer for 3 minutes","3分のタイマーをかけて","设置一个3分钟的计时器"] },
    Spec { name:"briefing", arg:Absent,
        title:["일정과 할 일 브리핑","Agenda and task briefing","予定とタスクの要約","日程和待办简报"],
        examples:["오늘 일정 브리핑해줘","Give me today's briefing","今日のブリーフィングをして","今天的简报"] },
];

#[rustfmt::skip]
pub(crate) const SEARCH_REF: &[Spec]=&[
    Spec { name:"search_tools", arg:Absent,
        title:["허용된 MCP 도구 목록","Allowed MCP tools","許可済みのMCPツール","已获准的 MCP 工具"],
        examples:["MCP 도구 목록 조회해줘","Discover MCP tools","MCPツールを取得して","查找MCP工具"] },
    Spec { name:"web_search", arg:Absent,
        title:["동의 후 공개 정보 검색","Search public sources with approval","確認後に公開情報を検索","确认后搜索公开资料"],
        examples:["오늘 주요 뉴스 검색해줘","Search for today's top news","今日の主なニュースを検索して","搜索今天的主要新闻"] },
];
