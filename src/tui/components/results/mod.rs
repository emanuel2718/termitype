use crate::{
    app::App,
    theme::Theme,
    tui::{
        components::{footer, title},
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
    if let Some(area) = layout.title {
        title::render(frame, app, theme, area);
    }
    let area = layout.results;
    match app.config.current_results_variant() {
        ResultsVariant::Minimal => minimal::render(frame, app, theme, area, reveal),
        ResultsVariant::Graph => graph::render(frame, app, theme, area, reveal),
        ResultsVariant::Neofetch => neofetch::render(frame, app, theme, area, reveal),
    }
    footer::render(frame, app, theme, layout.hints);
}
