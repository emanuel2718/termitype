use std::time;

/// Formats the given time like `2001-01-31T23:59:59.999Z`
pub fn format_timestamp(time: time::SystemTime) -> String {
    let date = chrono::DateTime::<chrono::Utc>::from(time);
    date.format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string()
}

/// Truncate a string to a maximum display width
pub fn truncate_to_width(s: &str, max_width: usize) -> String {
    let mut result = String::new();
    let mut current_width = 0;

    for c in s.chars() {
        let char_width = unicode_width::UnicodeWidthChar::width(c).unwrap_or(0);
        if current_width + char_width > max_width {
            break;
        }
        result.push(c);
        current_width += char_width;
    }

    result
}

/// Case-insensitive subsequence fuzzy match.
/// Returns true if every character in `pattern` appears in `text` in order.
pub fn fuzzy_match(text: &str, pattern: &str) -> bool {
    if pattern.is_empty() {
        return true;
    }

    let mut pattern_chars = pattern.chars().flat_map(char::to_lowercase);
    let mut current = pattern_chars.next();

    for ch in text.chars().flat_map(char::to_lowercase) {
        if let Some(c) = current
            && ch == c
        {
            current = pattern_chars.next();
            if current.is_none() {
                return true;
            }
        }
    }
    false
}

/// How well a text matches what somebody searches for. Lower is better, None is not at all.
/// Expects both in lower case.
pub fn match_rank(text: &str, pattern: &str) -> Option<u8> {
    // whatever matches better has the letters in order as well, and most texts do not match
    if !fuzzy_match(text, pattern) {
        return None;
    }
    if text == pattern {
        return Some(0);
    }
    if text.starts_with(pattern) {
        return Some(1);
    }
    let is_word_start = |(at, _)| {
        let before: Option<char> = text[..at].chars().next_back();
        before.is_none_or(|chr| !chr.is_alphanumeric())
    };
    if text.match_indices(pattern).any(is_word_start) {
        return Some(2);
    }
    Some(if text.contains(pattern) { 3 } else { 4 })
}

#[cfg(test)]
mod tests {
    use super::{format_timestamp, fuzzy_match, match_rank};
    use std::time::{Duration, UNIX_EPOCH};

    #[test]
    fn timestamps_are_real_dates() {
        let leap_day = UNIX_EPOCH + Duration::from_millis(1_709_251_199_007);
        assert_eq!(format_timestamp(leap_day), "2024-02-29T23:59:59.007Z");
    }

    #[test]
    fn empty_pattern_always_matches() {
        assert!(fuzzy_match("anything", ""));
        assert!(fuzzy_match("", ""));
    }

    #[test]
    fn empty_text_no_match() {
        assert!(!fuzzy_match("", "a"));
    }

    #[test]
    fn exact_match() {
        assert!(fuzzy_match("termitype dark", "termitype dark"));
        assert!(fuzzy_match("termitype light", "termitype light"));
    }

    #[test]
    fn subsequence_match() {
        assert!(fuzzy_match("termitype dark", "ttd"));
        assert!(fuzzy_match("termitype dark", "tdk"));
        assert!(fuzzy_match("termitype light", "ttl"));
        assert!(fuzzy_match("one-dark-pro", "odp"));
    }

    #[test]
    fn case_insensitive() {
        assert!(fuzzy_match("Termitype Dark", "ttd"));
        assert!(fuzzy_match("termitype dark", "TTD"));
        assert!(fuzzy_match("TERMITYPE LIGHT", "ttl"));
        assert!(fuzzy_match("Termitype Light", "TTL"));
    }

    #[test]
    fn no_match() {
        assert!(!fuzzy_match("termitype dark", "xyz"));
        assert!(!fuzzy_match("abc", "abcd"));
        assert!(!fuzzy_match("ab", "ba"));
    }

    #[test]
    fn theme_name_examples() {
        assert!(fuzzy_match("nord", "no"));
        assert!(fuzzy_match("gruvbox-dark", "gbd"));
        assert!(fuzzy_match("Solarized Light", "sl"));
        assert!(!fuzzy_match("nord", "nz"));
    }

    #[test]
    fn better_matches_have_a_lower_rank() {
        let texts = [
            "Nord",
            "Nord Light",
            "One Nord",
            "Winord",
            "Neon Orchid",
            "Gruvbox",
        ];
        let ranks = texts.map(|text| match_rank(&text.to_lowercase(), "nord"));
        let expected = [Some(0), Some(1), Some(2), Some(3), Some(4), None];
        assert_eq!(ranks, expected);
        assert_eq!(match_rank("ñandú", "ú"), Some(3));
    }
}
