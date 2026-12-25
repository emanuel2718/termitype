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

/// Renders the results as they are `reveal` of the way through their animation
pub fn render(frame: &mut Frame, app: &App, theme: &Theme, layout: ResultsLayout, reveal: f64) {
    let variant = app.config.current_results_variant();
    if let Some(area) = layout.title {
        title::render(frame, theme, area);
    }
    match variant {
        ResultsVariant::Minimal => minimal::render(frame, app, theme, layout.results, reveal),
        ResultsVariant::Graph => graph::render(frame, app, theme, layout.results, reveal),
        ResultsVariant::Neofetch => neofetch::render(frame, app, theme, layout.results),
    }

    let mut hints = vec![
        Hint::new(&["tab", "enter"], "next"),
        Hint::new(&["R"], "repeat"),
        Hint::new(&["esc"], "menu"),
        Hint {
            is_active: variant == ResultsVariant::Graph,
            ..Hint::new(&["g"], "graph")
        },
        Hint {
            is_active: variant == ResultsVariant::Neofetch,
            ..Hint::new(&["n"], "neofetch")
        },
        Hint {
            is_active: variant == ResultsVariant::Minimal,
            ..Hint::new(&["m"], "minimal")
        },
    ];
    if variant == ResultsVariant::Neofetch {
        hints.insert(3, Hint::new(&["↑", "↓"], "art"));
    }
    render_hints(frame, layout.hints, theme, theme.surface(), &hints);
}
