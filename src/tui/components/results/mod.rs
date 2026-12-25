use crate::{
    app::App,
    theme::Theme,
    tui::{
        components::title,
        helpers::{Hint, render_hints},
        layout::ResultsLayout,
        screen::Frame,
    },
    variants::ResultsVariant,
};

pub mod graph;
pub mod minimal;
pub mod neofetch;

pub use graph::describe_test;

/// Renders the results as they are `reveal` of the way through their animation
pub fn render(frame: &mut Frame, app: &App, theme: &Theme, layout: ResultsLayout, reveal: f64) {
    let variant = app.config.current_results_variant();
    if let Some(area) = layout.title {
        title::render(frame, app, theme, area);
    }
    match variant {
        ResultsVariant::Minimal => minimal::render(frame, app, theme, layout.results, reveal),
        ResultsVariant::Graph => graph::render(frame, app, theme, layout.results, reveal),
        ResultsVariant::Neofetch => neofetch::render(frame, app, theme, layout.results),
    }

    let mut hints = vec![Hint::new("tab", "next"), Hint::new("r", "repeat")];
    if app.missed_words().next().is_some() {
        hints.push(Hint::new("p", "practice"));
    }
    hints.extend([
        Hint::new("c", "copy"),
        Hint::new("←→", "view"),
        Hint::new("esc", "menu"),
    ]);
    if variant == ResultsVariant::Neofetch {
        hints.push(Hint::new("↑↓", "art"));
    }
    render_hints(frame, layout.hints, theme, theme.surface(), &hints);
}
