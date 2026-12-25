//! Animations. Each of them is over after a fraction of a second, and then nothing moves until
//! somebody presses a key.
//!
//! What a frame looks like only depends on how much time went by. So a slow terminal gets fewer
//! frames, not a longer animation, and there is nothing to keep track of from one to the next.
//! Nobody has to wait for an animation either: keys work as if it was over already.

use std::time::{Duration, Instant};

/// Time between two frames while something moves
pub const FRAME_INTERVAL: Duration = Duration::from_micros(16_667);

/// Everything around the text gives way to it when a test starts, and comes back after it
pub const FOCUS: Duration = Duration::from_millis(180);
/// The text of a new test appears
pub const APPEAR: Duration = Duration::from_millis(140);
/// One theme turns into another one
pub const RECOLOR: Duration = Duration::from_millis(160);
/// The results count up. Keys are ignored for almost as long after a test, see `handle_debounce`
pub const REVEAL: Duration = Duration::from_millis(650);
/// Confetti for a new personal best
pub const CELEBRATE: Duration = Duration::from_millis(1800);

/// Something that started at some point and takes a while
#[derive(Debug, Default, Clone, Copy)]
pub struct Animation {
    running: Option<(Instant, Duration)>,
}

impl Animation {
    pub fn start(&mut self, now: Instant, duration: Duration) {
        self.running = Some((now, duration));
    }

    pub fn stop(&mut self) {
        self.running = None;
    }

    pub const fn is_running(&self) -> bool {
        self.running.is_some()
    }

    /// Goes from 0 to 1 at an even pace. It is 1 if there is nothing to animate.
    ///
    /// The animation counts as running until this returned 1, so there always is a last frame.
    pub fn progress(&mut self, now: Instant) -> f64 {
        let Some((start, duration)) = self.running else {
            return 1.0;
        };
        let progress = now.saturating_duration_since(start).as_secs_f64() / duration.as_secs_f64();
        if progress >= 1.0 {
            self.stop();
        }
        progress.min(1.0)
    }
}

/// Starts fast and slows down towards the end
pub fn ease_out(progress: f64) -> f64 {
    1.0 - (1.0 - progress.clamp(0.0, 1.0)).powi(3)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_animation_ends_with_a_complete_frame() {
        let start = Instant::now();
        let mut animation = Animation::default();
        assert_eq!(animation.progress(start), 1.0);
        assert!(!animation.is_running());

        animation.start(start, Duration::from_millis(100));
        assert_eq!(animation.progress(start), 0.0);
        assert_eq!(animation.progress(start + Duration::from_millis(50)), 0.5);
        assert!(animation.is_running());
        assert_eq!(animation.progress(start + Duration::from_secs(1)), 1.0);
        assert!(!animation.is_running());
    }

    #[test]
    fn test_ease_out() {
        assert_eq!(ease_out(0.0), 0.0);
        assert_eq!(ease_out(1.0), 1.0);
        assert!(ease_out(0.5) > 0.5);
    }
}
