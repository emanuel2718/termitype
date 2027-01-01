//! The connection between what the app wants to show and the bytes that go to the terminal.
//!
//! ratatui's `Terminal` clears, renders and compares the whole screen for each frame, restores
//! the default colors at the end of it, and writes in several steps. That is fine a few times per
//! second, but it is most of the time between a key press and its echo. [`Screen`] knows what is on
//! the terminal, where its cursor is and which colors are active, and that survives a frame. So
//! there are three ways to change it:
//!
//! - [`Screen::draw`] renders everything and sends the differences, like ratatui does.
//! - The renderer can update just the rows with controls that fade while typing.
//! - [`Screen::patch`] puts single characters where they belong. This is what typing uses. The echo
//!   of a correct letter is the letter: the colors are already right, and so is the cursor.
//!
//! And there is a way to change it before there is a reason to: [`Screen::prepare_echo`] works out
//! what to send if the next key is the right one, so that it can be sent as soon as it is pressed.
//!
//! Nothing is sent before [`Screen::flush`], which does so with a single write.

use super::{
    caret::{Caret, Placement},
    colors,
};
use crate::{common::color::difference, variants::CursorVariant};
use ratatui::{
    buffer::{Buffer, Cell},
    layout::{Position, Rect},
    style::{Color, Modifier},
    widgets::{StatefulWidget, Widget},
};
use std::{
    io::{self, Write},
    time::{Duration, Instant},
};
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
    pub(crate) has_colors: bool,
    area: Rect,
    buffer: &'a mut Buffer,
    popup: Option<&'a mut Buffer>,
    cursor: Option<Position>,
}

impl Frame<'_> {
    pub const fn area(&self) -> Rect {
        self.area
    }

    /// An opaque message wholly below the stage needs only its own rectangle.
    pub(super) fn draw_popup(&mut self, area: Rect, render: impl FnOnce(&mut Frame)) {
        let Some(popup) = self.popup.take() else {
            return render(self);
        };
        debug_assert!(area.top() >= self.buffer.area.bottom());
        popup.resize(area);
        render(&mut Frame {
            area: self.area,
            has_colors: self.has_colors,
            buffer: popup,
            popup: None,
            cursor: None,
        });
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
    area: Rect,
    /// The live terminal can store just the area the UI needs.
    /// Public screen snapshots always keep the entire window.
    compact: bool,
    /// All the blank cells outside the stored regions of the current frame.
    margin: Cell,
    /// What the terminal shows
    front: Buffer,
    /// A replay notice at the bottom right should not enlarge both stage buffers.
    popup: Buffer,
    next_popup: Buffer,
    /// Where the next full frame is drawn. All cells are reset between frames
    back: Buffer,
    encoder: Encoder,
    cursor: Option<Position>,
    /// Whether the terminal shows its own cursor
    is_cursor_shown: bool,
    /// The one that we draw, if the terminal can do that
    caret: Option<Caret>,
    /// Whether it can take the place of the cursor
    is_caret_fine: bool,
    /// None if they were never changed, and `Some(None)` if they are whatever the terminal uses
    cursor_color: Option<Option<Color>>,
    background: Option<Option<Color>>,
    echo: Echo,
}

/// The answer to a key that nobody pressed yet
#[derive(Default)]
struct Echo {
    /// None if there is no key that we have an answer to
    letter: Option<(char, Ink)>,
    /// What to send
    bytes: Vec<u8>,
}

impl Screen {
    pub fn new(width: u16, height: u16) -> Self {
        Self::with_colors(width, height, Self::colors_enabled())
    }

    fn colors_enabled() -> bool {
        // https://no-color.org
        std::env::var_os("NO_COLOR").is_none_or(|value| value.is_empty())
    }

    pub(crate) fn for_terminal(width: u16, height: u16) -> Self {
        Self::create(width, height, Self::colors_enabled(), true)
    }

    /// Use the capabilities of a specific terminal, independent of the process environment.
    pub fn with_colors(width: u16, height: u16, has_colors: bool) -> Self {
        Self::create(width, height, has_colors, false)
    }

    fn create(width: u16, height: u16, has_colors: bool, compact: bool) -> Self {
        let area = Rect::new(0, 0, width, height);
        // Wait until the first draw to find out how much of the window needs cells.
        let stored = if compact { Rect::ZERO } else { area };
        let mut screen = Self {
            area,
            compact,
            margin: Cell::EMPTY,
            front: Buffer::empty(stored),
            popup: Buffer::empty(Rect::ZERO),
            next_popup: Buffer::empty(Rect::ZERO),
            back: Buffer::empty(stored),
            encoder: Encoder::new(has_colors),
            cursor: None,
            is_cursor_shown: false,
            caret: None,
            is_caret_fine: false,
            cursor_color: None,
            background: None,
            echo: Echo::default(),
        };
        screen.clear();
        screen
    }

    /// Terminal.app takes block characters from the font, see `without_gap`. And if its window is
    /// translucent then colors that we set are not, so its background shows wherever it has the
    /// right color anyway. Otherwise there would be an edge around everything.
    pub const fn adapt_to_terminal_app(&mut self) {
        self.encoder.is_terminal_app = true;
    }

    pub const fn area(&self) -> Rect {
        self.area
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
        self.area = Rect::new(0, 0, width, height);
        let area = if self.compact { Rect::ZERO } else { self.area };
        self.front.resize(area);
        self.back.resize(area);
        self.clear();
    }

    fn clear(&mut self) {
        self.front.reset();
        self.popup.resize(Rect::ZERO);
        self.margin = Cell::EMPTY;
        self.encoder.clear(self.area.width);
        self.echo.letter = None;
        self.cursor = None;
        self.is_cursor_shown = false;
        if let Some(caret) = &mut self.caret {
            caret.forget();
        }
    }

    /// Replaces the cursor with a caret that glides. Takes the size of a cell in pixels
    pub fn use_caret(&mut self, cell: (u16, u16)) {
        self.caret = (cell.0 > 0 && cell.1 > 0).then(|| Caret::new(cell));
    }

    pub const fn has_caret(&self) -> bool {
        self.caret.is_some()
    }

    /// How the caret looks. The cursor of the terminal takes over if there is none, or if we can not
    /// draw it like that
    pub fn set_caret_look(&mut self, variant: Option<CursorVariant>, color: Color) {
        let has_colors = self.encoder.has_colors;
        self.is_caret_fine = self
            .caret
            .as_mut()
            .is_some_and(|caret| caret.set_look(variant, color) && has_colors);
        self.show_cursor();
    }

    /// Moves the caret a bit closer to where the cursor is. Letters should be on their way already
    pub fn move_caret(&mut self, now: Instant) {
        let target = self.cursor.filter(|_| self.is_caret_fine);
        if let Some(caret) = &mut self.caret
            && let Some(placement) = caret.follow(target, now)
        {
            if let Placement::At { cell, .. } = placement {
                self.encoder.move_to(cell.x, cell.y);
            }
            caret.write(placement, &mut self.encoder.out);
        }
    }

    /// None if the caret is where it should be
    pub fn time_to_next_move(&self, now: Instant) -> Option<Duration> {
        self.caret.as_ref()?.time_to_next_move(now)
    }

    /// Draws a complete frame
    pub fn draw(&mut self, render: impl FnOnce(&mut Frame)) {
        self.draw_in(self.area, Color::Reset, render);
    }

    /// Keep coordinates relative to the whole window. A single blank cell describes
    /// everything outside `region` on the live terminal.
    pub(super) fn draw_in(
        &mut self,
        region: Rect,
        background: Color,
        render: impl FnOnce(&mut Frame),
    ) {
        let region = if self.compact { region } else { self.area };
        if region != self.back.area {
            self.back.resize(region);
        }
        // The back buffer is reset after each draw.
        if background != Color::Reset {
            for cell in &mut self.back.content {
                cell.bg = background;
            }
        }
        let mut frame = Frame {
            area: self.area,
            has_colors: self.encoder.has_colors,
            buffer: &mut self.back,
            popup: (region != self.area).then_some(&mut self.next_popup),
            cursor: None,
        };
        render(&mut frame);
        let cursor = frame.cursor;
        let mut margin = Cell::EMPTY;
        margin.bg = background;
        self.send_differences(&margin);
        self.margin = margin;
        std::mem::swap(&mut self.front, &mut self.back);
        self.back.reset();
        std::mem::swap(&mut self.popup, &mut self.next_popup);
        self.next_popup.resize(Rect::ZERO);
        self.place_cursor(cursor);
    }

    /// Changes parts of what is on the screen and puts the cursor to the position that is returned
    pub fn patch(&mut self, render: impl FnOnce(&mut Patch) -> Option<Position>) {
        let cursor = render(&mut Patch { screen: self });
        self.place_cursor(cursor);
    }

    /// Prepares for the letter appearing at the cursor, which goes on to the next column then.
    ///
    /// This is only good for the state that the screen has now. Nothing must be pending.
    pub fn prepare_echo(&mut self, letter: char, ink: Ink) {
        self.echo.letter = None;
        let Some(Position { x, y }) = self.cursor else {
            return;
        };
        let Some(cell) = self.front.cell((x, y)) else {
            return;
        };
        if !self.encoder.out.is_empty() || x + 1 >= self.area.width {
            return;
        }
        let (pen, at) = (self.encoder.pen, self.encoder.at);
        let was_blank = is_blank(cell);
        let mut cell = cell.clone();
        apply(&mut cell, letter, ink);
        self.encoder.write_change(x, y, &cell, was_blank);
        self.encoder.move_to(x + 1, y);

        self.echo.letter = Some((letter, ink));
        self.echo.bytes.clear();
        self.echo.bytes.append(&mut self.encoder.out);
        (self.encoder.pen, self.encoder.at) = (pen, at);
    }

    /// Sends the letter if it is what was typed, and if we are prepared for it.
    ///
    /// The app does not know about the key yet. When it does it will find that there is nothing
    /// left to do, or fix what turned out to be different.
    pub fn echo(&mut self, typed: &[u8], terminal: &mut impl Write) -> io::Result<bool> {
        let Some((letter, ink)) = self.echo.letter.take() else {
            return Ok(false);
        };
        if letter.encode_utf8(&mut [0; 4]).as_bytes() != typed {
            return Ok(false);
        }
        terminal.write_all(&self.echo.bytes)?;

        let Some(Position { x, y }) = self.cursor else {
            return Ok(false);
        };
        self.patch(|patch| {
            patch.put(x, y, letter, ink);
            Some(Position::new(x + 1, y))
        });
        // that is what we just sent
        debug_assert_eq!(self.encoder.out, self.echo.bytes);
        self.encoder.out.clear();
        Ok(true)
    }

    /// Changes the colors of the cursor and of the space between the text and the edge of the
    /// window, which no cell can reach. Colors other than RGB stand for those of the terminal.
    /// Terminals that can not do this ignore it. Has to be followed by a complete frame.
    pub fn set_terminal_colors(&mut self, cursor: Color, background: Color) {
        if !self.encoder.has_colors {
            return;
        }
        let window = Some(background).filter(|color| matches!(color, Color::Rgb(..)));
        if self.encoder.is_terminal_app && self.encoder.window != window {
            self.encoder.window = window;
            self.margin.set_symbol("");
            // some cells change with the window now and others do not, so all of them are sent again
            for cell in self.front.content.iter_mut().chain(&mut self.popup.content) {
                cell.set_symbol("");
            }
        }
        for (shown, color, code) in [
            (&mut self.cursor_color, cursor, colors::CURSOR),
            (&mut self.background, background, colors::BACKGROUND),
        ] {
            let color = Some(color).filter(|color| matches!(color, Color::Rgb(..)));
            if shown.unwrap_or_default() == color {
                continue;
            }
            if shown.replace(color).is_none() {
                self.encoder.push(format_args!("{}", colors::prepare(code)));
            }
            match color {
                Some(Color::Rgb(r, g, b)) => self
                    .encoder
                    .push(format_args!("\x1b]{code};#{r:02x}{g:02x}{b:02x}\x1b\\")),
                _ => self.encoder.push(format_args!("{}", colors::restore(code))),
            }
        }
    }

    fn send_differences(&mut self, margin: &Cell) {
        let (next, shown) = (&self.back, &self.front);
        if next.area == shown.area
            && self.next_popup.area == self.popup.area
            && (next.area == self.area || *margin == self.margin)
        {
            for (next, shown) in [(next, shown), (&self.next_popup, &self.popup)] {
                if next.area.is_empty() {
                    continue;
                }
                let area = next.area;
                let width = usize::from(area.width.max(1));
                let rows = next
                    .content
                    .chunks_exact(width)
                    .zip(shown.content.chunks_exact(width));
                for ((new, old), y) in rows.zip(area.y..) {
                    self.encoder.send_row(area.x, y, new.iter().zip(old));
                }
            }
        } else {
            // The first draw, a new background or a change in the bounds of the stage.
            for y in 0..self.area.height {
                let new = row_at(y, next, &self.next_popup, margin);
                let old = row_at(y, shown, &self.popup, &self.margin);
                self.encoder
                    .send_row(0, y, (0..self.area.width).map(|x| (new(x), old(x))));
            }
        }
    }

    /// Redraw whole rows on the typing screen without resetting the text or a moving race.
    /// The caller updates the cursor immediately afterwards through `patch`.
    pub(super) fn draw_rows(
        &mut self,
        rows: &[Rect],
        background: Color,
        render: impl FnOnce(&mut Frame),
    ) {
        let area = self.front.area;
        if self.back.area != area {
            self.back.resize(area);
        }
        let width = area.width as usize;
        let each_row = rows.iter().flat_map(|r| r.top()..r.bottom()).map(|y| {
            debug_assert!((area.top()..area.bottom()).contains(&y));
            let begin = (y - area.y) as usize * width;
            (y, begin..begin + width)
        });
        for (_, range) in each_row.clone() {
            for cell in &mut self.back.content[range] {
                cell.bg = background;
            }
        }
        render(&mut Frame {
            area: self.area,
            has_colors: self.encoder.has_colors,
            buffer: &mut self.back,
            popup: None,
            cursor: None,
        });
        for (y, range) in each_row {
            let old = &mut self.front.content[range.clone()];
            let new = &mut self.back.content[range];
            self.encoder.send_row(area.x, y, new.iter().zip(old.iter()));
            for (shown, next) in old.iter_mut().zip(new) {
                *shown = std::mem::take(next);
            }
        }
    }

    fn place_cursor(&mut self, cursor: Option<Position>) {
        if let Some(position) = cursor {
            self.encoder.move_to(position.x, position.y);
        }
        self.cursor = cursor;
        self.show_cursor();
    }

    /// Shows the cursor of the terminal if there should be one, unless we draw it
    fn show_cursor(&mut self) {
        let should_show = self.cursor.is_some() && !self.is_caret_fine;
        if should_show != self.is_cursor_shown {
            self.is_cursor_shown = should_show;
            let sequence = if should_show {
                b"\x1b[?25h"
            } else {
                b"\x1b[?25l"
            };
            self.encoder.out.extend_from_slice(sequence);
        }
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

/// The stage and a detached notification never share a row. Find the slice once
/// per row, even when we're comparing a small test to a full-width menu.
fn row_at<'a>(
    y: u16,
    stage: &'a Buffer,
    popup: &'a Buffer,
    margin: &'a Cell,
) -> impl Fn(u16) -> &'a Cell {
    let (left, cells) = [stage, popup]
        .into_iter()
        .find(|buf| (buf.area.top()..buf.area.bottom()).contains(&y))
        .map_or((0, &[][..]), |buf| {
            let width = usize::from(buf.area.width);
            let start = usize::from(y - buf.area.y) * width;
            (buf.area.x, &buf.content[start..start + width])
        });
    // Columns to the left wrap past the end and use the same margin as those to the right.
    move |x| {
        cells
            .get(usize::from(x.wrapping_sub(left)))
            .unwrap_or(margin)
    }
}

/// Whether all terminals agree that this takes up one column. Apart from ASCII that goes for what
/// is made to fill a cell: lines, blocks and braille dots
fn is_always_narrow(symbol: &str) -> bool {
    match symbol.as_bytes() {
        [_] => true,
        // U+2500 to U+259F, U+2800 to U+28FF
        [0xe2, 0x94..=0x96, last] => symbol.as_bytes()[1] < 0x96 || *last < 0xa0,
        [0xe2, 0xa0..=0xa3, _] => true,
        _ => false,
    }
}

fn cell_width(cell: &Cell) -> usize {
    match cell.symbol() {
        symbol if symbol.len() == 1 => 1,
        symbol => symbol.width(),
    }
}

/// Whether a color is so close to that of the window that it has to be the window. The box around
/// the settings almost disappears behind a menu, for example. But a translucent window with a dark
/// theme is a little brighter than its color, so such a box would be a dark one.
pub fn is_like_window(color: Color, window: Color) -> bool {
    const TOO_CLOSE: u32 = 8 * 8;
    matches!(color, Color::Rgb(..)) && difference(color, window) < TOO_CLOSE
}

/// Another way to draw the same block, for Terminal.app.
///
/// Most terminals draw blocks themselves, so that they fill their part of the cell. With those of a
/// font there can be a gap above them, and then a block is not connected to what is in the row
/// above. The background has no gaps. So this takes the background for the block. Round corners
/// become square ones.
fn without_gap(symbol: &str, pen: Pen) -> (&str, Pen) {
    let is_block = matches!(symbol, "█" | "▟" | "▙" | "▜" | "▛");
    if !is_block || pen.fg == Color::Reset {
        return (symbol, pen);
    }
    let (fg, bg) = (pen.bg, pen.fg);
    (" ", Pen { fg, bg, ..pen })
}

/// Produces escape sequences, and leaves out those that would not change anything
struct Encoder {
    out: Vec<u8>,
    /// Where the next character goes. None if that depends on the terminal
    at: Option<(u16, u16)>,
    pen: Pen,
    has_colors: bool,
    /// See [`Screen::adapt_to_terminal_app`]
    is_terminal_app: bool,
    /// The background of the window, if we use it instead of setting the same color
    window: Option<Color>,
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
    fn new(has_colors: bool) -> Self {
        Self {
            out: Vec::with_capacity(16 * 1024),
            at: None,
            pen: Pen::DEFAULT,
            has_colors,
            is_terminal_app: false,
            window: None,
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

    fn send_row<'a>(&mut self, x: u16, y: u16, cells: impl Iterator<Item = (&'a Cell, &'a Cell)>) {
        let (mut covered, mut damaged) = (0_usize, 0_usize);
        for ((next, shown), x) in cells.zip(x..) {
            let width = cell_width(next);
            if covered > 0 {
                covered -= 1;
            } else {
                if next != shown || damaged > 0 {
                    let was_blank = damaged == 0 && next.bg == shown.bg && is_blank(shown);
                    self.write_change(x, y, next, was_blank);
                }
                covered = width.saturating_sub(1);
            }
            damaged = damaged.max(width).max(cell_width(shown)).saturating_sub(1);
        }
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
        let mut symbol = cell.symbol();
        let is_pen_fine = is_blank
            && self.pen.bg == self.background(cell.bg)
            && !self.pen.modifier.intersects(VISIBLE_ON_BLANK);
        if !is_pen_fine {
            let mut pen = Pen {
                fg: cell.fg,
                bg: cell.bg,
                underline: cell.underline_color,
                modifier: cell.modifier,
            };
            if self.is_terminal_app && self.has_colors {
                (symbol, pen) = without_gap(symbol, pen);
            }
            pen.bg = self.background(pen.bg);
            self.set_pen(pen);
        }
        // Some terminals attach a skin tone to the preceding emoji and leave
        // both cells reserved for the modifier untouched. Erase them in place
        // so a scrolled line cannot show through. Others draw the tone there.
        if symbol.len() == 4 && matches!(symbol.chars().next(), Some('\u{1f3fb}'..='\u{1f3ff}')) {
            self.out.extend_from_slice(b"  ");
            self.at = None;
            self.move_to(x, y);
        }
        self.out.extend_from_slice(symbol.as_bytes());
        // Terminals disagree about the width of some characters, and about where the cursor is
        // after the last column.
        let is_predictable = is_always_narrow(symbol) && x + 1 < self.width;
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

    /// The one to ask for, to get this color
    fn background(&self, color: Color) -> Color {
        match self.window {
            Some(window) if is_like_window(color, window) => Color::Reset,
            _ => color,
        }
    }

    fn set_pen(&mut self, pen: Pen) {
        if pen == self.pen {
            return;
        }
        let start = self.out.len();
        self.out.extend_from_slice(b"\x1b[");

        // Terminal.app ignores the colons in the color of an underline. That makes it one number,
        // which can be so large that it is taken for a 0, and that resets everything. So it comes
        // first, and everything else is sent again.
        let is_underline_new = self.has_colors && pen.underline != self.pen.underline;
        let may_be_reset = is_underline_new && pen.underline != Color::Reset;
        if is_underline_new {
            self.push_color(pen.underline, UNDERLINE_COLOR);
        }

        let removed = self.pen.modifier - pen.modifier;
        let mut added = if may_be_reset {
            pen.modifier
        } else {
            pen.modifier - self.pen.modifier
        };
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
            if may_be_reset || pen.fg != self.pen.fg {
                self.push_color(pen.fg, 38);
            }
            if may_be_reset || pen.bg != self.pen.bg {
                self.push_color(pen.bg, 48);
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
            // most of them. With semicolons they would take the rest of it for dim or blinking text.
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tui::layout;

    #[test]
    fn live_buffers_grow_with_the_stage_and_keep_the_window_coordinates() {
        let mut screen = Screen::for_terminal(250, 80);
        let window = screen.area();
        let stage = layout::stage(window);
        assert!(screen.front.content.is_empty() && screen.back.content.is_empty());
        for _ in 0..2 {
            screen.draw_in(stage, Color::Black, |frame| {
                assert_eq!(frame.area(), window);
                frame.put(stage.x, stage.y, 'x', Ink::new(Color::White));
            });
        }
        assert_eq!(screen.front.area, stage);
        assert_eq!(screen.back.area, stage);
        assert_eq!(screen.front[(stage.x, stage.y)].symbol(), "x");
        screen.draw(|frame| assert_eq!(frame.buffer_mut().area, window));
        assert_eq!(screen.front.area, window);
    }

    #[test]
    fn changing_bounds_or_background_emits_the_same_bytes_as_a_full_buffer() {
        let window = Rect::new(0, 0, 120, 40);
        let stage = layout::stage(window);
        let dark = Color::Rgb(10, 20, 30);
        let light = Color::Rgb(200, 210, 220);
        for (colors, terminal_app) in [(true, false), (true, true), (false, false)] {
            let mut compact = Screen::create(window.width, window.height, colors, true);
            let mut full = Screen::with_colors(window.width, window.height, colors);
            if terminal_app {
                compact.adapt_to_terminal_app();
                full.adapt_to_terminal_app();
            }
            for (region, bg) in [
                (stage, dark),
                (stage, light),
                (window, light),
                (stage, light),
                (window, dark),
                (stage, Color::Reset),
            ] {
                let draw = |screen: &mut Screen| {
                    screen.set_terminal_colors(Color::White, bg);
                    screen.draw_in(region, bg, |frame| {
                        let ink = Ink::new(Color::Green);
                        frame.put(region.x, region.y, '語', ink);
                        frame.put(region.right() - 1, region.bottom() - 1, '!', ink);
                        if region == stage && bg == light {
                            let toast = Rect::new(91, stage.bottom(), 28, 3);
                            frame.draw_popup(toast, |frame| {
                                crate::tui::helpers::fill(frame, toast, dark);
                                frame.put(toast.x, toast.y, '▌', ink);
                                frame.put(toast.right() - 2, toast.bottom() - 1, '語', ink);
                            });
                        }
                    });
                    let mut bytes = Vec::new();
                    screen.flush(&mut bytes).unwrap();
                    bytes
                };
                assert!(draw(&mut compact) == draw(&mut full), "{region} {bg:?}");
            }
        }
    }
}
