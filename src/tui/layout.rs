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
    pub hints: Rect,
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

/// The title, first available row and shortcuts stay put across tests and results.
pub(super) fn anchors(stage: Rect) -> (Rect, u16, Rect) {
    let title = Rect {
        y: stage.y + u16::from(stage.height >= 17),
        height: 1,
        ..stage
    };
    // At eight rows the title, six rows of content and shortcuts fit exactly.
    let first = title.bottom() + u16::from(stage.height > 8);
    let hints = Rect {
        y: stage.bottom() - 1 - hints_margin(stage.height),
        height: 1,
        ..stage
    };
    (title, first, hints)
}

/// The rows a test and its ordinary results can draw on, without the blank margins.
pub(super) fn content_bounds(area: Rect) -> Rect {
    let (title, _, hints) = anchors(stage(area));
    title.union(hints)
}

/// Empty rows below the shortcuts
const fn hints_margin(stage_height: u16) -> u16 {
    match stage_height {
        24.. => 2,
        14.. => 1,
        _ => 0,
    }
}

pub fn create_main_layout(area: Rect, line_count: u8, has_track: bool) -> AppLayout {
    let stage = stage(area);
    let (title, first, hints) = anchors(stage);
    // --lines is a maximum. Scroll the text before it can displace the shortcuts.
    let content = (u16::from(line_count) + HEADER_HEIGHT).min(hints.y - 1 - first);
    let centered = (stage.y + top_padding(content, stage.height)).max(first);
    // On short screens let the language and words form one block. Leave a line
    // on both sides of the controls, without taking a lane from a visible race.
    let last = hints.y - 1 - content;
    let preferred = if has_track {
        last.saturating_sub(3) // two lanes and a gap
    } else {
        last
    };
    let text = Rect {
        y: centered.max((title.bottom() + 3).min(preferred)),
        height: content,
        ..stage
    };
    // Give an odd row to the gap below the controls so the language stays
    // grouped with the words. A race can use a tighter row above its opponents.
    let room = text.y - title.bottom();
    let height = if room >= 6 { 3 } else { 1 };
    let mode_bar = (room >= 3 || has_track && room == 2).then(|| Rect {
        y: title.bottom() + ((room - height) / 2).max(1),
        height,
        ..stage
    });
    // Keep a blank row on each side of the race before spending spare rows on wider gaps.
    let start = text.bottom() + 1;
    let end = hints.y - 1;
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
    let (title, top, hints) = anchors(stage);
    // Six rows are enough for the smallest results. Spend the next row on
    // separating the last statistic from the shortcuts before adding detail.
    let gap = (hints.y - top - 6).min(if stage.height >= 23 { 2 } else { 1 });
    ResultsLayout {
        title,
        results: Rect {
            y: top,
            height: hints.y - top - gap,
            ..stage
        },
        hints,
    }
}

/// Keep the whole title and shortcut row around menus. On the shortest
/// screens a search field, one choice and the actions need seven rows.
pub(super) fn menu_bounds(area: Rect) -> Rect {
    let (title, _, hints) = anchors(stage(area));
    Rect {
        y: title.bottom(),
        height: (hints.y - title.bottom()).max(7),
        ..area
    }
}

/// Reserve the height of the tallest menu so submenus open at the same position.
pub fn overlay_area(width: u16, height: u16, area: Rect) -> Rect {
    let bounds = menu_bounds(area);
    let space = dialog_area(width, height.max(MENU_HEIGHT), area).clamp(bounds);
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
    fn test_layout_preserves_gaps_and_anchors() {
        for area in all_sizes() {
            let results = create_results_layout(area);
            for lines in 1..=10 {
                for has_track in [false, true] {
                    let AppLayout {
                        title,
                        text,
                        hints,
                        mode_bar,
                        track,
                    } = create_main_layout(area, lines, has_track);
                    assert_eq!(title, results.title);
                    assert_eq!(text.width, results.results.width);
                    assert_eq!(hints, results.hints);
                    assert_eq!(text.intersection(area), text);
                    assert!(title.bottom() <= text.y);
                    assert!(title.bottom() < text.y || area.height == 8);
                    assert!(hints.y > text.bottom(), "{lines} lines in {area}");
                    assert!(
                        track.is_empty() || track.y > text.bottom() && track.bottom() < hints.y
                    );
                    if let Some(bar) = mode_bar {
                        let above = bar.y - title.bottom();
                        let below = text.y - bar.bottom();
                        assert!(above >= 1);
                        assert!(below >= 1 || has_track && text.y - title.bottom() == 2);
                        assert!(above.abs_diff(below) <= 1);
                    }
                    for block in [Some(title), mode_bar, Some(hints), Some(track)]
                        .into_iter()
                        .flatten()
                    {
                        assert_eq!((block.x, block.width), (text.x, text.width));
                    }
                    let first = title.bottom() + u16::from(area.height > 8);
                    assert_eq!(
                        text.height,
                        (u16::from(lines) + HEADER_HEIGHT).min(hints.y - 1 - first)
                    );
                }
            }
        }
    }

    #[test]
    fn center_the_words_unless_the_controls_need_space() {
        for area in all_sizes() {
            for lines in 1..=10 {
                for has_track in [false, true] {
                    let layout = create_main_layout(area, lines, has_track);
                    let text = layout.text;
                    let left = text.x - area.x;
                    let right = area.right() - text.right();
                    assert!(left.abs_diff(right) <= 1);
                    let above = text.y + HEADER_HEIGHT - area.y;
                    let below = area.bottom() - text.bottom();
                    if above.abs_diff(below) > 1 {
                        assert!(
                            above > below && text.y <= layout.title.bottom() + 3,
                            "{lines} lines in {area}: {text}"
                        );
                        assert!(
                            text.bottom() + 1 == layout.hints.y
                                || has_track
                                || layout.mode_bar.is_some()
                        );
                    }
                    assert!(
                        (layout.title.y - area.y).abs_diff(area.bottom() - layout.hints.bottom())
                            <= 1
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
                    create_main_layout(area, lines, true)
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
            assert!(layout.hints.y >= layout.results.bottom() + u16::from(area.height >= 10));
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
    fn a_whole_race_fits_on_a_standard_terminal() {
        assert!(
            create_main_layout(Rect::new(0, 0, 80, 24), 3, true)
                .track
                .height
                >= 5
        );
    }

    #[test]
    fn test_overlay_stays_on_the_screen() {
        for area in all_sizes() {
            assert_eq!(overlay_area(54, 9, area).y, overlay_area(54, 24, area).y);
            let overlay = overlay_area(90, 30, area);
            assert_eq!(overlay.intersection(area), overlay);
            let (title, _, hints) = anchors(stage(area));
            assert!(overlay.y >= title.bottom());
            assert!(overlay.bottom() <= hints.y || area.height == 8);
            for height in [7, 10, 11] {
                let prompt = dialog_area(50, height, area);
                assert_eq!(prompt.intersection(area), prompt);
                assert!((prompt.y - area.y).abs_diff(area.bottom() - prompt.bottom()) <= 1);
                assert!((prompt.x - area.x).abs_diff(area.right() - prompt.right()) <= 1);
            }
        }
    }
}
