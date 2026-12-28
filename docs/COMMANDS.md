# 모모 기능 목록과 네 언어의 명령 예시

**제어 센터 → 모모가 할 수 있는 일**에서 원하는 항목을 찾으세요. 각 행은 기기나 앱에서 접근할 수 있는 기능입니다. 현재 연결과 기종에 따라 사용할 수 없는 항목이 있습니다. 예시가 없는 항목은 현지어 기능명으로 표시했습니다. 삭제·전원·촬영 같은 동작은 대상을 직접 확인하세요.

‘확인’은 AI가 작업을 제안했을 때의 기본 권한입니다. 사용자가 기기에서 직접 등록하는 간단한 수첩 항목은 별도 모델 승인 없이 기록할 수 있습니다. ‘기기 전용’ 항목은 설정 화면으로 이동한 뒤 사용자가 직접 입력합니다. 여기에는 비밀 값을 읽어 내는 기능이 없습니다.

일정·수첩과 검색은 별도 도구를 사용합니다. [사용 흐름과 권한 설명](AGENT.md)에서 예외를 확인하세요. 각 문장은 [Rust의 실제 명령 목록](../evidence/os-catalog.json)에서 가져왔습니다.

## 기기 상태 · 14개

| 기능 | 한국어 | English | 日本語 | 简体中文 | 권한 |
|---|---|---|---|---|---|
| 모모 한눈에 보기 | 모모 상태 요약해줘 | Show the system overview | システムの概要を見せて | 查看系统概览 | 조회 |
| 모모가 할 수 있는 일 | 모모가 할 수 있는 일 알려줘 | What can Momo do? | モモにできることを教えて | 莫莫能做什么？ | 조회 |
| 기기 상태 | 기기 상태 알려줘 | Show device status | 端末の状態を教えて | 查看设备状态 | 조회 |
| 날짜와 현재 시각 | 지금 몇 시야? | What time is it? | 今何時？ | 现在几点？ | 조회 |
| 네트워크 상태 | 인터넷 연결 상태 알려줘 | Show network status | ネットワークの状態を教えて | 查看网络状态 | 조회 |
| 화면 해상도와 비율 | 현재 화면 비율 알려줘 | What is the screen aspect ratio? | 現在の画面の縦横比を教えて | 查看当前屏幕宽高比 | 조회 |
| 음량과 소리 | 현재 음량 알려줘 | What is the current volume? | 今の音量を教えて | 查看当前音量 | 조회 |
| 개인정보 보호 상태 | 개인정보 보호 상태 알려줘 | Show privacy status | プライバシーの状態を教えて | 查看隐私状态 | 조회 |
| AI 연결 상태 | AI 연결 상태 알려줘 | Show AI connection status | AIの接続状態を教えて | 查看AI连接状态 | 조회 |
| 검색 도구 상태 | 검색 도구 상태 알려줘 | Show search tool status | 検索ツールの状態を教えて | 查看搜索工具状态 | 조회 |
| 미확인 알림 수와 번호 | 미확인 알림 몇 개야? | How many reminders are pending? | 未確認の通知は何件？ | 有几条未读提醒？ | 조회 |
| 시스템 서비스 상태 | 시스템 서비스 상태 알려줘 | Show service status | サービスの状態を教えて | 查看系统服务状态 | 조회 |
| 설치된 버전과 업데이트 | 설치된 버전 알려줘 | Show installed version | 現在のバージョンを教えて | 查看当前版本 | 조회 |
| 주변 Wi-Fi 검색 | 주변 와이파이 찾아줘 | Scan for nearby Wi-Fi | 周辺のWi-Fiを探して | 扫描附近的Wi-Fi | 조회 |

## 기기 제어 · 37개

| 기능 | 한국어 | English | 日本語 | 简体中文 | 권한 |
|---|---|---|---|---|---|
| 음량 조절 | 음량 30%로 설정해줘 | Set volume to 30% | 音量を30%に設定して | 把音量设置为30% | 확인 |
| 밝기 조절 | 화면 밝기 60%로 바꿔줘 | Set screen brightness to 60% | 画面の明るさを60%に変更して | 把屏幕亮度调到60% | 확인 |
| 화면 회전 | 화면을 90도로 회전해줘 | Rotate the screen to 90 degrees | 画面を90度に回転して | 把屏幕旋转到90度 | 확인 |
| 화면 해상도 변경 | 화면 해상도를 1280×720으로 설정해줘 | Set screen resolution to 1280×720 | 画面の解像度を1280×720に設定して | 把屏幕分辨率设置为1280×720 | 확인 |
| 화면 비율 변경 | 화면 비율을 16:9로 바꿔줘 | Set the screen aspect ratio to 16:9 | 画面の縦横比を16:9に設定して | 把屏幕宽高比设置为16:9 | 확인 |
| 모니터 출력 전환 | HDMI 모니터로 전환해줘 | Switch to the HDMI monitor | HDMIモニターに切り替えて | 切换到HDMI显示器 | 확인 |
| 음성 답변 | 음성 답변 켜줘 | Turn on spoken replies | 音声応答をオンにして | 开启语音回复 | 확인 |
| 알림 소리 | 알림 소리 켜줘 | Turn on reminder sounds | 通知音をオンにして | 开启提醒声音 | 확인 |
| 마이크 허용 | 마이크 꺼줘 | Turn off the microphone | マイクをオフにして | 关闭麦克风 | 확인 |
| 카메라 허용 | 카메라 꺼줘 | Turn off the camera | カメラをオフにして | 关闭相机 | 확인 |
| AI 전송 허용 | AI 전송 꺼줘 | Turn off sharing with AI | AIへの送信をオフにして | 关闭向AI发送数据 | 확인 |
| 동작 줄이기 | 동작 줄이기 켜줘 | Turn on reduce motion | 動きを減らすをオンにして | 开启减少动态效果 | 확인 |
| 투명도 줄이기 | 투명도 줄이기 켜줘 | Turn on reduce transparency | 透明度を下げるをオンにして | 开启降低透明度 | 확인 |
| 표시 언어 변경 | 표시 언어를 영어로 바꿔줘 | Set the display language to Korean | 表示言語を英語に変更して | 把显示语言改为英语 | 확인 |
| MCP 검색 제공자 | 검색 제공자를 자동으로 바꿔줘 | Set search provider to auto | 検索プロバイダーを自動に変更して | 把搜索服务商设置为自动 | 확인 |
| AI 제공자 변경 | AI 제공자를 OpenAI로 바꿔줘 | Set AI provider to OpenAI | AIプロバイダーをOpenAIに変更して | 把AI服务商切换到OpenAI | 확인 |
| AI 모델 변경 | — | Change AI model | AIモデルの変更 | 切换 AI 模型 | 확인 |
| 표정 미리보기 | 기쁜 표정 보여줘 | Show a happy face | 笑顔を見せて | 做个开心的表情 | 직접 요청 |
| 화면 열기 | 설정 열어줘 | Open settings | 設定を開いて | 打开设置 | 직접 요청 |
| Wi-Fi 연결 | 와이파이에 연결해줘 | Connect to Wi-Fi | Wi-Fiに接続して | 连接Wi-Fi | 확인 |
| 대화 내역 지우기 | — | Clear chat history | 会話履歴を消去 | 清空聊天记录 | 확인 |
| 설정 백업 | 설정 백업해줘 | Back up settings | 設定をバックアップして | 备份设置 | 확인 |
| 설정 복원 | — | Restore settings | 設定の復元 | 恢复设置 | 확인 |
| 잠자기 | 모모 잠자기 모드로 바꿔줘 | Go to sleep | スリープにして | 进入休眠模式 | 확인 |
| 깨우기 | 모모 일어나 | Wake up | 起きて | 醒来 | 직접 요청 |
| 한 번 촬영 | — | Take one photo | 写真を1枚撮影 | 拍一张照片 | 확인 |
| 음성 대화 시작 | — | Start voice chat | 音声会話を開始 | 开始语音对话 | 확인 |
| 음성 대화 종료 | 음성 대화 종료해줘 | End voice chat | 音声会話を終了して | 结束语音对话 | 직접 요청 |
| 기기 재시작 | — | Restart device | 端末の再起動 | 重启设备 | 확인 |
| 기기 종료 | — | Shut down device | 端末の電源を切る | 设备关机 | 확인 |
| AI 연결 검사 | AI 연결 테스트해줘 | Test the AI connection | AI接続をテストして | 测试AI连接 | 확인 |
| 모델 목록 새로고침 | 모델 목록 새로고침해줘 | Refresh the model list | モデル一覧を更新して | 刷新模型列表 | 확인 |
| MCP 도구 탐색 | MCP 도구 목록 조회해줘 | Discover MCP tools | MCPツールを取得して | 查找MCP工具 | 확인 |
| 서명 패키지 검사 | 업데이트 파일 확인해줘 | Check the staged update | 更新ファイルを確認して | 检查本地更新包 | 직접 요청 |
| 서명된 업데이트 적용 | — | Apply signed update | 署名済み更新を適用 | 安装已签名更新 | 확인 |
| 직전 정상 버전 복귀 | — | Restore prior release | 前の正常版に戻す | 回滚到上一正常版本 | 확인 |
| 알림 한 건 확인 | — | Acknowledge one reminder | 通知1件を確認 | 确认单条提醒 | 확인 |

## 화면 바로가기 · 25개

| 기능 | 한국어 | English | 日本語 | 简体中文 | 권한 |
|---|---|---|---|---|---|
| 모모 기능 목록 | 모모 기능 목록 열어줘 | Open Momo's capabilities | モモの機能一覧を開いて | 打开莫莫的功能列表 | 직접 요청 |
| 모모 얼굴 | 홈 화면 열어줘 | Open home | ホーム画面を開いて | 打开主屏幕 | 직접 요청 |
| 독 | 독 보여줘 | Show the Dock | Dockを表示して | 显示程序坞 | 직접 요청 |
| 제어센터 | 제어센터 열어줘 | Open Control Center | コントロールセンターを開いて | 打开控制中心 | 직접 요청 |
| 대화 창 | 채팅 열어줘 | Open chat | チャットを開いて | 打开聊天 | 직접 요청 |
| 비서 수첩 | 수첩 열어줘 | Open planner | 手帳を開いて | 打开记事本 | 직접 요청 |
| 달력 | 달력 열어줘 | Open calendar | カレンダーを開いて | 打开日历 | 직접 요청 |
| 할 일 탭 | 할 일 화면 열어줘 | Open tasks | タスク画面を開いて | 打开待办事项 | 직접 요청 |
| 메모 탭 | 메모 화면 열어줘 | Open notes | メモ画面を開いて | 打开笔记 | 직접 요청 |
| 기억 탭 | 기억 화면 열어줘 | Open memories | 記憶画面を開いて | 打开记忆 | 직접 요청 |
| 알람 탭 | 알람 화면 열어줘 | Open alarms | アラーム画面を開いて | 打开闹钟 | 직접 요청 |
| 설정 | 설정 열어줘 | Open settings | 設定を開いて | 打开设置 | 직접 요청 |
| AI 연결 설정 | AI 연결 설정 열어줘 | Open AI settings | AI接続設定を開いて | 打开AI连接设置 | 직접 요청 |
| 개인정보 보호 설정 | 개인정보 설정 열어줘 | Open privacy settings | プライバシー設定を開いて | 打开隐私设置 | 직접 요청 |
| Wi-Fi 설정 | 와이파이 설정 열어줘 | Open Wi-Fi settings | Wi-Fi設定を開いて | 打开Wi-Fi设置 | 직접 요청 |
| 화면과 소리 설정 | 화면 설정 열어줘 | Open display settings | 画面設定を開いて | 打开屏幕设置 | 직접 요청 |
| 검색 도구 설정 | 검색 도구 설정 열어줘 | Open search settings | 検索設定を開いて | 打开搜索设置 | 직접 요청 |
| 기기 상태 화면 | 기기 상태 화면 열어줘 | Open device health | 端末の状態画面を開いて | 打开设备状态页 | 직접 요청 |
| 관리와 전원 | 관리와 전원 열어줘 | Open system settings | 管理と電源を開いて | 打开系统设置 | 직접 요청 |
| 터치 위치 검사 | 터치 검사 화면 열어줘 | Open touch check | タッチ確認画面を開いて | 打开触控检测 | 직접 요청 |
| 외형 미리보기 | 외형 미리보기 열어줘 | Open housing preview | 筐体プレビューを開いて | 打开外壳预览 | 직접 요청 |
| 언어 선택 | 언어 설정 열어줘 | Open language settings | 言語設定を開いて | 打开语言设置 | 직접 요청 |
| 모델 선택 | 모델 선택 화면 열어줘 | Open model picker | モデル選択を開いて | 打开模型选择 | 직접 요청 |
| 로그인 화면 | 로그인 화면 열어줘 | Open sign-in screen | ログイン画面を開いて | 打开登录页 | 직접 요청 |
| 화면 자판 | 화면 자판 열어줘 | Open keyboard | キーボードを開いて | 打开屏幕键盘 | 직접 요청 |

## 수첩 · 6개

| 기능 | 한국어 | English | 日本語 | 简体中文 | 권한 |
|---|---|---|---|---|---|
| 오늘 일정 확인 | 오늘 일정 알려줘 | Show my schedule for today | 今日の予定を教えて | 今天有什么日程？ | 조회 |
| 미팅·할 일·메모·기억 등록 | 내일 오후 3시에 거래처 미팅 등록해줘 | Schedule a client meeting for tomorrow at 3 PM | 明日の午後3時に取引先との打ち合わせを登録して | 帮我安排明天下午三点的客户会议 | 확인 |
| 선택한 일정·선알림 수정 | — | Change a selected entry or reminder | 選択した予定や事前通知を変更 | 修改选中的日程或提前提醒 | 확인 |
| 항목 완료·재개·삭제 | — | Complete, reopen or delete an item | 項目を完了・再開・削除 | 完成、重新打开或删除记录 | 확인 |
| 타이머 시작 | 3분 타이머 | Set a timer for 3 minutes | 3分のタイマーをかけて | 设置一个3分钟的计时器 | 확인 |
| 일정과 할 일 브리핑 | 오늘 일정 브리핑해줘 | Give me today's briefing | 今日のブリーフィングをして | 今天的简报 | 조회 |

## 검색 · 2개

| 기능 | 한국어 | English | 日本語 | 简体中文 | 권한 |
|---|---|---|---|---|---|
| 허용된 MCP 도구 목록 | MCP 도구 목록 조회해줘 | Discover MCP tools | MCPツールを取得して | 查找MCP工具 | 확인 |
| 동의 후 공개 정보 검색 | 오늘 주요 뉴스 검색해줘 | Search for today's top news | 今日の主なニュースを検索して | 搜索今天的主要新闻 | 확인 |

## 기기에서 직접 입력 · 5개

| 기능 | 한국어 | English | 日本語 | 简体中文 | 권한 |
|---|---|---|---|---|---|
| API 키 입력·교체 | — | Enter or replace an API key | APIキーの入力・変更 | 输入或更换 API 密钥 | 기기 전용 |
| Wi-Fi 암호 입력 | — | Enter a Wi-Fi password | Wi-Fiパスワードの入力 | 输入 Wi-Fi 密码 | 기기 전용 |
| 계정 로그인과 인증 | — | Authorize sign-in | 本人によるログイン認証 | 本人登录授权 | 기기 전용 |
| AI 주소와 인증 정보 편집 | — | Edit AI endpoint and credentials | AI接続先と認証情報の編集 | 编辑 AI 地址和身份验证 | 기기 전용 |
| MCP 서버 등록과 키 관리 | — | Register MCP server and manage keys | MCPサーバー登録とキー管理 | 注册 MCP 服务器并管理密钥 | 기기 전용 |
