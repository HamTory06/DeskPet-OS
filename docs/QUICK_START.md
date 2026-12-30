# DeskPet OS 1.0 · Momo 1.0.5

[한국어](FIRST_RUN.md) · [English](#english) · [日本語](#日本語) · [简体中文](#简体中文) · [v1.0.5](https://github.com/HamTory06/DeskPet-OS/releases/tag/v1.0.5)

## English

[Welcome screen](../evidence/1.0.5/languages/en/01-localized.png) · [Chat suggestions](../evidence/1.0.5/languages/en/03-prompts.png) · [On-device AI](../evidence/1.0.5/local-ui/800x480-local-chat-en.png)

**Install on a Raspberry Pi 5.** Download [DeskPet-OS-1.0-arm64.img.xz](https://github.com/HamTory06/DeskPet-OS/releases/download/v1.0.5/DeskPet-OS-1.0-arm64.img.xz) and its [SHA-256](https://github.com/HamTory06/DeskPet-OS/releases/download/v1.0.5/DeskPet-OS-1.0-arm64.img.xz.sha256) file from the same release. Check the SHA-256 digest before writing. In [Raspberry Pi Imager](https://www.raspberrypi.com/software/), choose **Use custom** and select the XZ file. Back up the microSD card and check the target carefully. Writing erases the selected card. Verify the write, insert the card and power on. Initial storage expansion can take a while.

1. Choose **English** in the top right. **Start offline** lets you use the planner, alarms and timers without an account. Dates and reminders use Seoul time.
2. For local text chat during setup, tap **Set up → Next → On-device AI**. After setup, open **Settings → AI connection → OpenBot → This device**.
3. Tap **Apply changes → Confirm**. Switch on **On-device chat** and select **Allow chat**. If you're in setup, tap **Start**. Tap Momo’s face and open **Chat**. The first reply may take longer while Qwen3 0.6B loads.
4. Tap **Set a 5 minute timer** to fill in the message, then tap **Send**. To try a follow-up, send “Schedule a client meeting for tomorrow at 3 PM.” followed by “Remind me 30 minutes before.” Check the 2:30 PM reminder in **Planner**.
5. Under **Settings → Display**, select a supported aspect ratio or **Auto**. To power off, use **Settings → System → Shut down** and confirm. Wait for shutdown to finish before unplugging power.

**You control Settings.** Momo can report the current volume or screen size. Only you can open Settings and change saved preferences. Try “Open completed items”, “Open a new note editor” and “Acknowledge the current alert”. Review the alert before confirming.

Local chat works without internet. External search needs a connection and approval. Voice requires a separate OpenAI Realtime connection and microphone permission. The Windows simulator uses a separate OpenBot engine for model chat. Physical Pi hardware and live paid accounts still need testing.

## 日本語

[最初の画面](../evidence/1.0.5/languages/ja/01-localized.png) · [チャットの候補](../evidence/1.0.5/languages/ja/03-prompts.png) · [内蔵AI](../evidence/1.0.5/local-ui/800x480-local-chat-ja.png)

**Raspberry Pi 5 にインストールする。** 同じリリースから [DeskPet-OS-1.0-arm64.img.xz](https://github.com/HamTory06/DeskPet-OS/releases/download/v1.0.5/DeskPet-OS-1.0-arm64.img.xz) と対応する [SHA-256](https://github.com/HamTory06/DeskPet-OS/releases/download/v1.0.5/DeskPet-OS-1.0-arm64.img.xz.sha256) ファイルを入手し、SHA-256 を照合します。[Raspberry Pi Imager](https://www.raspberrypi.com/software/) でカスタムイメージを選び、XZ ファイルを指定します。書き込み先のデータはすべて消去されます。先にバックアップを取り、対象の microSD カードを確認してください。書き込みと検証が終わったらカードを本体に挿し、電源を入れます。初回は保存領域の拡張に時間がかかります。

1. 右上で **日本語** を選びます。**オフラインで開始** を選ぶと、アカウントなしで手帳、アラーム、タイマーを使えます。予定と通知にはソウル時間を使います。
2. 端末内でチャットするには、**設定を開始 → 次へ → 内蔵AI** を選びます。初期設定後は **設定 → AI接続 → OpenBot → この端末** から選べます。
3. **変更を適用 → 確認** を押し、**内蔵AIとの会話** をオンにして **会話を許可** を選びます。初期設定中は **開始** を押します。モモの顔をタップして **チャット** を開きます。初回の返答には Qwen3 0.6B の読み込み時間がかかります。
4. **5分のタイマーをセットして** をタップし、入力内容を確かめて **送信** を押します。「明日の午後3時に取引先との打ち合わせを登録して。」に続けて「その30分前に知らせて。」と送ると、**手帳** で午後2時30分の通知を確認できます。
5. **設定 → 画面と音** で対応する画面比率または **自動** を選びます。電源を切るときは **設定 → システム → 電源オフ** で確認し、終了するまで電源を抜かないでください。

**設定はユーザー専用です。** モモは音量や画面サイズを読み取れます。設定を開いて変更する操作はご自身で行ってください。「完了した項目を開いて」「メモの新規作成画面を開いて」「今の通知を確認済みにして」を試せます。確認する通知の内容をお確かめください。

手帳の項目を番号で探すときは「3番の項目を見せて」のように入力します。3 は実際の項目番号に置き換えてください。「手帳3番を見せて」「手帳の3番を見せて」と短く言っても、同じ項目を確認できます。

内蔵AIのチャットはオフラインで使えます。外部検索にはインターネット接続と許可が必要です。音声会話には別途 OpenAI Realtime への接続とマイクの許可が必要です。Windows 版のチャットには別の OpenBot エンジンを使います。実機と有料アカウントでの動作は未確認です。

## 简体中文

[欢迎界面](../evidence/1.0.5/languages/zh-CN/01-localized.png) · [对话建议](../evidence/1.0.5/languages/zh-CN/03-prompts.png) · [本地 AI](../evidence/1.0.5/local-ui/800x480-local-chat-zh-CN.png)

**安装到 Raspberry Pi 5。** 在同一版本中下载 [DeskPet-OS-1.0-arm64.img.xz](https://github.com/HamTory06/DeskPet-OS/releases/download/v1.0.5/DeskPet-OS-1.0-arm64.img.xz) 和对应的 [SHA-256](https://github.com/HamTory06/DeskPet-OS/releases/download/v1.0.5/DeskPet-OS-1.0-arm64.img.xz.sha256) 文件，核对 SHA-256。打开 [Raspberry Pi Imager](https://www.raspberrypi.com/software/)，选择自定义镜像并指定 XZ 文件。写入会清除目标卡上的所有数据。请先备份，再确认所选的 microSD 卡。写入并校验后，将卡插入设备，接通电源。首次启动时扩展存储空间需要一些时间。

1. 在右上角选择 **简体中文**。选择 **离线开始** 即可使用记事本、闹钟和计时器，无需登录。日程和提醒使用首尔时间。
2. 要在设备上进行文字对话，请依次选择 **开始设置 → 下一步 → 本地 AI**。如果已经完成初始设置，请打开 **设置 → AI连接 → OpenBot → 本设备**。
3. 点按 **应用更改 → 确认**，打开 **与本地 AI 对话**，选择 **允许对话**。如果还在初始设置中，请点按 **开始**。点按莫莫的脸，打开 **文字对话**。首次回复前需要加载 Qwen3 0.6B，等待时间可能稍长。
4. 点按 **设置5分钟计时器**，检查输入框中的文字，再点按 **发送**。也可以先发送“帮我安排明天下午三点的客户会议。”，再发送“提前30分钟提醒我。”，然后到 **记事本** 查看下午两点半的提醒。
5. 在 **设置 → 显示与声音** 中选择屏幕支持的比例或 **自动**。要关机，请在 **设置 → 系统与电源 → 关机** 中确认，等关机完成后再拔掉电源。

**设置由你亲自管理。** 莫莫可以查询当前音量和分辨率。只有你可以打开设置并保存更改。试试“打开已完成事项”、“打开新建笔记窗口”和“把当前提醒标为已读”。确认前请先核对提醒内容。

本地文字对话可以离线使用。外部搜索需要联网并单独确认。语音对话需要另行连接 OpenAI Realtime 并授予麦克风权限。Windows 模拟器需要单独运行 OpenBot 引擎才能使用模型对话。树莓派实机和付费账号的使用效果仍需验证。
