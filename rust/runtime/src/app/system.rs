//! OS capabilities shared by offline instructions and model calls. There is
//! no general command runner, arbitrary filesystem path or raw credential tool.
use super::*;

pub(super) struct Navigation {
    id: String,
    destination: String,
    completed: SyncSender<bool>,
}

// The panel acknowledges after presenting its frame. Two 7.4 MP software
// outputs can take longer than the normal 9 s during ARM emulation. Scale
// only the upper bound for this reply, never an approval or a copy grant.
fn presentation_timeout(screen: &Value) -> Duration {
    let pixels = screen["width"]
        .as_u64()
        .unwrap_or(0)
        .saturating_mul(screen["height"].as_u64().unwrap_or(0));
    Duration::from_secs(pixels.div_ceil(140_000).clamp(9, 60))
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
        if let Some(rows) = rows.as_array_mut() {
            for entry in rows {
                let id = entry["id"].as_str().unwrap_or("");
                let excluded = if self.hardware.simulator {
                    matches!(
                        id,
                        "os_control.photo"
                            | "os_control.hide_photo"
                            | "os_control.apply_update"
                            | "os_control.rollback"
                            | "os_control.check_update"
                    )
                } else {
                    matches!(id, "os_control.open.housing" | "os_control.copy_source")
                };
                if excluded {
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
        let timeout = presentation_timeout(&lock(&self.screen));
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
                    if self.cancelled() || start.elapsed() >= timeout {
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
            "appearance" => {
                let label = lang.text([
                    "저장된 밝기",
                    "Saved brightness",
                    "設定した明るさ",
                    "保存的亮度",
                ]);
                let motion = lang.text([
                    "동작 줄이기",
                    "Reduce motion",
                    "視差効果を減らす",
                    "减弱动态效果",
                ]);
                let transparency = lang.text([
                    "투명도 줄이기",
                    "Reduce transparency",
                    "透明度を下げる",
                    "降低透明度",
                ]);
                receipt(
                    format!(
                        "{label} {}% · {} · {motion} {} · {transparency} {}",
                        cfg["brightness"],
                        cfg["language"].as_str().unwrap_or("ko"),
                        on("reduceMotion"),
                        on("reduceTransparency")
                    ),
                    false,
                    json!({"brightness":cfg["brightness"],"reduceMotion":cfg["reduceMotion"],"reduceTransparency":cfg["reduceTransparency"],"language":cfg["language"]}),
                )
            }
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
                let labels = ids
                    .iter()
                    .map(|id| format!("#{id}"))
                    .collect::<Vec<_>>()
                    .join(", ");
                let suffix = if ids.is_empty() {
                    String::new()
                } else {
                    format!(" · {labels}")
                };
                receipt(
                    format!(
                        "{} · {count}{suffix}",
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
    // A tool can select a numbered result, never supply a URL. Only the
    // panel receives the URL; it must still match the latest reference list.
    fn selected_source(&self, value: &Value, lang: Language) -> Result<String> {
        let index = value.as_u64().and_then(|v| v.checked_sub(1)).ok_or(BAD)? as usize;
        let link = {
            let room = lock(&self.room);
            room.history
                .iter()
                .rev()
                .filter(|row| row["role"] == "assistant")
                .filter_map(|row| row["sources"].as_array())
                .find(|rows| !rows.is_empty())
                .and_then(|rows| rows.get(index))
                .and_then(|row| row["url"].as_str())
                .map(str::to_owned)
        }
        .ok_or_else(|| lang.unavailable())?;
        let site = link
            .strip_prefix("https://")
            .or_else(|| link.strip_prefix("http://"))
            .and_then(|tail| tail.split(['/', '?', '#']).next())
            .ok_or(BAD)?;
        if link.len() > 4096
            || site.is_empty()
            || site.contains(['@', '%', '\\'])
            || link.chars().any(|c| {
                c.is_control()
                    || c.is_whitespace()
                    || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
            })
            || self.endpoints.contains_secret(&link)
        {
            return Err(BAD.into());
        }
        Ok(link)
    }

    fn show_work(
        &self,
        act: &str,
        val: &Value,
        label: &str,
        lang: Language,
        source: Option<String>,
    ) -> Result<Value> {
        let mut extra = if val.is_null() {
            json!({})
        } else {
            json!({"value":val})
        };
        match act {
            "view_entry" => {
                let item = self.book()?.get(val.as_i64().ok_or(BAD)?)?;
                extra["rev"] = json!(item["rev"].as_i64().ok_or(BAD)?);
            }
            "view_day" => {
                let today = Utc::now()
                    .with_timezone(&chrono::FixedOffset::east_opt(9 * 3600).unwrap())
                    .date_naive();
                let day = match val.as_str().ok_or(BAD)? {
                    "today" => today,
                    "tomorrow" => today.succ_opt().ok_or(BAD)?,
                    "yesterday" => today.pred_opt().ok_or(BAD)?,
                    text => chrono::NaiveDate::parse_from_str(text, "%Y-%m-%d").map_err(|_| BAD)?,
                };
                extra["value"] = json!(day.to_string());
            }
            "show_source" | "copy_source" => {
                let url = source.ok_or(BAD)?;
                if self.selected_source(val, lang)? != url {
                    return Err(lang.unavailable());
                }
                extra["url"] = json!(url);
            }
            _ => {}
        }
        self.navigate(act, extra, lang)?;
        let detail = if act == "copy_source" {
            lang.text([
                "주소를 복사했어요.",
                "Link copied.",
                "リンクをコピーしました。",
                "已复制链接。",
            ])
        } else {
            lang.text([
                "화면 표시 확인",
                "Shown on device",
                "表示を確認しました",
                "已在设备上显示",
            ])
        };
        Ok(receipt(
            format!("{label} · {detail}"),
            true,
            json!({"destination":act}),
        ))
    }

    fn acknowledge(&self, act: &str, val: &Value, l: Language) -> Result<Value> {
        let rows = self.book()?.due()?;
        if rows.is_empty() {
            return Err(l
                .text([
                    "확인할 알림이 없어요.",
                    "No pending alerts.",
                    "未確認の通知はありません。",
                    "没有未读提醒。",
                ])
                .into());
        }
        if act == "ack_current" && rows.len() != 1 {
            return Err(l
                .text([
                    "여러 알림이 있어요. 확인할 알림 번호를 알려 주세요.",
                    "Which alert ID should I acknowledge?",
                    "確認する通知番号を教えてください。",
                    "请指定要确认的提醒编号。",
                ])
                .into());
        }
        if act == "ack_all" && rows.len() > 20 {
            return Err(l
                .text([
                    "한 번에 20개까지 확인할 수 있어요. 번호로 먼저 확인해 주세요.",
                    "More than 20 pending. Choose an individual alert ID first.",
                    "20件を超えています。先に番号を指定してください。",
                    "未读提醒超过20条，请先指定一条。",
                ])
                .into());
        }
        let mut ids = Vec::new();
        let mut titles = Vec::new();
        for row in rows {
            let id = row["id"].as_i64().ok_or(BAD)?;
            if act == "ack" && Some(id) != val.as_i64() {
                continue;
            }
            ids.push(id);
            let name = row["title"]
                .as_str()
                .unwrap_or("")
                .chars()
                .take(48)
                .collect::<String>();
            titles.push(format!("#{id} · {name}"));
        }
        if ids.is_empty() {
            return Err(l.unavailable());
        }
        self.user_choice(act, val, l, &titles.join("\n"))?;
        if self.cancelled() {
            return Err(STOPPED.into());
        }
        let planner = self.book()?;
        let ok = if act == "ack" {
            planner.ack(ids[0])?
        } else {
            planner.ack_exact(&ids)?
        };
        if !ok
            || planner
                .due()?
                .iter()
                .any(|row| row["id"].as_i64().is_some_and(|id| ids.contains(&id)))
        {
            return Err(l
                .text([
                    "알림 목록이 바뀌었어요. 다시 확인해 주세요.",
                    "Alerts changed. Check again.",
                    "通知が変わりました。もう一度確認してください。",
                    "提醒已变更，请重新确认。",
                ])
                .into());
        }
        self.refresh();
        let mut msg = l
            .text([
                "알림을 확인했어요.",
                "Alert acknowledged.",
                "通知を確認しました。",
                "已确认提醒。",
            ])
            .to_owned();
        if act == "ack_all" {
            msg.push_str(&format!(" · {}", ids.len()))
        }
        Ok(receipt(msg, true, json!({"acknowledged":ids.len()})))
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
            "copy_source" => "copy_source",
            "reboot" | "poweroff" => "power",
            "clear_chat" => "delete",
            "apply_update" | "rollback" => "update",
            _ => "system",
        };
        if self.review_action(
            l.text([
                "모모가 이 작업을 실행할까요?",
                "Let Momo do this?",
                "モモに実行させますか？",
                "允许莫莫执行此操作？",
            ]),
            &detail,
            kind,
            (act == "copy_source").then_some(extra),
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
        let args = deskpet_system::validate(op, raw).map_err(|reason| {
            if reason == deskpet_system::MANUAL {
                deskpet_system::settings_notice(&language)
            } else {
                BAD
            }
        })?;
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
        if matches!(act, "ack" | "ack_current" | "ack_all") {
            return self.acknowledge(act, val, l);
        }
        let source = if matches!(act, "copy_source" | "show_source") {
            if act == "copy_source" && !self.hardware.simulator {
                return Err(l.unavailable());
            }
            let url = self.selected_source(val, l)?;
            if act == "copy_source" {
                context = url.clone();
            }
            Some(url)
        } else {
            None
        };
        if act == "voice_start" {
            self.permitted(true)?;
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
        if matches!(act, "test_ai" | "models" | "discover") {
            context = if act == "discover" {
                format!("MCP · {}", cfg["provider"].as_str().unwrap_or(""))
            } else {
                let p = self.endpoints.active();
                format!("{} · {}\n{}", p.name(), p.model(), p.url())
            };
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
        match act {
            "new_entry" | "find_entries" | "view_day" | "view_entry" | "find_capability"
            | "maximize" | "minimize" | "restore_window" | "close_window" | "scroll_up"
            | "scroll_down" | "show_source" | "copy_source" | "greet" | "hide_photo" => {
                self.show_work(act, val, &title, l, source)
            }
            "stop" => Ok(receipt(
                l.text([
                    "중단할 다른 작업이 없어요.",
                    "No other operation is active.",
                    "停止する処理はありません。",
                    "没有其他正在进行的操作。",
                ]),
                false,
                json!({"active":false}),
            )),
            "open" | "mood" | "sleep" | "wake" | "voice_start" => {
                let dest = if act == "open" { text } else { act };
                if dest == "housing" && !self.hardware.simulator {
                    return Err(l.unavailable());
                }
                let extra = if act == "mood" {
                    json!({"mood":text})
                } else {
                    json!({})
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
            "discover" | "test_ai" | "models" => {
                if self.hardware.offline.load(Ordering::Relaxed) {
                    return Err(OFFLINE.into());
                }
                let mut model_names = Vec::new();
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
                        if act == "models" && deskpet_system::public_model_id(p.model()) {
                            model_names.push(p.model().to_string());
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
                            model_names.extend(
                                choices
                                    .iter()
                                    .filter(|id| {
                                        deskpet_system::public_model_id(id)
                                            && !self.endpoints.contains_secret(id)
                                    })
                                    .take(12)
                                    .cloned(),
                            );
                        }
                        choices.len()
                    }
                };
                if self.cancelled() {
                    return Err(STOPPED.into());
                }
                let model_summary = if model_names.is_empty() {
                    String::new()
                } else {
                    format!("\n{}", model_names.join(", "))
                };
                Ok(receipt(
                    format!("{title} · {count}{model_summary}"),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_deadline_uses_pixel_count_in_both_orientations_and_is_bounded() {
        let seconds =
            |w: u64, h: u64| presentation_timeout(&json!({"width":w, "height":h})).as_secs();
        assert_eq!(presentation_timeout(&Value::Null).as_secs(), 9);
        assert_eq!(seconds(800, 480), 9);
        assert_eq!(seconds(480, 800), 9);
        assert_eq!(seconds(5120, 1440), 53);
        assert_eq!(seconds(1440, 5120), 53);
        assert_eq!(seconds(5120, 1728), 60);
        assert_eq!(seconds(u64::MAX, u64::MAX), 60);
    }
}
