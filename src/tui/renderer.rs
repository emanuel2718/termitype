use crate::{
    app::App,
    notifications,
    theme::{self, Theme},
    tui::{
        components::{
            confetti, footer, leaderboard, modal_dialog, mode_bar, notifications as toasts,
            palette, picker, race_track, results, size_warning, stats, title, typing_area,
        },
        helpers::{fill, put_centered, wrap_text},
        layout::{self, AppLayout, create_main_layout, create_results_layout},
        motion::{self, Animation, ease_out},
        screen::{Frame, Ink, Screen},
    },
};
use ratatui::layout::Rect;
use std::io::{self, Write};
use std::time::{Duration, Instant};

/// How much of everything else is gone while a menu or something like that is open
const BEHIND_OVERLAY: f64 = 0.85;

/// Identifies what is on the screen apart from the text to type. As long as it stays the same,
/// updating the typing area is all it takes to get from one frame to the next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Scene {
    screen_area: Rect,
    layout: AppLayout,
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
    earned_badge: bool,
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
    glint: f64,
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
    glint: Animation,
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

    /// If the terminal took a whole frame just to accept the previous one, send
    /// the finished scene next. Don't time writes on the ordinary typing path.
    pub(crate) fn flush(&mut self, screen: &mut Screen, output: &mut impl Write) -> io::Result<()> {
        if self.next_frame_at.is_none() {
            return screen.flush(output);
        }
        let start = Instant::now();
        screen.flush(output)?;
        if start.elapsed() >= motion::FRAME_INTERVAL {
            self.stop_animations();
            // One more draw removes the confetti and completes any fades.
            self.next_frame_at = Some(start);
        }
        Ok(())
    }

    fn stop_animations(&mut self) {
        self.recolor.stop();
        self.focus.stop();
        self.appear.stop();
        self.reveal.stop();
        self.celebrate.stop();
        self.glint.stop();
    }

    pub(crate) fn render_saving(screen: &mut Screen) {
        let theme = theme::current_theme();
        screen.draw(|frame| {
            let area = frame.area();
            fill(frame, area, theme.bg());
            let message = "Waiting for the database. Quit again to leave without saving.";
            let lines = wrap_text(message, area.width.max(1));
            let top = area.y + area.height.saturating_sub(lines.len() as u16) / 2;
            for (y, line) in (top..area.bottom()).zip(lines) {
                put_centered(frame, Rect { y, ..area }, &line, theme.warning());
            }
        });
    }

    pub fn render_at(&mut self, screen: &mut Screen, app: &mut App, now: Instant) {
        let theme = theme::current_theme();
        let is_only_typing =
            app.tracker.is_typing() && !app.is_anything_open() && !notifications::has_any();

        if is_only_typing
            && !self.is_frame_due(now)
            && let Some(scene) = self.scene
            && scene.screen_area == screen.area()
            && scene.theme_revision == theme.revision()
        {
            screen.patch(|patch| {
                let cursor = typing_area::render_changes(patch, app, &theme, scene.layout);
                race_track::render_changes(patch, app, &theme, scene.layout.track);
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
        screen.set_terminal_colors(shown_theme.main(), shown_theme.bg());
        let mut test = None;
        screen.draw(|frame| test = draw_ui(frame, app, &shown_theme, &view));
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
            &self.glint,
        ]
        .into_iter()
        .any(Animation::is_running);
        self.next_frame_at = is_moving.then(|| now + motion::FRAME_INTERVAL);

        self.scene = test.filter(|_| is_only_typing).map(|layout| Scene {
            screen_area: screen.area(),
            layout,
            theme_revision: theme.revision(),
        });
    }

    /// Works out how the screen looks if the next key is the right one. See `Screen::prepare_echo`
    pub fn prepare_echo(&self, screen: &mut Screen, app: &App) {
        let is_text_visible = match self.last {
            Some(moment) if moment.stage == Stage::Typing => self.scene.is_some(),
            Some(moment) => moment.stage == Stage::Idle && !app.is_anything_open(),
            None => false,
        };
        if is_text_visible && let Some(letter) = typing_area::next_letter(app) {
            screen.prepare_echo(letter, Ink::new(theme::current_theme().fg()));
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
            earned_badge: !app.badges.result.unlocked.is_empty(),
        };
        // there is no reason to wait for the very first frame
        let Some(last) = self.last.replace(moment) else {
            return;
        };
        if !self.is_animated || app.config.should_hide_animations() {
            self.stop_animations();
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
            self.glint.stop();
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
        if moment.earned_badge && !last.earned_badge {
            self.glint.start(now, motion::REVEAL);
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
            glint: self.glint.progress(now),
            // the last frame has none, or the pieces would stay there in the color of the background
            confetti: Some(self.celebrate.progress(now)).filter(|progress| *progress < 1.0),
        }
    }
}

/// Keep the layout that was actually drawn for subsequent incremental updates.
fn draw_ui(frame: &mut Frame, app: &mut App, theme: &Theme, view: &View) -> Option<AppLayout> {
    let area = frame.area();
    fill(frame, area, theme.bg());

    if layout::is_too_smol(area) {
        size_warning::render(frame, theme);
        return None;
    }

    // there is so much to see that it needs the whole screen
    if app.stats.is_some() {
        let hints = stats::render(frame, app, theme, area);
        if !app.config.should_hide_notifications() {
            toasts::render(frame, theme, hints);
        }
        return None;
    }

    let has_overlay = app.modal.is_some()
        || app.leaderboard.is_some()
        || app.menu.is_open()
        || app.palette.is_some();
    // the test itself is the best place to see what a theme looks like
    let is_theme_shown = app.palette.is_some() && theme::is_using_preview_theme();
    let behind;
    let screen_theme = if has_overlay && !is_theme_shown {
        behind = theme.faded(BEHIND_OVERLAY);
        &behind
    } else {
        theme
    };
    let (hints, test) = if app.tracker.is_complete() {
        let layout = create_results_layout(area);
        results::render(frame, app, screen_theme, layout, view.reveal, view.glint);
        if let Some(progress) = view.confetti
            && !has_overlay
        {
            confetti::render(frame, theme, progress);
        }
        (Some(layout.hints), None)
    } else {
        let test = render_test_screen(frame, app, screen_theme, view, !has_overlay);
        (Some(test.hints), Some(test))
    };

    if let Some(modal) = &app.modal {
        modal_dialog::render(frame, modal, theme, area);
    } else if app.leaderboard.is_some() {
        leaderboard::render(frame, app, theme, area);
    } else if app.palette.is_some() {
        palette::render(frame, app, theme, area);
    } else if app.menu.is_open() {
        picker::render(frame, app, theme, area);
    }
    if !app.config.should_hide_notifications() {
        toasts::render(frame, theme, hints);
    }
    test
}

/// Renders the text to type and the surrounding controls that disappear during a test.
///
/// ```text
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
/// ```
///
/// If the screen is small then those go first.
fn render_test_screen(
    frame: &mut Frame,
    app: &mut App,
    theme: &Theme,
    view: &View,
    has_cursor: bool,
) -> AppLayout {
    let lines = typing_area::visible_lines(
        &app.tracker,
        app.config.current_line_count(),
        layout::stage(frame.area()).width,
    );
    // The race can arrive one frame later, after the history lookup.
    let has_track = !app.is_practice() && app.config.current_opponent().has_track();
    let layout = create_main_layout(frame.area(), lines, has_track);
    if view.surroundings > 0.0 {
        let theme = theme.faded(1.0 - view.surroundings);
        title::render(frame, app, &theme, layout.title, 1.0);
        if let Some(area) = layout.mode_bar {
            mode_bar::render(frame, app, &theme, area);
        }
        footer::render(frame, app, &theme, layout.hints);
    }

    let theme = theme.faded(1.0 - view.text);
    let cursor = typing_area::render(frame, app, &theme, layout);
    race_track::render(frame, app, &theme, layout.track);
    if let Some(cursor) = cursor
        && has_cursor
    {
        frame.set_cursor_position(cursor);
    }
    layout
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_blocked_frame_leaves_one_final_draw_and_no_more_animation() {
        struct SlowWriter;

        impl Write for SlowWriter {
            fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
                std::thread::sleep(motion::FRAME_INTERVAL);
                Ok(bytes.len())
            }

            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }

        let mut screen = Screen::new(80, 24);
        let mut app = App::new(&crate::config::Config::default());
        let mut renderer = Renderer::new(true);
        renderer.render(&mut screen, &mut app);
        let start = Instant::now();
        renderer.reveal.start(start, motion::REVEAL);
        renderer.celebrate.start(start, motion::CELEBRATE);
        renderer.glint.start(start, motion::REVEAL);
        renderer.next_frame_at = Some(start + motion::FRAME_INTERVAL);
        renderer.flush(&mut screen, &mut SlowWriter).unwrap();
        assert!(renderer.is_frame_due(Instant::now()));
        let view = renderer.view(Instant::now());
        assert_eq!(view.reveal, 1.0);
        assert_eq!(view.glint, 1.0);
        assert!(view.confetti.is_none());
        renderer.render(&mut screen, &mut app);
        assert_eq!(renderer.time_to_next_frame(Instant::now()), None);
    }
}
