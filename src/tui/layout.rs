//! Where things go. Everything lines up with the column of the text, and nothing that comes or goes
//! ever moves the text.

use super::components::race_track::MAX_RACERS;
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
    /// The progress or language, the gap below it, and the visible typing lines
    pub text: Rect,
    /// Name of the app, and how you are doing
    pub title: Rect,
    /// Settings of the test. Three lines if there is space for a box around them, or else one
    pub mode_bar: Option<Rect>,
    /// Where everybody in a race is. As high as there is space for
    pub track: Rect,
    /// What keys there are
    pub hints: Option<Rect>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResultsLayout {
    pub title: Rect,
    pub results: Rect,
    pub hints: Rect,
}

pub(super) const MIN_WIDTH: u16 = 35;
pub(super) const MIN_HEIGHT: u16 = 8;

pub fn is_too_smol(area: Rect) -> bool {
    area.height < MIN_HEIGHT || area.width < MIN_WIDTH
}

/// The column that everything is in, with the same width on every screen
pub(super) fn stage(area: Rect) -> Rect {
    // leaves enough for all settings of a test on a screen with 80 columns
    let margins = (area.width / 13).max(4);
    let mut stage = centered_rect(MAX_WIDTH.min(area.width - margins), STAGE_HEIGHT, area);
    // The stage has one more empty row below the footer than above the title. Put any
    // spare row above it so centering the words inside doesn't round down twice.
    stage.y += (area.height - stage.height) % 2;
    stage
}

/// Keep the same heading on both screens. On short terminals give up the
/// top margin so the controls still fit above three centered lines of text.
fn title_and_first_row(stage: Rect) -> (Rect, u16) {
    let title = Rect {
        y: stage.y + u16::from(stage.height >= 17),
        height: 1,
        ..stage
    };
    // At eight rows the title, six rows of content and shortcuts fit exactly.
    let first = title.bottom() + u16::from(stage.height > 8);
    (title, first)
}

/// Empty rows below the shortcuts
const fn hints_margin(stage_height: u16) -> u16 {
    match stage_height {
        24.. => 2,
        14.. => 1,
        _ => 0,
    }
}

pub fn create_main_layout(area: Rect, line_count: u8) -> AppLayout {
    let stage = stage(area);
    let (title, first) = title_and_first_row(stage);
    let content = (u16::from(line_count) + HEADER_HEIGHT).min(stage.bottom() - first);
    let text = Rect {
        y: (stage.y + top_padding(content, stage.height)).max(first),
        height: content,
        ..stage
    };
    // Divide the space between the title and the language. Give an odd row to the
    // gap below the controls so the language stays grouped with the words.
    let room = text.y - title.bottom();
    let height = if room >= 6 { 3 } else { 1 };
    let mode_bar = (room >= 2).then(|| Rect {
        y: title.bottom() + (room - height) / 2,
        height,
        ..stage
    });
    let padding = hints_margin(stage.height);
    let hints = (stage.bottom() - text.bottom() >= padding + 2).then(|| Rect {
        y: stage.bottom() - 1 - padding,
        height: 1,
        ..stage
    });
    // Keep a blank row on each side of the race before spending spare rows on wider gaps.
    let start = (text.bottom() + 1).min(stage.bottom());
    let end = hints.map_or(stage.bottom(), |hints| hints.y - 1);
    let lanes = 1 + MAX_RACERS as u16;
    let spare = end.saturating_sub(start + lanes);
    let end = end - u16::from(spare >= 1);
    let start = start + u16::from(spare >= 2);
    let height = end.saturating_sub(start);
    let track = Rect {
        y: start,
        // A race needs a lane for you and at least one opponent.
        height: if height >= 2 { height } else { 0 },
        ..text
    };
    AppLayout {
        text,
        title,
        mode_bar,
        track,
        hints,
    }
}

/// Align the upper middle line with the upper middle row of the terminal.
/// The language or progress sits above that block and doesn't affect its center.
pub fn top_padding(content_height: u16, height: u16) -> u16 {
    let lines = content_height.saturating_sub(HEADER_HEIGHT);
    height
        .div_ceil(2)
        .saturating_sub(lines.div_ceil(2) + HEADER_HEIGHT)
}

/// Title and hints are where they are before the test, so that they do not jump
pub fn create_results_layout(area: Rect) -> ResultsLayout {
    let stage = stage(area);
    let (title, top) = title_and_first_row(stage);
    let margin = hints_margin(stage.height);
    let gap = hints_margin(stage.height + 1);
    ResultsLayout {
        title,
        results: Rect {
            y: top,
            height: stage.bottom() - top - gap - 1 - margin,
            ..stage
        },
        hints: Rect {
            y: stage.bottom() - 1 - margin,
            height: 1,
            ..stage
        },
    }
}

/// Reserve the height of the tallest menu so submenus open at the same position.
pub fn overlay_area(width: u16, height: u16, area: Rect) -> Rect {
    let space = dialog_area(width, height.max(MENU_HEIGHT), area);
    Rect {
        height: height.min(space.height),
        ..space
    }
}

/// Standalone prompts have their own center, with the same margins as a menu.
pub(super) fn dialog_area(width: u16, height: u16, area: Rect) -> Rect {
    let width = width.min(area.width.saturating_sub(4).max(35));
    let limit = area.height.saturating_sub(2).max(8);
    centered_rect(width, height.min(limit), area)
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
                let top = layout.text.y;
                let bottom = layout.text.bottom();
                let title = layout.title;
                assert!(title.bottom() <= top, "{lines} lines in {area}");
                assert!(title.bottom() < top || area.height == 8);
                if let Some(mode_bar) = layout.mode_bar {
                    assert!(mode_bar.bottom() < top, "{lines} lines in {area}");
                    assert!(title.bottom() <= mode_bar.y, "{lines} lines in {area}");
                    let above = mode_bar.y - title.bottom();
                    let below = top - mode_bar.bottom();
                    assert!(above >= 1 || top - title.bottom() == 2);
                    assert!(
                        (above..=above + 1).contains(&below),
                        "{lines} lines in {area}"
                    );
                }
                if let Some(hints) = layout.hints {
                    assert!(hints.y > bottom && hints.bottom() <= area.bottom());
                    assert!(layout.track.is_empty() || layout.track.bottom() < hints.y);
                }
                let track = layout.track;
                assert!(track.is_empty() || track.y > bottom && track.bottom() <= area.bottom());
            }
        }
    }

    #[test]
    fn typing_lines_are_centered_to_the_nearest_cell() {
        for area in all_sizes() {
            for lines in 1..=10 {
                let layout = create_main_layout(area, lines);
                let text = layout.text;
                let first = layout.title.bottom() + u16::from(area.height > 8);
                assert_eq!(
                    text.height,
                    (u16::from(lines) + HEADER_HEIGHT).min(area.bottom() - first)
                );
                let left = text.x - area.x;
                let right = area.right() - text.right();
                assert!(left.abs_diff(right) <= 1);
                let above = text.y + HEADER_HEIGHT - area.y;
                let below = area.bottom() - text.bottom();
                // Center the words unless they'd run into the title.
                assert!(
                    above.abs_diff(below) <= 1 || text.y == first && below < above,
                    "{lines} lines in {area}: {text}"
                );
                for block in [
                    Some(layout.title),
                    layout.mode_bar,
                    layout.hints,
                    Some(layout.track),
                ]
                .into_iter()
                .flatten()
                {
                    assert_eq!((block.x, block.width), (text.x, text.width));
                }
                if let Some(hints) = layout.hints {
                    assert!(
                        (layout.title.y - area.y).abs_diff(area.bottom() - hints.bottom()) <= 1
                    );
                }
            }
        }
    }

    #[test]
    fn growing_the_window_never_loses_space_for_data() {
        for area in all_sizes() {
            let larger = Rect {
                height: area.height + 1,
                ..area
            };
            let results = create_results_layout(area).results;
            assert!(
                results.height <= create_results_layout(larger).results.height,
                "{area}"
            );
            for lines in 1..=10 {
                let lanes = |area| {
                    create_main_layout(area, lines)
                        .track
                        .height
                        .min(MAX_RACERS as u16 + 1)
                };
                assert!(lanes(area) <= lanes(larger), "{lines} lines in {area}");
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
            assert_eq!(layout.title.intersection(area), layout.title);
            assert_eq!(layout.title.height, 1);
            assert_eq!(
                layout.results.y - layout.title.bottom(),
                u16::from(area.height > 8)
            );
        }
    }

    #[test]
    fn test_nothing_jumps_between_screens() {
        for area in all_sizes() {
            let test = create_main_layout(area, 3);
            let results = create_results_layout(area);
            assert_eq!(test.text.width, results.results.width);
            for lines in 1..=10 {
                assert_eq!(
                    create_main_layout(area, lines).title,
                    results.title,
                    "{area}"
                );
            }
            assert_eq!(test.hints, Some(results.hints), "{area}");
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
            for height in [7, 10, 11] {
                let prompt = dialog_area(50, height, area);
                assert_eq!(prompt.intersection(area), prompt);
                assert!((prompt.y - area.y).abs_diff(area.bottom() - prompt.bottom()) <= 1);
                assert!((prompt.x - area.x).abs_diff(area.right() - prompt.right()) <= 1);
            }
        }
    }
}
