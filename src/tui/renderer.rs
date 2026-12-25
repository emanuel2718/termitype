use crate::{
    app::App,
    notifications,
    theme::{self, Theme},
    tui::{
        components::{
            command_bar, footer, leaderboard::LeaderboardOverlay, modal_dialog::ModalDialog,
            mode_bar, notifications::NotificationComponent, pickers::Picker, results::Results,
            size_warning, title, typing_area,
        },
        layout::{
            AppLayout, LayoutBuilder, ResultsLayout, create_main_layout, create_results_layout,
        },
        screen::{Frame, Screen},
    },
};
use ratatui::{layout::Rect, style::Style, widgets::Block};

/// Identifies what is on the screen apart from the text to type. As long as it stays the same,
/// updating the typing area is all it takes to get from one frame to the next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Scene {
    screen_area: Rect,
    typing_area: Rect,
    theme_revision: u64,
}

/// Remembers the scene of the last frame, if there was nothing but typing in it
#[derive(Debug, Default)]
pub struct Renderer {
    scene: Option<Scene>,
}

impl Renderer {
    /// Brings the screen up to date
    pub fn render(&mut self, screen: &mut Screen, app: &mut App) {
        let theme = theme::current_theme();
        let is_only_typing = app.tracker.is_typing()
            && app.modal.is_none()
            && app.leaderboard.is_none()
            && !app.menu.is_open()
            && !notifications::has_any();

        if is_only_typing
            && let Some(scene) = self.scene
            && scene.screen_area == screen.area()
            && scene.theme_revision == theme.revision()
        {
            screen
                .patch(|patch| typing_area::render_changes(patch, app, &theme, scene.typing_area));
            return;
        }

        screen.draw(|frame| draw_ui(frame, app, &theme));

        let area = screen.area();
        self.scene = (is_only_typing && !LayoutBuilder::is_too_smol(area)).then(|| Scene {
            screen_area: area,
            typing_area: create_main_layout(area).center_area,
            theme_revision: theme.revision(),
        });
    }
}

pub fn draw_ui(frame: &mut Frame, app: &mut App, theme: &Theme) {
    let area = frame.area();

    // outer background
    let bg_block = Block::default().style(Style::default().bg(theme.bg()));
    frame.render_widget(bg_block, area);

    // that's what she said
    if LayoutBuilder::is_too_smol(area) {
        if area.height >= 2 && area.width >= 1 {
            let (warning, warning_width) =
                size_warning::create_size_warning_element(theme, area.height, area.width);
            let warning_height = 2;
            let clamped_width = warning_width.min(area.width);
            let x = (area.width - clamped_width) / 2;
            let y = (area.height - warning_height) / 2;
            let warning_rect = Rect::new(x, y, clamped_width, warning_height);
            frame.render_widget(warning, warning_rect);
        }
        return;
    }

    if app.tracker.is_complete() {
        render_results_screen(frame, app, theme, create_results_layout(area));
    } else {
        let layout = create_main_layout(area);
        if app.tracker.is_idle() {
            render_idle_screen(frame, app, theme, layout);
        } else {
            render_typing_screen(frame, app, theme, layout);
        }
    }
    // TODO: have a flag like `app.an_overlay_open` or something like that
    try_render_overlays(frame, app, theme, area);
}

/// Render the idle screen. This renders when the user is not typing or actively seeing the Results screen
/// The <lang>, <cmd_bar> and <footer> are known as the `extra` sections.
/// What the above means is that if the screen size is small enough we hide those sections first.
///
/// The rough IDLE screen will look something like this:
///
///  ------------------------
/// |  <title>               |
/// |        <mode>          |
/// |                        |
/// |        <lang>          |
/// |     <typing_area>      |
/// |                        |
/// |       <cmd_bar>        |
/// |               <footer> |
///  ------------------------
///
fn render_idle_screen(frame: &mut Frame, app: &mut App, theme: &Theme, layout: AppLayout) {
    // title
    if let Some(rect) = layout.title_area {
        let title = title::create_title(app, theme);
        frame.render_widget(title, rect);
    }

    // action bar
    if let Some(rect) = layout.mode_bar_area {
        let mode_line = mode_bar::create_mode_line(app, theme, rect.height, rect.width);
        frame.render_widget(mode_line, rect);
    }

    // typing area
    render_text(frame, app, theme, &layout);

    // commands
    if layout.show_command_bar {
        let commands_area = command_bar::create_command_area(theme);
        frame.render_widget(commands_area, layout.command_area);
    }

    // footer
    if layout.show_footer {
        let footer_element = footer::create_footer_element(theme);
        frame.render_widget(footer_element, layout.footer_area);
    }
}

/// Render the typing screen. This only renders when actively typing (`TypingStatus::InProgress`)
/// The rough screen will look something like this:
///
///  ------------------------
/// |  <title>               |
/// |                        |
/// |                        |
/// |     <mode_bar>         |
/// |     <typing_area>      |
/// |                        |
/// |                        |
/// |                        |
///  ------------------------
///
fn render_typing_screen(frame: &mut Frame, app: &mut App, theme: &Theme, layout: AppLayout) {
    // title
    if let Some(rect) = layout.title_area {
        let title = title::create_title(app, theme);
        frame.render_widget(title, rect);
    }

    // typing area
    render_text(frame, app, theme, &layout);
}

fn render_text(frame: &mut Frame, app: &mut App, theme: &Theme, layout: &AppLayout) {
    if app.menu.is_open() {
        return;
    }
    let cursor = typing_area::render(frame, app, theme, layout.center_area);
    let is_covered = app.modal.is_some() || app.leaderboard.is_some();
    if let Some(cursor) = cursor
        && !is_covered
    {
        frame.set_cursor_position(cursor);
    }
}

/// Render the results screen. This render when the typing test is completed (`TypingStatus::Completed`)
/// The way this looks varies depending on the current `ResultsVariant`.
fn render_results_screen(frame: &mut Frame, app: &mut App, theme: &Theme, layout: ResultsLayout) {
    Results::render(frame, app, theme, layout);
}

/// Tries to render any of the apps overlays
fn try_render_overlays(frame: &mut Frame, app: &mut App, theme: &Theme, area: Rect) {
    let leaderboard_is_open = app.leaderboard.is_some();
    // modal overlay
    if let Some(ref modal) = app.modal {
        ModalDialog::render(frame, modal, theme, area);
        return;
    }

    // leaderboard overlay
    if leaderboard_is_open {
        LeaderboardOverlay::render(frame, app, theme, area);
        return;
    }

    // menu overlay
    if !leaderboard_is_open && app.menu.is_open() {
        Picker::render(frame, app, theme, area);
    }

    // notification overlay (if any or we are not hiding them)
    if !app.config.should_hide_notifications() {
        NotificationComponent::render(frame, theme, area);
    }
}
