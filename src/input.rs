use crate::{
    actions::Action,
    keymap::{Key, KeyMap, keymap},
};
use crossterm::event::{KeyCode, KeyEvent};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputContext {
    Idle,
    Typing,
    Completed,
    Modal,
    Menu {
        searching: bool,
    },
    Leaderboard,
    Stats,
    /// The command palette
    Palette,
}

pub struct Input {
    keymap: &'static KeyMap,
    last_esc_time: Option<Instant>,
}

impl Default for Input {
    fn default() -> Self {
        Self {
            keymap: keymap(),
            last_esc_time: None,
        }
    }
}

#[derive(Debug, PartialEq)]
pub struct InputResult {
    pub action: Action,
    pub skip_debounce: bool,
}

impl Input {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn handle(&mut self, event: KeyEvent, ctx: InputContext) -> InputResult {
        self.handle_with_clock(event, ctx, Instant::now)
    }

    fn handle_with_clock(
        &mut self,
        event: KeyEvent,
        ctx: InputContext,
        now: impl FnOnce() -> Instant,
    ) -> InputResult {
        // A dual-role Caps Lock on Linux can send two consecutive Esc events for one tap.
        if event.code == KeyCode::Esc {
            let now = now();
            if let Some(last) = self.last_esc_time
                && now.duration_since(last) < Duration::from_millis(20)
            {
                return Self::wrap_input_result(Action::NoOp, false);
            }
            self.last_esc_time = Some(now);
        } else {
            // Queued keys may arrive together. An intervening key rules out a duplicate.
            self.last_esc_time = None;
        }

        let key = Key::from(&event);
        if let Some(action) = self.keymap.get(key, ctx) {
            // nobody types this by accident after the end of a test, unless it is a letter. Those who
            // are used to press enter after a restart can go on doing so, as it does nothing then
            let skip_debounce = matches!(action, Action::Quit | Action::Restart) && !key.is_text();
            return Self::wrap_input_result(action.clone(), skip_debounce);
        }

        let action = match (event.code, ctx) {
            (KeyCode::Char(chr), _) if key.is_text() => match ctx {
                InputContext::Idle | InputContext::Typing => Action::Input(chr),
                InputContext::Menu { searching: false } => Action::MenuShortcut(chr),
                InputContext::Menu { searching: true } => Action::MenuUpdateSearch(chr.to_string()),
                InputContext::Modal => Action::ModalInput(chr),
                InputContext::Palette => Action::PaletteInput(chr),
                InputContext::Completed | InputContext::Leaderboard | InputContext::Stats => {
                    Action::NoOp
                }
            },
            _ => Action::NoOp,
        };
        Self::wrap_input_result(action, false)
    }

    /// Creates an InputResult with the given action and debounce skip flag.
    ///
    /// # Args
    /// * action - The action to return.
    /// * skip_debounce - Whether to skip debouncing or not in the main loop.
    fn wrap_input_result(action: Action, skip_debounce: bool) -> InputResult {
        InputResult {
            action,
            skip_debounce,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::menu::{MenuContext, MenuMotion};
    use crossterm::event::KeyModifiers;

    fn create_event(mods: KeyModifiers, code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, mods)
    }

    #[test]
    fn test_quit_sequence() {
        let mut input = Input::new();
        let event = create_event(KeyModifiers::CONTROL, KeyCode::Char('c'));
        let result = input.handle(event, InputContext::Idle);

        assert_eq!(result.action, Action::Quit);
    }

    #[test]
    fn test_quitting_is_never_ignored() {
        let mut input = Input::new();
        for ctx in [
            InputContext::Idle,
            InputContext::Typing,
            InputContext::Completed,
            InputContext::Modal,
            InputContext::Menu { searching: false },
            InputContext::Menu { searching: true },
            InputContext::Leaderboard,
            InputContext::Stats,
            InputContext::Palette,
        ] {
            for key in ['c', 'z'] {
                let event = create_event(KeyModifiers::CONTROL, KeyCode::Char(key));
                let result = input.handle(event, ctx);
                assert_eq!(result.action, Action::Quit);
                assert!(result.skip_debounce, "ctrl+{key} in {ctx:?}");
            }
        }
        // this one may still belong to the test that just ended
        let event = create_event(KeyModifiers::NONE, KeyCode::Char('q'));
        assert!(!input.handle(event, InputContext::Completed).skip_debounce);
    }

    #[test]
    fn test_is_typing_input() {
        let mut input = Input::new();

        let typing_event = create_event(KeyModifiers::NONE, KeyCode::Char('c'));
        for ctx in [InputContext::Idle, InputContext::Typing] {
            let result = input.handle(typing_event, ctx);
            assert_eq!(result.action, Action::Input('c'));
        }

        // should be a quit sequence
        let non_typing_event = create_event(KeyModifiers::CONTROL, KeyCode::Char('c'));
        assert_eq!(
            input.handle(non_typing_event, InputContext::Typing).action,
            Action::Quit
        );
    }

    #[test]
    fn test_tab_restarts() {
        let mut input = Input::new();
        let tab = create_event(KeyModifiers::NONE, KeyCode::Tab);
        let enter = create_event(KeyModifiers::NONE, KeyCode::Enter);
        for ctx in [
            InputContext::Idle,
            InputContext::Typing,
            InputContext::Completed,
        ] {
            let result = input.handle(tab, ctx);
            assert_eq!(result.action, Action::Restart);
            assert!(result.skip_debounce);
            // out of habit, but one restart is enough
            assert_eq!(input.handle(enter, ctx).action, Action::NoOp);
        }
        let menu = InputContext::Menu { searching: false };
        assert_eq!(input.handle(tab, menu).action, Action::NoOp);
    }

    #[test]
    fn test_typing_input_action() {
        let mut input = Input::new();
        let event = create_event(KeyModifiers::NONE, KeyCode::Char('a'));
        let result = input.handle(event, InputContext::Typing);
        assert_eq!(result.action, Action::Input('a'));
    }

    #[test]
    fn test_menu_shortcut() {
        let mut input = Input::new();
        let event = create_event(KeyModifiers::NONE, KeyCode::Char('s'));
        let result = input.handle(event, InputContext::Menu { searching: false });
        assert_eq!(result.action, Action::MenuShortcut('s'));
    }

    /// Somebody who presses ctrl+o in a menu does not mean the entry with an o
    #[test]
    fn test_letters_with_ctrl_or_alt_are_not_letters() {
        let mut input = Input::new();
        for modifier in [KeyModifiers::CONTROL, KeyModifiers::ALT] {
            let event = create_event(modifier, KeyCode::Char('o'));
            for ctx in [
                InputContext::Typing,
                InputContext::Modal,
                InputContext::Menu { searching: false },
                InputContext::Menu { searching: true },
            ] {
                assert_eq!(input.handle(event, ctx).action, Action::NoOp, "{ctx:?}");
            }
        }
    }

    #[test]
    fn test_menu_search_update() {
        let mut input = Input::new();
        let event = create_event(KeyModifiers::NONE, KeyCode::Char('q'));
        let result = input.handle(event, InputContext::Menu { searching: true });
        assert_eq!(result.action, Action::MenuUpdateSearch("q".to_string()));
    }

    #[test]
    fn test_idle_keymap_action() {
        let mut input = Input::new();
        let event = create_event(KeyModifiers::NONE, KeyCode::Esc);
        let result = input.handle(event, InputContext::Idle);
        assert_eq!(result.action, Action::MenuOpen(MenuContext::Root));
    }

    #[test]
    fn only_consecutive_escapes_are_debounced() {
        let mut input = Input::new();
        let start = Instant::now();
        let mut press = |code, ctx, ms| {
            let event = create_event(KeyModifiers::NONE, code);
            input
                .handle_with_clock(event, ctx, || start + Duration::from_millis(ms))
                .action
        };
        let menu = InputContext::Menu { searching: false };
        let stats = InputContext::Stats;

        // The first Esc opens the menu. Its duplicate must not close it.
        assert_eq!(
            press(KeyCode::Esc, InputContext::Idle, 0),
            Action::MenuOpen(MenuContext::Root)
        );
        assert_eq!(press(KeyCode::Esc, menu, 19), Action::NoOp);
        assert_eq!(press(KeyCode::Esc, menu, 20), Action::MenuGoBack);

        // A terminal can deliver the entire badge case round trip in one batch.
        assert_eq!(press(KeyCode::Esc, stats, 40), Action::StatsClose);
        assert_eq!(press(KeyCode::Char('b'), stats, 40), Action::OpenBadges);
        assert_eq!(press(KeyCode::Esc, stats, 40), Action::StatsClose);
    }

    #[test]
    fn test_noop_for_unhandled_key() {
        let mut input = Input::new();
        let event = create_event(KeyModifiers::NONE, KeyCode::F(12)); // Not bound
        let result = input.handle(event, InputContext::Idle);
        assert_eq!(result.action, Action::NoOp);
    }

    #[test]
    fn test_ctrl_p_behavior_by_context() {
        let mut input = Input::new();
        let event = create_event(KeyModifiers::CONTROL, KeyCode::Char('p'));

        assert_eq!(
            input.handle(event, InputContext::Idle).action,
            Action::CommandPaletteOpen
        );
        assert_eq!(
            input
                .handle(event, InputContext::Menu { searching: false })
                .action,
            Action::MenuNav(MenuMotion::Up)
        );
        assert_eq!(
            input
                .handle(event, InputContext::Menu { searching: true })
                .action,
            Action::MenuNav(MenuMotion::Up)
        );
        assert_ne!(
            input.handle(event, InputContext::Modal).action,
            Action::CommandPaletteOpen
        );
        assert_eq!(
            input.handle(event, InputContext::Leaderboard).action,
            Action::NoOp
        );
    }
}
