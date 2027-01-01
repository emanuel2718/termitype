//! Prompt is a typing exercise. These tokens are only ever displayed as text.
use rand::{
    Rng,
    seq::{SliceRandom, index},
};

const NAMES: [&str; 30] = [
    "view", "byte", "data", "mode", "line", "grid", "list", "file", "base", "text", "rows", "size",
    "echo", "load", "edit", "diff", "tree", "font", "draw", "pack", "hold", "code", "page", "tail",
    "tabs", "path", "tags", "flag", "test", "main",
];
const FLAGS: [&str; 25] = [
    "raw", "log", "src", "tag", "tab", "out", "all", "new", "pad", "key", "dir", "map", "top",
    "row", "end", "dev", "bin", "run", "set", "txt", "env", "mem", "fix", "dry", "val",
];
const KEYS: [&str; 20] = [
    "key", "tab", "col", "pad", "min", "max", "tag", "sys", "fmt", "src", "set", "dev", "out",
    "row", "dst", "lib", "dir", "ref", "url", "val",
];
const VALUES: [&str; 20] = [
    "red", "off", "low", "new", "old", "top", "end", "log", "raw", "tmp", "run", "txt", "map",
    "tty", "tab", "bin", "dev", "app", "dot", "key",
];
const EXTENSIONS: [&str; 16] = [
    "rs", "py", "js", "ts", "go", "sh", "cc", "md", "db", "rb", "hs", "cs", "pl", "el", "gz", "io",
];

/// Each group of five has the same mix, even if the order and text change.
/// Nine assignments have three-letter values. One has four, for 300 keys
/// including the 49 spaces. Draw without replacement within each category.
pub(super) fn generate(rng: &mut impl Rng) -> String {
    let mut names = NAMES;
    let mut flags = FLAGS;
    let mut keys = KEYS;
    let mut values = VALUES;
    let mut extensions = EXTENSIONS;
    let mut dirs = *b"abcdefghijklmnopqrstuvwxyz";
    let mut files = dirs;
    for pool in [
        &mut names[..],
        &mut flags,
        &mut keys,
        &mut values,
        &mut extensions,
    ] {
        pool.shuffle(rng);
    }
    dirs.shuffle(rng);
    files.shuffle(rng);
    let numbers = index::sample(rng, 900, 10);
    values[9] = names[10];
    let mut text = String::with_capacity(300);
    for i in 0..10 {
        let mut group = [
            names[i].to_owned(),
            format!("--{}", flags[i]),
            format!("{}/{}.{}", dirs[i] as char, files[i] as char, extensions[i]),
            (100 + numbers.index(i)).to_string(),
            format!("{}={}", keys[i], values[i]),
        ];
        group.shuffle(rng);
        if i != 0 {
            text.push(' ');
        }
        text.push_str(&group.join(" "));
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::{SeedableRng, rngs::StdRng};
    use std::collections::HashSet;

    #[test]
    fn every_prompt_has_the_same_mix_and_length() {
        let mut rng = StdRng::seed_from_u64(2718);
        let mut seen = HashSet::new();
        for _ in 0..1000 {
            let text = generate(&mut rng);
            assert_eq!(text.len(), 300);
            assert_eq!(text.bytes().filter(u8::is_ascii_digit).count(), 30);
            assert_eq!(text.bytes().filter(u8::is_ascii_punctuation).count(), 50);
            for (ch, count) in [('-', 20), ('/', 10), ('.', 10), ('=', 10), (' ', 49)] {
                assert_eq!(text.matches(ch).count(), count);
            }
            let tokens: Vec<_> = text.split(' ').collect();
            assert_eq!(tokens.iter().collect::<HashSet<_>>().len(), 50);
            for group in tokens.chunks(5) {
                assert!(group.iter().any(|w| w.starts_with("--")));
                assert!(group.iter().any(|w| w.contains('/') && w.contains('.')));
                assert!(group.iter().any(|w| w.contains('=')));
                assert!(group.iter().any(|w| w.parse::<u16>().is_ok()));
                assert!(
                    group
                        .iter()
                        .any(|w| w.len() == 4 && w.bytes().all(|b| b.is_ascii_lowercase()))
                );
            }
            assert!(seen.insert(text));
        }
    }
}
