use crate::{
    app::App,
    notifications,
    theme::{self, Theme},
    tui::{
        components::{
            confetti, leaderboard, modal_dialog, mode_bar, notifications as toasts, picker,
            race_track, results, size_warning, stats, title, typing_area,
        },
        helpers::{Hint, fill, render_hints},
        layout::{self, create_main_layout, create_results_layout},
        motion::{self, Animation, ease_out},
        screen::{Frame, Ink, Screen},
    },
};
use ratatui::layout::Rect;
use std::time::{Duration, Instant};

/// How much of everything else is gone while a menu or something like that is open
const BEHIND_OVERLAY: f64 = 0.85;

const IDLE_HINTS: [Hint; 6] = [
    Hint::new("tab", "restart"),
    Hint::new("esc", "menu"),
    Hint::new("←→", "length"),
    Hint::new("↑↓", "mode"),
    Hint::new("ctrl+r", "race"),
    Hint::new("ctrl+c", "quit"),
];

/// Identifies what is on the screen apart from the text to type. As long as it stays the same,
/// updating the typing area is all it takes to get from one frame to the next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Scene {
    screen_area: Rect,
    typing_area: Rect,
    track_area: Rect,
    theme_revision: u64,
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
    /// There is something to show that takes a frame, but there was none since then
    needs_frame: bool,
    recolor: Animation,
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

    /// Returns false if it did not take a complete frame
    pub fn render_at(&mut self, screen: &mut Screen, app: &mut App, now: Instant) -> bool {
        let is_frame = self.is_frame_due(now) || !self.render_changes(screen, app);
        if is_frame {
            self.render_frame(screen, app, now);
        }
        is_frame
    }

    /// The same for when there can not be a frame now. If it takes one then that is due from now on,
    /// and nothing else is shown before it
    pub fn render_without_frame(&mut self, screen: &mut Screen, app: &mut App) {
        self.needs_frame = self.needs_frame || !self.render_changes(screen, app);
    }

    /// Whether what is on the screen is out of date
    pub const fn needs_frame(&self) -> bool {
        self.needs_frame
    }

    pub const fn request_frame(&mut self) {
        self.needs_frame = true;
    }

    /// Brings the screen up to date if nothing but the text and the race changed. Returns false if
    /// that is not enough
    fn render_changes(&mut self, screen: &mut Screen, app: &mut App) -> bool {
        let theme = theme::current_theme();
        let scene = self.scene.filter(|scene| {
            is_only_typing(app)
                && scene.screen_area == screen.area()
                && scene.theme_revision == theme.revision()
        });
        let Some(scene) = scene else {
            return false;
        };
        screen.patch(|patch| {
            let cursor = typing_area::render_changes(patch, app, &theme, scene.typing_area);
            race_track::render_changes(patch, app, &theme, scene.track_area);
            cursor
        });
        true
    }

    fn render_frame(&mut self, screen: &mut Screen, app: &mut App, now: Instant) {
        self.needs_frame = false;
        let theme = theme::current_theme();
        self.notice_changes(app, &theme, now);
        let recolored = ease_out(self.recolor.progress(now));
        let shown_theme = match &self.old_theme {
            Some(old) if recolored < 1.0 => old.blend(&theme, recolored),
            _ => theme.as_ref().clone(),
        };
        let view = self.view(now);
        screen.draw(|frame| draw_ui(frame, app, &shown_theme, &view));
        screen.set_terminal_colors(shown_theme.main(), shown_theme.bg());
        let is_animated = !app.config.should_hide_animations();
        let variant = is_animated.then(|| app.shown_cursor_variant());
        screen.set_caret_look(variant, shown_theme.main());
        self.shown_theme = Some(shown_theme);

        let is_moving = [
            &self.recolor,
            &self.focus,
            &self.appear,
            &self.reveal,
            &self.celebrate,
        ]
        .into_iter()
        .any(Animation::is_running);
        self.next_frame_at = is_moving.then(|| now + motion::FRAME_INTERVAL);

        let area = screen.area();
        self.scene = (is_only_typing(app) && !layout::is_too_smol(area)).then(|| {
            let layout = create_main_layout(area, app.config.current_line_count());
            Scene {
                screen_area: area,
                typing_area: layout.text,
                track_area: layout.track,
                theme_revision: theme.revision(),
            }
        });
    }

    /// Works out how the screen looks if the next key is the right one. See `Screen::prepare_echo`
    pub fn prepare_echo(&self, screen: &mut Screen, app: &App) {
        let is_text_visible = match self.last {
            Some(moment) if moment.stage == Stage::Typing => self.scene.is_some(),
            Some(moment) => moment.stage == Stage::Idle && !app.is_anything_open(),
            None => false,
        } && !self.needs_frame;
        if is_text_visible && let Some(letter) = typing_area::next_letter(app) {
            screen.prepare_echo(letter, Ink::new(theme::current_theme().fg()));
        }
    }

    /// Whether something is not on the screen yet, or it is time to go on with an animation
    pub fn is_frame_due(&self, now: Instant) -> bool {
        self.needs_frame || self.next_frame_at.is_some_and(|at| at <= now)
    }

    /// None if nothing is moving
    pub fn time_to_next_frame(&self, now: Instant) -> Option<Duration> {
        if self.needs_frame {
            return Some(Duration::ZERO);
        }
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
            self.old_theme = self.shown_theme.take();
            self.recolor.start(now, motion::RECOLOR);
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

fn is_only_typing(app: &App) -> bool {
    app.tracker.is_typing() && !app.is_anything_open() && !notifications::has_any()
}

fn draw_ui(frame: &mut Frame, app: &mut App, theme: &Theme, view: &View) {
    let area = frame.area();
    fill(frame, area, theme.bg());

    // that's what she said
    if layout::is_too_smol(area) {
        render_size_warning(frame, theme);
        return;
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
    if !app.config.should_hide_notifications() {
        toasts::render(frame, theme, area);
    }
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
/// |  <hints>               |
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
            let cap = theme.surface();
            render_hints(frame, area, &theme, cap, &IDLE_HINTS);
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
