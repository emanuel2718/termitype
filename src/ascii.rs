//! The pictures next to the results: the bundled ones, and those of the user.

use crate::{
    assets,
    common::{
        art::{Art, Picture, split_colors},
        filesystem::config_dir,
    },
    constants::DEFAULT_ASCII_ART,
    log_warn,
};
use std::{fs, path::Path, str::FromStr, sync::OnceLock};
use unicode_width::UnicodeWidthStr;

/// The folder with the arts of the user, next to the settings
const USER_ART_DIR: &str = "ascii";
/// Larger files are not meant to be a picture. No screen has space for this many letters
const MAX_USER_ART_SIZE: u64 = 256 * 1024;

/// Stands for those of the arts below that belongs to the speed of the result
pub const BY_SPEED: &str = "Speed";
/// `Speed 60` is for results with 60 words per minute, up to the next one that there is
const SPEED_PREFIX: &str = "Speed ";

/// All names, sorted. An art of the user with the name of a bundled one replaces that
pub fn list_ascii() -> Vec<String> {
    let mut names = assets::list_ascii();
    names.extend(user_arts().iter().map(|(name, _)| name.clone()));
    names.push(BY_SPEED.to_string());
    names.sort_by_cached_key(|name| (name.to_lowercase(), name.clone()));
    names.dedup();
    names
}

/// The art to show next to a result
pub fn art_for(name: &str, wpm: f64) -> Option<Picture<'static>> {
    if name != BY_SPEED {
        return get_ascii(name);
    }
    get_ascii(&name_for_speed(list_ascii().into_iter(), wpm)?)
}

/// The one with the highest number that was reached. People see whole numbers, so it is about those
fn name_for_speed(names: impl Iterator<Item = String>, wpm: f64) -> Option<String> {
    let speeds = names.filter_map(|name| {
        let speed: u32 = name.strip_prefix(SPEED_PREFIX)?.parse().ok()?;
        (f64::from(speed) <= wpm.round()).then_some((speed, name))
    });
    speeds.max().map(|(_, name)| name)
}

/// The name as it is in the list, no matter how it is written
pub fn find_ascii(name: &str) -> Option<String> {
    let names = list_ascii();
    let is_similar = |other: &&String| other.to_lowercase() == name.to_lowercase();
    let exact = names.iter().find(|other| *other == name);
    exact.or_else(|| names.iter().find(is_similar)).cloned()
}

/// An art as it is in the menu, where there is no result. So for `BY_SPEED` this is the one to aim for
pub fn get_preview(name: &str) -> Option<Picture<'static>> {
    art_for(name, f64::INFINITY)
}

/// Whether there is something to show for this name
pub fn has_ascii(name: &str) -> bool {
    get_preview(name).is_some()
}

pub fn get_ascii(name: &str) -> Option<Picture<'static>> {
    let own = user_arts().iter().find(|(own, _)| own == name);
    let text = own.map(|(_, text)| text.as_str());
    let text = text.or_else(|| assets::get_ascii(name))?;
    Some(Picture::parse(text).unwrap_or_else(|_| Picture::with_default_colors(text)))
}

/// The largest one that there is enough space for
pub fn fitting<'a>(picture: &Picture<'a>, max_width: u16, max_height: u16) -> Option<Art<'a>> {
    let fits = |art: &Art| height(art) <= max_height && width(art) <= max_width;
    picture.sizes().find(fits)
}

pub fn width(art: &Art) -> u16 {
    let (mut widest, mut current, mut last_row) = (0, 0, 0);
    art.for_each_piece(|row, text, _| {
        if row != last_row {
            (current, last_row) = (0, row);
        }
        current += text.width();
        widest = widest.max(current);
    });
    u16::try_from(widest).unwrap_or(u16::MAX)
}

pub fn height(art: &Art) -> u16 {
    u16::try_from(art.height()).unwrap_or(u16::MAX)
}

/// They are read once, when they are needed for the first time
fn user_arts() -> &'static [(String, String)] {
    static USER_ARTS: OnceLock<Vec<(String, String)>> = OnceLock::new();
    USER_ARTS.get_or_init(|| {
        config_dir().map_or_else(|_| Vec::new(), |dir| read_arts(&dir.join(USER_ART_DIR)))
    })
}

fn read_arts(dir: &Path) -> Vec<(String, String)> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut arts = Vec::new();
    for path in entries.flatten().map(|entry| entry.path()) {
        let name = path.file_stem().unwrap_or_default().to_string_lossy();
        let is_art = path.extension().is_some_and(|extension| extension == "txt")
            && !name.starts_with('.')
            && fs::metadata(&path)
                .is_ok_and(|meta| meta.is_file() && meta.len() <= MAX_USER_ART_SIZE);
        if !is_art {
            continue;
        }
        let Ok(bytes) = fs::read(&path) else {
            log_warn!("Could not read the ascii art {}", path.display());
            continue;
        };
        let text = tidy(&String::from_utf8_lossy(&bytes));
        if let Err(err) = Picture::parse(&text) {
            log_warn!("{}: {err}", path.display());
        }
        let is_empty = Picture::with_default_colors(&text)
            .sizes()
            .all(|art| art.height() == 0);
        if !is_empty {
            arts.push((name.into_owned(), text));
        }
    }
    arts
}

/// Leaves out what does not belong to a picture: escape sequences and control characters, and
/// everything around it that would keep it from being centered.
fn tidy(text: &str) -> String {
    let mut clean = String::with_capacity(text.len());
    let mut chars = text.trim_start_matches('\u{feff}').chars().peekable();
    while let Some(chr) = chars.next() {
        match chr {
            '\u{1b}' if chars.next_if_eq(&'[').is_some() => {
                // up to the letter that says what it does
                while chars
                    .next_if(|chr| !matches!(chr, '@'..='~' | '\n'))
                    .is_some()
                {}
                chars.next_if(|chr| *chr != '\n');
            }
            '\t' => clean.push_str("    "),
            '\n' => clean.push('\n'),
            chr if chr.is_control() => {}
            chr => clean.push(chr),
        }
    }

    let (colors, body) = split_colors(&clean);
    let lines: Vec<&str> = body.lines().map(str::trim_end).collect();
    let start = lines.iter().position(|line| !line.is_empty());
    let end = lines.iter().rposition(|line| !line.is_empty());
    let mut tidy = colors.map_or_else(String::new, |colors| format!("colors: {colors}\n"));
    if let (Some(start), Some(end)) = (start, end) {
        tidy.push_str(&lines[start..=end].join("\n"));
    }
    tidy
}

#[derive(Debug, Clone)]
pub struct Ascii {
    pub name: String,
}

pub fn get_default_art_by_os() -> &'static str {
    // NOTE: this only gets called the first time app gets launched
    match () {
        _ if cfg!(target_os = "macos") => "Apple",
        _ if cfg!(target_os = "windows") => "Windows7",
        _ if cfg!(target_os = "linux") => get_art_by_linux_distro(),
        _ if cfg!(target_os = "android") => "Android",
        _ if cfg!(target_os = "freebsd") => "FreeBSD",
        _ if cfg!(target_os = "openbsd") => "OpenBSD",
        _ if cfg!(target_os = "netbsd") => "NetBSD",
        _ if cfg!(target_os = "dragonfly") => "FreeBSD",
        _ => DEFAULT_ASCII_ART,
    }
}

/// Detects the Linux distribution and returns the appropriate ASCII art name.
/// Falls back to `DEFAULT_ASCII_ART` if detection fails or no matching art is found.
fn get_art_by_linux_distro() -> &'static str {
    // NOTE: we could use `https://crates.io/crates/os_info` but not needed for now
    let os_release = match std::fs::read_to_string("/etc/os-release") {
        Ok(content) => content,
        Err(_) => return DEFAULT_ASCII_ART,
    };

    // Reference: https://github.com/which-distro/os-release
    for line in os_release.lines() {
        if let Some(id) = line.strip_prefix("ID=") {
            let id = id.trim_matches('"').trim();
            return match id {
                "arch" if is_potentially_omarchy() => "Omarchy",
                id => get_art_by_distro_id(id),
            };
        }
    }

    DEFAULT_ASCII_ART
}

fn get_art_by_distro_id(id: &str) -> &'static str {
    match id {
        "almalinux" => "AlmaLinux",
        "alpine" => "Alpine Linux",
        "amzn" => "Amazon",
        "arch" => "Arch Linux",
        "cachyos" => "CachyOS",
        "centos" => "CentOS",
        "debian" => "Debian Linux",
        "elementary" => "elementary OS",
        "endeavouros" => "EndeavourOS",
        "fedora" => "Fedora Linux",
        "garuda" => "Garuda Linux",
        "gentoo" => "Gentoo Linux",
        "kali" => "Kali Linux",
        "linuxmint" => "Linux Mint",
        "manjaro" => "Manjaro Linux",
        "neon" => "KDE neon",
        "nixos" => "NixOS",
        "omarchy" => "Omarchy",
        "opensuse-leap" | "opensuse-tumbleweed" => "openSUSE",
        "pop" => "Pop!_OS",
        "raspbian" => "Raspberry Pi",
        "rhel" => "Red Hat",
        "rocky" => "Rocky Linux",
        "slackware" => "Slackware",
        "solus" => "Solus",
        "steamos" => "SteamOS",
        "ubuntu" => "Ubuntu Linux",
        "void" => "Void Linux",
        "zorin" => "Zorin OS",
        _ => "GNU",
    }
}

fn is_potentially_omarchy() -> bool {
    // check if the env var is set
    if let Ok(path) = std::env::var("OMARCHY_PATH")
        && std::path::Path::new(&path).exists()
    {
        return true;
    }
    // manual check for the manual path
    // ref: https://github.com/basecamp/omarchy/blob/master/install.sh
    if std::path::Path::new(&format!(
        "{}/.local/share/omarchy",
        std::env::var("HOME").unwrap_or_default()
    ))
    .exists()
    {
        return true;
    }
    // lastly manually check for the omarchy version. not the best but maybe one day
    // omarchy will include the change of `/etc/os-release` to have id=omarchy
    std::process::Command::new("omarchy-version")
        .output()
        .is_ok()
}

impl FromStr for Ascii {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        if has_ascii(s) {
            Ok(Ascii {
                name: s.to_string(),
            })
        } else {
            Err(format!("Ascii art '{s}' not found"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_every_distro_has_its_art() {
        let ids = [
            "almalinux",
            "alpine",
            "amzn",
            "arch",
            "cachyos",
            "centos",
            "debian",
            "elementary",
            "endeavouros",
            "fedora",
            "garuda",
            "gentoo",
            "kali",
            "linuxmint",
            "manjaro",
            "neon",
            "nixos",
            "omarchy",
            "opensuse-leap",
            "opensuse-tumbleweed",
            "pop",
            "raspbian",
            "rhel",
            "rocky",
            "slackware",
            "solus",
            "steamos",
            "ubuntu",
            "void",
            "zorin",
        ];
        for id in ids {
            let art = get_art_by_distro_id(id);
            assert_ne!(art, "GNU", "{id}");
            assert!(get_ascii(art).is_some(), "{id}: {art}");
        }
        assert!(get_ascii(get_art_by_distro_id("something else")).is_some());
        assert!(get_ascii(get_default_art_by_os()).is_some());
    }

    #[test]
    fn test_arts_by_speed() {
        for (wpm, expected) in [
            (0.0, "Speed 0"),
            (29.4, "Speed 0"),
            (29.6, "Speed 30"),
            (99.0, "Speed 60"),
            (100.0, "Speed 100"),
            (299.4, "Speed 150"),
            (412.0, "Speed 300"),
        ] {
            let name = name_for_speed(assets::list_ascii().into_iter(), wpm);
            assert_eq!(name.as_deref(), Some(expected), "{wpm}");
        }
        // those of the user are more of them
        let names = ["Speed", "Speed 0", "Speed 200", "Speed up", "Rust"];
        let name_at = |wpm| name_for_speed(names.map(String::from).into_iter(), wpm);
        assert_eq!(name_at(199.0).as_deref(), Some("Speed 0"));
        assert_eq!(name_at(200.0).as_deref(), Some("Speed 200"));
        assert!(has_ascii(BY_SPEED) && list_ascii().contains(&BY_SPEED.to_string()));
        assert!(art_for("Rust", 0.0).is_some());
    }

    fn lines(art: &Art) -> Vec<String> {
        let mut lines = vec![String::new(); art.height()];
        art.for_each_piece(|row, text, _| lines[row].push_str(text));
        lines
    }

    /// Blank lines and spaces around a picture count as a part of it, so it would not be centered
    #[test]
    fn test_arts_have_nothing_around_them() {
        for name in assets::list_ascii() {
            for art in get_ascii(&name).unwrap().sizes() {
                let lines = lines(&art);
                assert!(!lines.first().unwrap().trim().is_empty(), "{name}");
                assert!(!lines.last().unwrap().trim().is_empty(), "{name}");
                for line in lines {
                    assert_eq!(line, line.trim_end_matches(' '), "{name}");
                    assert!(!line.contains(char::is_control), "{name}: {line}");
                    assert_eq!(line.width(), line.chars().count(), "{name}: {line}");
                }
            }
        }
    }

    /// Otherwise the first one that fits would not be the largest
    #[test]
    fn test_sizes_get_smaller() {
        for name in assets::list_ascii() {
            let sizes: Vec<Art> = get_ascii(&name).unwrap().sizes().collect();
            for pair in sizes.windows(2) {
                assert!(height(&pair[0]) > height(&pair[1]), "{name}");
                assert!(width(&pair[0]) > width(&pair[1]), "{name}");
            }
        }
    }

    /// There are 16 lines next to the results on a terminal with 80 by 24
    #[test]
    fn test_there_is_something_that_fits_for_every_art() {
        for name in assets::list_ascii() {
            let picture = get_ascii(&name).unwrap();
            assert!(fitting(&picture, 40, 16).is_some(), "{name}");
            assert!(fitting(&picture, 1, 1).is_none(), "{name}");
        }
        assert!(get_ascii("nope").is_none());
    }

    #[test]
    fn test_arts_of_the_user() {
        let dir = std::env::temp_dir().join(format!("termitype-arts-{}", std::process::id()));
        fs::create_dir_all(dir.join("folder.txt")).unwrap();
        for (name, text) in [
            ("Cat.txt", "\n  colors\n =^.^=  \n\n"),
            ("Typo.txt", "colors: rde\n$2a"),
            ("Empty.txt", " \n\n"),
            (".hidden.txt", "a"),
            ("notes.md", "a"),
        ] {
            fs::write(dir.join(name), text).unwrap();
        }
        let mut arts = read_arts(&dir);
        fs::remove_dir_all(&dir).unwrap();
        arts.sort();
        let cat = ("Cat".to_string(), "  colors\n =^.^=".to_string());
        let typo = ("Typo".to_string(), "colors: rde\n$2a".to_string());
        assert_eq!(arts, [cat, typo]);
        assert!(read_arts(&dir).is_empty());
    }

    #[test]
    fn test_tidy() {
        assert_eq!(
            tidy("\u{feff}colors: red\r\n\r\n a \r\n"),
            "colors: red\n a"
        );
        assert_eq!(tidy("\u{1b}[1;31ma\u{1b}[0m\tb\u{7}"), "a    b");
        assert_eq!(tidy("a\u{1b}[31\nb\u{1b}["), "a\nb");
    }

    /// The logo is made of 15 by 15 squares. A square is two columns wide, or half a row high.
    /// Reference: https://github.com/omacom/omarchy/blob/quattro/icon.png
    #[test]
    fn test_omarchy_is_the_official_logo() {
        let logo = [
            "###############",
            "#......#......#",
            "#.######...##.#",
            "#.#.........#.#",
            "#.#.........#.#",
            "#.#.........#.#",
            "#.#.........#.#",
            "###.........#.#",
            "#.#.........#.#",
            "#.#.........#.#",
            "#.#.........#.#",
            "#.#.........#.#",
            "#.###########.#",
            "#......#......#",
            "########.######",
        ];
        let picture = get_ascii("Omarchy").unwrap();
        let mut sizes = picture.sizes().map(|art| lines(&art));
        let expected = logo.map(|row| row.replace('#', "██").replace('.', "  "));
        assert_eq!(sizes.next().unwrap(), expected);
        let halves = |rows: &[&str]| -> String {
            let is_filled = |row: usize, column| {
                let row = rows.get(row);
                row.is_some_and(|row: &&str| row.as_bytes()[column] == b'#')
            };
            let half = |column| match (is_filled(0, column), is_filled(1, column)) {
                (true, true) => '█',
                (true, false) => '▀',
                (false, true) => '▄',
                (false, false) => ' ',
            };
            (0..15).map(half).collect()
        };
        let expected: Vec<String> = logo.chunks(2).map(halves).collect();
        assert_eq!(sizes.next().unwrap(), expected);
        assert_eq!(sizes.next(), None);
    }
}
