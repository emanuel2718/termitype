//! A caret that glides from letter to letter, as the one of Monkeytype does.
//!
//! The cursor of a terminal can only be in one cell or in another. But some terminals can show
//! images, and those can be anywhere. So where that is possible the caret is a tiny image, and the
//! real cursor stays hidden. See <https://sw.kovidgoyal.net/kitty/graphics-protocol/>.
//!
//! It never holds up a letter: those are on their way to the terminal before the caret moves.

use crate::{share::base64, variants::CursorVariant};
use ratatui::{layout::Position, style::Color};
use std::{
    env,
    io::Write,
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

/// Asks for an answer that says whether the terminal can do this. See `terminal::Event`
pub const QUESTION: &str = "\x1b_Gi=7401,s=1,v=1,a=q,t=d,f=24;AAAA\x1b\\";
/// Removes all traces
pub const REMOVE: &str = "\x1b_Ga=d,d=I,i=7401,q=2\x1b\\";
const HIDE: &str = "\x1b_Ga=d,d=i,i=7401,q=2\x1b\\";

const FRAME: Duration = Duration::from_micros(8_333);
/// It covers two thirds of the way in this time, and two thirds of the rest in the same time again,
/// and so on. So it is there before the next key of even a very fast typist, and if not then it
/// does not fall behind by more than a part of a letter.
const PACE: Duration = Duration::from_millis(20);

/// The terminal does not take more than this at once
const MAX_CHUNK: usize = 4096;

static IS_IN_USE: AtomicBool = AtomicBool::new(false);

/// Whether there is anything to remove at the end
pub fn is_in_use() -> bool {
    IS_IN_USE.load(Ordering::Relaxed)
}

/// Whether it makes sense to ask. Some print the question, or take it for a title, instead of
/// ignoring what they do not understand
pub fn is_worth_asking() -> bool {
    let is = |name: &str, value: &str| env::var_os(name).is_some_and(|actual| actual == value);
    // all that is left of tmux and screen on the other side of an SSH connection
    let term = env::var("TERM").unwrap_or_default();
    env::var_os("TMUX").is_none()
        && env::var_os("STY").is_none()
        && !["tmux", "screen", "linux"]
            .iter()
            .any(|name| term.starts_with(name))
        && !is("TERM_PROGRAM", "Apple_Terminal")
}

/// What the image looks like
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Look {
    variant: CursorVariant,
    color: (u8, u8, u8),
}

impl Look {
    /// Width and height in pixels. It stands on the bottom of the cell
    fn line(self, (width, height): (u16, u16)) -> (u16, u16) {
        let thickness = (width / 6).max(2);
        match self.variant {
            CursorVariant::Block => (width, height),
            CursorVariant::Underline => (width, thickness.min(height)),
            _ => (thickness.min(width), height),
        }
    }
}

#[derive(Debug)]
pub struct Caret {
    /// Size of a cell in pixels
    cell: (u16, u16),
    look: Option<Look>,
    /// The one that the terminal knows
    sent: Option<Look>,
    /// Where it is, in pixels from the left and in rows. None if it is hidden
    at: Option<(f64, u16)>,
    /// The same as far as the terminal knows
    shown: Option<(u16, u16)>,
    /// When it moved the last time, unless it arrived
    moving_since: Option<Instant>,
}

impl Caret {
    /// Takes the size of a cell in pixels
    pub fn new(cell: (u16, u16)) -> Self {
        Self {
            cell,
            look: None,
            sent: None,
            at: None,
            shown: None,
            moving_since: None,
        }
    }

    /// Returns false if it can not look like this, and the real cursor has to be there instead.
    /// That includes those that blink, as the terminal does that without waking us up.
    pub fn set_look(&mut self, variant: Option<CursorVariant>, color: Color) -> bool {
        use CursorVariant::{Beam, Block, Underline};
        self.look = match (variant, color) {
            (Some(variant @ (Beam | Block | Underline)), Color::Rgb(r, g, b)) => Some(Look {
                variant,
                color: (r, g, b),
            }),
            _ => None,
        };
        self.look.is_some()
    }

    /// The terminal was cleared, and there is nothing left of it
    pub fn forget(&mut self) {
        (self.sent, self.at, self.shown) = (None, None, None);
        self.moving_since = None;
    }

    pub fn time_to_next_move(&self, now: Instant) -> Option<Duration> {
        Some((self.moving_since? + FRAME).saturating_duration_since(now))
    }

    /// Moves it closer to where it should be. Returns the cell that the output is for, which is
    /// where the cursor has to be when it arrives. None if there is nothing to do.
    pub fn follow(&mut self, target: Option<Position>, now: Instant) -> Option<Placement> {
        let (Some(look), Some(target)) = (self.look, target) else {
            self.at = None;
            self.moving_since = None;
            return self.shown.take().map(|_| Placement::Hidden);
        };
        let end = f64::from(target.x) * f64::from(self.cell.0);
        let x = match self.at {
            // it glides along the line, but it does not fly across the screen
            Some((x, row)) if row == target.y && x != end => {
                // the first step is immediate
                let elapsed = self
                    .moving_since
                    .map_or(FRAME, |at| now.saturating_duration_since(at));
                let left = (x - end) * (-elapsed.as_secs_f64() / PACE.as_secs_f64()).exp();
                if left.abs() < 0.75 { end } else { end + left }
            }
            _ => end,
        };
        self.at = Some((x, target.y));
        self.moving_since = (x != end).then_some(now);

        let place = Some((x.round() as u16, target.y));
        let is_new = self.sent != Some(look);
        if place == self.shown && !is_new {
            return None;
        }
        self.shown = place;
        let x = x.round() as u16;
        Some(Placement::At {
            cell: Position::new(x / self.cell.0, target.y),
            offset: x % self.cell.0,
        })
    }

    /// Writes what it takes to get it there
    pub fn write(&mut self, placement: Placement, out: &mut Vec<u8>) {
        let Placement::At { offset, .. } = placement else {
            out.extend_from_slice(HIDE.as_bytes());
            return;
        };
        let Some(look) = self.look else {
            return;
        };
        if self.sent != Some(look) {
            write_image(look, self.cell, out);
            IS_IN_USE.store(true, Ordering::Relaxed);
            self.sent = Some(look);
        }
        // It is below the letters but above their background. The cursor stays where it is.
        //
        // There is an offset in pixels in the protocol, but it is not what moves it. Multiplexers
        // tell the terminal how many cells an image covers, and then it stretches a thin line until
        // it is as wide as those. This is as large as the cells already, so nothing is stretched.
        let (width, height) = self.cell;
        let columns = 1 + u16::from(offset + look.line(self.cell).0 > width);
        let _ = write!(
            out,
            "\x1b_Ga=p,i=7401,p=1,x={},w={},h={height},c={columns},r=1,z=-1,C=1,q=2\x1b\\",
            width - offset,
            columns * width,
        );
    }
}

/// See [`Caret::follow`]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Placement {
    At {
        cell: Position,
        /// In pixels from the left edge of the cell
        offset: u16,
    },
    Hidden,
}

/// It is three cells wide, and the caret is at the left edge of the one in the middle. The other two
/// are transparent. So what decides where the caret appears is which part of that is shown
fn write_image(look: Look, cell: (u16, u16), out: &mut Vec<u8>) {
    let (r, g, b) = look.color;
    // a letter has to be readable in front of it
    let alpha = match look.variant {
        CursorVariant::Block => 0x70,
        _ => 0xff,
    };
    let (line_width, line_height) = look.line(cell);
    let (width, height) = (cell.0 * 3, cell.1);
    let mut pixels = Vec::with_capacity(usize::from(width) * usize::from(height) * 4);
    for y in 0..height {
        for x in 0..width {
            let is_line = (cell.0..cell.0 + line_width).contains(&x) && y >= height - line_height;
            pixels.extend_from_slice(&[r, g, b, if is_line { alpha } else { 0 }]);
        }
    }
    let data = base64(&pixels);
    let mut chunks = data.as_bytes().chunks(MAX_CHUNK).peekable();
    let mut header = format!("a=t,i=7401,f=32,s={width},v={height},q=2,");
    while let Some(chunk) = chunks.next() {
        let has_more = u8::from(chunks.peek().is_some());
        let _ = write!(out, "\x1b_G{header}m={has_more};");
        out.extend_from_slice(chunk);
        out.extend_from_slice(b"\x1b\\");
        header.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAIN: Color = Color::Rgb(1, 2, 3);

    fn caret() -> Caret {
        let mut caret = Caret::new((10, 20));
        assert!(caret.set_look(Some(CursorVariant::Beam), MAIN));
        caret
    }

    /// Lets it get there and returns the pixels where it was on the way
    fn glide(caret: &mut Caret, target: Position, now: &mut Instant) -> Vec<u16> {
        let mut places = Vec::new();
        loop {
            if let Some(placement) = caret.follow(Some(target), *now) {
                caret.write(placement, &mut Vec::new());
                if let Placement::At { cell, offset } = placement {
                    places.push(cell.x * 10 + offset);
                }
            }
            match caret.time_to_next_move(*now) {
                Some(wait) => *now += wait,
                None => return places,
            }
            assert!(places.len() < 100, "it never arrives");
        }
    }

    #[test]
    fn test_it_glides_along_the_line() {
        let mut now = Instant::now();
        let mut caret = caret();
        assert_eq!(glide(&mut caret, Position::new(4, 2), &mut now), [40]);
        let start = now;
        let places = glide(&mut caret, Position::new(5, 2), &mut now);
        assert!(places.len() > 3 && places.is_sorted(), "{places:?}");
        assert!(places[0] > 41, "it has to react at once");
        assert_eq!(places.last(), Some(&50));
        assert!(now - start < Duration::from_millis(80));
        // and back
        let places = glide(&mut caret, Position::new(1, 2), &mut now);
        assert!(places.is_sorted_by(|a, b| a > b) && places.last() == Some(&10));
        // another line
        assert_eq!(glide(&mut caret, Position::new(0, 3), &mut now), [0]);
        assert!(caret.follow(Some(Position::new(0, 3)), now).is_none());
    }

    #[test]
    fn test_it_keeps_up_with_fast_typists() {
        let mut now = Instant::now();
        let mut caret = caret();
        caret.follow(Some(Position::new(0, 0)), now);
        // 300 words per minute
        for column in 1..100 {
            let key_at = now + Duration::from_millis(40);
            while now < key_at {
                caret.follow(Some(Position::new(column, 0)), now);
                now += FRAME;
            }
            let (x, _) = caret.at.unwrap();
            assert!(f64::from(column) * 10.0 - x < 5.0, "column {column}: {x}");
        }
    }

    #[test]
    fn test_hiding() {
        let now = Instant::now();
        let mut caret = caret();
        assert_eq!(caret.follow(None, now), None);
        caret.follow(Some(Position::new(1, 1)), now);
        assert_eq!(caret.follow(None, now), Some(Placement::Hidden));
        assert_eq!(caret.follow(None, now), None);
        // the terminal takes care of blinking
        assert!(!caret.set_look(Some(CursorVariant::BlinkingBeam), MAIN));
        assert!(!caret.set_look(Some(CursorVariant::Beam), Color::Reset));
        assert!(!caret.set_look(None, MAIN));
        assert_eq!(caret.follow(Some(Position::new(1, 1)), now), None);
    }

    #[test]
    fn test_it_shows_the_right_part_of_the_image() {
        for (variant, offset, expected) in [
            (CursorVariant::Beam, 0, "x=10,w=10,h=20,c=1,r=1"),
            (CursorVariant::Beam, 8, "x=2,w=10,h=20,c=1,r=1"),
            // it is in two cells at once
            (CursorVariant::Beam, 9, "x=1,w=20,h=20,c=2,r=1"),
            (CursorVariant::Block, 0, "x=10,w=10,h=20,c=1,r=1"),
            (CursorVariant::Underline, 1, "x=9,w=20,h=20,c=2,r=1"),
        ] {
            let mut caret = Caret::new((10, 20));
            assert!(caret.set_look(Some(variant), MAIN));
            let mut out = Vec::new();
            let cell = Position::new(3, 3);
            caret.write(Placement::At { cell, offset }, &mut out);
            let out = String::from_utf8(out).unwrap();
            assert!(out.contains(expected), "{variant:?} at {offset}: {out:?}");
        }
    }

    #[test]
    fn test_large_images_are_sent_in_parts() {
        let mut caret = Caret::new((40, 90));
        assert!(caret.set_look(Some(CursorVariant::Block), MAIN));
        let mut out = Vec::new();
        let placement = caret.follow(Some(Position::new(1, 1)), Instant::now());
        caret.write(placement.unwrap(), &mut out);
        let out = String::from_utf8(out).unwrap();
        let parts: Vec<&str> = out.split_terminator("\x1b\\").collect();
        assert!(parts.len() > 2);
        assert!(parts.iter().all(|part| part.len() < MAX_CHUNK + 100));
        let last = parts.len() - 2;
        assert!(parts[..last].iter().all(|part| part.contains("m=1;")));
        assert!(parts[last].contains("m=0;"));
        assert!(parts[last + 1].contains("a=p"));
    }
}
