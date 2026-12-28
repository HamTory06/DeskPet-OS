//! OS capabilities shared by offline instructions and model calls. There is
//! no general command runner, arbitrary filesystem path or raw credential tool.
use super::*;

pub(super) struct Navigation {
    id: String,
    destination: String,
    completed: SyncSender<bool>,
}

#[derive(Clone, Copy)]
struct Language(usize);
impl Language {
    fn new(s: &str) -> Self {
        Self(match s {
            "en" => 1,
            "ja" => 2,
            "zh-CN" => 3,
            _ => 0,
        })
    }
    fn text<'a>(&self, choices: [&'a str; 4]) -> &'a str {
        choices[self.0]
    }
    fn flag(&self, b: bool) -> &'static str {
        if b {
            self.text(["켜짐", "On", "オン", "开启"])
        } else {
            self.text(["꺼짐", "Off", "オフ", "关闭"])
        }
    }
    fn closed(&self) -> String {
        self.text([
            "승인하지 않아 실행하지 않았어요.",
            "Declined. Nothing was changed.",
            "承認されなかったため実行しませんでした。",
            "未获批准，未执行。",
        ])
        .into()
    }
    fn unavailable(&self) -> String {
        self.text([
            "지금은 이 기능을 사용할 수 없어요.",
            "Unavailable on this device.",
            "この端末では利用できません。",
            "此设备暂不支持该功能。",
        ])
        .into()
    }
}
fn receipt(message: impl AsRef<str>, changed: bool, data: Value) -> Value {
    json!({"ok":true,"message":message.as_ref(),"changed":changed,"data":data})
}
fn details_number(n: &Value, suffix: &str) -> String {
    if n.is_number() {
        format!("{n}{suffix}")
    } else {
        "—".into()
    }
}

impl Assistant {
    pub(super) fn features(&self, lang: &str) -> Value {
        let mut rows = deskpet_system::catalog(lang);
        let fixed_model = self.endpoints.active().provider() == "openai";
        let external = self.display_state()["kind"] == "hdmi";
        if let Some(rows) = rows.as_array_mut() {
            for entry in rows {
                let id = entry["id"].as_str().unwrap_or("");
                let excluded = if self.hardware.simulator {
                    matches!(
                        id,
                        "os_control.photo"
                            | "os_control.displayOutput"
                            | "os_control.apply_update"
                            | "os_control.rollback"
                            | "os_control.check_update"
                    )
                } else {
                    id == "os_control.open.housing"
                };
                if excluded
                    || (fixed_model && id == "os_control.model")
                    || (external && matches!(id, "os_control.brightness" | "os_control.rotation"))
                {
                    entry["available"] = json!(false)
                }
            }
        }
        rows
    }

    pub(crate) fn finish_navigation(&self, reply: &Value) -> Result<()> {
        let ok = reply["ok"].as_bool().ok_or(BAD)?;
        let mut nav = lock(&self.nav);
        if !nav
            .as_ref()
            .is_some_and(|r| reply["nav_id"] == r.id && reply["destination"] == r.destination)
        {
            return Err(EXPIRED.into());
        }
        if let Some(n) = nav.take() {
            let _ = n.completed.try_send(ok);
        }
        Ok(())
    }

    fn navigate(&self, where_to: &str, mut extras: Value, lang: Language) -> Result<()> {
        let (tx, rx) = mpsc::sync_channel(1);
        let id = nonce()?;
        {
            let mut track = lock(&self.nav);
            if track.is_some() {
                return Err(BUSY.into());
            }
            *track = Some(Navigation {
                id: id.clone(),
                destination: where_to.into(),
                completed: tx,
            });
        }
        extras["type"] = json!("navigate");
        extras["nav_id"] = json!(id);
        extras["destination"] = json!(where_to);
        self.hub.send(extras);
        let start = Instant::now();
        loop {
            match rx.recv_timeout(Duration::from_millis(150)) {
                Ok(true) => return Ok(()),
                Ok(false) => {
                    return Err(lang
                        .text([
                            "입력이나 확인을 마친 뒤 다시 요청해 주세요.",
                            "Finish editing or confirming first.",
                            "現在の入力や確認を終えてください。",
                            "请先完成输入或确认。",
                        ])
                        .into())
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    if self.cancelled() || start.elapsed() > Duration::from_secs(9) {
                        break;
                    }
                }
            }
        }
        let mut pending = lock(&self.nav);
        if pending.as_ref().is_some_and(|v| v.id == id) {
            pending.take();
        }
        Err(lang
            .text([
                "화면이 열렸는지 확인할 수 없어요.",
                "Display did not confirm the change.",
                "画面の切替を確認できません。",
                "无法确认画面是否已打开。",
            ])
            .into())
    }

    fn feature_name(&self, id: &str) -> String {
        let catalog = deskpet_system::catalog(&self.language());
        catalog
            .as_array()
            .and_then(|rows| rows.iter().find(|r| r["id"] == id))
            .and_then(|row| row["title"].as_str())
            .unwrap_or(id)
            .to_string()
    }

    fn system_read(&self, section: &str, lang: Language) -> Result<Value> {
        let cfg = self.config();
        let link = self.hardware.link();
        let online = !link.address.is_empty();
        let kst = Utc::now().with_timezone(&chrono::FixedOffset::east_opt(9 * 3600).unwrap());
        let stamp = kst.format("%Y-%m-%d %H:%M:%S KST").to_string();
        let health = self.hardware.health();
        let on = |k: &str| lang.flag(cfg[k] == true);
        let desc = match section {
            "health" | "overview" => {
                let values = format!(
                    "CPU {} · RAM {} · {} {} · {} {}",
                    details_number(&health["temp"], " °C"),
                    details_number(&health["memory"], "%"),
                    lang.text(["저장공간", "Storage", "ストレージ", "存储"]),
                    details_number(&health["storage"], "%"),
                    lang.text(["팬", "Fan", "ファン", "风扇"]),
                    details_number(&health["fan"], " rpm")
                );
                let mut public = health.clone();
                public["version"] = json!(VERSION);
                public["online"] = json!(online);
                let mut lines = format!("DeskPet OS {VERSION}\n{values}");
                if section == "overview" {
                    public["locale"] = cfg["language"].clone();
                    public["ai"] = cfg["ai"]["provider"].clone();
                    lines.push_str(&format!(
                        "\n{stamp} · {} · {}",
                        self.endpoints.active().name(),
                        if online {
                            lang.text(["연결됨", "Connected", "接続済み", "已连接"])
                        } else {
                            lang.text(["오프라인", "Offline", "オフライン", "离线"])
                        }
                    ));
                }
                receipt(lines, false, public)
            }
            "capabilities" => {
                let rows = self.features(&self.language());
                let ids = rows
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|r| r["available"] != false)
                    .filter_map(|r| r["id"].as_str())
                    .collect::<Vec<_>>();
                let line = lang.text([
                    "제어 센터의 ‘모모가 할 수 있는 일’에서 명령과 필요한 승인을 확인하세요.",
                    "Open Control Center to see actions and approvals.",
                    "コントロールセンターで操作と許可を確認できます。",
                    "可在控制中心查看操作及授权要求。",
                ]);
                receipt(
                    format!(
                        "{} · {}\n{line}",
                        lang.text([
                            "지원 기능",
                            "Available actions",
                            "利用可能な操作",
                            "可用操作"
                        ]),
                        ids.len()
                    ),
                    false,
                    json!({"available":ids}),
                )
            }
            "clock" => receipt(
                &stamp,
                false,
                json!({"time":stamp,"timezone":"Asia/Seoul","synced":health["clockSynced"]}),
            ),
            "network" => receipt(
                if online {
                    lang.text([
                        "네트워크에 연결돼 있어요.",
                        "Network connected.",
                        "ネットワーク接続済みです。",
                        "网络已连接。",
                    ])
                } else {
                    lang.text([
                        "네트워크가 끊겨 있어요.",
                        "Offline.",
                        "オフラインです。",
                        "网络已断开。",
                    ])
                },
                false,
                json!({"online":online,"wifi":!link.wifi.is_empty()}),
            ),
            "wifi_scan" => {
                let count = self.hardware.scan().len();
                receipt(
                    format!(
                        "Wi-Fi · {count} · {}",
                        lang.text([
                            "이름은 기기에서만 확인하세요.",
                            "Names stay on the device.",
                            "名前は端末で確認してください。",
                            "名称仅在设备上查看。"
                        ])
                    ),
                    false,
                    json!({"count":count}),
                )
            }
            "audio" => receipt(
                format!(
                    "{} {}% · {} {} · {} {}",
                    lang.text(["음량", "Volume", "音量", "音量"]),
                    cfg["volume"],
                    lang.text(["음성", "Voice", "音声", "语音"]),
                    on("audio"),
                    lang.text(["알림", "Alerts", "通知", "提醒"]),
                    on("alerts")
                ),
                false,
                json!({"volume":cfg["volume"],"audio":cfg["audio"],"alerts":cfg["alerts"],"device":health["audio"]}),
            ),
            "display" => {
                let info = self.display_state();
                let mode = match (info["width"].as_u64(), info["height"].as_u64()) {
                    (Some(w), Some(h)) => format!("{w} × {h}"),
                    _ => lang
                        .text([
                            "해상도 확인 중",
                            "Waiting for display",
                            "画面を確認中",
                            "正在检测屏幕",
                        ])
                        .to_owned(),
                };
                let kind = match info["kind"].as_str() {
                    Some("hdmi") => lang.text([
                        "외부 모니터",
                        "External display",
                        "外部モニター",
                        "外接显示器",
                    ]),
                    Some("dsi") => "DSI",
                    Some("window") => lang.text([
                        "시뮬레이터 창",
                        "Simulator window",
                        "シミュレーターのウィンドウ",
                        "模拟器窗口",
                    ]),
                    Some("virtual") => {
                        lang.text(["가상 화면", "Virtual display", "仮想画面", "虚拟显示器"])
                    }
                    _ => lang.text(["화면", "Display", "画面", "显示器"]),
                };
                let mut line = format!("{kind} · {mode}");
                if let Some(ratio) = info["aspectRatio"].as_str() {
                    line.push_str(&format!(" · {ratio}"));
                }
                if info["kind"] == "dsi" {
                    line.push_str(&format!(
                        " · {} {}%",
                        lang.text(["밝기", "Brightness", "明るさ", "亮度"]),
                        cfg["brightness"]
                    ));
                    if let Some(angle) = info["rotation"].as_u64() {
                        line.push_str(&format!(" · {angle}°"));
                    }
                }
                if info["fallback"] == true {
                    line.push_str(lang.text([
                        " · 대체 모드 사용 중",
                        " · Using a fallback mode",
                        " · 代替モードを使用中",
                        " · 正在使用备用模式",
                    ]));
                }
                let modes = info["modes"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .take(64)
                    .collect::<Vec<_>>();
                if !modes.is_empty() {
                    let shown = modes
                        .iter()
                        .filter_map(|v| v.as_str())
                        .take(8)
                        .map(|v| v.replace('x', "×"))
                        .collect::<Vec<_>>()
                        .join(" · ");
                    let more = if modes.len() > 8 { " …" } else { "" };
                    line.push_str(&format!(
                        "\n{}  {shown}{more}",
                        lang.text(["지원 해상도", "Available", "対応解像度", "支持的分辨率"])
                    ));
                }
                receipt(
                    line,
                    false,
                    json!({"width":info["width"],"height":info["height"],"kind":info["kind"],
                 "actualRotation":info["rotation"],"requestedMode":cfg["displayMode"],"requestedOutput":cfg["displayOutput"],
                 "supportedModes":modes,"outputs":info["outputs"],"fallback":info["fallback"],
                 "aspectRatio":info["aspectRatio"],"supportedRatios":info["supportedRatios"],
                 "brightness":cfg["brightness"],"rotation":cfg["rotation"],"reduceMotion":cfg["reduceMotion"],
                 "reduceTransparency":cfg["reduceTransparency"],"language":cfg["language"]}),
                )
            }
            "privacy" => receipt(
                format!(
                    "{} {} · {} {} · {} {}",
                    lang.text(["마이크 허용", "Mic access", "マイク許可", "麦克风权限"]),
                    on("mic"),
                    lang.text(["카메라 허용", "Camera access", "カメラ許可", "相机权限"]),
                    on("camera"),
                    lang.text(["AI 전송", "AI sharing", "AI送信", "AI发送"]),
                    on("share")
                ),
                false,
                json!({"mic":cfg["mic"],"camera":cfg["camera"],"share":cfg["share"]}),
            ),
            "ai" => {
                let profile = self.endpoints.active();
                receipt(
                    format!("{} · {} · {}", profile.name(), profile.model(), on("share")),
                    false,
                    json!({"provider":profile.provider(),"share":cfg["share"]}),
                )
            }
            "search" => receipt(
                format!("MCP · {}", cfg["provider"].as_str().unwrap_or("auto")),
                false,
                json!({"mode":cfg["provider"],"extra":cfg["servers"].as_array().map(Vec::len).unwrap_or(0)}),
            ),
            "alerts" => {
                let pending = self.book()?.due()?;
                let count = pending.len();
                let ids = pending
                    .iter()
                    .filter_map(|v| v["id"].as_i64())
                    .take(20)
                    .collect::<Vec<_>>();
                receipt(
                    format!(
                        "{} · {count}",
                        lang.text([
                            "미확인 알림",
                            "Pending alerts",
                            "未確認の通知",
                            "待确认提醒"
                        ])
                    ),
                    false,
                    json!({"pending":count,"ids":ids}),
                )
            }
            "services" => {
                let units = self.hardware.services();
                let body = units
                    .as_object()
                    .unwrap()
                    .iter()
                    .map(|(k, v)| format!("{k} · {}", v.as_str().unwrap_or("—")))
                    .collect::<Vec<_>>()
                    .join("\n");
                receipt(body, false, units)
            }
            "update" => receipt(
                format!("DeskPet OS 1.0 · Rust {VERSION}"),
                false,
                json!({"version":VERSION,"native":"rust"}),
            ),
            _ => return Err(lang.unavailable()),
        };
        Ok(desc)
    }
    fn verified_setting(&self, field: &str, v: &Value, lang: Language) -> Result<Value> {
        let before = self.config();
        let name = self.feature_name(&format!("os_control.{field}"));
        let note = self.settings(json!({(field):v}), false)?;
        let after = self.config();
        if after[field] != *v || !lock(&self.prefs).readback(field, v) {
            return Err(lang
                .text([
                    "설정 저장을 확인하지 못했어요.",
                    "Could not confirm the saved value.",
                    "設定の保存を確認できません。",
                    "无法确认设置已保存。",
                ])
                .into());
        }
        let display = match field {
            "brightness" | "volume" => format!("{v}%"),
            "rotation" => format!(
                "{v}° · {}",
                lang.text([
                    "DSI 방향 설정 저장",
                    "DSI rotation saved",
                    "DSIの向きを保存",
                    "已保存 DSI 方向"
                ])
            ),
            "displayMode" | "displayOutput" => {
                let value = match v.as_str().unwrap_or_default() {
                    "auto" => lang.text(["자동", "Automatic", "自動", "自动"]).to_owned(),
                    "hdmi" => "HDMI / DP".to_owned(),
                    "dsi" => "DSI".to_owned(),
                    size => size.replace('x', " × "),
                };
                format!(
                    "{value} · {}",
                    lang.text([
                        "설정을 저장했어요. 실제 화면 크기는 화면 상태에서 확인하세요.",
                        "Preference saved. Check Display status for the current size.",
                        "設定を保存しました。実際のサイズは画面の状態で確認してください。",
                        "偏好已保存。请在屏幕状态中查看实际尺寸。"
                    ])
                )
            }
            _ if v.is_boolean() => lang.flag(v == true).to_owned(),
            _ => v.as_str().unwrap_or("").to_owned(),
        };
        let mut message = format!("{name} · {display}");
        if field == "brightness" && note["message"] != "설정을 저장했어요." {
            message.push_str(lang.text([
                " · 설정만 저장했어요. 화면 반영은 확인되지 않았어요.",
                " · Saved. Hardware change not confirmed.",
                " · 設定を保存しました。画面の変化は未確認です。",
                " · 已保存，未能确认屏幕变化。",
            ]));
        }
        Ok(receipt(
            message,
            before[field] != *v,
            json!({"setting":field,"value":v}),
        ))
    }

    fn user_choice(&self, act: &str, v: &Value, l: Language, extra: &str) -> Result<()> {
        let key = self.feature_name(&format!("os_control.{act}"));
        let value = match v {
            Value::Bool(flag) => l.flag(*flag).to_string(),
            Value::Null => String::new(),
            Value::String(s) => s.clone(),
            _ => v.to_string(),
        };
        let mut detail = key;
        if !value.is_empty() {
            detail.push_str(" · ");
            detail.push_str(&value)
        }
        if !extra.is_empty() {
            detail.push('\n');
            detail.push_str(extra)
        }
        if matches!(act, "mic" | "camera" | "share") && v == true {
            detail.push_str(l.text([
                "\n권한을 켜도 녹음이나 촬영은 별도로 시작해야 해요.",
                "\nYou still control when capture starts.",
                "\n録音や撮影の開始は別の操作です。",
                "\n授权后仍需单独开启录音或拍照。",
            ]));
        }
        if matches!(act, "reboot" | "poweroff") {
            detail.push_str(if self.hardware.simulator {
                l.text([
                    "\nPC 전원은 바뀌지 않아요.",
                    "\nYour computer will stay on.",
                    "\nPCの電源には影響しません。",
                    "\n不会影响电脑电源。",
                ])
            } else {
                l.text([
                    "\n진행 중인 대화가 끝나요.",
                    "\nCurrent conversations will end.",
                    "\n進行中の会話が終了します。",
                    "\n当前对话将结束。",
                ])
            })
        }
        let kind = match act {
            "photo" => "photo",
            "reboot" | "poweroff" => "power",
            "clear_chat" => "delete",
            "restore" => "restore",
            "share" | "camera" | "mic" => "permission",
            "apply_update" | "rollback" => "update",
            _ => "system",
        };
        if self.approve(
            l.text([
                "모모가 이 작업을 실행할까요?",
                "Let Momo do this?",
                "モモに実行させますか？",
                "允许莫莫执行此操作？",
            ]),
            &detail,
            kind,
        ) && !self.cancelled()
        {
            Ok(())
        } else {
            Err(l.closed())
        }
    }
    pub(super) fn dispatch_os(&self, op: &str, raw: &Value) -> Result<Value> {
        let language = self.language();
        let l = Language::new(&language);
        let args = deskpet_system::validate(op, raw)?;
        if self.cancelled() {
            return Err(STOPPED.into());
        }
        if op == "os_status" {
            let section = str_field(&args, "section")?;
            return self.system_read(section, l);
        }
        let act = str_field(&args, "action")?;
        let val = &args["value"];
        let text = val.as_str().unwrap_or("");
        let cfg = self.config();
        let keys = self.keys();
        if self.endpoints.contains_secret(text) {
            return Err(BAD.into());
        }
        let mut context = String::new();
        let mut expected = String::new();
        let mut profile = None;
        let mut restored = None;
        if matches!(act, "rotation" | "brightness") && self.display_state()["kind"] == "hdmi" {
            return Err(l
                .text([
                    "이 설정은 내장 DSI 화면 전용이에요. 외부 모니터에서 조절하세요.",
                    "This setting is for the DSI panel. Use the monitor’s own controls.",
                    "内蔵DSI画面用の設定です。外部モニター側で調整してください。",
                    "此设置仅用于内置 DSI 屏幕。请使用显示器的控制面板。",
                ])
                .to_owned());
        }
        let mut aspect = None;
        if matches!(act, "displayOutput" | "displayMode" | "displayAspect") {
            let input = if act == "displayAspect" {
                let info = self.display_state();
                let target = super::display::aspect_mode(&info, text).ok_or_else(|| {
                    l.text([
                        "연결된 화면이 지원하는 비율을 선택해 주세요.",
                        "Choose an aspect ratio supported by this display.",
                        "接続した画面が対応する縦横比を選んでください。",
                        "请选择屏幕支持的宽高比。",
                    ])
                    .to_owned()
                })?;
                let input = json!({"displayMode":target});
                aspect = Some((info, target));
                input
            } else {
                json!({(act):val})
            };
            self.display_request(input)
                .map_err(|e| service_text(&language, &e).to_owned())?;
            context =
                if self.hardware.simulator {
                    l.text([
                        "시뮬레이터 창만 변경해요. PC의 화면 설정은 그대로예요.",
                        "Only the simulator window will resize.",
                        "シミュレーターのウィンドウだけを変更します。",
                        "仅调整模拟器窗口大小。",
                    ])
                } else {
                    l.text(["화면이 잠시 꺼질 수 있어요. 연결을 바꾸면 권장 해상도로 시작해요.",
                    "The display may briefly turn off. New outputs start in their preferred mode.",
                    "画面が一時的に消える場合があります。接続変更時は推奨解像度で開始します。",
                    "屏幕可能短暂熄灭，切换输出后使用推荐分辨率。"])
                }
                .into();
            if let Some((_, target)) = &aspect {
                if target != "auto" {
                    context = format!("{}\n{context}", target.replace('x', " × "));
                }
            }
        }
        if act == "provider" {
            lock(&self.prefs).merge(&json!({"provider":text}), false)?;
        }
        if act == "photo" {
            if self.hardware.simulator {
                return Err(l
                    .text([
                        "PC에서는 실제 사진을 찍지 않아요.",
                        "This simulator does not capture photos.",
                        "PCでは撮影しません。",
                        "电脑模拟器不会拍摄照片。",
                    ])
                    .into());
            }
            if cfg["camera"] != true {
                return Err(l
                    .text([
                        "먼저 설정에서 카메라를 허용해 주세요.",
                        "Enable camera access in Settings first.",
                        "設定でカメラを許可してください。",
                        "请先在设置中允许使用摄像头。",
                    ])
                    .into());
            }
            context = l
                .text([
                    "사진 한 장을 이 화면에서만 미리 봐요. 저장·전송하지 않아요.",
                    "Preview one photo here. It will not be stored or sent.",
                    "写真を1枚だけ表示します。保存や送信はしません。",
                    "仅在本机预览一张照片，不保存也不发送。",
                ])
                .into()
        }
        if act == "ack" {
            let alert = self
                .book()?
                .due()?
                .into_iter()
                .find(|a| a["id"] == *val)
                .ok_or_else(|| l.unavailable())?;
            context = alert["title"].as_str().unwrap_or("").to_owned();
        }
        if act == "restore" {
            restored = Some(self.restore_values(&Value::Null)?);
        }
        if act == "wifi_connect" {
            context = l
                .text([
                    "암호는 기기의 Wi-Fi 설정에 직접 입력하세요.",
                    "Enter the password in the Wi-Fi settings on this device.",
                    "パスワードは端末のWi-Fi設定で入力してください。",
                    "请在本机的Wi-Fi设置中输入密码。",
                ])
                .into();
        }
        if act == "model" {
            let current = self.endpoints.active();
            if current.provider() == "openai" {
                return Err(l
                    .text([
                        "OpenAI Realtime은 지정된 모델을 사용해요. 다른 연결을 선택해 주세요.",
                        "OpenAI Realtime uses a fixed model. Select another connection first.",
                        "OpenAI Realtimeのモデルは固定です。別の接続先を選んでください。",
                        "OpenAI Realtime 使用固定模型，请先选择其他连接。",
                    ])
                    .into());
            }
            if current.model() == text {
                return Ok(receipt(
                    format!("{} · {text}", current.name()),
                    false,
                    json!({}),
                ));
            }
            if self.hardware.offline.load(Ordering::Relaxed) {
                return Err(OFFLINE.into());
            }
            let next = current.with_model(text)?;
            next.ensure(true)?;
            context=format!("{} · {} → {}\n{}\n{}",current.name(),current.model(),text,current.url(),l.text([
              "이 서버의 모델 목록에서 확인한 뒤, 전송과 마이크를 끄고 AI 문맥을 지워요.",
              "Check this server’s model list, then turn off sharing and the mic and clear AI context.",
              "サーバーのモデル一覧で確認し、送信とマイクをオフにして文脈を消去します。",
              "先查询服务器的模型列表，再关闭发送和麦克风并清除 AI 上下文。"
            ]));
            profile = Some(next);
        }
        if act == "ai_provider" {
            let p = self.endpoints.candidate(&json!({"provider":text}))?;
            if p.ensure(true).is_err() {
                self.navigate("ai", json!({"provider":text}), l)?;
                return Ok(receipt(
                    l.text([
                        "연결 설정을 열었어요. 기기에서 모델과 인증을 확인하고 적용하세요.",
                        "Connection settings opened. Check the model and credentials here.",
                        "接続設定を開きました。モデルと認証を確認してください。",
                        "已打开连接设置，请确认模型和凭据。",
                    ]),
                    false,
                    json!({}),
                ));
            }
            context = format!(
                "{} · {}\n{}\n{}",
                p.name(),
                p.model(),
                p.url(),
                l.text([
                    "전송 동의와 마이크를 끄고 이전 AI 문맥을 지워요.",
                    "This clears AI context and turns off sharing and the mic.",
                    "文脈を消去し、送信とマイクをオフにします。",
                    "将清除AI上下文并关闭发送权限和麦克风。"
                ])
            );
            profile = Some(p)
        }
        if matches!(act, "test_ai" | "models" | "share" | "discover") {
            context = if act == "discover" {
                format!("MCP · {}", cfg["provider"].as_str().unwrap_or(""))
            } else {
                let p = self.endpoints.active();
                format!("{} · {}\n{}", p.name(), p.model(), p.url())
            };
            if act == "share" && val == true {
                context.push_str(l.text([
                    "\n대화 내용과 문맥을 전송하며 서비스 요금이 발생할 수 있어요.",
                    "\nMessages and context may be sent. Provider fees may apply.",
                    "\n会話内容と文脈を送信します。料金がかかる場合があります。",
                    "\n将发送消息和上下文，服务商可能收费。",
                ]))
            }
        }
        if matches!(act, "apply_update" | "rollback" | "check_update") {
            if self.hardware.simulator {
                return Err(l.unavailable());
            }
            let state = self.hardware.update_info();
            if state["ok"] != true {
                return Err(l.unavailable());
            }
            if act == "check_update" {
                let ver = state["candidate"].as_str().unwrap_or("");
                let notice = if state["available"] == true {
                    format!(
                        "{} · {ver}",
                        l.text([
                            "서명 검사 통과",
                            "Signature verified",
                            "署名確認済み",
                            "签名已验证"
                        ])
                    )
                } else {
                    l.text([
                        "준비된 서명 업데이트가 없어요.",
                        "No verified update is staged.",
                        "署名済みの更新がありません。",
                        "没有已验证的更新包。",
                    ])
                    .into()
                };
                return Ok(receipt(
                    notice,
                    false,
                    json!({"available":state["available"],"candidate":ver,"previous":state["previous"]}),
                ));
            }
            let target = if act == "apply_update" {
                expected = state["sha256"]
                    .as_str()
                    .ok_or_else(|| l.unavailable())?
                    .into();
                state["candidate"]
                    .as_str()
                    .ok_or_else(|| l.unavailable())?
                    .to_owned()
            } else {
                expected = state["previous"]
                    .as_str()
                    .ok_or_else(|| l.unavailable())?
                    .into();
                expected.clone()
            };
            context = format!(
                "{VERSION} → {target}\n{}",
                l.text([
                    "비서가 다시 시작되고 대화가 종료됩니다.",
                    "This restarts the assistant and ends this conversation.",
                    "会話を終えてアシスタントを再起動します。",
                    "当前对话将结束，助手将重启。"
                ])
            );
        }
        if self.cancelled() {
            return Err(STOPPED.into());
        }
        if deskpet_system::permission(act) == "confirm" {
            self.user_choice(act, val, l, &context)?;
        }
        if self.cancelled() {
            return Err(STOPPED.into());
        }
        let title = self.feature_name(&format!("os_control.{act}"));
        if let Some((offered, target)) = aspect {
            // A hotplug, manual resize or changed EDID may have invalidated the
            // exact mode that was displayed in the approval dialog.
            if self.display_state() != offered {
                return Err(l
                    .text([
                        "화면 연결이나 크기가 바뀌었어요. 다시 선택해 주세요.",
                        "The display changed. Choose the aspect ratio again.",
                        "画面が変わりました。縦横比を選び直してください。",
                        "屏幕已更改，请重新选择宽高比。",
                    ])
                    .to_owned());
            }
            let mut saved = self.verified_setting("displayMode", &json!(target), l)?;
            if text != "auto" {
                saved["message"] = json!(format!(
                    "{title} · {text}\n{}",
                    saved["message"].as_str().unwrap_or_default()
                ));
            }
            saved["data"]["requestedAspect"] = val.clone();
            if lock(&self.room).voice {
                self.hub.send(json!({"type":"voice","active":false}));
            }
            return Ok(saved);
        }
        match act {
            "volume" | "brightness" | "audio" | "alerts" | "rotation" | "mic" | "camera"
            | "displayMode" | "displayOutput" | "share" | "reduceMotion" | "reduceTransparency"
            | "language" | "provider" => {
                let v = self.verified_setting(act, val, l)?;
                if ((matches!(act, "share" | "mic") && val == false)
                    || matches!(act, "displayMode" | "displayOutput"))
                    && lock(&self.room).voice
                {
                    // End local capture immediately. The agent consumes the receipt,
                    // does not forward it, and then closes the voice session.
                    self.hub.send(json!({"type":"voice","active":false}));
                }
                Ok(v)
            }
            "open" | "mood" | "sleep" | "wake" | "wifi_connect" | "voice_start" => {
                let dest = match act {
                    "open" => text,
                    "wifi_connect" => "wifi",
                    _ => act,
                };
                if dest == "housing" && !self.hardware.simulator {
                    return Err(l.unavailable());
                }
                let extra = match act {
                    "mood" => json!({"mood":text}),
                    "wifi_connect" => json!({"focus":"connect","ssid":text}),
                    _ => json!({}),
                };
                self.navigate(dest, extra, l)?;
                let label = if act == "open" {
                    self.feature_name(&format!("os_control.open.{dest}"))
                } else {
                    title
                };
                let detail = match dest {
                    "voice_start" => l.text([
                        "화면에서 음성 시작을 확인하세요.",
                        "Confirm voice on the device.",
                        "画面で音声開始を確認してください。",
                        "请在设备上确认语音启动。",
                    ]),
                    "wifi" if act == "wifi_connect" => l.text([
                        "Wi-Fi 입력 화면을 열었어요. 연결을 마쳐 주세요.",
                        "Finish connecting on the device.",
                        "端末で接続を完了してください。",
                        "请在设备上完成连接。",
                    ]),
                    _ => l.text([
                        "화면 표시 확인",
                        "Shown on device",
                        "表示を確認しました",
                        "已在设备上显示",
                    ]),
                };
                Ok(receipt(
                    format!("{label} · {detail}"),
                    true,
                    json!({"destination":dest}),
                ))
            }
            "voice_stop" => {
                self.hub.send(json!({"type":"voice","active":false}));
                Ok(receipt(
                    l.text([
                        "음성 종료를 요청했어요.",
                        "Voice stop requested.",
                        "音声停止を要求しました。",
                        "已请求停止语音。",
                    ]),
                    true,
                    json!({}),
                ))
            }
            "poweroff" | "reboot" => {
                self.hardware.power(act)?;
                let status = if self.hardware.simulator {
                    l.text([
                        "모의 실행 · PC 전원은 그대로예요.",
                        "Simulated. PC power unchanged.",
                        "シミュレーションです。PCの電源は変わりません。",
                        "仅模拟，未改变电脑电源。",
                    ])
                } else {
                    l.text([
                        "기기에 요청을 전달했어요.",
                        "Request accepted by the device.",
                        "端末に要求を送りました。",
                        "设备已接收请求。",
                    ])
                };
                Ok(receipt(
                    format!("{title} · {status}"),
                    !self.hardware.simulator,
                    json!({"simulated":self.hardware.simulator}),
                ))
            }
            "photo" => {
                self.run(Work::Photo, mpsc::channel::<Input>().1)?;
                Ok(receipt(
                    l.text([
                        "사진 한 장을 기기 화면에만 보냈어요.",
                        "One photo sent to this screen only.",
                        "端末に写真を1枚だけ表示しました。",
                        "已将一张照片发送至本机屏幕。",
                    ]),
                    true,
                    json!({"local_preview":true}),
                ))
            }
            "model" | "ai_provider" => {
                let mut p = profile.ok_or(BAD)?;
                if act == "model" {
                    p = self.endpoints.prepare(p)?;
                    if !p.models()?.iter().any(|m| m == text) {
                        return Err(service_text(
                            &language,
                            "모델 목록을 확인하고 사용 가능한 모델을 선택해 주세요.",
                        )
                        .into());
                    }
                    if self.cancelled() {
                        return Err(STOPPED.into());
                    }
                }
                let provider = p.provider().to_owned();
                let model = p.model().to_owned();
                let name = format!("{} · {}", p.name(), p.model());
                lock(&self.prefs).change(&json!({"mic":false,"share":false}), false, false)?;
                self.agent.clear();
                self.hub.send(json!({"type":"voice","active":false}));
                self.endpoints.store(p)?;
                let stored = self.endpoints.active();
                if stored.provider() != provider || stored.model() != model {
                    return Err(l.unavailable());
                }
                self.refresh();
                Ok(receipt(
                    format!(
                        "{} · {name}",
                        l.text([
                            "연결 변경 · 전송 꺼짐",
                            "Connection changed, sharing off",
                            "接続変更・送信オフ",
                            "连接已更改，发送已关闭"
                        ])
                    ),
                    true,
                    json!({}),
                ))
            }
            "clear_chat" => {
                lock(&self.room).history.clear();
                if let Some(p) = &self.planner {
                    p.clear_context()
                }
                self.agent.clear();
                self.refresh();
                Ok(receipt(
                    l.text([
                        "대화와 참조를 지웠어요. 수첩은 유지했어요.",
                        "Cleared chat and context, kept the planner.",
                        "会話と文脈を消去し、手帳は保持しました。",
                        "已清空对话和上下文，记事本已保留。",
                    ]),
                    true,
                    json!({}),
                ))
            }
            "backup" => {
                let p = lock(&self.prefs);
                let _ = p.backup()?;
                p.load_backup(&Value::Null)?;
                Ok(receipt(
                    l.text([
                        "화면과 소리 설정을 백업하고 다시 확인했어요.",
                        "Settings were backed up and rechecked.",
                        "設定をバックアップして再確認しました。",
                        "已备份并复核设置。",
                    ]),
                    true,
                    json!({}),
                ))
            }
            "restore" => {
                let data = restored.ok_or(BAD)?;
                self.hub.send(json!({"type":"voice","active":false}));
                self.settings(data.clone(), false)?;
                let cfg = self.config();
                if !data
                    .as_object()
                    .is_some_and(|m| m.iter().all(|(k, v)| cfg[k] == *v))
                {
                    return Err(l.unavailable());
                }
                Ok(receipt(
                    l.text([
                        "설정을 복원하고 마이크·카메라·AI 전송을 껐어요.",
                        "Restored settings. Mic, camera and sharing are off.",
                        "設定を復元し、マイク・カメラ・AI送信をオフにしました。",
                        "已恢复设置并关闭麦克风、摄像头和AI发送。",
                    ]),
                    true,
                    json!({}),
                ))
            }
            "ack" => {
                let id = val.as_i64().ok_or(BAD)?;
                if !self.book()?.ack(id)? || self.book()?.due()?.iter().any(|v| v["id"] == *val) {
                    return Err(l.unavailable());
                }
                self.refresh();
                Ok(receipt(
                    l.text([
                        "알림을 확인했어요.",
                        "Alert acknowledged.",
                        "通知を確認しました。",
                        "已确认提醒。",
                    ]),
                    true,
                    json!({}),
                ))
            }
            "discover" | "test_ai" | "models" => {
                if self.hardware.offline.load(Ordering::Relaxed) {
                    return Err(OFFLINE.into());
                }
                let count = if act == "discover" {
                    self.agent
                        .discover(&cfg, &keys)?
                        .as_array()
                        .map_or(0, Vec::len)
                } else {
                    let p = self.endpoints.prepare(self.endpoints.active())?;
                    if p.provider() == "openai" {
                        let k = p.openai_key().ok_or(MUTED)?;
                        self.agent.check_api(k)?;
                        if act == "models" && !self.cancelled() {
                            self.navigate(
                                "models",
                                json!({"focus":"models","provider":"openai"}),
                                l,
                            )?;
                        }
                        1
                    } else {
                        let choices = p.models()?;
                        if self.cancelled() {
                            return Err(STOPPED.into());
                        }
                        if act == "test_ai"
                            && !p.model().is_empty()
                            && !choices.iter().any(|m| m == p.model())
                        {
                            return Err(service_text(
                                &language,
                                "모델 목록을 확인하고 사용 가능한 모델을 선택해 주세요.",
                            )
                            .into());
                        }
                        if act == "models" {
                            // Only the local display receives model names. No second
                            // request, automatic switch or model-generated URLs.
                            self.navigate(
                                "models",
                                json!({"focus":"models","provider":p.provider(),"models":choices}),
                                l,
                            )?;
                        }
                        choices.len()
                    }
                };
                Ok(receipt(
                    format!("{title} · {count}"),
                    false,
                    json!({"count":count}),
                ))
            }
            "apply_update" | "rollback" => {
                if !self.hardware.request_update(act, &expected) {
                    return Err(l.unavailable());
                }
                Ok(receipt(
                    l.text([
                        "요청을 접수했어요. 재시작 후 버전을 확인하세요.",
                        "Request queued. Check the version after restart.",
                        "要求を受け付けました。再起動後に確認してください。",
                        "请求已提交，请在重启后检查版本。",
                    ]),
                    false,
                    json!({"queued":true}),
                ))
            }
            _ => Err(l.unavailable()),
        }
    }

    pub(super) fn run_local_system(&self, work: Vec<(String, Value)>) -> Result<()> {
        if work.len() > 6 {
            return Err(BAD.into());
        }
        for (name, args) in &work {
            deskpet_system::validate(name, args)?;
        }
        let mut done = Vec::new();
        let mut wiped = false;
        for (name, args) in work {
            match self.dispatch_os(&name, &args) {
                Ok(v) => {
                    if args["action"] == "clear_chat" {
                        wiped = true;
                    }
                    done.push(v["message"].as_str().ok_or(BAD)?.to_owned())
                }
                Err(e) => {
                    if done.is_empty() {
                        return Err(e);
                    }
                    done.push(e);
                    break;
                }
            }
        }
        if !wiped {
            self.emit(json!({"type":"done","text":done.join("\n"),"sources":[]}))
        }
        Ok(())
    }
}
