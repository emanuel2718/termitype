use crate::{
    app::App,
    notifications,
    theme::{self, Theme},
    tui::{
        components::{
            confetti, footer, leaderboard, modal_dialog, mode_bar, notifications as toasts, picker,
            race_track, results, size_warning, stats, title, typing_area,
        },
        helpers::fill,
        layout::{self, create_main_layout, create_results_layout},
        motion::{self, Animation, ease_out},
        screen::{Frame, Ink, Screen},
    },
    variants::ResultsVariant,
};
use ratatui::layout::Rect;
use std::time::{Duration, Instant};

/// How much of everything else is gone while a menu or something like that is open
const BEHIND_OVERLAY: f64 = 0.85;

/// Identifies what is on the screen apart from the text to type. As long as it stays the same,
/// updating the typing area is all it takes to get from one frame to the next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Scene {
    screen_area: Rect,
    typing_area: Rect,
    track_area: Rect,
    theme_revision: u64,
    /// The notifications next to the text. See `notifications::shown`
    toasts: Option<(Instant, Instant)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stage {
    Idle,
    Typing,
    Results,
}

/// What the last frame was about, to notice when that changes
#[derive(Debug, Clone, Copy)]
struct Moment {
    stage: Stage,
    test_id: u64,
    theme_revision: u64,
    is_record_beaten: bool,
}

/// How far the animations are. Everything is at its end if nothing moves
struct View {
    /// How much there is to see of what is around the text
    surroundings: f64,
    /// How much there is to see of the text
    text: f64,
    /// How far the results are
    reveal: f64,
    confetti: Option<f64>,
}

/// Remembers the scene of the last frame, if there was nothing but typing in it
#[derive(Debug, Default)]
pub struct Renderer {
    scene: Option<Scene>,
    is_animated: bool,
    last: Option<Moment>,
    /// The theme of the last complete frame, somewhere between two themes if that is animated
    shown_theme: Option<Theme>,
    /// The theme that is being replaced
    old_theme: Option<Theme>,
    next_frame_at: Option<Instant>,
    recolor: Animation,
    /// When the theme changed the last time
    recolored_at: Option<Instant>,
    focus: Animation,
    appear: Animation,
    reveal: Animation,
    celebrate: Animation,
}

impl Renderer {
    /// The default is not animated
    pub fn new(is_animated: bool) -> Self {
        Self {
            is_animated,
            ..Self::default()
        }
    }

    /// Brings the screen up to date
    pub fn render(&mut self, screen: &mut Screen, app: &mut App) {
        self.render_at(screen, app, Instant::now());
    }

    pub fn render_at(&mut self, screen: &mut Screen, app: &mut App, now: Instant) {
        let theme = theme::current_theme();
        let is_only_typing = app.tracker.is_typing() && !app.is_anything_open();
        let shown_toasts = if app.config.should_hide_notifications() {
            None
        } else {
            notifications::shown()
        };

        if is_only_typing
            && !self.is_frame_due(now)
            && let Some(scene) = self.scene
            && scene.screen_area == screen.area()
            && scene.theme_revision == theme.revision()
            && scene.toasts == shown_toasts
            && let Some(theme) = &self.shown_theme
        {
            screen.patch(|patch| {
                let cursor = typing_area::render_changes(patch, app, theme, scene.typing_area);
                race_track::render_changes(patch, app, theme, scene.track_area);
                cursor
            });
            return;
        }

        self.notice_changes(app, &theme, now);
        let recolored = ease_out(self.recolor.progress(now));
        let shown_theme = match &self.old_theme {
            Some(old) if recolored < 1.0 => old.blend(&theme, recolored),
            _ => theme.as_ref().clone(),
        };
        let view = self.view(now);
        let mut toast_area = Rect::ZERO;
        screen.draw(|frame| toast_area = draw_ui(frame, app, &shown_theme, &view));
        screen.set_terminal_colors(shown_theme.main(), shown_theme.bg());
        let is_animated = !app.config.should_hide_animations();
        let variant = is_animated.then(|| app.shown_cursor_variant());
        screen.set_caret_look(variant, shown_theme.main());
        self.shown_theme = Some(shown_theme);

        // this one shows everything at once, so all frames would be the same
        let has_reveal = app.config.current_results_variant() != ResultsVariant::Neofetch;
        let is_moving = [&self.recolor, &self.focus, &self.appear, &self.celebrate]
            .into_iter()
            .any(Animation::is_running)
            || has_reveal && self.reveal.is_running();
        self.next_frame_at = is_moving.then(|| now + motion::FRAME_INTERVAL);

        self.scene = None;
        let area = screen.area();
        if is_only_typing && !layout::is_too_smol(area) {
            let layout = create_main_layout(area, app.config.current_line_count());
            // changes would end up on top of what covers the text
            if !toast_area.intersects(layout.live) {
                self.scene = Some(Scene {
                    screen_area: area,
                    typing_area: layout.text,
                    track_area: layout.track,
                    theme_revision: theme.revision(),
                    toasts: shown_toasts,
                });
            }
        }
    }

    /// Works out how the screen looks if the next key is the right one. See `Screen::prepare_echo`
    pub fn prepare_echo(&self, screen: &mut Screen, app: &App) {
        let is_text_visible = match self.last {
            Some(moment) if moment.stage == Stage::Typing => self.scene.is_some(),
            Some(moment) => moment.stage == Stage::Idle && !app.is_anything_open(),
            None => false,
        };
        if is_text_visible
            && let Some(theme) = &self.shown_theme
            && let Some(letter) = typing_area::next_letter(app)
        {
            screen.prepare_echo(letter, Ink::new(theme.fg()));
        }
    }

    /// Whether it is time to go on with an animation
    pub fn is_frame_due(&self, now: Instant) -> bool {
        self.next_frame_at.is_some_and(|at| at <= now)
    }

    /// None if nothing is moving
    pub fn time_to_next_frame(&self, now: Instant) -> Option<Duration> {
        Some(self.next_frame_at?.saturating_duration_since(now))
    }

    /// Starts the animations that go with what happened since the last frame
    fn notice_changes(&mut self, app: &App, theme: &Theme, now: Instant) {
        let moment = Moment {
            stage: if app.tracker.is_complete() {
                Stage::Results
            } else if app.tracker.is_idle() {
                Stage::Idle
            } else {
                Stage::Typing
            },
            test_id: app.test_id(),
            theme_revision: theme.revision(),
            is_record_beaten: app.record.is_some_and(|record| record.is_beaten()),
        };
        // there is no reason to wait for the very first frame
        let Some(last) = self.last.replace(moment) else {
            return;
        };
        if !self.is_animated || app.config.should_hide_animations() {
            for animation in [
                &mut self.recolor,
                &mut self.focus,
                &mut self.appear,
                &mut self.reveal,
                &mut self.celebrate,
            ] {
                animation.stop();
            }
            return;
        }

        if last.theme_revision != moment.theme_revision {
            // whoever holds a key in the list wants to see the themes, and not a mix of them
            let is_in_a_hurry = self
                .recolored_at
                .replace(now)
                .is_some_and(|at| now.saturating_duration_since(at) < motion::RECOLOR);
            if is_in_a_hurry {
                self.recolor.stop();
            } else {
                self.old_theme = self.shown_theme.take();
                self.recolor.start(now, motion::RECOLOR);
            }
        }
        if last.stage != moment.stage || last.test_id != moment.test_id {
            self.reveal.stop();
            self.celebrate.stop();
            match moment.stage {
                Stage::Idle => {
                    self.appear.start(now, motion::APPEAR);
                    if last.stage != Stage::Idle {
                        self.focus.start(now, motion::FOCUS);
                    }
                }
                Stage::Typing => {
                    self.appear.stop();
                    self.focus.start(now, motion::FOCUS);
                }
                Stage::Results => {
                    self.focus.stop();
                    self.reveal.start(now, motion::REVEAL);
                }
            }
        }
        if moment.is_record_beaten && !last.is_record_beaten {
            self.celebrate.start(now, motion::CELEBRATE);
        }
    }

    fn view(&mut self, now: Instant) -> View {
        let focused = ease_out(self.focus.progress(now));
        let is_typing = self
            .last
            .is_some_and(|moment| moment.stage == Stage::Typing);
        View {
            surroundings: if is_typing { 1.0 - focused } else { focused },
            text: ease_out(self.appear.progress(now)),
            reveal: self.reveal.progress(now),
            // the last frame has none, or the pieces would stay there in the color of the background
            confetti: Some(self.celebrate.progress(now)).filter(|progress| *progress < 1.0),
        }
    }
}

/// Draws all of it and returns the part that is covered by notifications
fn draw_ui(frame: &mut Frame, app: &mut App, theme: &Theme, view: &View) -> Rect {
    let area = frame.area();
    fill(frame, area, theme.bg());

    // that's what she said
    if layout::is_too_smol(area) {
        render_size_warning(frame, theme);
        return Rect::ZERO;
    }

    let has_overlay = app.modal.is_some()
        || app.leaderboard.is_some()
        || app.stats.is_some()
        || app.menu.is_open();
    let behind;
    let screen_theme = if has_overlay {
        behind = theme.faded(BEHIND_OVERLAY);
        &behind
    } else {
        theme
    };
    if app.tracker.is_complete() {
        let layout = create_results_layout(area);
        results::render(frame, app, screen_theme, layout, view.reveal);
        if let Some(progress) = view.confetti
            && !has_overlay
        {
            confetti::render(frame, theme, progress);
        }
    } else {
        render_test_screen(frame, app, screen_theme, view, !has_overlay);
    }

    if let Some(modal) = &app.modal {
        modal_dialog::render(frame, modal, theme, area);
    } else if app.leaderboard.is_some() {
        leaderboard::render(frame, app, theme, area);
    } else if let Some(stats) = &app.stats {
        stats::render(frame, stats, theme, area);
    } else if app.menu.is_open() {
        picker::render(frame, app, theme, area);
    }
    if app.config.should_hide_notifications() {
        return Rect::ZERO;
    }
    toasts::render(frame, theme, area)
}

/// Renders the text to type, and around it everything that is only there when nobody types:
///
///  ------------------------
/// |  <title>     <streak>  |
/// |  <mode_bar>            |
/// |                        |
/// |  <language>  <against> |
/// |  <typing_area>         |
/// |                        |
/// |  <race_track>          |
/// |                        |
/// |  <footer>              |
///  ------------------------
///
/// If the screen is small then those go first.
fn render_test_screen(
    frame: &mut Frame,
    app: &mut App,
    theme: &Theme,
    view: &View,
    has_cursor: bool,
) {
    let layout = create_main_layout(frame.area(), app.config.current_line_count());
    if view.surroundings > 0.0 {
        let theme = theme.faded(1.0 - view.surroundings);
        if let Some(area) = layout.title {
            title::render(frame, app, &theme, area);
        }
        if let Some(area) = layout.mode_bar {
            mode_bar::render(frame, &app.config, &theme, area);
        }
        if let Some(area) = layout.hints {
            footer::render(frame, app, &theme, area);
        }
    }

    let theme = theme.faded(1.0 - view.text);
    let cursor = typing_area::render(frame, app, &theme, layout.text);
    race_track::render(frame, app, &theme, layout.track);
    if let Some(cursor) = cursor
        && has_cursor
    {
        frame.set_cursor_position(cursor);
    }
}

fn render_size_warning(frame: &mut Frame, theme: &Theme) {
    let area = frame.area();
    if area.height < 2 || area.width < 1 {
        return;
    }
    let (warning, width) =
        size_warning::create_size_warning_element(theme, area.height, area.width);
    frame.render_widget(warning, layout::centered_rect(width, 2, area));
}
