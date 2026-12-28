//! Read only compositor-advertised outputs. EDID labels and serial numbers are
//! intentionally not stored or passed to either the UI or a service.
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, HashSet},
    fmt, fs,
    path::Path,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) struct Size(pub u32, pub u32);
impl Size {
    pub const DEFAULT: Self = Self(800, 480);
    pub fn valid(self) -> bool {
        (320..=4096).contains(&self.0)
            && (240..=4096).contains(&self.1)
            && self.0 * self.1 <= 4096 * 2160
    }
    pub fn parse(text: &str) -> Option<Self> {
        let (w, h) = text.split_once('x')?;
        if ![w, h].iter().all(|s| {
            !s.is_empty()
                && s.len() <= 4
                && !s.starts_with('0')
                && s.bytes().all(|b| b.is_ascii_digit())
        }) {
            return None;
        }
        let size = Self(w.parse().ok()?, h.parse().ok()?);
        size.valid().then_some(size)
    }
    fn turned(self, degrees: u64) -> Self {
        if degrees == 0 {
            self
        } else {
            Self(self.1, self.0)
        }
    }
}
impl fmt::Display for Size {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}x{}", self.0, self.1)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Preferences {
    pub output: String,
    pub mode: Option<Size>,
    pub rotation: u64,
}
impl Preferences {
    pub fn defaults(rotation: u64) -> Self {
        Self {
            output: "auto".into(),
            mode: None,
            rotation,
        }
    }
    pub fn parse(s: &Value) -> Option<Self> {
        if s["ok"] != true {
            return None;
        }
        let output = s["displayOutput"].as_str()?;
        let mode = s["displayMode"].as_str()?;
        let rotation = s["rotation"].as_u64()?;
        if !matches!(output, "auto" | "dsi" | "hdmi") || !matches!(rotation, 90 | 270) {
            return None;
        }
        Some(Self {
            output: output.into(),
            rotation,
            mode: if mode == "auto" {
                None
            } else {
                Some(Size::parse(mode)?)
            },
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SessionKind {
    Physical,
    Headless(Option<Size>),
    Viewer(Option<Size>),
}
impl SessionKind {
    pub fn detect() -> Self {
        let compatible = fs::read("/sys/firmware/devicetree/base/compatible").unwrap_or_default();
        let board = compatible
            .split(|n| *n == 0)
            .any(|s| s == b"linux,dummy-virt");
        Self::from_flags(
            board,
            std::env::var("WLR_BACKENDS").as_deref() == Ok("headless"),
            std::env::var("DESKPET_VIRTUAL_OUTPUT").as_deref() == Ok("1"),
            std::env::var("DESKPET_VIRTUAL_MODE").ok().as_deref(),
        )
    }
    pub fn from_flags(virt: bool, headless: bool, viewer: bool, raw: Option<&str>) -> Self {
        if !virt {
            return Self::Physical;
        }
        let mode = raw.and_then(Size::parse);
        if viewer {
            Self::Viewer(mode)
        } else if headless {
            Self::Headless(mode)
        } else {
            Self::Physical
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Kind {
    Dsi,
    Hdmi,
    DisplayPort,
    Headless,
    Virtual,
    Other,
}
impl Kind {
    fn of(name: &str) -> Self {
        let port = |prefix: &str| {
            name.strip_prefix(prefix).is_some_and(|n| {
                n.split('-')
                    .all(|s| !s.is_empty() && s.len() <= 4 && s.bytes().all(|b| b.is_ascii_digit()))
            })
        };
        if port("DSI-") {
            Self::Dsi
        } else if port("HDMI-A-") || port("HDMI-") {
            Self::Hdmi
        } else if port("DP-") {
            Self::DisplayPort
        } else if port("HEADLESS-") {
            Self::Headless
        } else if port("Virtual-") || port("Unknown-") {
            Self::Virtual
        } else {
            Self::Other
        }
    }
    fn label(self) -> &'static str {
        match self {
            Self::Dsi => "dsi",
            Self::Hdmi | Self::DisplayPort => "hdmi",
            _ => "virtual",
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
struct Mode {
    size: Size,
    preferred: bool,
    current: bool,
    preferred_active: bool,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Output {
    name: String,
    kind: Kind,
    enabled: bool,
    connected: bool,
    normal_scale: bool,
    origin: bool,
    transform: String,
    modes: Vec<Mode>,
}
pub(super) type Inventory = Vec<Output>;
fn connector_flags() -> BTreeMap<String, bool> {
    let mut flags = BTreeMap::new();
    if let Ok(entries) = fs::read_dir(Path::new("/sys/class/drm")) {
        for entry in entries.flatten().take(96) {
            let n = entry.file_name();
            let Some((card, name)) = n.to_str().and_then(|s| s.split_once('-')) else {
                continue;
            };
            if !card.starts_with("card") || Kind::of(name) == Kind::Other {
                continue;
            }
            let Ok(status) = fs::read_to_string(entry.path().join("status")) else {
                continue;
            };
            let active = match status.trim() {
                "connected" => true,
                "disconnected" => false,
                _ => continue,
            };
            flags
                .entry(name.to_owned())
                .and_modify(|v| *v |= active)
                .or_insert(active);
        }
    }
    flags
}
pub(super) fn safe_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 80
        && !name.starts_with('-')
        && name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_.-".contains(&c))
}

fn dimensions(raw: &Value) -> Option<Size> {
    let w = u32::try_from(raw["width"].as_u64()?).ok()?;
    let h = u32::try_from(raw["height"].as_u64()?).ok()?;
    (w > 0 && h > 0 && w <= 16384 && h <= 16384).then_some(Size(w, h))
}

/// wlr-randr 0.4.1 reports refresh rates as separate rows. Coalesce only
/// equal dimensions while retaining both the preferred and current markers.
pub(super) fn parse(raw: &[u8], flags: &BTreeMap<String, bool>) -> Option<Inventory> {
    let json: Value = serde_json::from_slice(raw).ok()?;
    let list = json.as_array().or_else(|| json["outputs"].as_array())?;
    if list.len() > 64 {
        return None;
    }
    let mut outputs = Vec::new();
    let mut seen = HashSet::new();
    for entry in list {
        let name = entry["name"].as_str()?;
        if !safe_name(name) || !seen.insert(name) {
            return None;
        }
        if name.starts_with("NOOP-") {
            continue;
        }
        let mut modes: Vec<Mode> = Vec::new();
        if let Some(values) = entry["modes"].as_array() {
            for pair in values.iter().take(4096) {
                let Some(size) = dimensions(pair) else {
                    continue;
                };
                let preferred = pair["preferred"] == true;
                let current = pair["current"] == true;
                if let Some(m) = modes.iter_mut().find(|m| m.size == size) {
                    m.preferred |= preferred;
                    m.current |= current;
                    m.preferred_active |= preferred && current;
                } else {
                    modes.push(Mode {
                        size,
                        preferred,
                        current,
                        preferred_active: preferred && current,
                    });
                }
            }
        }
        let kind = Kind::of(name);
        let transform = match &entry["transform"] {
            Value::String(s) => s.clone(),
            Value::Number(n) => n.to_string(),
            _ => "normal".into(),
        };
        let scale = entry["scale"].as_f64().unwrap_or(1.);
        let origin = entry["position"]["x"].as_i64().unwrap_or(0) == 0
            && entry["position"]["y"].as_i64().unwrap_or(0) == 0;
        outputs.push(Output {
            name: name.to_owned(),
            kind,
            modes,
            enabled: entry["enabled"].as_bool()?,
            connected: flags.get(name).copied().unwrap_or(true),
            normal_scale: (scale - 1.).abs() < 0.0001,
            origin,
            transform,
        });
    }
    outputs.sort_by(|a, b| a.name.cmp(&b.name));
    Some(outputs)
}

pub(super) fn inventory(kind: SessionKind) -> Option<Inventory> {
    let raw = crate::hardware::run("/usr/bin/wlr-randr", &["--json"], 4, 1024 * 1024, false)?;
    let flags = if kind == SessionKind::Physical {
        connector_flags()
    } else {
        BTreeMap::new()
    };
    parse(&raw, &flags)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Route {
    pub name: String,
    pub angle: u64,
    pub size: Size,
    pub fallback: bool,
    pub kind: &'static str,
    preferred: bool,
    custom: bool,
}
impl Route {
    fn transform(&self) -> String {
        if self.angle == 0 {
            "normal".into()
        } else {
            self.angle.to_string()
        }
    }
    pub fn command(&self, all: &Inventory) -> Vec<String> {
        let mut args = vec![
            "--output".into(),
            self.name.clone(),
            "--on".into(),
            "--pos".into(),
            "0,0".into(),
            "--scale".into(),
            "1".into(),
            "--transform".into(),
            self.transform(),
        ];
        if self.custom {
            args.extend([
                "--custom-mode".into(),
                self.size.turned(self.angle).to_string(),
            ]);
        } else if self.preferred {
            args.push("--preferred".into());
        } else {
            args.extend(["--mode".into(), self.size.turned(self.angle).to_string()]);
        }
        for other in all.iter().filter(|o| o.name != self.name && o.enabled) {
            args.extend(["--output".into(), other.name.clone(), "--off".into()]);
        }
        args
    }
    pub fn matches(&self, all: &Inventory) -> bool {
        let mut heads = all.iter().filter(|o| o.enabled);
        let Some(head) = heads.next() else {
            return false;
        };
        head.name == self.name
            && head.connected
            && head.normal_scale
            && head.origin
            && heads.next().is_none()
            && head.transform == self.transform()
            && head.modes.iter().any(|m| {
                m.current
                    && (!self.preferred || m.preferred_active)
                    && m.size.turned(self.angle) == self.size
            })
    }
    pub fn metadata(&self, all: &Inventory) -> Value {
        let mut modes = vec![self.size.to_string()];
        if let Some(chosen) = all.iter().find(|o| o.name == self.name) {
            for item in &chosen.modes {
                let value = logical(chosen.kind, item.size, 90).0;
                if modes.len() < 256 && value.valid() && !modes.contains(&value.to_string()) {
                    modes.push(value.to_string());
                }
            }
        }
        let outputs: Vec<_> = ["dsi", "hdmi"]
            .into_iter()
            .filter(|kind| {
                all.iter().any(|o| {
                    o.connected
                        && o.kind.label() == *kind
                        && o.modes
                            .iter()
                            .any(|m| logical(o.kind, m.size, 90).0.valid())
                })
            })
            .collect();
        json!({"width":self.size.0,"height":self.size.1,"output":self.name,"kind":self.kind,
              "modes":modes,"outputs":outputs,"fallback":self.fallback,"rotation":self.angle})
    }
}

fn logical(kind: Kind, raw: Size, rotation: u64) -> (Size, u64) {
    let degrees = if kind == Kind::Headless || (kind == Kind::Dsi && raw.0 < raw.1) {
        rotation
    } else {
        0
    };
    (raw.turned(degrees), degrees)
}

pub(super) fn routes(all: &Inventory, pref: &Preferences, system: SessionKind) -> Vec<Route> {
    let mut order = Vec::new();
    for head in all.iter().filter(|h| h.connected) {
        let priority = match (system, head.kind) {
            (SessionKind::Physical, Kind::Dsi) => {
                if pref.output == "dsi" {
                    0
                } else {
                    3
                }
            }
            (SessionKind::Physical, Kind::Hdmi) => 1,
            (SessionKind::Physical, Kind::DisplayPort) => 2,
            (SessionKind::Headless(_), Kind::Headless)
            | (SessionKind::Viewer(_), Kind::Virtual) => 0,
            _ => continue,
        };
        order.push((priority, head));
    }
    order.sort_by_key(|(rank, _)| *rank);
    let mut routes = Vec::new();
    for (index, (_, head)) in order.into_iter().enumerate() {
        let fallback_output = index != 0
            || (system == SessionKind::Physical
                && pref.output != "auto"
                && pref.output != head.kind.label());
        let base = Route {
            name: head.name.clone(),
            angle: 0,
            size: Size::DEFAULT,
            fallback: fallback_output,
            kind: head.kind.label(),
            preferred: false,
            custom: false,
        };
        if let SessionKind::Headless(mode) = system {
            // Only WLR's synthetic backend on QEMU can receive a custom mode.
            let size = pref.mode.or(mode).unwrap_or(Size::DEFAULT);
            routes.push(Route {
                size,
                angle: pref.rotation,
                custom: true,
                ..base.clone()
            });
            if size != Size::DEFAULT {
                routes.push(Route {
                    size: Size::DEFAULT,
                    angle: pref.rotation,
                    custom: true,
                    fallback: true,
                    ..base
                });
            }
            continue;
        }
        let requested = match system {
            SessionKind::Viewer(mode) => Some(pref.mode.or(mode).unwrap_or(Size::DEFAULT)),
            _ => pref.mode,
        };
        let available: Vec<_> = head
            .modes
            .iter()
            .filter_map(|m| {
                let (size, angle) = logical(head.kind, m.size, pref.rotation);
                size.valid().then_some(Route {
                    size,
                    angle,
                    preferred: m.preferred,
                    ..base.clone()
                })
            })
            .collect();
        if available.is_empty() {
            continue;
        }
        let native = available
            .iter()
            .find(|m| m.preferred)
            .unwrap_or(&available[0]);
        let limited = !native.preferred && head.modes.iter().any(|m| m.preferred);
        if let Some(size) = requested {
            if let Some(selection) = available.iter().find(|m| m.size == size) {
                routes.push(selection.clone());
            }
        }
        if requested != Some(native.size) {
            routes.push(Route {
                fallback: fallback_output || requested.is_some() || limited,
                ..native.clone()
            });
        }
        // If the preferred timing itself fails, retry the exact advertised
        // dimensions, then one other advertised timing before trying the next head.
        if native.preferred {
            routes.push(Route {
                preferred: false,
                fallback: true,
                ..native.clone()
            });
        }
        if let Some(alt) = available
            .iter()
            .find(|m| m.size != native.size && Some(m.size) != requested)
        {
            routes.push(Route {
                fallback: true,
                ..alt.clone()
            });
        }
    }
    routes
}

#[cfg(test)]
#[path = "output_tests.rs"]
mod output_tests;
