//! Output preferences are durable. The actual mode belongs to the live panel.
//! Never derive a successful hardware switch from a saved preference.
use super::*;

const INVALID: &str = "화면 연결 정보가 올바르지 않아요.";
const UNSUPPORTED: &str = "현재 화면에서 지원하는 해상도를 선택해 주세요.";
const UNAVAILABLE: &str = "연결된 화면을 선택하거나 자동을 사용하세요.";

fn usable_name(s: &str) -> bool {
    (1..=48).contains(&s.len())
        && s.as_bytes()[0].is_ascii_alphanumeric()
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"-_. ".contains(&c))
}

fn target(v: &Value) -> bool {
    matches!(v.as_str(), Some("hdmi" | "dsi"))
}

fn normalize(input: &Value, simulator: bool) -> Result<Value> {
    let checked = |s: &str| {
        input[s]
            .as_u64()
            .filter(|v| (1..=16384).contains(v))
            .ok_or(INVALID)
    };
    let width = checked("width")?;
    let height = checked("height")?;
    let output = input["output"]
        .as_str()
        .filter(|s| usable_name(s))
        .ok_or(INVALID)?;
    let kind = input["kind"].as_str().ok_or(INVALID)?;
    if !matches!(kind, "dsi" | "hdmi" | "window" | "virtual")
        || (simulator && kind != "window")
        || (!simulator && kind == "window")
    {
        return Err(INVALID.into());
    }
    let fallback = input["fallback"].as_bool().ok_or(INVALID)?;
    let list = input["modes"]
        .as_array()
        .filter(|m| m.len() <= 256)
        .ok_or(INVALID)?;
    let mut modes = Vec::new();
    for item in list {
        let value = item
            .as_str()
            .filter(|v| deskpet_system::valid_mode(v))
            .ok_or(INVALID)?;
        if value != "auto" && !modes.contains(&value) {
            modes.push(value)
        }
    }
    let mut outputs = Vec::new();
    if let Some(items) = input.get("outputs") {
        for item in items.as_array().filter(|o| o.len() <= 8).ok_or(INVALID)? {
            if !target(item) {
                return Err(INVALID.into());
            }
            if !outputs.contains(item) {
                outputs.push(item.clone())
            }
        }
    }
    if matches!(kind, "dsi" | "hdmi") && !outputs.iter().any(|v| v == kind) {
        outputs.push(json!(kind));
    }
    if simulator && !outputs.is_empty() {
        return Err(INVALID.into());
    }
    // The UI may be running in an untrusted seat. Copy only the fixed
    // connector fields and never forward EDID, monitor serials or raw text.
    let mut result = json!({"width":width,"height":height,"output":output,"kind":kind,"fallback":fallback,
          "modes":modes,"outputs":outputs});
    if let Some(degrees) = input
        .get("rotation")
        .and_then(Value::as_u64)
        .filter(|v| matches!(v, 0 | 90 | 180 | 270))
    {
        result["rotation"] = json!(degrees);
    }
    let pairs = deskpet_system::aspect_choices(
        &modes.iter().map(|s| s.to_string()).collect::<Vec<_>>(),
        width as u32,
        height as u32,
    );
    result["aspectRatio"] = json!(deskpet_system::aspect_ratio(width as u32, height as u32));
    result["supportedRatios"] = json!(pairs.iter().map(|p| &p.0).collect::<Vec<_>>());
    Ok(result)
}

/// Use only advertised modes. An aspect choice resolves to a single durable
/// resolution so a later explicit resolution can never conflict with it.
pub(super) fn aspect_mode(info: &Value, aspect: &str) -> Option<String> {
    let (w, h) = (info["width"].as_u64()?, info["height"].as_u64()?);
    if aspect == "auto" {
        return Some("auto".to_string());
    }
    let modes: Vec<String> = info["modes"]
        .as_array()?
        .iter()
        .filter_map(|v| v.as_str().map(str::to_owned))
        .collect();
    deskpet_system::aspect_choices(&modes, w as u32, h as u32)
        .into_iter()
        .find(|pair| pair.0 == aspect)
        .map(|pair| pair.1)
}

impl Assistant {
    pub(crate) fn display_config(&self) -> Value {
        let c = lock(&self.prefs).public();
        json!({"ok":true,"displayMode":c["displayMode"],"displayOutput":c["displayOutput"],"rotation":c["rotation"]})
    }
    pub(crate) fn display_notice(&self, msg: &Value) -> Result<()> {
        let current = normalize(msg, self.hardware.simulator)?;
        let mut saved = lock(&self.screen);
        if *saved != current {
            *saved = current;
            drop(saved);
            self.refresh();
        }
        Ok(())
    }
    pub(super) fn display_state(&self) -> Value {
        lock(&self.screen).clone()
    }
    /// Resolve a single setting against the list the panel actually reported.
    /// A connector switch always starts in its own safe automatic mode.
    pub(super) fn display_request(&self, mut fields: Value) -> Result<Value> {
        let Some(map) = fields.as_object_mut() else {
            return Err(BAD.into());
        };
        // Only the manual Settings API calls this path. Resolve against the
        // current monitor so a stale or unsupported selection cannot be forced.
        if let Some(aspect) = map.remove("displayAspect") {
            if !map.is_empty() {
                return Err(UNSUPPORTED.into());
            }
            let current = self.display_state();
            let mode = aspect
                .as_str()
                .and_then(|ratio| aspect_mode(&current, ratio))
                .ok_or(UNSUPPORTED)?;
            map.insert("displayMode".into(), json!(mode));
        }
        if !map.contains_key("displayOutput") && !map.contains_key("displayMode") {
            return Ok(fields);
        }
        let info = self.display_state();
        let old = lock(&self.prefs).public();
        if let Some(output) = map.get("displayOutput") {
            if output != "auto"
                && (self.hardware.simulator
                    || !target(output)
                    || !info["outputs"]
                        .as_array()
                        .is_some_and(|o| o.contains(output)))
            {
                return Err(UNAVAILABLE.into());
            }
            if old["displayOutput"] != *output {
                if map.get("displayMode").is_some_and(|v| v != "auto") {
                    return Err(UNSUPPORTED.into());
                }
                map.insert("displayMode".into(), json!("auto"));
            }
        }
        if let Some(mode) = map.get("displayMode") {
            if mode != "auto" && !info["modes"].as_array().is_some_and(|m| m.contains(mode)) {
                return Err(UNSUPPORTED.into());
            }
        }
        Ok(fields)
    }
    /// A backup can come from a differently sized display. Keep the other
    /// restored settings, but never force its mode onto the new monitor.
    pub(super) fn restore_values(&self, source: &Value) -> Result<Value> {
        let mut values = lock(&self.prefs).load_backup(source)?;
        if self.display_request(values.clone()).is_err() {
            values["displayOutput"] = json!("auto");
            values["displayMode"] = json!("auto");
        }
        Ok(values)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn connector_names_and_caps_cannot_import_monitor_metadata() {
        let input = json!({"width":1920,"height":1080,"output":"HDMI-A-1","kind":"hdmi","modes":["800x600","1920x1080","800x600"],"outputs":["dsi","hdmi"],"fallback":false,"private":"never-visible","serial":"private"});
        let actual = normalize(&input, false).unwrap();
        assert_eq!(actual["modes"], json!(["800x600", "1920x1080"]));
        assert!(actual.get("serial").is_none() && actual.get("private").is_none());
        assert!(normalize(&input, true).is_err());
        for (key, value) in [
            ("width", json!(0)),
            ("height", json!(20000)),
            ("output", json!("../screen")),
            ("kind", json!("shell")),
            ("modes", json!(["10000x20000"])),
            ("outputs", json!(["shell"])),
            ("fallback", json!(1)),
        ] {
            let mut raw = input.clone();
            raw[key] = value;
            assert!(normalize(&raw, false).is_err(), "{key}");
        }
    }
}
