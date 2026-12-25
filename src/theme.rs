use crate::{
    common::{
        color::{self, mix},
        colorscheme::{self, COLOR_COUNT},
    },
    config::Config,
    constants::DEFAULT_THEME,
    desktop,
    error::AppError,
};
use anyhow::Result;
use rand::{Rng, rng};
use ratatui::style::Color;
use std::{
    collections::HashMap,
    sync::{
        Arc, LazyLock, RwLock,
        atomic::{AtomicU64, Ordering},
    },
};

pub type ThemeHandle = Arc<Theme>;

static THEME_REVISION: AtomicU64 = AtomicU64::new(1);
static FALLBACK_THEME: LazyLock<ThemeHandle> = LazyLock::new(|| Arc::new(Theme::fallback()));

fn next_theme_revision() -> u64 {
    THEME_REVISION.fetch_add(1, Ordering::Relaxed)
}

fn fallback_theme_handle() -> ThemeHandle {
    FALLBACK_THEME.clone()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ThemeColor {
    Background = 0,
    Foreground,
    Muted,
    Accent,
    Info,
    Primary,
    Highlight,
    Success,
    Error,
    Warning,
    Cursor,
    CursorText,
    SelectionBg,
    SelectionFg,
}

impl ThemeColor {
    pub fn all() -> &'static [Self] {
        &[
            ThemeColor::Background,
            ThemeColor::Foreground,
            ThemeColor::Muted,
            ThemeColor::Accent,
            ThemeColor::Info,
            ThemeColor::Primary,
            ThemeColor::Highlight,
            ThemeColor::Success,
            ThemeColor::Error,
            ThemeColor::Warning,
            ThemeColor::Cursor,
            ThemeColor::CursorText,
            ThemeColor::SelectionBg,
            ThemeColor::SelectionFg,
        ]
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, PartialOrd)]
pub enum ColorSupport {
    #[default]
    /// Basic ANSI colors (8 colors)
    Basic = 4,
    /// Extended color palette (256 colors)
    Extended = 8,
    /// Full RGB/True Color support (16.7 million colors)
    TrueColor = 24,
}

impl ColorSupport {
    pub fn support_themes(self) -> bool {
        self >= ColorSupport::Extended
    }

    pub fn support_unicode(self) -> bool {
        self >= ColorSupport::Extended
    }

    pub fn detect_color_support() -> Self {
        // TODO: improve this
        if let Ok(ct) = std::env::var("COLORTERM")
            && Self::is_truecolor_term(&ct)
        {
            return ColorSupport::TrueColor;
        }
        ColorSupport::Basic
    }

    fn is_truecolor_term(colorterm: &str) -> bool {
        matches!(colorterm.to_lowercase().as_str(), "truecolor" | "24bit")
    }
}

impl std::str::FromStr for ColorSupport {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.to_lowercase().as_str() {
            "basic" => Ok(Self::Basic),
            "256" | "extended" => Ok(Self::Extended),
            "true" | "truecolor" => Ok(Self::TrueColor),
            _ => Err(format!("Invalid color support value: {s}")),
        }
    }
}

/// The part a color plays in the interface. All of them come from the colors of the theme, so that
/// every one of the bundled themes gets the same hierarchy: one color to look at, text, and two
/// steps of things that are there but do not ask for attention.
#[derive(Debug, Clone, Copy)]
struct Roles {
    main: Color,
    sub: Color,
    faint: Color,
    surface: Color,
    extra: Color,
}

impl Roles {
    /// Main colors have to be readable, which not every color of every theme is
    const MIN_MAIN_CONTRAST: f64 = 3.0;
    const MIN_SUB_CONTRAST: f64 = 3.0;

    fn new(colors: &[Color; COLOR_COUNT]) -> Self {
        let get = |color: ThemeColor| colors[color as usize];
        let (bg, fg) = (get(ThemeColor::Background), get(ThemeColor::Foreground));
        let main = [
            ThemeColor::Highlight,
            ThemeColor::Accent,
            ThemeColor::Primary,
            ThemeColor::Info,
        ]
        .map(get)
        .into_iter()
        .find(|color| color::contrast(*color, bg) >= Self::MIN_MAIN_CONTRAST)
        .unwrap_or(fg);
        let sub = [0.45, 0.52, 0.6, 0.7]
            .map(|amount| mix(bg, fg, amount))
            .into_iter()
            .find(|color| color::contrast(*color, bg) >= Self::MIN_SUB_CONTRAST)
            .unwrap_or(fg);
        Self {
            main,
            sub,
            faint: mix(bg, fg, 0.18),
            surface: mix(bg, fg, 0.07),
            extra: mix(get(ThemeColor::Error), bg, 0.4),
        }
    }
}

#[derive(Debug, Clone)]
pub struct Theme {
    pub id: Arc<str>,
    colors: [Color; COLOR_COUNT],
    roles: Roles,
    /// Leaves the background to the terminal, which may be transparent
    is_see_through: bool,
    revision: u64,
}

impl Default for Theme {
    fn default() -> Self {
        Self::fallback()
    }
}

impl Theme {
    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn get(&self, color: ThemeColor) -> Color {
        self.colors[color as usize]
    }

    pub fn from_colorscheme(name: impl Into<Arc<str>>, colorscheme: &str) -> Result<Self> {
        let colors = colorscheme::parse(colorscheme).map_err(anyhow::Error::msg)?;
        Ok(Self::from_rgb(name, &colors))
    }

    pub fn from_rgb(name: impl Into<Arc<str>>, colors: &[[u8; 3]; COLOR_COUNT]) -> Self {
        let colors = colors.map(|[r, g, b]| Color::Rgb(r, g, b));
        Self {
            id: name.into(),
            roles: Roles::new(&colors),
            colors,
            is_see_through: false,
            revision: next_theme_revision(),
        }
    }

    /// The same theme on top of the background of the terminal
    pub fn see_through(self) -> Self {
        Self {
            is_see_through: true,
            ..self
        }
    }

    pub fn fallback() -> Self {
        Self {
            id: Arc::from("Fallback"),
            colors: [
                Color::Black,        // Background
                Color::White,        // Foreground
                Color::Gray,         // Muted
                Color::LightMagenta, // Accent
                Color::Cyan,         // Info
                Color::LightCyan,    // Primary
                Color::LightGreen,   // Highlight
                Color::Green,        // Success
                Color::Red,          // Error
                Color::LightYellow,  // Warning
                Color::White,        // Cursor
                Color::Black,        // CursorText
                Color::DarkGray,     // SelectionBg
                Color::White,        // SelectionFg
            ],
            roles: Roles {
                main: Color::LightCyan,
                sub: Color::DarkGray,
                faint: Color::DarkGray,
                surface: Color::Black,
                extra: Color::LightRed,
            },
            is_see_through: false,
            revision: 0,
        }
    }

    /// A step on the way from this theme to another one, or all of the way for an `amount` of 1
    pub fn blend(&self, target: &Self, amount: f64) -> Self {
        let mut colors = self.colors;
        for (color, target) in colors.iter_mut().zip(target.colors) {
            *color = mix(*color, target, amount);
        }
        Self {
            id: target.id.clone(),
            roles: self.roles.blend(&target.roles, amount),
            colors,
            is_see_through: target.is_see_through,
            revision: next_theme_revision(),
        }
    }

    /// The theme with everything but the background fading into it. Nothing is left at 1
    pub fn faded(&self, amount: f64) -> Self {
        if amount <= 0.0 {
            return self.clone();
        }
        let bg = self.get(ThemeColor::Background);
        let blank = Self {
            colors: [bg; COLOR_COUNT],
            roles: Roles {
                main: bg,
                sub: bg,
                faint: bg,
                surface: bg,
                extra: bg,
            },
            ..self.clone()
        };
        self.blend(&blank, amount)
    }

    /// The color that is worth looking at. There should not be much of it
    pub fn main(&self) -> Color {
        self.roles.main
    }
    /// Text that can wait: labels, hints, and words that are not typed yet
    pub fn sub(&self) -> Color {
        self.roles.sub
    }
    /// Lines and borders
    pub fn faint(&self) -> Color {
        self.roles.faint
    }
    /// The background of things that lie on top of the background
    pub fn surface(&self) -> Color {
        self.roles.surface
    }
    /// Letters that do not belong to the text at all
    pub fn extra(&self) -> Color {
        self.roles.extra
    }

    pub fn bg(&self) -> Color {
        if self.is_see_through {
            Color::Reset
        } else {
            self.get(ThemeColor::Background)
        }
    }
    pub fn fg(&self) -> Color {
        self.get(ThemeColor::Foreground)
    }
    pub fn muted(&self) -> Color {
        self.get(ThemeColor::Muted)
    }
    pub fn accent(&self) -> Color {
        self.get(ThemeColor::Accent)
    }
    pub fn info(&self) -> Color {
        self.get(ThemeColor::Info)
    }
    pub fn primary(&self) -> Color {
        self.get(ThemeColor::Primary)
    }
    pub fn highlight(&self) -> Color {
        self.get(ThemeColor::Highlight)
    }
    pub fn success(&self) -> Color {
        self.get(ThemeColor::Success)
    }
    pub fn error(&self) -> Color {
        self.get(ThemeColor::Error)
    }
    pub fn warning(&self) -> Color {
        self.get(ThemeColor::Warning)
    }
    pub fn cursor(&self) -> Color {
        self.get(ThemeColor::Cursor)
    }
    pub fn cursor_text(&self) -> Color {
        self.get(ThemeColor::CursorText)
    }
    pub fn selection_bg(&self) -> Color {
        self.get(ThemeColor::SelectionBg)
    }
    pub fn selection_fg(&self) -> Color {
        self.get(ThemeColor::SelectionFg)
    }

    pub fn border(&self) -> Color {
        self.faint()
    }
}

impl Roles {
    fn blend(&self, target: &Self, amount: f64) -> Self {
        Self {
            main: mix(self.main, target.main, amount),
            sub: mix(self.sub, target.sub, amount),
            faint: mix(self.faint, target.faint, amount),
            surface: mix(self.surface, target.surface, amount),
            extra: mix(self.extra, target.extra, amount),
        }
    }
}

#[derive(Default)]
pub struct ThemeManager {
    themes: Arc<RwLock<HashMap<String, ThemeHandle>>>,
    current_theme: Arc<RwLock<Option<ThemeHandle>>>,
    preview_theme: Arc<RwLock<Option<ThemeHandle>>>,
    color_support: ColorSupport,
}

impl ThemeManager {
    pub fn new() -> Self {
        let color_support = ColorSupport::detect_color_support();
        Self {
            themes: Arc::new(RwLock::new(HashMap::new())),
            current_theme: Arc::new(RwLock::new(None)),
            preview_theme: Arc::new(RwLock::new(None)),
            color_support,
        }
    }

    pub fn init_from_config(&self, config: &Config) -> Result<()> {
        let theme = config.current_theme();
        let theme_name = theme.as_deref().unwrap_or(DEFAULT_THEME);
        // the settings may be from another computer, where there is a desktop to follow
        let resolved = self
            .get_theme(theme_name)
            .unwrap_or_else(|_| self.get_theme_or_fallback(DEFAULT_THEME));
        *self.current_theme.write().unwrap() = Some(resolved);
        Ok(())
    }

    pub fn load_theme(&self, name: &str) -> Result<()> {
        if !self.themes.read().unwrap().contains_key(name) {
            if let Some(colors) = crate::assets::get_theme(name) {
                let theme = Arc::new(Theme::from_rgb(name, colors));
                self.themes.write().unwrap().insert(name.to_string(), theme);
            } else {
                return Err(anyhow::anyhow!("Theme '{name}' not found"));
            }
        }
        Ok(())
    }

    pub fn get_theme(&self, name: &str) -> Result<ThemeHandle> {
        if name == "Fallback" {
            return Ok(fallback_theme_handle());
        }
        // this one can be different every time
        if name == desktop::THEME_NAME {
            return desktop::load_theme().map(Arc::new);
        }

        // get with read lock first
        {
            let themes = self.themes.read().unwrap();
            if let Some(theme) = themes.get(name) {
                return Ok(theme.clone());
            }
        } // drop

        // try to load then
        if let Some(colors) = crate::assets::get_theme(name) {
            let theme = Arc::new(Theme::from_rgb(name, colors));
            let mut themes = self.themes.write().unwrap();
            if let Some(existing) = themes.get(name) {
                return Ok(existing.clone());
            }
            themes.insert(name.to_string(), theme.clone());
            Ok(theme)
        } else {
            Err(anyhow::anyhow!("Theme '{name}' not found"))
        }
    }

    pub fn get_theme_or_fallback(&self, name: &str) -> ThemeHandle {
        self.get_theme(name)
            .unwrap_or_else(|_| fallback_theme_handle())
    }

    /// Gets the currently active theme. If there's a an active `preview_theme` it takes
    /// precedence over the `current_theme`.
    pub fn get_active_theme(&self) -> Option<ThemeHandle> {
        if let Some(preview) = self.preview_theme.read().unwrap().as_ref() {
            Some(preview.clone())
        } else {
            self.current_theme.read().unwrap().clone()
        }
    }

    pub fn set_as_current_theme(&self, name: &str) -> Result<(), AppError> {
        let theme = self.get_theme(name)?;
        *self.current_theme.write().unwrap() = Some(theme);
        Ok(())
    }

    pub fn set_as_preview_theme(&self, name: &str) -> Result<()> {
        let theme = self.get_theme(name)?;
        *self.preview_theme.write().unwrap() = Some(theme);
        Ok(())
    }

    pub fn confirm_preview_as_current_theme(&self) -> Result<()> {
        if let Some(preview) = self.preview_theme.write().unwrap().take() {
            *self.current_theme.write().unwrap() = Some(preview);
        }
        Ok(())
    }

    pub fn cancel_theme_preview(&self) {
        *self.preview_theme.write().unwrap() = None;
    }

    pub fn is_theme_loaded(&self, name: &str) -> bool {
        self.themes.read().unwrap().contains_key(name)
    }

    pub fn is_using_preview_theme(&self) -> bool {
        self.preview_theme.read().unwrap().as_ref().is_some()
    }

    pub fn loaded_theme_count(&self) -> usize {
        self.themes.read().unwrap().len()
    }

    pub fn clear_cache(&self) {
        self.themes.write().unwrap().clear();
    }

    pub fn available_themes(&self) -> Vec<String> {
        let mut themes = crate::assets::list_themes();
        if desktop::has_theme() {
            themes.insert(0, desktop::THEME_NAME.to_string());
        }
        themes
    }

    /// Catches up with the desktop, if its theme is what we use
    pub fn reload_desktop_theme(&self) {
        let is_in_use = |slot: &RwLock<Option<ThemeHandle>>| {
            let theme = slot.read().unwrap();
            theme
                .as_ref()
                .is_some_and(|theme| theme.id() == desktop::THEME_NAME)
        };
        for slot in [&self.current_theme, &self.preview_theme] {
            // While the desktop replaces the file there may be none, but then we get woken up again.
            // If it is still the same theme then only the size of the terminal has changed.
            if is_in_use(slot)
                && let Ok(theme) = desktop::load_theme()
                && slot
                    .read()
                    .unwrap()
                    .as_ref()
                    .is_none_or(|current| current.colors != theme.colors)
            {
                *slot.write().unwrap() = Some(Arc::new(theme));
            }
        }
    }

    pub fn color_support(&self) -> ColorSupport {
        self.color_support
    }

    pub fn use_random_theme(&self) -> Result<(), AppError> {
        let available = self.available_themes();
        if available.is_empty() {
            return Err(AppError::ThemesNotFound);
        }
        let mut rng = rng();
        let idx = rng.random_range(0..available.len());
        let name = &available[idx];
        self.set_as_current_theme(name)?;
        Ok(())
    }

    pub fn randomize_theme(&self) -> Result<()> {
        let mut rng = rng();
        let mut colors = [Color::Black; COLOR_COUNT];
        for color in &mut colors {
            let r = rng.random::<u8>();
            let g = rng.random::<u8>();
            let b = rng.random::<u8>();
            *color = Color::Rgb(r, g, b);
        }
        let theme = Arc::new(Theme {
            id: Arc::from("Random"),
            roles: Roles::new(&colors),
            colors,
            is_see_through: false,
            revision: next_theme_revision(),
        });
        *self.current_theme.write().unwrap() = Some(theme);
        Ok(())
    }
}

static THEME_MANAGER: LazyLock<ThemeManager> = LazyLock::new(ThemeManager::new);

pub fn theme_manager() -> &'static ThemeManager {
    &THEME_MANAGER
}

pub fn init_from_config(config: &Config) -> Result<()> {
    theme_manager().init_from_config(config)
}

pub fn current_theme() -> ThemeHandle {
    theme_manager()
        .get_active_theme()
        .unwrap_or_else(fallback_theme_handle)
}

pub fn is_using_preview_theme() -> bool {
    theme_manager().is_using_preview_theme()
}

pub fn set_as_preview_theme(name: &str) -> Result<()> {
    theme_manager().set_as_preview_theme(name)
}

pub fn set_as_current_theme(name: &str) -> Result<(), AppError> {
    theme_manager().set_as_current_theme(name)
}

pub fn confirm_preview_as_current_theme() -> Result<()> {
    theme_manager().confirm_preview_as_current_theme()
}

pub fn cancel_theme_preview() {
    theme_manager().cancel_theme_preview()
}

pub fn available_themes() -> Vec<String> {
    theme_manager().available_themes()
}

pub fn reload_desktop_theme() {
    theme_manager().reload_desktop_theme()
}

pub fn use_random_theme() -> Result<(), AppError> {
    theme_manager().use_random_theme()
}

pub fn randomize_theme() -> Result<()> {
    theme_manager().randomize_theme()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::str::FromStr;

    const COLORSCHEME: &str = r#"
background = #000000
foreground = #ffffff
palette0 = #000000
palette1 = #ff0000
palette2 = #00ff00
palette3 = #ffff00
palette4 = #0000ff
palette5 = #ff00ff
palette6 = #00ffff
palette7 = #ffffff
palette8 = #808080
palette9 = #ff8080
palette10 = #80ff80
palette11 = #ffff80
palette12 = #8080ff
palette13 = #ff80ff
cursor-color = #ffffff
cursor-text = #000000
selection-background = #808080
selection-foreground = #ffffff
"#;

    #[test]
    fn test_all_theme_colors() {
        let all_colors = ThemeColor::all();
        assert_eq!(all_colors.len(), COLOR_COUNT);
        assert_eq!(all_colors[0], ThemeColor::Background);
    }

    #[test]
    fn test_get_theme() {
        let theme = Theme::fallback();
        assert_eq!(theme.get(ThemeColor::Background), Color::Black);
    }

    #[test]
    fn test_parse_colorscheme() {
        let theme = Theme::from_colorscheme("test1", COLORSCHEME).unwrap();
        assert_eq!(theme.id.as_ref(), "test1");
        assert_eq!(
            theme.get(ThemeColor::Background),
            Color::from_str("#000000").unwrap()
        );
        assert_eq!(
            theme.get(ThemeColor::SelectionBg),
            Color::from_str("#808080").unwrap()
        );
        assert_eq!(
            theme.get(ThemeColor::CursorText),
            Color::from_str("#000000").unwrap()
        );
    }

    #[test]
    fn test_parse_incomplete_colorscheme() {
        let content = "background = #000000\nforeground = #ffffff";
        assert!(Theme::from_colorscheme("test", content).is_err());
    }

    #[test]
    fn test_every_theme_is_readable() {
        for name in crate::assets::list_themes() {
            let theme = ThemeManager::new().get_theme(&name).unwrap();
            let bg = theme.get(ThemeColor::Background);
            // a theme can not do better than its own text
            let limit = color::contrast(theme.fg(), bg);
            for (role, color, wanted) in [("main", theme.main(), 3.0), ("sub", theme.sub(), 3.0)] {
                let contrast = color::contrast(color, bg);
                assert!(
                    contrast >= f64::min(wanted, limit),
                    "{name}: {role} has a contrast of {contrast:.1}"
                );
            }
        }
    }

    #[test]
    fn test_blend() {
        let manager = ThemeManager::new();
        let from = manager.get_theme("tokyonight").unwrap();
        let to = manager.get_theme("Catppuccin Latte").unwrap();
        for color in ThemeColor::all() {
            assert_eq!(from.blend(&to, 0.0).get(*color), from.get(*color));
            assert_eq!(from.blend(&to, 1.0).get(*color), to.get(*color));
        }
        assert_eq!(from.blend(&to, 1.0).main(), to.main());
        assert_eq!(from.faded(1.0).main(), from.bg());
        assert_eq!(from.faded(1.0).bg(), from.bg());
    }

    #[test]
    fn test_see_through_theme_leaves_the_background_alone() {
        let theme = Theme::from_colorscheme("test", COLORSCHEME)
            .unwrap()
            .see_through();
        assert_eq!(theme.bg(), Color::Reset);
        assert_eq!(theme.get(ThemeColor::Background), Color::Rgb(0, 0, 0));
    }
}
