//! Results as text, to show them to others

use crate::{app::App, race::ordinal, tui::components::results::describe_test};
use std::io::{self, Write, stdout};

/// More than this does not fit into a chat message
const MAX_BARS: usize = 30;
const BARS: [char; 8] = ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];

/// A few lines that look good in a chat
pub fn describe_result(app: &App) -> String {
    let summary = app.tracker.summary();
    let accuracy = (summary.accuracy * 100.0).floor();
    let mut text = format!(
        "termitype · {}\n{:.0} wpm · {accuracy:.0}% accuracy",
        describe_test(app),
        summary.wpm,
    );
    if let Some(race) = app.race.as_ref().filter(|race| race.has_track) {
        let standings = race.standings(summary.wpm);
        let place = standings.iter().position(|standing| standing.is_you);
        let place = ordinal(place.unwrap_or_default() + 1);
        text.push_str(&format!(" · {place} of {}", standings.len()));
    }
    if app.streak.days > 1 {
        text.push_str(&format!(" · {} day streak", app.streak.days));
    }
    let speeds: Vec<f64> = summary.snapshots.iter().copied().collect();
    if speeds.len() > 1 {
        text.push('\n');
        text.push_str(&bars(&speeds, MAX_BARS));
    }
    text
}

/// A tiny chart of the values, or of averages of them if there are too many
pub fn bars(values: &[f64], max_count: usize) -> String {
    let count = values.len().min(max_count);
    let averages: Vec<f64> = (0..count)
        .map(|idx| {
            let part = &values[idx * values.len() / count..(idx + 1) * values.len() / count];
            part.iter().sum::<f64>() / part.len() as f64
        })
        .collect();
    let lowest = averages.iter().copied().fold(f64::INFINITY, f64::min);
    let highest = averages.iter().copied().fold(0.0, f64::max);
    let range = (highest - lowest).max(1.0);
    let bar = |value: f64| BARS[((value - lowest) / range * 7.0).round() as usize];
    averages.into_iter().map(bar).collect()
}

/// Asks the terminal to do it, which works through SSH too. There is no answer, so there is no way
/// to find out about terminals that can not or must not do that.
pub fn copy_to_clipboard(text: &str) -> io::Result<()> {
    let mut stdout = stdout();
    write!(stdout, "\x1b]52;c;{}\x1b\\", base64(text.as_bytes()))?;
    stdout.flush()
}

pub fn base64(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut text = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let byte = |idx: usize| u32::from(chunk.get(idx).copied().unwrap_or(0));
        let bits = byte(0) << 16 | byte(1) << 8 | byte(2);
        for digit in 0..4 {
            text.push(if digit <= chunk.len() {
                char::from(DIGITS[(bits >> (18 - 6 * digit) & 63) as usize])
            } else {
                '='
            });
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_base64() {
        for (text, expected) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foobar", "Zm9vYmFy"),
            ("▁█", "4paB4paI"),
        ] {
            assert_eq!(base64(text.as_bytes()), expected);
        }
    }

    #[test]
    fn test_bars() {
        assert_eq!(bars(&[], 5), "");
        assert_eq!(bars(&[50.0], 5), "▁");
        assert_eq!(bars(&[0.0, 70.0, 35.0], 5), "▁█▅");
        assert_eq!(bars(&[1.0; 100], 30).chars().count(), 30);
    }
}
