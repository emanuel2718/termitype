//! What is different about the writing systems of the world

/// About how many keys it takes to type a character, which is what the speed is measured in.
///
/// Korean puts up to three letters into one character, and each of them has a key. All others count as
/// one, also those of Chinese, where it depends on the input method.
pub fn strokes(chr: char) -> usize {
    const FIRST: u32 = 0xAC00;
    const LAST: u32 = 0xD7A3;
    let code = chr as u32;
    if !(FIRST..=LAST).contains(&code) {
        return 1;
    }
    let (vowel, end) = ((code - FIRST) / 28 % 21, (code - FIRST) % 28);
    // some vowels and endings are made of two
    let vowel = if matches!(vowel, 9..=11 | 14..=16 | 19) {
        2
    } else {
        1
    };
    let end = match end {
        0 => 0,
        3 | 5 | 6 | 9..=15 | 18 => 2,
        _ => 1,
    };
    1 + vowel + end
}

/// The average number of keys for a character of the text
pub fn strokes_per_char(text: &str) -> f64 {
    let (chars, all) = text
        .chars()
        .fold((0, 0), |(chars, all), chr| (chars + 1, all + strokes(chr)));
    all as f64 / chars.max(1) as f64
}

/// Input methods for Chinese and Japanese type marks and digits that are as wide as their characters.
/// These are the usual ones.
pub const fn narrow(chr: char) -> char {
    match chr {
        '\u{ff01}'..='\u{ff5e}' => ((chr as u32 - 0xfee0) as u8) as char,
        '。' => '.',
        _ => chr,
    }
}

/// Whether an input method for Chinese, Japanese or Korean types this character with the key of the
/// symbol. The key of `[` is `【` in Chinese and `「` in Japanese, and there is no other way to type it.
pub fn is_on_key_of(typed: char, symbol: char) -> bool {
    let others: &[char] = match symbol {
        '{' => &['「', '『'],
        '}' => &['」', '』'],
        '[' => &['【', '「'],
        ']' => &['】', '」'],
        '<' => &['《'],
        '>' => &['》'],
        '/' => &['・'],
        '\\' => &['、', '¥', '￥', '₩', '￦'],
        '$' => &['¥', '￥'],
        '`' => &['·', '₩', '￦'],
        '~' => &['〜'],
        _ => &[],
    };
    others.contains(&typed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_strokes() {
        // ㄱㅏ, ㅎㅏㄴ, ㄱㅏㅂㅅ, ㅇㅗㅏ, ㅇㅣㅆ, ㄷㅏㄺ is ㄷㅏㄹㄱ, ㅇㅡㅣ
        for (chr, expected) in [
            ('가', 2),
            ('한', 3),
            ('값', 4),
            ('와', 3),
            ('있', 3),
            ('닭', 4),
            ('의', 3),
            ('힣', 3),
            ('a', 1),
            ('ß', 1),
            ('我', 1),
            ('ㅋ', 1),
            (' ', 1),
        ] {
            assert_eq!(strokes(chr), expected, "{chr}");
        }
        assert_eq!(strokes_per_char("한 "), 2.0);
        assert_eq!(strokes_per_char(""), 0.0);
    }

    #[test]
    fn test_narrow() {
        let narrowed: String = "，。？！（）：；１ａ、".chars().map(narrow).collect();
        assert_eq!(narrowed, ",.?!():;1a、");
    }
}
