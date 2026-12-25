//! Parser for Ghostty-style color schemes.
//!
//! This file has no dependencies because it is compiled twice: as part of the crate, and into the
//! build script, which turns all bundled themes into a table so that nothing is parsed at runtime.

/// Number of colors a theme consists of
pub const COLOR_COUNT: usize = 14;

/// The keys of a color scheme that are used, in the order of `ThemeColor`
const KEYS: [&str; COLOR_COUNT] = [
    "background",
    "foreground",
    "palette7", // NOTE: originally was palette8
    "palette10",
    "palette4",
    "palette5",
    "palette6",
    "palette2",
    "palette1",
    "palette3",
    "cursor-color",
    "cursor-text",
    "selection-background",
    "selection-foreground",
];

/// Reads the colors of a theme. If a key is there more than once the last one wins.
///
/// Possible cases by shape:
/// ```text
/// background = #000000
/// palette = 0=#000000
/// ```
pub fn parse(scheme: &str) -> Result<[[u8; 3]; COLOR_COUNT], String> {
    let mut colors = [None; COLOR_COUNT];
    for line in scheme.lines().map(str::trim) {
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let (key, value) = (key.trim(), value.trim());
        let (key, value) = match value.split_once('=') {
            Some((idx, color)) if key == "palette" => (format!("palette{}", idx.trim()), color),
            _ => (key.to_string(), value),
        };
        if let Some(slot) = KEYS.iter().position(|wanted| *wanted == key) {
            let color = parse_hex(value.trim())
                .ok_or_else(|| format!("Invalid color for {key}: {value}"))?;
            colors[slot] = Some(color);
        }
    }

    let mut result = [[0; 3]; COLOR_COUNT];
    for (slot, color) in colors.into_iter().enumerate() {
        result[slot] = color.ok_or_else(|| format!("Missing required color: {}", KEYS[slot]))?;
    }
    Ok(result)
}

fn parse_hex(value: &str) -> Option<[u8; 3]> {
    let hex = value.strip_prefix('#').unwrap_or(value);
    if hex.len() != 6 {
        return None;
    }
    let rgb = u32::from_str_radix(hex, 16).ok()?;
    let [_, r, g, b] = rgb.to_be_bytes();
    Some([r, g, b])
}
