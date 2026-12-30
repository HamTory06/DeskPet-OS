//! Syntax and grouping only. The live output owns the list of usable modes.
use std::collections::HashMap;

fn number(s: &str) -> Option<u32> {
    if !(1..=4).contains(&s.len()) || s.starts_with('0') || !s.bytes().all(|d| d.is_ascii_digit()) {
        return None;
    }
    s.parse().ok()
}

/// Keep the same total raster budget for wide, rotated and conventional displays.
pub const MAX_DISPLAY_PIXELS: u64 = 4096 * 2160;
pub const MAX_DISPLAY_EDGE: u32 = 5120;

/// This is a size limit only. A physical route still requires an advertised mode.
pub fn valid_display_size(w: u32, h: u32) -> bool {
    (320..=MAX_DISPLAY_EDGE).contains(&w)
        && (240..=MAX_DISPLAY_EDGE).contains(&h)
        && u64::from(w) * u64::from(h) <= MAX_DISPLAY_PIXELS
}

fn dimensions(mode: &str) -> Option<(u32, u32)> {
    let (x, y) = mode.split_once('x')?;
    let (w, h) = (number(x)?, number(y)?);
    valid_display_size(w, h).then_some((w, h))
}

/// Validate the canonical stored setting. This does not imply that a screen supports it.
pub fn valid_mode(value: &str) -> bool {
    value == "auto" || dimensions(value).is_some()
}

/// A display label, never a custom timing. Integer math also works for large desktops.
pub fn aspect_ratio(width: u32, height: u32) -> String {
    if width == 0 || height == 0 {
        return String::new();
    }
    let (w, h) = (width.max(height), width.min(height));
    let (mut a, mut b) = (w, h);
    while b != 0 {
        (a, b) = (b, a % b);
    }
    let (x, y) = match (w / a, h / a) {
        (8, 5) => (16, 10),
        // Common ultrawide panel families, including 2560×1080, 3440×1440
        // and 3840×1600, are sold as 21:9 despite different exact fractions.
        (7, 3) | (64, 27) | (43, 18) | (12, 5) => (21, 9),
        // Rounded 1366×768, 1360×768, 854×480 and 853×480 families.
        // Work on reduced pairs so that the label is independent of scale.
        (683, 384) | (85, 48) | (427, 240) | (853, 480) => (16, 9),
        reduced => reduced,
    };
    if width < height {
        format!("{y}:{x}")
    } else {
        format!("{x}:{y}")
    }
}

/// Accept only canonical labels that can occur within the display size limits.
/// At execution time the label must still be resolved against the current mode list.
pub fn valid_aspect(value: &str) -> bool {
    if value == "auto" {
        return true;
    }
    let Some((x, y)) = value.split_once(':') else {
        return false;
    };
    let (Some(w), Some(h)) = (number(x), number(y)) else {
        return false;
    };
    let multiplier = 320u32.div_ceil(w).max(240u32.div_ceil(h));
    valid_display_size(w * multiplier, h * multiplier) && aspect_ratio(w, h) == value
}

/// One existing mode per ratio, in first-seen group order. Keep the first mode
/// on equal distance. The caller supplies Auto separately as a reset action.
pub fn aspect_choices(modes: &[String], width: u32, height: u32) -> Vec<(String, String)> {
    use std::collections::hash_map::Entry;
    let current_area = u64::from(width) * u64::from(height);
    let mut result = Vec::<(String, String)>::new();
    let mut groups = HashMap::<String, (usize, u64)>::new();
    for mode in modes {
        let Some((w, h)) = dimensions(mode) else {
            continue;
        };
        let label = aspect_ratio(w, h);
        let delta = (u64::from(w) * u64::from(h)).abs_diff(current_area);
        match groups.entry(label) {
            Entry::Vacant(entry) => {
                let index = result.len();
                result.push((entry.key().clone(), mode.clone()));
                entry.insert((index, delta));
            }
            Entry::Occupied(mut entry) => {
                let (index, best) = entry.get_mut();
                if delta < *best {
                    result[*index].1.clone_from(mode);
                    *best = delta;
                }
            }
        }
    }
    result
}
