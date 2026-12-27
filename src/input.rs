use crate::{
    actions::Action,
    builders::keymap_builder::{
        global_keymap, idle_keymap, leaderboard_keymap, menu_base_keymap, menu_search_keymap,
        modal_keymap, results_keymap, stats_keymap, typing_keymap,
    },
};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputContext {
    Idle,
    Typing,
    Completed,
    Modal,
    Menu { searching: bool },
    Leaderboard,
    Stats,
}

#[derive(Default)]
pub struct Input {
    last_esc_time: Option<Instant>,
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
        // HOTFIX: we must debounce `Esc` because there is a bug of duplicated key events for me only on Linux. Resulting in the menu not opening and closing properly.
        // I have setup `CapsLock` as dual-key (`Esc` when pressed alone and `Control` when pressed alongside another key).
        // I do have that same setup in MacOS, but the bug only triggers on Linux. A quick solution for now, to make Linux build usable for testing, would be to debounce
        // the esc events to a couple of ms to only register one of the duplicated back-to-back press events caused by my dual key setup.
        // TODO: find a proper solution for this.
        if event.code == KeyCode::Esc {
            let now = Instant::now();
            if let Some(last) = self.last_esc_time
                && now.duration_since(last) < Duration::from_millis(20)
            {
                return Self::wrap_input_result(Action::NoOp, false);
            }
            self.last_esc_time = Some(now);
        }

        if let Some(action) = global_keymap().get_action_from(&event) {
            // nobody types this by accident after the end of a test
            let is_quit = action == Action::Quit;
            return Self::wrap_input_result(action, is_quit);
        }

        if Self::is_restart(&event, &ctx) {
            return Self::wrap_input_result(Action::Restart, true);
        }

        if self.is_typing_input(event, &ctx) {
            if let Some(c) = event.code.as_char() {
                return Self::wrap_input_result(Action::Input(c), false);
            }
        }

        let keymap = match ctx {
            InputContext::Idle => idle_keymap(),
            InputContext::Typing => typing_keymap(),
            InputContext::Completed => results_keymap(),
            InputContext::Modal => modal_keymap(),
            InputContext::Menu { searching: false } => menu_base_keymap(),
            InputContext::Menu { searching: true } => menu_search_keymap(),
            InputContext::Leaderboard => leaderboard_keymap(),
            InputContext::Stats => stats_keymap(),
        };

        if let Some(action) = keymap.get_action_from(&event) {
            return Self::wrap_input_result(action, false);
        }

        // try handling menu shortcuts key inputs
        if self.is_menu_shortcut_input(event, &ctx)
            && let Some(c) = event.code.as_char()
        {
            return Self::wrap_input_result(Action::MenuShortcut(c), false);
        }

        // handle menu search query input
        if self.is_menu_search_input(event, &ctx)
            && let Some(c) = event.code.as_char()
        {
            let action = Action::MenuUpdateSearch(c.to_string());
            return Self::wrap_input_result(action, false);
        }

        // handle modal inputs
        if self.is_modal_input(event, &ctx)
            && let Some(c) = event.code.as_char()
        {
            return Self::wrap_input_result(Action::ModalInput(c), false);
        }

        Self::wrap_input_result(Action::NoOp, false)
    }

    /// The same as the quick restart of Monkeytype. Those who are used to press enter after it can
    /// go on doing so, as enter does nothing at that point.
    fn is_restart(event: &KeyEvent, ctx: &InputContext) -> bool {
        event.code == KeyCode::Tab
            && matches!(
                ctx,
                InputContext::Idle | InputContext::Typing | InputContext::Completed
            )
    }

    fn is_typing_input(&self, event: KeyEvent, ctx: &InputContext) -> bool {
        matches!(event.code, KeyCode::Char(_))
            && !event
                .modifiers
                .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
            && matches!(ctx, InputContext::Idle | InputContext::Typing)
            && !matches!(ctx, InputContext::Menu { .. })
    }

    fn is_modal_input(&self, event: KeyEvent, ctx: &InputContext) -> bool {
        matches!(event.code, KeyCode::Char(_)) && matches!(ctx, InputContext::Modal)
    }

    fn is_menu_shortcut_input(&self, event: KeyEvent, ctx: &InputContext) -> bool {
        matches!(event.code, KeyCode::Char(_))
            && matches!(ctx, InputContext::Menu { searching: false })
    }

    fn is_menu_search_input(&self, event: KeyEvent, ctx: &InputContext) -> bool {
        matches!(event.code, KeyCode::Char(_))
            && matches!(ctx, InputContext::Menu { searching: true })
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
        assert!(input.is_typing_input(typing_event, &InputContext::Idle));
        assert!(input.is_typing_input(typing_event, &InputContext::Typing));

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
