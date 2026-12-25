//! Where things go. Everything lines up with the column of the text, and nothing that comes or goes
//! ever moves the text.

use ratatui::layout::Rect;

/// Widest line of text. Longer ones are hard to follow
const MAX_TEXT_WIDTH: u16 = 80;
/// On large screens things stay together in the middle instead of going to the corners
const MAX_STAGE_HEIGHT: u16 = 30;
const MAX_RESULTS_WIDTH: u16 = 100;
const MAX_RESULTS_HEIGHT: u16 = 28;

/// The line above the text, with the progress or the language, and the empty line below it
pub const HEADER_HEIGHT: u16 = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AppLayout {
    /// The text is in the middle of this, below the line with the progress
    pub text: Rect,
    /// Name of the app and name of the theme
    pub title: Option<Rect>,
    /// Settings of the test. Three lines if there is space for a box around them, or else one
    pub mode_bar: Option<Rect>,
    /// What keys there are
    pub hints: Option<Rect>,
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

pub fn create_main_layout(area: Rect, line_count: u8) -> AppLayout {
    let content = u16::from(line_count) + HEADER_HEIGHT;
    let stage = centered_rect(area.width, MAX_STAGE_HEIGHT.max(content + 14), area);
    let width = MAX_TEXT_WIDTH.min((u32::from(area.width) * 4 / 5) as u16);
    let text = centered_rect(width, stage.height, stage);

    let above = top_padding(content, stage.height);
    let below = stage.height.saturating_sub(above + content);
    let (title, mode_bar) = match above {
        8.. => (row(text, 1, 1), row(stage, above / 2, 3)),
        5.. => (row(text, 1, 1), row(stage, 3, 1)),
        3.. => (None, row(stage, 1, 1)),
        _ => (None, None),
    };
    let hints = match below {
        8.. => row(stage, stage.height - 4, 1),
        3.. => row(stage, stage.height - 2, 1),
        _ => None,
    };
    AppLayout {
        text,
        title,
        mode_bar,
        hints,
    }
}

/// Space above the text that centers it, a little bit higher than the middle
pub fn top_padding(content_height: u16, height: u16) -> u16 {
    (height.saturating_sub(content_height) / 2).saturating_sub(1)
}

pub fn create_results_layout(area: Rect) -> ResultsLayout {
    let width = MAX_RESULTS_WIDTH.min(area.width - (area.width / 10).max(2));
    let stage = centered_rect(width, MAX_RESULTS_HEIGHT, area);
    let has_title = stage.height >= 20;
    let top = if has_title { 3 } else { 1 };
    let bottom = if stage.height >= 16 { 3 } else { 1 };
    ResultsLayout {
        title: has_title.then(|| Rect::new(stage.x, stage.y + 1, stage.width, 1)),
        results: Rect {
            y: stage.y + top,
            height: stage.height - top - bottom,
            ..stage
        },
        hints: Rect {
            x: area.x,
            y: stage.bottom() - if bottom == 3 { 2 } else { 1 },
            width: area.width,
            height: 1,
        },
    }
}

/// The area of an overlay that would like to have the given size
pub fn overlay_area(width: u16, height: u16, area: Rect) -> Rect {
    centered_rect(
        width.min(area.width.saturating_sub(4).max(35)),
        height.min(area.height.saturating_sub(2).max(8)),
        area,
    )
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
                }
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
    fn test_overlay_stays_on_the_screen() {
        for area in all_sizes() {
            let overlay = overlay_area(90, 30, area);
            assert_eq!(overlay.intersection(area), overlay);
        }
    }
}
