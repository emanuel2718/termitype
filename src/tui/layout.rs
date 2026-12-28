//! Where things go. Everything lines up with the column of the text, and nothing that comes or goes
//! ever moves the text.

use ratatui::layout::Rect;

/// Widest line of text. Longer ones are hard to follow
const MAX_WIDTH: u16 = 80;
/// On large screens things stay together in the middle instead of going to the corners
const STAGE_HEIGHT: u16 = 30;
/// The tallest menu. All others start where this one does
const MENU_HEIGHT: u16 = 24;

/// The line above the text, with the progress or the language, and the empty line below it
pub const HEADER_HEIGHT: u16 = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AppLayout {
    /// The text is in the middle of this, below the line with the progress
    pub text: Rect,
    /// Name of the app, and how you are doing
    pub title: Option<Rect>,
    /// Settings of the test. Three lines if there is space for a box around them, or else one
    pub mode_bar: Option<Rect>,
    /// Where everybody in a race is. As high as there is space for
    pub track: Rect,
    /// What keys there are
    pub hints: Option<Rect>,
    /// Everything that can change while somebody is typing
    pub live: Rect,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResultsLayout {
    pub title: Option<Rect>,
    pub results: Rect,
    pub hints: Rect,
}

pub fn is_too_smol(area: Rect) -> bool {
    area.height < 8 || area.width < 35
}

/// A row of an area, unless it is outside of it
fn row(area: Rect, offset: u16, height: u16) -> Option<Rect> {
    (offset + height <= area.height).then(|| Rect::new(area.x, area.y + offset, area.width, height))
}

/// The column that everything is in, with the same width on every screen
fn stage(area: Rect, height: u16) -> Rect {
    // leaves enough for all settings of a test on a screen with 80 columns
    let margins = (area.width / 13).max(4);
    centered_rect(MAX_WIDTH.min(area.width - margins), height, area)
}

/// Rows below the hints
const fn hints_margin(stage_height: u16) -> u16 {
    match stage_height {
        24.. => 3,
        14.. => 1,
        _ => 0,
    }
}

pub fn create_main_layout(area: Rect, line_count: u8) -> AppLayout {
    let content = u16::from(line_count) + HEADER_HEIGHT;
    let text = stage(area, STAGE_HEIGHT.max(content + 14));

    let above = top_padding(content, text.height);
    let below = text.height.saturating_sub(above + content);
    let (title, mode_bar) = match above {
        8.. => (row(text, 1, 1), row(text, above / 2, 3)),
        5.. => (row(text, 1, 1), row(text, 3, 1)),
        3.. => (None, row(text, 1, 1)),
        _ => (None, None),
    };
    let hints = match below {
        3.. => row(text, text.height - 1 - hints_margin(text.height), 1),
        _ => None,
    };
    // an empty line above and below it, and a second one above if there is enough space
    let start = above + content + 1;
    let end = hints.map_or(text.height, |hints| hints.y - text.y - 1);
    let start = if end >= start + 7 { start + 1 } else { start };
    let track = Rect {
        y: text.y + start.min(text.height),
        height: end.saturating_sub(start),
        ..text
    };
    // a text with fewer lines than there is space for starts further down
    let live = Rect {
        y: text.y + above,
        height: text.height - above,
        ..text
    };
    AppLayout {
        text,
        title,
        mode_bar,
        track,
        hints,
        live,
    }
}

/// Space above the text that centers it, a little bit higher than the middle
pub fn top_padding(content_height: u16, height: u16) -> u16 {
    (height.saturating_sub(content_height) / 2).saturating_sub(1)
}

/// Title and hints are where they are before the test, so that they do not jump
pub fn create_results_layout(area: Rect) -> ResultsLayout {
    let stage = stage(area, STAGE_HEIGHT);
    let has_title = stage.height >= 20;
    let top = if has_title { 3 } else { 1 };
    let margin = hints_margin(stage.height);
    let bottom = 1 + margin + if stage.height >= 14 { 1 } else { 0 };
    ResultsLayout {
        title: has_title.then(|| Rect::new(stage.x, stage.y + 1, stage.width, 1)),
        results: Rect {
            y: stage.y + top,
            height: stage.height - top - bottom,
            ..stage
        },
        hints: Rect {
            y: stage.bottom() - 1 - margin,
            height: 1,
            ..stage
        },
    }
}

/// The area of an overlay that would like to have the given size. The top is at the same place for
/// all of them, so that a menu does not jump when it leads to a longer one.
pub fn overlay_area(width: u16, height: u16, area: Rect) -> Rect {
    let width = width.min(area.width.saturating_sub(4).max(35));
    let limit = area.height.saturating_sub(2).max(8);
    let height = height.min(limit);
    let space = centered_rect(width, height.max(MENU_HEIGHT).min(limit), area);
    Rect { height, ..space }
}

/// An area of the size in the middle of another one, or as much of it as there is
pub fn centered_rect(width: u16, height: u16, area: Rect) -> Rect {
    let width = width.min(area.width);
    let height = height.min(area.height);
    Rect {
        x: area.x + (area.width - width) / 2,
        y: area.y + (area.height - height) / 2,
        width,
        height,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all_sizes() -> impl Iterator<Item = Rect> {
        (35..150).flat_map(|width| (8..80).map(move |height| Rect::new(0, 0, width, height)))
    }

    #[test]
    fn test_nothing_overlaps_the_text() {
        for area in all_sizes() {
            for lines in 1..=10 {
                let layout = create_main_layout(area, lines);
                assert_eq!(layout.text.intersection(area), layout.text);
                let content = u16::from(lines) + HEADER_HEIGHT;
                let top = layout.text.y + top_padding(content, layout.text.height);
                let bottom = top + content;
                for rect in [layout.title, layout.mode_bar].into_iter().flatten() {
                    assert!(rect.bottom() < top, "{lines} lines in {area}: {rect}");
                }
                if let (Some(title), Some(mode_bar)) = (layout.title, layout.mode_bar) {
                    assert!(title.bottom() < mode_bar.y, "{lines} lines in {area}");
                }
                if let Some(hints) = layout.hints {
                    assert!(hints.y > bottom && hints.bottom() <= area.bottom());
                    assert!(layout.track.is_empty() || layout.track.bottom() < hints.y);
                }
                let track = layout.track;
                assert!(track.is_empty() || track.y > bottom && track.bottom() <= area.bottom());
                assert_eq!(layout.live.y, top);
                assert_eq!(layout.live.union(track), layout.live);
                assert_eq!(layout.live.intersection(layout.text), layout.live);
            }
        }
    }

    #[test]
    fn test_results_fit() {
        for area in all_sizes() {
            let layout = create_results_layout(area);
            assert_eq!(layout.results.intersection(area), layout.results);
            assert!(layout.results.height >= 6, "{area}");
            assert!(layout.hints.y >= layout.results.bottom());
            assert!(layout.hints.bottom() <= area.bottom());
            if let Some(title) = layout.title {
                assert!(title.bottom() < layout.results.y);
            }
        }
    }

    #[test]
    fn test_nothing_jumps_between_screens() {
        for area in all_sizes() {
            let test = create_main_layout(area, 3);
            let results = create_results_layout(area);
            assert_eq!(test.text.width, results.results.width);
            if let (Some(before), Some(after)) = (test.title, results.title) {
                assert_eq!(before, after, "{area}");
            }
            if let Some(hints) = test.hints {
                assert_eq!(hints, results.hints, "{area}");
            }
        }
        let area = Rect::new(0, 0, 94, 48);
        let top = |height| overlay_area(54, height, area).y;
        assert_eq!(top(9), top(24));
        // a whole race fits on the most common size
        assert!(create_main_layout(Rect::new(0, 0, 80, 24), 3).track.height >= 5);
    }

    #[test]
    fn test_overlay_stays_on_the_screen() {
        for area in all_sizes() {
            let overlay = overlay_area(90, 30, area);
            assert_eq!(overlay.intersection(area), overlay);
        }
    }
}
