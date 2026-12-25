//! The connection between what the app wants to show and the bytes that go to the terminal.
//!
//! ratatui's `Terminal` clears, renders and compares the whole screen for each frame, restores
//! the default colors at the end of it, and writes in several steps. That is fine a few times per
//! second, but it is most of the time between a key press and its echo. [`Screen`] knows what is on
//! the terminal, where its cursor is and which colors are active, and that survives a frame. So
//! there are two ways to change it:
//!
//! - [`Screen::draw`] renders everything and sends the differences, like ratatui does.
//! - [`Screen::patch`] puts single characters where they belong. This is what typing uses. The echo
//!   of a correct letter is the letter: the colors are already right, and so is the cursor.
//!
//! Either way nothing is sent before [`Screen::flush`], which does so with a single write.

use ratatui::{
    buffer::{Buffer, Cell},
    layout::{Position, Rect},
    style::{Color, Modifier},
    widgets::{StatefulWidget, Widget},
};
use std::io::{self, Write};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

/// Updates larger than this ask the terminal to hold back painting until all of it arrived
const SYNC_THRESHOLD: usize = 256;
const BEGIN_SYNC: &[u8] = b"\x1b[?2026h";
const END_SYNC: &[u8] = b"\x1b[?2026l";

/// Modifiers that can be seen on a space
const VISIBLE_ON_BLANK: Modifier = Modifier::UNDERLINED
    .union(Modifier::REVERSED)
    .union(Modifier::CROSSED_OUT);

/// What widgets draw on. Has the same interface as `ratatui::Frame`.
pub struct Frame<'a> {
    buffer: &'a mut Buffer,
    cursor: Option<Position>,
}

impl Frame<'_> {
    pub const fn area(&self) -> Rect {
        self.buffer.area
    }

    pub fn render_widget<W: Widget>(&mut self, widget: W, area: Rect) {
        widget.render(area, self.buffer);
    }

    pub fn render_stateful_widget<W: StatefulWidget>(
        &mut self,
        widget: W,
        area: Rect,
        state: &mut W::State,
    ) {
        widget.render(area, self.buffer, state);
    }

    /// Shows the cursor at the position. It is hidden in frames that do not call this.
    pub fn set_cursor_position<P: Into<Position>>(&mut self, position: P) {
        self.cursor = Some(position.into());
    }

    pub const fn buffer_mut(&mut self) -> &mut Buffer {
        self.buffer
    }
}

/// How a character looks. The background always stays as it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ink {
    pub fg: Color,
    pub modifier: Modifier,
    pub underline: Color,
}

impl Ink {
    pub const fn new(fg: Color) -> Self {
        Self {
            fg,
            modifier: Modifier::empty(),
            underline: Color::Reset,
        }
    }

    pub const fn bold(self) -> Self {
        Self {
            modifier: self.modifier.union(Modifier::BOLD),
            ..self
        }
    }

    pub const fn underlined(self, color: Color) -> Self {
        Self {
            modifier: self.modifier.union(Modifier::UNDERLINED),
            underline: color,
            ..self
        }
    }
}

/// Takes characters one by one, without asking whether that is part of a full redraw or not
pub trait Canvas {
    fn put(&mut self, x: u16, y: u16, chr: char, ink: Ink);

    /// Changes the background of a character and nothing else
    fn tint(&mut self, x: u16, y: u16, color: Color);
}

impl Canvas for Frame<'_> {
    fn put(&mut self, x: u16, y: u16, chr: char, ink: Ink) {
        if let Some(cell) = self.buffer.cell_mut((x, y)) {
            apply(cell, chr, ink);
            cover_next(self.buffer, x, y, chr, ink);
        }
    }

    fn tint(&mut self, x: u16, y: u16, color: Color) {
        tint(self.buffer, x, y, color);
    }
}

/// See [`Screen::patch`]
pub struct Patch<'a> {
    screen: &'a mut Screen,
}

impl Canvas for Patch<'_> {
    fn put(&mut self, x: u16, y: u16, chr: char, ink: Ink) {
        let Some(cell) = self.screen.front.cell_mut((x, y)) else {
            return;
        };
        let is_same = cell.fg == ink.fg
            && cell.modifier == ink.modifier
            && cell.underline_color == ink.underline
            && is_symbol(cell, chr);
        if !is_same {
            let was_blank = is_blank(cell);
            apply(cell, chr, ink);
            self.screen.encoder.write_change(x, y, cell, was_blank);
            cover_next(&mut self.screen.front, x, y, chr, ink);
        }
    }

    fn tint(&mut self, x: u16, y: u16, color: Color) {
        if tint(&mut self.screen.front, x, y, color) {
            let cell = &self.screen.front[(x, y)];
            self.screen.encoder.write_change(x, y, cell, false);
        }
    }
}

/// Returns true if there is something to change
fn tint(buffer: &mut Buffer, x: u16, y: u16, color: Color) -> bool {
    let Some(cell) = buffer.cell_mut((x, y)) else {
        return false;
    };
    if cell.bg == color {
        return false;
    }
    cell.bg = color;
    // the second half of a wide character comes with the first one
    if cell_width(cell) == 2
        && let Some(cell) = buffer.cell_mut((x + 1, y))
    {
        cell.bg = color;
    }
    true
}

/// A wide character takes up two cells, the second one of which has to be blank
fn cover_next(buffer: &mut Buffer, x: u16, y: u16, chr: char, ink: Ink) {
    if !chr.is_ascii()
        && chr.width() == Some(2)
        && let Some(cell) = buffer.cell_mut((x + 1, y))
    {
        apply(cell, ' ', ink);
    }
}

fn is_symbol(cell: &Cell, chr: char) -> bool {
    let mut utf8 = [0; 4];
    cell.symbol() == chr.encode_utf8(&mut utf8)
}

fn is_blank(cell: &Cell) -> bool {
    cell.symbol() == " " && !cell.modifier.intersects(VISIBLE_ON_BLANK)
}

fn apply(cell: &mut Cell, chr: char, ink: Ink) {
    cell.set_char(chr);
    cell.fg = ink.fg;
    cell.modifier = ink.modifier;
    cell.underline_color = ink.underline;
}

pub struct Screen {
    /// What the terminal shows
    front: Buffer,
    /// Where the next full frame is drawn. All cells are reset between frames
    back: Buffer,
    encoder: Encoder,
    cursor: Option<Position>,
    /// None if they are whatever the terminal uses
    cursor_color: Option<Color>,
    background: Option<Color>,
}

impl Screen {
    pub fn new(width: u16, height: u16) -> Self {
        let area = Rect::new(0, 0, width, height);
        let mut screen = Self {
            front: Buffer::empty(area),
            back: Buffer::empty(area),
            encoder: Encoder::new(),
            cursor: None,
            cursor_color: None,
            background: None,
        };
        screen.clear();
        screen
    }

    pub const fn area(&self) -> Rect {
        self.front.area
    }

    /// What the terminal shows after everything is flushed
    pub const fn buffer(&self) -> &Buffer {
        &self.front
    }

    pub const fn cursor(&self) -> Option<Position> {
        self.cursor
    }

    /// Adapts to a new size of the terminal. It is blank after this.
    pub fn resize(&mut self, width: u16, height: u16) {
        let area = Rect::new(0, 0, width, height);
        self.front.resize(area);
        self.back.resize(area);
        self.clear();
    }

    fn clear(&mut self) {
        self.front.reset();
        self.encoder.clear(self.front.area.width);
        self.cursor = None;
    }

    /// Draws a complete frame
    pub fn draw(&mut self, render: impl FnOnce(&mut Frame)) {
        let mut frame = Frame {
            buffer: &mut self.back,
            cursor: None,
        };
        render(&mut frame);
        let cursor = frame.cursor;
        self.send_differences();
        std::mem::swap(&mut self.front, &mut self.back);
        self.back.reset();
        self.place_cursor(cursor);
    }

    /// Changes parts of what is on the screen and puts the cursor to the position that is returned
    pub fn patch(&mut self, render: impl FnOnce(&mut Patch) -> Option<Position>) {
        let cursor = render(&mut Patch { screen: self });
        self.place_cursor(cursor);
    }

    /// Changes the colors of the cursor and of the space between the text and the edge of the
    /// window, which no cell can reach. Colors other than RGB stand for those of the terminal.
    /// Terminals that can not do this ignore it.
    pub fn set_terminal_colors(&mut self, cursor: Color, background: Color) {
        if !self.encoder.has_colors {
            return;
        }
        for (shown, color, code) in [
            (&mut self.cursor_color, cursor, 12),
            (&mut self.background, background, 11),
        ] {
            let color = Some(color).filter(|color| matches!(color, Color::Rgb(..)));
            if *shown == color {
                continue;
            }
            *shown = color;
            match color {
                Some(Color::Rgb(r, g, b)) => self
                    .encoder
                    .push(format_args!("\x1b]{code};#{r:02x}{g:02x}{b:02x}\x1b\\")),
                _ => self.encoder.push(format_args!("\x1b]1{code}\x1b\\")),
            }
        }
    }

    fn send_differences(&mut self) {
        let width = self.front.area.width;
        let cells = self.back.content.iter().zip(&self.front.content);
        // The number of cells that are hidden behind a wide character, and of those that need to be
        // sent in any case because a wide character was there before.
        let (mut covered, mut damaged) = (0_usize, 0_usize);
        let (mut x, mut y) = (0, 0);
        for (next, shown) in cells {
            if covered > 0 {
                covered -= 1;
            } else {
                if next != shown || damaged > 0 {
                    let was_blank = damaged == 0 && next.bg == shown.bg && is_blank(shown);
                    self.encoder.write_change(x, y, next, was_blank);
                }
                covered = cell_width(next).saturating_sub(1);
            }
            damaged = damaged
                .max(cell_width(next))
                .max(cell_width(shown))
                .saturating_sub(1);

            x += 1;
            if x == width {
                (x, y) = (0, y + 1);
                (covered, damaged) = (0, 0);
            }
        }
    }

    fn place_cursor(&mut self, cursor: Option<Position>) {
        match cursor {
            Some(position) => {
                self.encoder.move_to(position.x, position.y);
                if self.cursor.is_none() {
                    self.encoder.out.extend_from_slice(b"\x1b[?25h");
                }
            }
            None if self.cursor.is_some() => self.encoder.out.extend_from_slice(b"\x1b[?25l"),
            None => {}
        }
        self.cursor = cursor;
    }

    /// Sends everything that changed since the last call. Does not write at all if nothing did.
    pub fn flush(&mut self, terminal: &mut impl Write) -> io::Result<()> {
        let out = &mut self.encoder.out;
        if out.is_empty() {
            return Ok(());
        }
        if out.len() > SYNC_THRESHOLD {
            out.splice(..0, BEGIN_SYNC.iter().copied());
            out.extend_from_slice(END_SYNC);
        }
        terminal.write_all(out)?;
        out.clear();
        terminal.flush()
    }
}

fn cell_width(cell: &Cell) -> usize {
    match cell.symbol() {
        symbol if symbol.len() == 1 => 1,
        symbol => symbol.width(),
    }
}

/// Produces escape sequences, and leaves out those that would not change anything
struct Encoder {
    out: Vec<u8>,
    /// Where the next character goes. None if that depends on the terminal
    at: Option<(u16, u16)>,
    pen: Pen,
    has_colors: bool,
    width: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Pen {
    fg: Color,
    bg: Color,
    underline: Color,
    modifier: Modifier,
}

impl Pen {
    const DEFAULT: Self = Self {
        fg: Color::Reset,
        bg: Color::Reset,
        underline: Color::Reset,
        modifier: Modifier::empty(),
    };
}

const UNDERLINE_COLOR: u8 = 58;

impl Encoder {
    fn new() -> Self {
        Self {
            out: Vec::with_capacity(16 * 1024),
            at: None,
            pen: Pen::DEFAULT,
            // https://no-color.org
            has_colors: std::env::var_os("NO_COLOR").is_none_or(|value| value.is_empty()),
            width: 0,
        }
    }

    fn clear(&mut self, width: u16) {
        self.width = width;
        self.out.clear();
        self.out.extend_from_slice(b"\x1b[0m\x1b[?25l\x1b[2J");
        self.at = None;
        self.pen = Pen::DEFAULT;
    }

    /// Writes a cell. `was_blank` is for cells that had no content and the same background before
    fn write_change(&mut self, x: u16, y: u16, cell: &Cell, was_blank: bool) {
        let is_blank = is_blank(cell);
        // The color of nothing can not be seen. But if this is where the cursor is, then writing
        // the space is the shortest way to get it to the next cell.
        if is_blank && was_blank && self.at != Some((x, y)) {
            return;
        }
        self.move_to(x, y);
        let is_pen_fine =
            is_blank && self.pen.bg == cell.bg && !self.pen.modifier.intersects(VISIBLE_ON_BLANK);
        if !is_pen_fine {
            self.set_pen(Pen {
                fg: cell.fg,
                bg: cell.bg,
                underline: cell.underline_color,
                modifier: cell.modifier,
            });
        }
        let symbol = cell.symbol();
        self.out.extend_from_slice(symbol.as_bytes());
        // Terminals disagree about the width of some characters, and about where the cursor is
        // after the last column.
        let is_predictable = symbol.len() == 1 && x + 1 < self.width;
        self.at = is_predictable.then_some((x + 1, y));
    }

    fn move_to(&mut self, x: u16, y: u16) {
        if self.at != Some((x, y)) {
            self.push(format_args!("\x1b[{};{}H", y + 1, x + 1));
            self.at = Some((x, y));
        }
    }

    fn push(&mut self, sequence: std::fmt::Arguments) {
        // writing to a Vec can not fail
        let _ = self.out.write_fmt(sequence);
    }

    fn set_pen(&mut self, pen: Pen) {
        if pen == self.pen {
            return;
        }
        let start = self.out.len();
        self.out.extend_from_slice(b"\x1b[");

        let removed = self.pen.modifier - pen.modifier;
        let mut added = pen.modifier - self.pen.modifier;
        if removed.intersects(Modifier::BOLD | Modifier::DIM) {
            // there is only one code to turn off both of them
            self.out.extend_from_slice(b"22;");
            added |= pen.modifier & (Modifier::BOLD | Modifier::DIM);
        }
        for (modifier, on, off) in MODIFIER_CODES {
            if removed.contains(modifier) && !off.is_empty() {
                self.push(format_args!("{off};"));
            }
            if added.contains(modifier) {
                self.push(format_args!("{on};"));
            }
        }
        if self.has_colors {
            if pen.fg != self.pen.fg {
                self.push_color(pen.fg, 38);
            }
            if pen.bg != self.pen.bg {
                self.push_color(pen.bg, 48);
            }
            if pen.underline != self.pen.underline {
                self.push_color(pen.underline, UNDERLINE_COLOR);
            }
        }

        if self.out.last() == Some(&b';') {
            self.out.pop();
            self.out.push(b'm');
        } else {
            // only colors changed, and we do not use any
            self.out.truncate(start);
        }
        self.pen = pen;
    }

    fn push_color(&mut self, color: Color, kind: u8) {
        let index = match color {
            Color::Reset => return self.push(format_args!("{};", kind + 1)),
            // Not every terminal knows this one. With colons it is a single unknown parameter to
            // them. With semicolons they would take the rest of it for dim or blinking text.
            Color::Rgb(r, g, b) if kind == UNDERLINE_COLOR => {
                return self.push(format_args!("{kind}:2::{r}:{g}:{b};"));
            }
            Color::Rgb(r, g, b) => return self.push(format_args!("{kind};2;{r};{g};{b};")),
            Color::Indexed(index) => index,
            Color::Black => 0,
            Color::Red => 1,
            Color::Green => 2,
            Color::Yellow => 3,
            Color::Blue => 4,
            Color::Magenta => 5,
            Color::Cyan => 6,
            Color::Gray => 7,
            Color::DarkGray => 8,
            Color::LightRed => 9,
            Color::LightGreen => 10,
            Color::LightYellow => 11,
            Color::LightBlue => 12,
            Color::LightMagenta => 13,
            Color::LightCyan => 14,
            Color::White => 15,
        };
        let separator = if kind == UNDERLINE_COLOR { ':' } else { ';' };
        self.push(format_args!("{kind}{separator}5{separator}{index};"));
    }
}

/// Modifier, code to turn it on, code to turn it off
const MODIFIER_CODES: [(Modifier, &str, &str); 9] = [
    (Modifier::BOLD, "1", ""),
    (Modifier::DIM, "2", ""),
    (Modifier::ITALIC, "3", "23"),
    (Modifier::UNDERLINED, "4", "24"),
    (Modifier::SLOW_BLINK, "5", "25"),
    (Modifier::RAPID_BLINK, "6", "25"),
    (Modifier::REVERSED, "7", "27"),
    (Modifier::HIDDEN, "8", "28"),
    (Modifier::CROSSED_OUT, "9", "29"),
];
