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
    variants::ResultsVariant,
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
        let show_notifications =
            !app.config.should_hide_notifications() && notifications::has_any();
        let unobstructed = !app.is_anything_open();
        let is_only_typing = unobstructed && app.tracker.is_typing() && !show_notifications;

        let due = self.is_frame_due(now);
        if is_only_typing
            && let Some(scene) = self.scene
            && scene.screen_area == screen.area()
            && self.last.is_some_and(|last| {
                last.theme_revision == theme.revision() && last.test_id == app.test_id()
            })
            && (!due || self.can_redraw_controls(app))
        {
            if due {
                let layout = scene.layout;
                let faded = self.view(now).surroundings;
                screen.draw_rows(
                    &[
                        layout.title,
                        layout.mode_bar.unwrap_or_default(),
                        layout.hints,
                    ],
                    theme.bg(),
                    |frame| render_surroundings(frame, app, &theme, layout, faded),
                );
                self.next_frame_at = self
                    .focus
                    .is_running()
                    .then(|| now + motion::FRAME_INTERVAL);
            }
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
        let area = screen.area();
        // Ordinary results line up with the test. Only confetti and Neofetch can
        // reach past its edges, even when the title and shortcuts are visible.
        let wide_results = app.tracker.is_complete()
            && (view.confetti.is_some()
                || app.config.current_results_variant() == ResultsVariant::Neofetch);
        let region = if unobstructed && !wide_results && !layout::is_too_smol(area) {
            let bounds = layout::content_bounds(area);
            if show_notifications && !toasts::fits_below(area.bottom() - bounds.bottom()) {
                area
            } else {
                bounds
            }
        } else {
            area
        };
        screen.draw_in(region, shown_theme.bg(), |frame| {
            test = draw_ui(frame, app, &shown_theme, &view, show_notifications);
        });
        let is_animated = !app.config.should_hide_animations();
        let variant = is_animated.then(|| app.shown_cursor_variant());
        screen.set_caret_look(variant, shown_theme.main());
        self.shown_theme = Some(shown_theme);

        let is_moving = self.focus.is_running() || self.other_animation_is_running();
        self.next_frame_at = is_moving.then(|| now + motion::FRAME_INTERVAL);

        self.scene = test.filter(|_| is_only_typing).map(|layout| Scene {
            screen_area: area,
            layout,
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

    /// A focus fade only affects the rows surrounding the text. Every other animation
    /// and the final frame after a slow write need a complete redraw.
    fn can_redraw_controls(&self, app: &App) -> bool {
        self.focus.is_running()
            && !app.config.should_hide_animations()
            && !self.other_animation_is_running()
    }

    fn other_animation_is_running(&self) -> bool {
        [
            &self.recolor,
            &self.appear,
            &self.reveal,
            &self.celebrate,
            &self.glint,
        ]
        .into_iter()
        .any(Animation::is_running)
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
fn draw_ui(
    frame: &mut Frame,
    app: &mut App,
    theme: &Theme,
    view: &View,
    show_notifications: bool,
) -> Option<AppLayout> {
    let area = frame.area();

    if layout::is_too_smol(area) {
        size_warning::render(frame, theme);
        return None;
    }

    // there is so much to see that it needs the whole screen
    if app.stats.is_some() {
        let hints = stats::render(frame, app, theme, area);
        if show_notifications {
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
    if show_notifications {
        toasts::render(frame, theme, hints);
    }
    test
}

fn render_surroundings(
    frame: &mut Frame,
    app: &App,
    theme: &Theme,
    layout: AppLayout,
    surroundings: f64,
) {
    if surroundings > 0.0 {
        let theme = theme.faded(1.0 - surroundings);
        title::render(frame, app, &theme, layout.title, 1.0);
        if let Some(area) = layout.mode_bar {
            mode_bar::render(frame, app, &theme, area);
        }
        footer::render(frame, app, &theme, layout.hints);
    }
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
    render_surroundings(frame, app, theme, layout, view.surroundings);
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
    use crate::config::{Config, Mode};

    #[test]
    fn normal_results_reuse_the_stage_but_wider_effects_get_the_whole_window() {
        let mut screen = Screen::for_terminal(250, 80);
        let window = screen.area();
        let mut renderer = Renderer::new(true);
        let mut app = App::new(&Config::default());
        app.type_char('a');
        app.tracker.complete();
        let now = Instant::now();
        for variant in [
            ResultsVariant::Graph,
            ResultsVariant::Minimal,
            ResultsVariant::Banner,
        ] {
            app.config.change_results_variant(variant);
            renderer.render_at(&mut screen, &mut app, now);
            assert_eq!(screen.buffer().area, layout::content_bounds(window));
        }
        renderer.celebrate.start(now, motion::CELEBRATE);
        renderer.render_at(&mut screen, &mut app, now);
        assert_eq!(screen.buffer().area, window);
        renderer.render_at(&mut screen, &mut app, now + motion::CELEBRATE);
        assert_eq!(screen.buffer().area, layout::content_bounds(window));
        app.config.change_results_variant(ResultsVariant::Neofetch);
        renderer.render_at(&mut screen, &mut app, now + motion::CELEBRATE);
        assert_eq!(screen.buffer().area, window);
    }

    #[test]
    fn a_restart_and_new_input_in_the_same_frame_start_a_fresh_fade() {
        let mut screen = Screen::for_terminal(120, 40);
        let mut renderer = Renderer::new(true);
        let mut app = App::new(&Config::default());
        let start = Instant::now();
        renderer.render_at(&mut screen, &mut app, start);
        app.type_char('a');
        renderer.render_at(&mut screen, &mut app, start);
        app.redo().unwrap();
        app.type_char('b');
        let next = start + Duration::from_millis(1);
        assert!(!renderer.is_frame_due(next));
        renderer.render_at(&mut screen, &mut app, next);
        assert_eq!(
            renderer.time_to_next_frame(next),
            Some(motion::FRAME_INTERVAL)
        );
        assert_eq!(renderer.last.unwrap().test_id, app.test_id());
    }

    #[test]
    fn fading_only_the_controls_matches_full_frames() {
        let mut config = Config::default();
        let words = "a 日語 small words ö 😀 chase one two three four five six";
        config
            .change_mode(Mode::with_words(words.split_whitespace().count()))
            .unwrap();
        config.cli.words = Some(words.to_string());
        for (width, height) in [(35, 8), (42, 12), (80, 24), (120, 40), (250, 80)] {
            let mut screens = [
                Screen::for_terminal(width, height),
                Screen::new(width, height),
            ];
            let mut apps = [App::new(&config), App::new(&config)];
            let mut renderers = [Renderer::new(true), Renderer::new(true)];
            let mut terminals = [
                vt100::Parser::new(height, width, 0),
                vt100::Parser::new(height, width, 0),
            ];
            let start = Instant::now();
            for step in 0..=25 {
                match step {
                    20 | 23 => notifications::explain("A notification outside the typing area"),
                    24 => notifications::explain("A longer message. ".repeat(20)),
                    21 | 25 => notifications::clear_notifications(),
                    _ => {}
                }
                for idx in 0..2 {
                    let app = &mut apps[idx];
                    match step {
                        1 => app.type_char('a'),
                        2 => app.type_char(' '),
                        3 => app.type_char('日'),
                        5 => app.type_char('x'),
                        6 => app.handler.handle_backspace(app).unwrap(),
                        8 => app.type_char('語'),
                        11 => app.type_char(' '),
                        13 => app.handler.handle_command_palette_open(app).unwrap(),
                        14 => app.handler.handle_palette_close(app).unwrap(),
                        15 => app.type_char('s'),
                        16 => {
                            screens[idx].resize(89, 27);
                            terminals[idx].screen_mut().set_size(27, 89);
                        }
                        17 => app.type_char('m'),
                        18 => app.tracker.toggle_pause(),
                        19 => app.tracker.toggle_pause(),
                        22 => {
                            screens[idx].resize(120, 40);
                            terminals[idx].screen_mut().set_size(40, 120);
                        }
                        _ => {}
                    }
                    if idx == 1 {
                        renderers[idx].scene = None;
                    }
                    let now = start + Duration::from_millis(step * 17);
                    renderers[idx].render_at(&mut screens[idx], app, now);
                    let mut bytes = Vec::new();
                    screens[idx].flush(&mut bytes).unwrap();
                    terminals[idx].process(&bytes);
                }
                let actual = terminals[0].screen();
                let expected = terminals[1].screen();
                assert_eq!(actual.cursor_position(), expected.cursor_position());
                assert_eq!(actual.hide_cursor(), expected.hide_cursor());
                for pos in screens[0].area().positions() {
                    assert_eq!(
                        actual.cell(pos.y, pos.x),
                        expected.cell(pos.y, pos.x),
                        "{width}x{height} step {step} at {pos:?}",
                    );
                }
            }
        }
    }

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
        let mut app = App::new(&Config::default());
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
