//! Looks like the rest of the desktop, on desktops that have one theme for everything.
//!
//! So far that is [Omarchy](https://omarchy.org). It keeps the colors of its current theme in a
//! file. When the user picks another theme the file is replaced, and we change along with
//! everything else on the screen.

use crate::{common::colorscheme::COLOR_COUNT, theme::Theme};
use anyhow::{Context, Result};
use std::{env, fs, path::PathBuf};

/// The name of the theme that follows the desktop
pub const THEME_NAME: &str = "omarchy";

/// Where the current theme is, below the home directory. It moved in version 4.
const CURRENT_DIRS: [&str; 2] = [".local/state/omarchy/current", ".config/omarchy/current"];

/// What the colors of a theme are called, in the same order as in `colorscheme`. The first name that
/// is there wins
const KEYS: [&[&str]; COLOR_COUNT] = [
    &["background", "bg", "color0"],
    &["foreground", "fg", "color7"],
    &["accent", "cursor", "blue", "color4"],
    &["color0", "background", "bg"],
    &["red", "color1"],
    &["green", "color2"],
    &["yellow", "color3"],
    &["blue", "color4"],
    &["magenta", "color5"],
    &["cyan", "color6", "accent", "blue"],
    &["color7", "foreground", "fg"],
    &["color8", "dark_foreground", "muted", "selection"],
    &["color9", "bright_red", "red"],
    &["color10", "bright_green", "green"],
    &["color11", "bright_yellow", "yellow"],
    &["color12", "bright_blue", "blue"],
    &["color13", "bright_magenta", "magenta"],
    &["color14", "bright_cyan", "cyan", "accent", "blue"],
    &["color15", "bright_foreground", "foreground", "fg"],
];

fn current_dir() -> Option<PathBuf> {
    let home = PathBuf::from(env::var_os("HOME")?);
    CURRENT_DIRS
        .iter()
        .map(|dir| home.join(dir))
        .find(|dir| dir.join("theme/colors.toml").is_file())
}

/// Whether there is a theme to follow on this computer
pub fn has_theme() -> bool {
    current_dir().is_some()
}

/// The theme of the desktop as it is now
pub fn load_theme() -> Result<Theme> {
    let dir = current_dir().context("The desktop has no theme")?;
    let colors = parse(&fs::read_to_string(dir.join("theme/colors.toml"))?)?;
    // the terminal has the same background already, and maybe a wallpaper that shines through
    Ok(Theme::from_rgb(THEME_NAME, &colors).see_through())
}

/// Reads the lines with colors, such as `accent = "#7aa2f7"`. There is nothing else in the file
/// that matters to us, so this does not need to know all of TOML.
fn parse(toml: &str) -> Result<[[u8; 3]; COLOR_COUNT]> {
    let find = |wanted: &str| {
        toml.lines().find_map(|line| {
            let (key, value) = line.split_once('=')?;
            (key.trim() == wanted).then(|| parse_hex(value))?
        })
    };
    let mut colors = [[0; 3]; COLOR_COUNT];
    for (color, names) in colors.iter_mut().zip(KEYS) {
        *color = names
            .iter()
            .find_map(|name| find(name))
            .with_context(|| format!("The theme of the desktop has no color '{}'", names[0]))?;
    }
    Ok(colors)
}

/// Reads the color between the quotes, whatever comes after them
fn parse_hex(value: &str) -> Option<[u8; 3]> {
    let hex = value.trim().trim_start_matches(['"', '\'']).get(..7)?;
    let rgb = u32::from_str_radix(hex.strip_prefix('#')?, 16).ok()?;
    let [_, r, g, b] = rgb.to_be_bytes();
    Some([r, g, b])
}

/// Wakes us up when the desktop changes its theme.
///
/// Asking again and again would keep an idle computer busy, and a thread that waits would be one
/// more for something that happens once a day. But we are asleep in a system call that ends when
/// the terminal changes its size, which it tells us with the signal `SIGWINCH`. The kernel can send
/// the same signal when something happens in a directory. So a theme change looks like a resize to
/// the size that we have already, and costs nothing until then.
#[derive(Debug, Default)]
pub struct Watch {
    #[cfg(target_os = "linux")]
    inotify: Option<fs::File>,
}

impl Watch {
    #[cfg(target_os = "linux")]
    pub fn new() -> Self {
        let inotify = current_dir().and_then(|dir| match Self::watch(&dir) {
            Ok(inotify) => Some(inotify),
            Err(err) => {
                crate::log_warn!("Can not watch the theme of the desktop: {err}");
                None
            }
        });
        Self { inotify }
    }

    #[cfg(not(target_os = "linux"))]
    pub fn new() -> Self {
        Self::default()
    }

    #[cfg(target_os = "linux")]
    fn watch(dir: &std::path::Path) -> std::io::Result<fs::File> {
        use std::{
            ffi::CString,
            io::Error,
            os::{
                fd::{AsRawFd, FromRawFd},
                unix::ffi::OsStrExt,
            },
        };
        // the same on every architecture, but the libc crate does not know it on all of them
        const F_SETSIG: libc::c_int = 10;
        let check = |result| match result {
            -1 => Err(Error::last_os_error()),
            result => Ok(result),
        };
        let path = CString::new(dir.as_os_str().as_bytes())?;
        // SAFETY: no pointers are involved
        let fd = check(unsafe { libc::inotify_init1(libc::IN_NONBLOCK | libc::IN_CLOEXEC) })?;
        // SAFETY: the descriptor is new, so nothing else owns it
        let inotify = unsafe { fs::File::from_raw_fd(fd) };
        let fd = inotify.as_raw_fd();
        let events = libc::IN_CREATE | libc::IN_MOVED_TO | libc::IN_CLOSE_WRITE;
        // SAFETY: the path is a valid C string, and the rest are calls on a descriptor that we own
        unsafe {
            check(libc::inotify_add_watch(fd, path.as_ptr(), events))?;
            check(libc::fcntl(fd, libc::F_SETOWN, libc::getpid()))?;
            check(libc::fcntl(fd, F_SETSIG, libc::SIGWINCH))?;
            let flags = check(libc::fcntl(fd, libc::F_GETFL))?;
            check(libc::fcntl(fd, libc::F_SETFL, flags | libc::O_ASYNC))?;
        }
        Ok(inotify)
    }

    /// Forgets what happened so far. There is no signal for an event if the same one is waiting.
    pub fn acknowledge(&mut self) {
        #[cfg(target_os = "linux")]
        if let Some(inotify) = &mut self.inotify {
            use std::io::Read;
            let mut events = [0; 1024];
            while inotify.read(&mut events).is_ok_and(|length| length > 0) {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::style::Color;

    const COLORS: &str = r##"
mode = "dark"
accent = "#7aa2f7"
selection = "#292e42"   # with a comment
muted = "#414868"
background = "#1a1b26"
foreground = "#a9b1d6"
bright_foreground = "#c0caf5"
red = "#f7768e"
yellow = "#e0af68"
green = "#9ece6a"
blue = "#7aa2f7"
magenta = "#ad8ee6"
"##;

    #[test]
    fn test_parse() {
        let theme = Theme::from_rgb(THEME_NAME, &parse(COLORS).unwrap());
        assert_eq!(theme.bg(), Color::Rgb(0x1a, 0x1b, 0x26));
        assert_eq!(theme.error(), Color::Rgb(0xf7, 0x76, 0x8e));
        assert_eq!(theme.main(), Color::Rgb(0x7a, 0xa2, 0xf7));
        // there is no `color8`, and `muted` is another one of the names
        assert_eq!(theme.palette(8), Color::Rgb(0x41, 0x48, 0x68));
        assert_eq!(theme.palette(15), Color::Rgb(0xc0, 0xca, 0xf5));
    }

    #[test]
    fn test_parse_numbered_colors() {
        let colors: String = (0..16)
            .map(|idx| format!("color{idx} = \"#0000{idx:02x}\"\n"))
            .collect();
        let toml = format!("foreground = '#ffffff'\n{colors}");
        let theme = Theme::from_rgb(THEME_NAME, &parse(&toml).unwrap());
        assert_eq!(theme.fg(), Color::Rgb(255, 255, 255));
        assert_eq!(theme.palette(2), Color::Rgb(0, 0, 2));
    }

    #[test]
    fn test_parse_garbage() {
        for toml in ["", "background = \"red\"", "accent", "red = \"#12ñ456\""] {
            assert!(parse(toml).is_err(), "{toml}");
        }
    }
}
