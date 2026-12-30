use super::*;

fn mode(width: u32, height: u32, preferred: bool, current: bool) -> Value {
    json!({"width":width,"height":height,"refresh":60.0,"preferred":preferred,"current":current})
}
fn dsi() -> Value {
    json!({"name":"DSI-1","enabled":true,"position":{"x":0,"y":0},"transform":"90",
        "scale":1.0,"modes":[mode(480,800,true,true)]})
}
fn hdmi() -> Value {
    json!({"name":"HDMI-A-1","enabled":true,"model":"private-serial","position":{"x":0,"y":0},
        "transform":"normal","scale":1.0,"modes":[mode(1280,720,false,true),mode(1920,1080,true,false),mode(1920,1080,false,false)]})
}
fn list(rows: Value) -> Inventory {
    parse(rows.to_string().as_bytes(), &BTreeMap::new()).unwrap()
}
fn primary(all: &Inventory, pref: &Preferences) -> Route {
    routes(all, pref, SessionKind::Physical).remove(0)
}
fn pref(output: &str, mode: &str, rotation: u64) -> Preferences {
    Preferences::parse(
        &json!({"ok":true,"displayOutput":output,"displayMode":mode,"rotation":rotation}),
    )
    .unwrap()
}

#[test]
fn hdmi_beats_forced_dsi_and_native_replaces_previous_mode() {
    let heads = list(json!([dsi(), hdmi()]));
    let selected = primary(&heads, &pref("auto", "auto", 90));
    assert_eq!(selected.name, "HDMI-A-1");
    assert_eq!(selected.size, Size(1920, 1080));
    assert_eq!(selected.angle, 0);
    assert!(!selected.matches(&heads));
    assert!(!selected.fallback);
    let argv = selected.command(&heads);
    assert!(argv.iter().any(|a| a == "--preferred"));
    assert!(!argv.iter().any(|a| a == "--custom-mode"));
    assert!(argv.ends_with(&["--output".into(), "DSI-1".into(), "--off".into()]));
    let report = selected.metadata(&heads);
    assert_eq!(report["outputs"], json!(["dsi", "hdmi"]));
    assert_eq!(report["rotation"], 0);
    assert_eq!(report["modes"], json!(["1920x1080", "1280x720"]));
    assert!(!report.to_string().contains("private"));
}

#[test]
fn valid_hdmi_uses_advertised_timing_and_rotation_does_not_change_it() {
    let heads = list(json!([hdmi()]));
    let selected = primary(&heads, &pref("hdmi", "1280x720", 270));
    assert!(selected.matches(&heads));
    assert_eq!(selected.angle, 0);
    assert_eq!(selected, primary(&heads, &pref("hdmi", "1280x720", 90)));
    let argv = selected.command(&heads);
    assert!(argv.ends_with(&["--mode".into(), "1280x720".into()]));
    assert!(argv
        .windows(2)
        .any(|p| p[0] == "--transform" && p[1] == "normal"));
    assert_eq!(selected.metadata(&heads)["outputs"], json!(["hdmi"]));
}

#[test]
fn unsupported_and_rejected_modes_have_an_explicit_native_recovery() {
    let heads = list(json!([hdmi()]));
    let selected = primary(&heads, &pref("auto", "1366x768", 90));
    assert!(selected.fallback && selected.preferred);
    assert_eq!(selected.size, Size(1920, 1080));
    assert!(!selected.matches(&heads));
    let options = routes(&heads, &pref("auto", "1280x720", 90), SessionKind::Physical);
    assert_eq!(options[0].size, Size(1280, 720));
    assert_eq!(options[1].size, Size(1920, 1080));
    assert!(options[1].preferred && options[1].fallback);
    assert!(options[1].command(&heads).contains(&"--preferred".into()));
}

#[test]
fn activation_requires_one_enabled_head_exact_geometry_and_transform() {
    let q = pref("auto", "1280x720", 90);
    let head = primary(&list(json!([hdmi()])), &q);
    for (key, bad) in [
        ("enabled", json!(false)),
        ("transform", json!("90")),
        ("scale", json!(1.25)),
        ("position", json!({"x":800,"y":0})),
    ] {
        let mut monitor = hdmi();
        monitor[key] = bad;
        assert!(!head.matches(&list(json!([monitor]))));
    }
    assert!(!head.matches(&list(json!([hdmi(), dsi()]))));
}

#[test]
fn native_timing_is_preferred_even_if_dimensions_are_identical() {
    let mut output = hdmi();
    output["modes"] = json!([mode(1920, 1080, false, true), mode(1920, 1080, true, false)]);
    output["modes"][0]["refresh"] = 30.into();
    let heads = list(json!([output]));
    let selected = primary(&heads, &Preferences::defaults(90));
    assert!(!selected.matches(&heads));
    assert!(selected.preferred);
    assert_eq!(selected.metadata(&heads)["modes"], json!(["1920x1080"]));
}

#[test]
fn explicit_dsi_and_unplug_restore_portrait_calibration() {
    let pref_auto = Preferences::defaults(270);
    let with = list(json!([dsi(), hdmi()]));
    let detached = list(json!([dsi()]));
    let selected = primary(&with, &pref("dsi", "800x480", 270));
    assert_eq!(selected.size, Size(800, 480));
    assert_eq!(selected.angle, 270);
    assert_eq!(selected.name, "DSI-1");
    assert_eq!(selected.metadata(&with)["modes"], json!(["800x480"]));
    assert_eq!(selected.metadata(&with)["rotation"], 270);
    assert_eq!(primary(&with, &pref_auto).angle, 0);
    assert_eq!(primary(&detached, &pref_auto), selected);
    let fallback = primary(&detached, &pref("hdmi", "1920x1080", 90));
    assert!(fallback.fallback);
    assert_eq!(fallback.name, "DSI-1");
    assert!(fallback.matches(&detached));
    let mut landscape = dsi();
    landscape["modes"] = json!([mode(1024, 600, true, true)]);
    assert_eq!(primary(&list(json!([landscape])), &pref_auto).angle, 0);
}

#[test]
fn hdmi_two_and_displayport_skip_unplugged_or_inactive_dummy_heads() {
    let mut second = hdmi();
    second["name"] = "HDMI-A-2".into();
    let mut dp = hdmi();
    dp["name"] = "DP-1-1".into();
    let raw = json!([dsi(), hdmi(), dp, second]).to_string();
    let mut status = BTreeMap::from([("HDMI-A-1".into(), false)]);
    let p = Preferences::defaults(90);
    assert_eq!(
        primary(&parse(raw.as_bytes(), &status).unwrap(), &p).name,
        "HDMI-A-2"
    );
    status.insert("HDMI-A-2".into(), false);
    let list = parse(raw.as_bytes(), &status).unwrap();
    let candidate = primary(&list, &p);
    assert_eq!(candidate.name, "DP-1-1");
    assert_eq!(candidate.metadata(&list)["kind"], "hdmi");
    status.insert("DP-1-1".into(), false);
    assert_eq!(
        primary(&parse(raw.as_bytes(), &status).unwrap(), &p).name,
        "DSI-1"
    );
}

#[test]
fn virtual_driver_only_uses_allowed_connectors_and_supported_modes() {
    let mut kms = hdmi();
    kms["name"] = "Virtual-1".into();
    kms["modes"]
        .as_array_mut()
        .unwrap()
        .push(mode(800, 480, false, false));
    let heads = list(json!([kms, hdmi(), dsi()]));
    let p = Preferences::defaults(270);
    assert_eq!(
        SessionKind::from_flags(false, true, true, Some("1920x1080")),
        SessionKind::Physical
    );
    let vm = SessionKind::from_flags(true, false, true, Some("1280x720"));
    let selected = routes(&heads, &p, vm).remove(0);
    assert_eq!(selected.name, "Virtual-1");
    assert_eq!(selected.size, Size(1280, 720));
    assert_eq!(selected.angle, 0);
    assert!(!selected.custom);
    let fallback = routes(&heads, &p, SessionKind::Viewer(Some(Size(1440, 900)))).remove(0);
    assert_eq!(fallback.size, Size(1920, 1080));
    assert!(fallback.fallback);
    assert_eq!(
        routes(&heads, &p, SessionKind::Viewer(None))[0].size,
        Size::DEFAULT
    );
    assert_eq!(primary(&heads, &p).name, "HDMI-A-1");
}

#[test]
fn headless_defaults_custom_height_and_safe_override() {
    let mut fake = dsi();
    fake["name"] = "HEADLESS-1".into();
    let heads = list(json!([fake]));
    let p = Preferences::defaults(90);
    assert!(routes(&heads, &p, SessionKind::Physical).is_empty());
    let first = routes(&heads, &p, SessionKind::Headless(None)).remove(0);
    assert!(first.matches(&heads));
    assert_eq!(first.metadata(&heads)["kind"], "virtual");
    assert_eq!(first.command(&heads).last().unwrap(), "480x800");
    let mode = SessionKind::from_flags(true, true, false, Some("1280x720"));
    assert_eq!(
        routes(&heads, &p, mode)[0].command(&heads).last().unwrap(),
        "720x1280"
    );
}

#[test]
fn malformed_input_never_becomes_a_command_and_modes_are_bounded() {
    assert!(parse(b"broken", &BTreeMap::new()).is_none());
    for name in [
        "--help",
        "screen\n--off",
        "HDMI-A-2\" extra",
        "x#",
        "$(fake)",
        "",
    ] {
        assert!(parse(
            json!([{"name":name,"enabled":true}]).to_string().as_bytes(),
            &BTreeMap::new()
        )
        .is_none());
    }
    for value in [
        "0x0",
        "111x980",
        "1980x10",
        "5120x1729",
        "1440x5121",
        "4096x2161",
        "1280X720",
        "1280x720@60Hz",
        "640x360 --off",
        "800x0480",
        "3000x3000",
    ] {
        assert!(Size::parse(value).is_none(), "{value}");
    }
    for value in ["320x240", "3840x2160", "4096x2160", "2160x4096", "800x480"] {
        assert!(Size::parse(value).is_some());
    }
    let mut screen = hdmi();
    let modes = (320..740)
        .map(|w| mode(w, 480, w == 480, w == 320))
        .collect::<Vec<_>>();
    screen["modes"] = json!(modes);
    let heads = list(json!([screen]));
    let route = primary(&heads, &pref("auto", "731x480", 90));
    let info = route.metadata(&heads);
    assert_eq!(info["modes"].as_array().unwrap().len(), 256);
    assert_eq!(info["modes"][0], "731x480");
}

#[test]
fn missing_or_too_large_preferred_modes_recover_without_custom_timings() {
    let mut output = hdmi();
    output["modes"] = json!([mode(5120, 2880, true, true), mode(3840, 2160, false, false)]);
    let heads = list(json!([output]));
    let primary_route = primary(&heads, &Preferences::defaults(90));
    assert!(primary_route.fallback);
    assert_eq!(primary_route.size, Size(3840, 2160));
    assert!(primary_route
        .command(&heads)
        .ends_with(&["--mode".into(), "3840x2160".into()]));
    assert_eq!(
        primary_route.metadata(&heads)["modes"],
        json!(["3840x2160"])
    );
    let mut pending = hdmi();
    pending["modes"] = json!([]);
    let heads = list(json!([pending, dsi()]));
    let fallback = primary(&heads, &Preferences::defaults(90));
    assert_eq!(fallback.name, "DSI-1");
    assert!(fallback.fallback);
    assert_eq!(fallback.metadata(&heads)["outputs"], json!(["dsi"]));
}

#[test]
fn dsi_modes_are_logical_independently_of_the_previous_rotation() {
    let mut panel = dsi();
    panel["modes"] = json!([
        mode(480, 800, true, true),
        mode(720, 1280, false, false),
        mode(1024, 600, false, false)
    ]);
    let heads = list(json!([panel]));
    let selected = primary(&heads, &pref("dsi", "1280x720", 270));
    assert_eq!(selected.angle, 270);
    assert!(selected
        .command(&heads)
        .ends_with(&["--mode".into(), "720x1280".into()]));
    let info = selected.metadata(&heads);
    assert_eq!(info["rotation"], 270);
    assert_eq!(info["modes"], json!(["1280x720", "800x480", "1024x600"]));
    let normal = primary(&heads, &pref("dsi", "1024x600", 270));
    assert_eq!(normal.angle, 0);
    assert_eq!(normal.metadata(&heads)["rotation"], 0);
    let returned = primary(&heads, &pref("dsi", "auto", 90));
    assert_eq!(returned.size, Size(800, 480));
    assert_eq!(returned.angle, 90);
}

#[test]
fn superwide_hdmi_selects_only_an_existing_mode() {
    let mut output = hdmi();
    output["modes"] = json!([
        mode(5120, 2880, false, false),
        mode(5120, 1440, true, true),
        mode(3840, 1080, false, false),
        mode(5121, 1440, false, false)
    ]);
    let heads = list(json!([output]));
    let selected = primary(&heads, &pref("hdmi", "5120x1440", 90));
    assert_eq!(selected.size, Size(5120, 1440));
    assert_eq!(
        selected.metadata(&heads)["modes"],
        json!(["5120x1440", "3840x1080"])
    );
    assert!(!selected
        .command(&heads)
        .iter()
        .any(|s| s == "--custom-mode"));
    assert!(!selected.fallback);
}
