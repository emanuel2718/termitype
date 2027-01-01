use crate::{
    common::{
        art::{ArtColor, Shade},
        color::{colorfulness, contrast, difference, mix, mix_to_contrast},
        colorscheme::{self, COLOR_COUNT, PALETTE_START},
    },
    config::Config,
    constants::DEFAULT_THEME,
    desktop,
    error::AppError,
    race::MAX_RACERS,
};
use anyhow::Result;
use rand::{Rng, rng, seq::IteratorRandom};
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

/// What the colors of the interface are for.
///
/// A color scheme says what blue looks like, but not what to use it for, and some of its colors can
/// hardly be seen on its own background. So nothing in the interface uses a color of the scheme
/// directly. These rules turn any scheme into the same hierarchy: text, one color to look at, and a
/// few steps of things that are there but do not ask for attention.
#[derive(Debug, Clone, Copy)]
struct Roles {
    text: Color,
    main: Color,
    sub: Color,
    shortcut: Color,
    faint: Color,
    surface: Color,
    error: Color,
    extra: Color,
    success: Color,
    warning: Color,
    info: Color,
    racers: [Color; MAX_RACERS],
    /// From the oldest week of a year to the last one
    year: [Color; 4],
}

impl Roles {
    /// Text needs this much to be twice as strong as what is not typed yet
    const TEXT_CONTRAST: f64 = 6.0;
    /// The least that everything else with a meaning needs
    const MIN_CONTRAST: f64 = 3.0;
    /// Easy to read, so there is no reason to look for something better
    const GOOD_CONTRAST: f64 = 4.5;
    /// Two colors that are closer than this look the same
    const MIN_DIFFERENCE: u32 = 40 * 40;
    /// What lies on top of the background is only a little different from it
    const SURFACE_CONTRAST: f64 = 1.15;
    /// Most of that is lost if something bright shines through a window with a dark theme, or the
    /// other way around. The windows of Terminal.app are translucent in its newer profiles
    const SURFACE_CONTRAST_IN_TERMINAL_APP: f64 = 1.25;
    /// For schemes without any color that stands out as a mistake
    const RED: Color = Color::Rgb(0xe0, 0x3c, 0x46);

    fn new(colors: &[Color; COLOR_COUNT]) -> Self {
        let [bg, fg, accent, palette @ ..] = *colors;
        let differs = |a, b| difference(a, b) >= Self::MIN_DIFFERENCE;

        let text = Self::text(bg, fg, &palette);
        let shade = |to, wanted| mix_to_contrast(bg, to, bg, wanted);
        let lift = |color| mix_to_contrast(color, text, bg, Self::MIN_CONTRAST);
        // Most schemes have each color twice. The bright one is for when the other one is too dark,
        // but in some of them it is just another gray.
        let hue = |idx: usize| {
            [palette[idx], palette[idx + 8]]
                .into_iter()
                .find(|color| {
                    colorfulness(*color) >= 20 && contrast(*color, bg) >= Self::GOOD_CONTRAST
                })
                .unwrap_or_else(|| lift(palette[idx]))
        };

        // half of the way between the background and the text, as the eye sees it
        let sub = shade(text, contrast(text, bg).sqrt().max(Self::MIN_CONTRAST));
        let error = [hue(1), lift(Self::RED)]
            .into_iter()
            .find(|color| differs(*color, text) && differs(*color, sub))
            .unwrap_or(Self::RED);
        // pale colors look too much like text, but they are better than nothing
        let accents = [lift(accent), hue(6), hue(4), hue(5), hue(3), hue(2)];
        let main = [40, 20]
            .into_iter()
            .flat_map(|least| accents.map(|color| (least, color)))
            .find(|(least, color)| {
                let others = [text, sub, error];
                colorfulness(*color) >= *least && others.iter().all(|used| differs(*color, *used))
            })
            .map_or(text, |(_, color)| color);
        let surface = if crate::terminal::is_terminal_app() {
            Self::SURFACE_CONTRAST_IN_TERMINAL_APP
        } else {
            Self::SURFACE_CONTRAST
        };
        let success = hue(2);
        let warning = hue(3);
        let info = hue(4);
        // Correct palette colors once, before measuring how different the lanes are.
        // Typing and moving the racers then need no contrast calculations.
        let candidates = [
            info,
            success,
            warning,
            palette[5],
            palette[6],
            palette[10],
            palette[12],
            palette[13],
        ];
        let racers = Self::racers(main, candidates.map(lift), Self::rotate(main).map(lift));
        Self {
            text,
            main,
            sub,
            shortcut: mix_to_contrast(sub, text, bg, Self::GOOD_CONTRAST),
            faint: shade(text, 1.6),
            surface: shade(text, surface),
            error,
            extra: shade(error, contrast(error, bg).sqrt().max(2.2)),
            success,
            warning,
            info,
            racers,
            year: [hue(6), hue(4), hue(5), hue(1)],
        }
    }

    /// Choose each lane as far from the others and the player as possible.
    /// Prefer colors from the theme, using other hues for monochrome schemes.
    fn racers(main: Color, own: [Color; 8], rotated: [Color; 5]) -> [Color; MAX_RACERS] {
        const MIN_DIFFERENCE: u32 = 80 * 80;
        let mut taken = [main; MAX_RACERS + 1];
        for count in 1..=MAX_RACERS {
            let distance = |color: &Color| {
                let distances = taken[..count]
                    .iter()
                    .map(|other| difference(*other, *color));
                distances.min().unwrap_or(0)
            };
            let furthest = |colors: &[Color]| colors.iter().copied().max_by_key(distance);
            taken[count] = furthest(&own)
                .filter(|color| distance(color) >= MIN_DIFFERENCE)
                .or_else(|| furthest(&rotated))
                .unwrap_or(main);
        }
        std::array::from_fn(|idx| taken[idx + 1])
    }

    /// Other hues that are about as bright and as colorful
    fn rotate(color: Color) -> [Color; 5] {
        let Color::Rgb(r, g, b) = color else {
            return [color; 5];
        };
        let (low, high) = (r.min(g).min(b), r.max(g).max(b));
        // there is nothing to rotate in a gray, and little to see if it is dark
        let high = high.max(200);
        let low = low.min(high / 4);
        let middle = low + (high - low) / 2;
        [
            Color::Rgb(low, high, middle),
            Color::Rgb(high, low, middle),
            Color::Rgb(middle, low, high),
            Color::Rgb(low, middle, high),
            Color::Rgb(high, middle, low),
        ]
    }

    /// The text of the scheme, unless it is too dim. Then one of the grays may be better.
    fn text(bg: Color, fg: Color, palette: &[Color; 16]) -> Color {
        let mut text = fg;
        if contrast(fg, bg) < Self::GOOD_CONTRAST {
            for gray in [15, 7, 0, 8].map(|idx| palette[idx]) {
                if contrast(text, bg) < Self::TEXT_CONTRAST
                    && contrast(gray, bg) > contrast(text, bg)
                {
                    text = gray;
                }
            }
        }
        let strongest = [Color::Rgb(255, 255, 255), Color::Rgb(0, 0, 0)]
            .into_iter()
            .max_by(|a, b| contrast(*a, bg).total_cmp(&contrast(*b, bg)))
            .unwrap_or(fg);
        mix_to_contrast(text, strongest, bg, Self::TEXT_CONTRAST)
    }

    /// The same for each pair of colors
    fn zip(&self, other: &Self, f: impl Fn(Color, Color) -> Color) -> Self {
        Self {
            text: f(self.text, other.text),
            main: f(self.main, other.main),
            sub: f(self.sub, other.sub),
            shortcut: f(self.shortcut, other.shortcut),
            faint: f(self.faint, other.faint),
            surface: f(self.surface, other.surface),
            error: f(self.error, other.error),
            extra: f(self.extra, other.extra),
            success: f(self.success, other.success),
            warning: f(self.warning, other.warning),
            info: f(self.info, other.info),
            racers: std::array::from_fn(|idx| f(self.racers[idx], other.racers[idx])),
            year: std::array::from_fn(|idx| f(self.year[idx], other.year[idx])),
        }
    }
}

/// The colors of one row in a menu or palette.
#[derive(Debug, Clone, Copy)]
pub(crate) struct MenuColors {
    pub bg: Color,
    pub fg: Color,
    pub main: Color,
    pub sub: Color,
    pub error: Color,
}

#[derive(Debug, Clone)]
pub struct Theme {
    pub id: Arc<str>,
    /// As they are in the color scheme. See `Roles` for what to use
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
                Color::Black, // background
                Color::White, // text
                Color::LightCyan,
                Color::Black,
                Color::Red,
                Color::Green,
                Color::Yellow,
                Color::Blue,
                Color::Magenta,
                Color::Cyan,
                Color::Gray,
                Color::DarkGray,
                Color::LightRed,
                Color::LightGreen,
                Color::LightYellow,
                Color::LightBlue,
                Color::LightMagenta,
                Color::LightCyan,
                Color::White,
            ],
            roles: Roles {
                text: Color::White,
                main: Color::LightCyan,
                sub: Color::DarkGray,
                shortcut: Color::Gray,
                faint: Color::DarkGray,
                surface: Color::Black,
                error: Color::Red,
                extra: Color::LightRed,
                success: Color::Green,
                warning: Color::LightYellow,
                info: Color::Cyan,
                racers: [Color::Green, Color::Magenta, Color::Yellow, Color::Blue],
                year: [Color::Cyan, Color::Blue, Color::Magenta, Color::Red],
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
            roles: self
                .roles
                .zip(&target.roles, |from, to| mix(from, to, amount)),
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
        let bg = self.background();
        let blank = Self {
            colors: [bg; COLOR_COUNT],
            roles: self.roles.zip(&self.roles, |_, _| bg),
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
    /// Shortcut keys stand out from their labels without using the accent.
    pub fn shortcut(&self) -> Color {
        self.roles.shortcut
    }
    /// Lines and borders
    pub fn faint(&self) -> Color {
        self.roles.faint
    }
    /// The background of things that lie on top of the background
    pub fn surface(&self) -> Color {
        self.roles.surface
    }

    /// Both the box and its highlight change the background behind the text.
    /// Keep the same shades wherever they are still readable on that row.
    pub(crate) fn menu_colors(&self, selected: bool) -> MenuColors {
        let bg = if selected {
            mix(self.surface(), self.main(), 0.16)
        } else {
            self.surface()
        };
        let fg = self.fg();
        let lift = |color| mix_to_contrast(color, fg, bg, Roles::MIN_CONTRAST);
        MenuColors {
            bg,
            fg,
            main: lift(self.main()),
            sub: lift(self.sub()),
            error: lift(self.error()),
        }
    }

    /// Letters that do not belong to the text at all
    pub fn extra(&self) -> Color {
        self.roles.extra
    }

    /// The text itself, and everything else that is there to be read
    pub fn fg(&self) -> Color {
        self.roles.text
    }
    pub fn error(&self) -> Color {
        self.roles.error
    }
    pub fn success(&self) -> Color {
        self.roles.success
    }
    pub fn warning(&self) -> Color {
        self.roles.warning
    }
    pub fn info(&self) -> Color {
        self.roles.info
    }

    pub(crate) fn racers(&self) -> [Color; MAX_RACERS] {
        self.roles.racers
    }

    /// The colors of pictures. In contrast to those of the palette they can always be seen
    pub fn art_color(&self, shade: Shade, position: f64) -> Color {
        let [cyan, blue, magenta, red] = self.roles.year;
        let color = |color| match color {
            ArtColor::Main => self.main(),
            ArtColor::Text => self.fg(),
            ArtColor::Dim => self.sub(),
            ArtColor::Red => red,
            ArtColor::Orange => mix(red, self.warning(), 0.5),
            ArtColor::Yellow => self.warning(),
            ArtColor::Green => self.success(),
            ArtColor::Cyan => cyan,
            ArtColor::Blue => blue,
            ArtColor::Magenta => magenta,
        };
        let (from, to, share) = shade.at(position);
        mix(color(from), color(to), share)
    }

    /// The color of a time in a year, where 0 is long ago and 1 is now
    pub fn year(&self, share: f64) -> Color {
        let colors = &self.roles.year;
        let place = share.clamp(0.0, 1.0) * (colors.len() - 1) as f64;
        let idx = (place as usize).min(colors.len() - 2);
        mix(colors[idx], colors[idx + 1], place - idx as f64)
    }

    /// What to draw on
    pub fn bg(&self) -> Color {
        if self.is_see_through {
            Color::Reset
        } else {
            self.background()
        }
    }
    /// The background of the scheme, even if the terminal shows something else. For mixing colors
    pub fn background(&self) -> Color {
        self.colors[0]
    }
    /// One of the 16 colors of the terminal, just as it is in the scheme. It may not be readable
    pub fn palette(&self, idx: usize) -> Color {
        self.colors[PALETTE_START + idx]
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
        theme_names().map(str::to_owned).collect()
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

    pub fn random_theme_name(&self) -> Option<String> {
        self.available_themes().into_iter().choose(&mut rng())
    }

    pub fn use_random_theme(&self) -> Result<(), AppError> {
        let name = self.random_theme_name().ok_or(AppError::ThemesNotFound)?;
        self.set_as_current_theme(&name)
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

pub(crate) fn theme_names() -> impl Iterator<Item = &'static str> {
    desktop::has_theme()
        .then_some(desktop::THEME_NAME)
        .into_iter()
        .chain(crate::assets::theme_names())
}

pub fn reload_desktop_theme() {
    theme_manager().reload_desktop_theme()
}

pub fn random_theme_name() -> Option<String> {
    theme_manager().random_theme_name()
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

    const COLORSCHEME: &str = r#"
background = #000000
foreground = #ffffff
cursor-color = #00ffff
cursor-text = #000000
palette = 0=#000000
palette = 1=#ff0000
palette = 2=#00ff00
palette = 3=#ffff00
palette = 4=#0000ff
palette = 5=#ff00ff
palette = 6=#00ffff
palette = 7=#ffffff
palette = 8=#808080
palette = 9=#ff8080
palette = 10=#80ff80
palette = 11=#ffff80
palette = 12=#8080ff
palette = 13=#ff80ff
palette = 14=#80ffff
palette = 15=#ffffff
"#;

    fn themes() -> impl Iterator<Item = ThemeHandle> {
        let names = crate::assets::list_themes().into_iter();
        names.map(|name| ThemeManager::new().get_theme(&name).unwrap())
    }

    #[test]
    fn test_parse_colorscheme() {
        let theme = Theme::from_colorscheme("test1", COLORSCHEME).unwrap();
        assert_eq!(theme.id.as_ref(), "test1");
        assert_eq!(theme.background(), Color::Rgb(0, 0, 0));
        assert_eq!(theme.fg(), Color::Rgb(255, 255, 255));
        assert_eq!(theme.main(), Color::Rgb(0, 255, 255));
        assert_eq!(theme.palette(8), Color::Rgb(0x80, 0x80, 0x80));
        assert_eq!(theme.palette(15), Color::Rgb(255, 255, 255));
    }

    #[test]
    fn test_parse_incomplete_colorscheme() {
        let content = "background = #000000\nforeground = #ffffff";
        assert!(Theme::from_colorscheme("test", content).is_err());
        let (content, _) = COLORSCHEME.split_once("palette = 15").unwrap();
        assert!(Theme::from_colorscheme("test", content).is_err());
    }

    #[test]
    fn test_every_theme_is_readable() {
        for theme in themes() {
            let name = theme.id();
            let bg = theme.background();
            for (role, color, wanted) in [
                ("text", theme.fg(), 6.0),
                ("main", theme.main(), 3.0),
                ("sub", theme.sub(), 3.0),
                ("shortcut", theme.shortcut(), 4.5),
                ("error", theme.error(), 3.0),
                ("extra", theme.extra(), 1.7),
                ("success", theme.success(), 3.0),
                ("warning", theme.warning(), 3.0),
                ("info", theme.info(), 3.0),
                ("faint", theme.faint(), 1.5),
                ("surface", theme.surface(), 1.1),
            ] {
                // no color can do better than black and white, and mixing rounds a little
                let limit = [Color::Rgb(0, 0, 0), Color::Rgb(255, 255, 255)]
                    .map(|color| contrast(color, bg))
                    .into_iter()
                    .fold(0.0, f64::max);
                let contrast = contrast(color, bg);
                assert!(
                    contrast >= f64::min(wanted, limit) - 0.05,
                    "{name}: {role} has a contrast of {contrast:.1}"
                );
            }
        }
    }

    #[test]
    fn labels_stay_readable_on_both_menu_backgrounds() {
        for theme in themes() {
            for selected in [false, true] {
                let row = theme.menu_colors(selected);
                for color in [
                    row.fg,
                    row.main,
                    row.sub,
                    row.error,
                    mix(row.sub, row.fg, 0.5),
                ] {
                    let ratio = contrast(color, row.bg);
                    assert!(
                        ratio >= Roles::MIN_CONTRAST,
                        "{}: {color} on {} has contrast {ratio}",
                        theme.id(),
                        row.bg
                    );
                }
            }
        }
    }

    /// The whole point of a typing test
    #[test]
    fn test_typed_letters_stand_out_in_every_theme() {
        for theme in themes() {
            let name = theme.id();
            let typed = contrast(theme.fg(), theme.sub());
            assert!(
                typed >= 1.8,
                "{name}: typed is only {typed:.1} times pending"
            );
            for (role, color) in [("typed", theme.fg()), ("pending", theme.sub())] {
                let distance = difference(theme.error(), color);
                assert!(
                    distance >= Roles::MIN_DIFFERENCE,
                    "{name}: a mistake looks like {role} letters"
                );
            }
        }
    }

    #[test]
    fn test_a_year_goes_through_all_colors() {
        let theme = Theme::from_colorscheme("test", COLORSCHEME).unwrap();
        assert_eq!(theme.year(-1.0), theme.year(0.0));
        assert_eq!(theme.year(0.0), Color::Rgb(0, 255, 255));
        assert_eq!(theme.year(2.0 / 3.0), Color::Rgb(255, 0, 255));
        assert_eq!(theme.year(1.0), theme.year(9.0));
    }

    #[test]
    fn test_themes_keep_their_character() {
        let main = |name| ThemeManager::new().get_theme(name).unwrap().main();
        assert_eq!(main("tokyonight"), Color::Rgb(0x7d, 0xcf, 0xff));
        assert_eq!(main("Termitype Dark"), Color::Rgb(0xff, 0x5d, 0x00));
        let is_gray = |theme: &ThemeHandle| theme.main() == theme.fg();
        let grays = themes().filter(is_gray).count();
        assert!(grays <= 20, "{grays} themes have no color to look at");
    }

    #[test]
    fn test_blend() {
        let manager = ThemeManager::new();
        let from = manager.get_theme("tokyonight").unwrap();
        let to = manager.get_theme("Catppuccin Latte").unwrap();
        for (amount, theme) in [(0.0, &from), (1.0, &to)] {
            let blended = from.blend(&to, amount);
            assert_eq!(blended.colors, theme.colors);
            assert_eq!(blended.main(), theme.main());
            assert_eq!(blended.fg(), theme.fg());
        }
        assert_eq!(from.faded(1.0).main(), from.bg());
        assert_eq!(from.faded(1.0).bg(), from.bg());
    }

    #[test]
    fn test_see_through_theme_leaves_the_background_alone() {
        let theme = Theme::from_colorscheme("test", COLORSCHEME)
            .unwrap()
            .see_through();
        assert_eq!(theme.bg(), Color::Reset);
        assert_eq!(theme.background(), Color::Rgb(0, 0, 0));
    }
}
