use super::outputs::Preferences;
use super::{configuration, matrix, seat_xml, Pending, TouchDevice, CONFIG_STABLE};
use std::time::{Duration, Instant};

#[test]
fn touch_rotation_and_identity() {
    assert_eq!(matrix(0).unwrap(), "1 0 0 0 1 0");
    assert!(matrix(180).is_err());
    assert!(configuration(90).unwrap().contains("0 -1 1 1 0 0"));
    assert!(configuration(270).unwrap().contains("0 1 0 -1 0 1"));
    assert!(seat_xml(0, "HDMI-1\"/>", &[]).is_err());
    let devices = vec![
        TouchDevice {
            name: "Goodix I2C".into(),
            internal: true,
        },
        TouchDevice {
            name: "USB & touch".into(),
            internal: false,
        },
    ];
    let external = seat_xml(0, "HDMI-A-2", &devices).unwrap();
    assert!(external.contains("mapToOutput=\"HDMI-A-2\""));
    assert!(external.contains("category=\"Goodix I2C\"><sendEventsMode>no"));
    assert!(external.contains("category=\"USB &amp; touch\"><sendEventsMode>yes"));
    assert!(!external.contains("0 -1 1 1 0 0"));
    let restored = seat_xml(270, "DSI-1", &devices).unwrap();
    assert!(restored.contains("category=\"Goodix I2C\"><sendEventsMode>yes"));
    assert!(restored.contains("category=\"USB &amp; touch\"><sendEventsMode>no"));
    assert!(restored.contains("0 1 0 -1 0 1"));
}
#[test]
fn saved_receipt_precedes_restart_and_reverted_edits_do_not_restart() {
    let old = Preferences::defaults(90);
    let mut edits = Pending {
        selected: old.clone(),
        next: None,
    };
    let mut change = old.clone();
    change.rotation = 270;
    let start = Instant::now();
    assert!(!edits.update(change.clone(), start));
    assert!(!edits.update(change.clone(), start + Duration::from_millis(1499)));
    assert!(!edits.update(old.clone(), start + Duration::from_secs(2)));
    assert_eq!(edits.selected, old);
    let now = start + Duration::from_secs(4);
    assert!(!edits.update(change.clone(), now));
    assert!(edits.update(change.clone(), now + CONFIG_STABLE));
    assert!(!edits.update(change.clone(), now + Duration::from_secs(7)));
    assert_eq!(edits.selected, change);
}
