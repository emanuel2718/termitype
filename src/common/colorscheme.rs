//! Parser for Ghostty-style color schemes.
//!
//! This file has no dependencies because it is compiled twice: as part of the crate, and into the
//! build script, which turns all bundled themes into a table so that nothing is parsed at runtime.

/// Number of colors a theme consists of: background, text, accent, and the palette of the terminal
pub const COLOR_COUNT: usize = PALETTE_START + 16;
/// Where the palette starts. The colors before it are the background, the text and the accent
pub const PALETTE_START: usize = 3;

/// The color of the cursor is what comes closest to an accent in a scheme for terminals
const KEYS: [&str; PALETTE_START] = ["background", "foreground", "cursor-color"];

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
        let (slot, color) = match value.split_once('=') {
            Some((idx, color)) if key == "palette" => {
                let idx = idx.trim().parse::<usize>().ok().filter(|idx| *idx < 16);
                (idx.map(|idx| PALETTE_START + idx), color.trim())
            }
            _ => (KEYS.iter().position(|wanted| *wanted == key), value),
        };
        if let Some(slot) = slot {
            let color = parse_hex(color).ok_or_else(|| format!("Invalid color: {line}"))?;
            colors[slot] = Some(color);
        }
    }

    let mut result = [[0; 3]; COLOR_COUNT];
    for (slot, color) in colors.into_iter().enumerate() {
        result[slot] = color.ok_or_else(|| match KEYS.get(slot) {
            Some(key) => format!("Missing required color: {key}"),
            None => format!("Missing required color: palette {}", slot - PALETTE_START),
        })?;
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
