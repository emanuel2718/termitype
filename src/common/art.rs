//! The format of the ASCII arts: text with markers for the colors, just like in fastfetch.
//!
//! This file has no dependencies because it is compiled twice: as part of the crate, and into the
//! build script, so that a mistake in a bundled art fails the build.
//!
//! ```text
//! colors: green>yellow red
//! $1this goes from green to yellow
//! $2and this is red
//! ---
//! $1smaller
//! ```
//!
//! A color goes on until the next marker, also on the next line. `$$` is a dollar sign. Below a line
//! with `---` is the same picture once more, for when there is no space for the one above.

const SEPARATOR: &str = "---";

/// The colors come from the theme, so that a picture fits in with everything else
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArtColor {
    Main,
    Text,
    Dim,
    Red,
    Orange,
    Yellow,
    Green,
    Cyan,
    Blue,
    Magenta,
}

impl ArtColor {
    fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "main" => Self::Main,
            "text" | "white" => Self::Text,
            "dim" | "gray" | "black" => Self::Dim,
            "red" => Self::Red,
            "orange" => Self::Orange,
            "yellow" => Self::Yellow,
            "green" => Self::Green,
            "cyan" => Self::Cyan,
            "blue" => Self::Blue,
            "magenta" => Self::Magenta,
            _ => return None,
        })
    }
}

/// How many colors a fade can go through
const MAX_STOPS: usize = 6;

/// A color, or a few of them that go from the top to the bottom
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shade {
    stops: [ArtColor; MAX_STOPS],
    count: usize,
}

impl Shade {
    pub const fn new(color: ArtColor) -> Self {
        Self {
            stops: [color; MAX_STOPS],
            count: 1,
        }
    }

    fn from_names(names: &str) -> Result<Self, String> {
        let mut shade = Self::new(ArtColor::Main);
        shade.count = 0;
        for name in names.split('>') {
            let color =
                ArtColor::from_name(name).ok_or_else(|| format!("Unknown color: {name}"))?;
            // so that two with the same colors are equal
            let rest = shade.stops.get_mut(shade.count..).unwrap_or_default();
            if rest.is_empty() {
                return Err("Too many colors".to_string());
            }
            rest.fill(color);
            shade.count += 1;
        }
        Ok(shade)
    }

    /// Two colors, and how far it is from the first to the second one. The top is 0 and the bottom 1
    pub fn at(&self, position: f64) -> (ArtColor, ArtColor, f64) {
        let last = self.count - 1;
        let position = position.clamp(0.0, 1.0) * last as f64;
        let idx = (position as usize).min(last.saturating_sub(1));
        let next = (idx + 1).min(last);
        (self.stops[idx], self.stops[next], position - idx as f64)
    }

    fn is_colorful(&self) -> bool {
        let stops = &self.stops[..self.count];
        stops
            .iter()
            .any(|color| !matches!(color, ArtColor::Text | ArtColor::Dim))
    }
}

/// There are markers from `$1` to `$9`
const COLOR_COUNT: usize = 9;
type Shades = [Shade; COLOR_COUNT];

/// What they are for a picture that does not say it
const DEFAULT_COLORS: Shades = [
    Shade::new(ArtColor::Main),
    Shade::new(ArtColor::Text),
    Shade::new(ArtColor::Dim),
    Shade::new(ArtColor::Red),
    Shade::new(ArtColor::Yellow),
    Shade::new(ArtColor::Green),
    Shade::new(ArtColor::Cyan),
    Shade::new(ArtColor::Blue),
    Shade::new(ArtColor::Magenta),
];

/// All sizes of a picture, from the largest to the smallest
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Picture<'a> {
    colors: Shades,
    accent: Shade,
    text: &'a str,
}

impl<'a> Picture<'a> {
    pub fn parse(text: &'a str) -> Result<Self, String> {
        let (names, text) = split_colors(text);
        let mut colors = DEFAULT_COLORS;
        let mut accent = None;
        let names = names.unwrap_or_default().split([' ', ',']);
        for (idx, name) in names.filter(|name| !name.is_empty()).enumerate() {
            let shade = Shade::from_names(name)?;
            *colors.get_mut(idx).ok_or("Too many colors")? = shade;
            accent = accent.or(Some(shade).filter(Shade::is_colorful));
        }
        Ok(Self {
            colors,
            accent: accent.unwrap_or(DEFAULT_COLORS[0]),
            text,
        })
    }

    /// Without the colors that it asks for
    pub fn with_default_colors(text: &'a str) -> Self {
        Self {
            colors: DEFAULT_COLORS,
            accent: DEFAULT_COLORS[0],
            text: split_colors(text).1,
        }
    }

    /// The color for what belongs to the picture
    pub fn accent(&self) -> Shade {
        self.accent
    }

    pub fn sizes(&self) -> impl Iterator<Item = Art<'a>> + use<'a> {
        let colors = self.colors;
        let mut rest = Some(self.text);
        std::iter::from_fn(move || {
            let text = rest?;
            let mut start = 0;
            for line in text.split_inclusive('\n') {
                let end = start + line.len();
                if line.trim_end() == SEPARATOR {
                    rest = Some(&text[end..]);
                    return Some(&text[..start]);
                }
                start = end;
            }
            rest.take()
        })
        .map(move |body| Art { colors, body })
    }
}

/// One size of a picture
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Art<'a> {
    colors: Shades,
    body: &'a str,
}

impl<'a> Art<'a> {
    pub fn height(&self) -> usize {
        self.body.lines().count()
    }

    /// Calls the function with the number of the line, for each piece of it that has one color
    pub fn for_each_piece(&self, mut f: impl FnMut(usize, &'a str, Shade)) {
        let mut color = self.colors[0];
        for (row, mut line) in self.body.lines().enumerate() {
            let mut start = 0;
            while let Some(offset) = line[start..].find('$') {
                let at = start + offset;
                let marker = line.as_bytes().get(at + 1).copied();
                // the first dollar sign of two is a part of the text
                let text_end = if marker == Some(b'$') { at + 1 } else { at };
                let next = match marker {
                    Some(b'$') => color,
                    Some(digit @ b'1'..=b'9') => self.colors[usize::from(digit - b'1')],
                    _ => {
                        start = at + 1;
                        continue;
                    }
                };
                if text_end > 0 {
                    f(row, &line[..text_end], color);
                }
                color = next;
                line = &line[at + 2..];
                start = 0;
            }
            if !line.is_empty() {
                f(row, line, color);
            }
        }
    }
}

/// Splits the first line off if that is the one with the colors
pub fn split_colors(text: &str) -> (Option<&str>, &str) {
    let (first, rest) = text.split_once('\n').unwrap_or((text, ""));
    match first.strip_prefix("colors:") {
        Some(colors) => (Some(colors.trim()), rest),
        None => (None, text),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn one(color: ArtColor) -> Shade {
        Shade::new(color)
    }

    fn pieces(text: &str) -> Vec<(usize, &str, Shade)> {
        let mut pieces = Vec::new();
        let art = Picture::parse(text).unwrap().sizes().next().unwrap();
        art.for_each_piece(|row, text, color| pieces.push((row, text, color)));
        pieces
    }

    #[test]
    fn test_plain_text_has_the_main_color() {
        assert_eq!(
            pieces("a b\n\nc"),
            [
                (0, "a b", one(ArtColor::Main)),
                (2, "c", one(ArtColor::Main))
            ]
        );
    }

    #[test]
    fn test_colors_go_on_until_the_next_one() {
        assert_eq!(
            pieces("colors: red, blue\na$2b\nc$1d"),
            [
                (0, "a", one(ArtColor::Red)),
                (0, "b", one(ArtColor::Blue)),
                (1, "c", one(ArtColor::Blue)),
                (1, "d", one(ArtColor::Red)),
            ]
        );
    }

    #[test]
    fn test_dollar_signs() {
        let text = |art| -> String { pieces(art).iter().map(|(_, text, _)| *text).collect() };
        assert_eq!(text("a$$1b$$$$"), "a$1b$$");
        assert_eq!(text("$M$ $0 é$"), "$M$ $0 é$");
        assert_eq!(text("$1$2$3"), "");
    }

    #[test]
    fn test_mistakes_in_the_colors() {
        for colors in [
            "rde",
            "red red red red red red red red red red",
            "red>rde",
            "red>red>red>red>red>red>red",
            "red>",
        ] {
            let text = format!("colors: {colors}\na");
            assert!(Picture::parse(&text).is_err(), "{colors}");
        }
        let empty = Picture::parse("colors: red").unwrap();
        assert_eq!(empty.sizes().next().unwrap().height(), 0);
    }

    #[test]
    fn test_fades() {
        use ArtColor::{Blue, Cyan, Main, Red};
        let shade = Shade::from_names("cyan>blue>red").unwrap();
        assert_eq!(shade.at(0.0), (Cyan, Blue, 0.0));
        assert_eq!(shade.at(0.25), (Cyan, Blue, 0.5));
        assert_eq!(shade.at(0.5), (Blue, Red, 0.0));
        assert_eq!(shade.at(1.0), (Blue, Red, 1.0));
        assert_eq!(shade.at(7.0), (Blue, Red, 1.0));
        assert_eq!(one(Main).at(0.7), (Main, Main, 0.0));
    }

    #[test]
    fn test_accent_is_a_color() {
        let accent = |text| Picture::parse(text).unwrap().accent();
        assert_eq!(accent("colors: dim text yellow\na"), one(ArtColor::Yellow));
        assert_eq!(accent("colors: text\na"), one(ArtColor::Main));
        assert_eq!(accent("a"), one(ArtColor::Main));
    }

    #[test]
    fn test_sizes() {
        let heights = |text| -> Vec<usize> {
            let picture = Picture::parse(text).unwrap();
            picture.sizes().map(|art| art.height()).collect()
        };
        assert_eq!(
            heights("colors: red\na\nb\nc\n---\na\nb\n---\na\n"),
            [3, 2, 1]
        );
        assert_eq!(heights("a\n ---\n----\nb"), [4]);
        assert_eq!(heights("a"), [1]);
    }
}
