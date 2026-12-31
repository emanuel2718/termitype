use crate::{
    actions::{self},
    app::App,
    ascii,
    config::{self, Mode, ModeKind, Setting},
    error::AppError,
    leaderboard::{Leaderboard, LeaderboardMotion, SortColumn},
    log_error, log_warn,
    menu::{MenuContext, MenuMotion},
    modal::{Modal, ModalContext},
    notify_info,
    quotes::QuoteLength,
    race::Opponent,
    share::{self, copy_to_clipboard},
    stats::FilterPart,
    theme,
    variants::{CursorVariant, PickerVariant, ResultsVariant},
};

#[derive(Debug, Clone, Copy)]
pub struct AppHandler;

impl AppHandler {
    pub fn handle_input(self, app: &mut App, chr: char) -> Result<(), AppError> {
        app.type_char(chr);
        Ok(())
    }

    pub fn handle_change_theme(self, app: &mut App, theme_name: String) -> Result<(), AppError> {
        theme::set_as_current_theme(&theme_name)?;
        // the preview is of this theme, and nothing that is only looked at may be saved
        theme::cancel_theme_preview();
        app.config.change_theme(theme::current_theme().as_ref());
        Ok(())
    }

    pub fn handle_randomize_theme(self, app: &mut App) -> Result<(), AppError> {
        theme::use_random_theme()?;
        theme::cancel_theme_preview();
        let theme = theme::current_theme();
        app.config.change_theme(theme.as_ref());
        notify_info!(theme.id().to_string());
        Ok(())
    }

    pub fn handle_toggle_setting(self, app: &mut App, setting: Setting) -> Result<(), AppError> {
        app.config.toggle(&setting)?;
        if setting.should_trigger_restart() {
            app.restart()?;
        }
        if setting == Setting::SaveReplays && !app.config.can_save_replays() {
            notify_info!("no more replays, and `termitype --delete-replays` deletes the old ones");
        }
        Ok(())
    }

    pub fn handle_enable_setting(self, app: &mut App, setting: Setting) -> Result<(), AppError> {
        if !app.config.is_enabled(setting.clone()) {
            self.handle_toggle_setting(app, setting)?;
        }
        Ok(())
    }

    pub fn handle_disable_setting(self, app: &mut App, setting: Setting) -> Result<(), AppError> {
        if app.config.is_enabled(setting.clone()) {
            self.handle_toggle_setting(app, setting)?;
        }
        Ok(())
    }

    pub fn handle_command_palette_open(self, app: &mut App) -> Result<(), AppError> {
        if app.menu.is_open() {
            // if the cmd palette is currently open, do nothing
            if let Some(current_menu) = app.menu.current_menu()
                && current_menu.is_cmd_palette
            {
                return Ok(());
            }
            // we don't want cmd palette and the actual menu to be open at the same time,
            // thus if the menu is currently opened, then close it
            AppHandler.handle_menu_close(app)?;
        }
        AppHandler.handle_menu_open(app, MenuContext::CommandPalette)
    }

    pub fn handle_menu_open(self, app: &mut App, ctx: MenuContext) -> Result<(), AppError> {
        app.menu.open(ctx, &app.config)?;
        app.try_preview()?;
        app.tracker.toggle_pause();
        Ok(())
    }

    pub fn handle_menu_close(self, app: &mut App) -> Result<(), AppError> {
        // TODO: this clearing of preview should be done cleanly
        app.restore_cursor_style();
        app.menu.close()?;
        app.tracker.toggle_pause();
        Ok(())
    }

    pub fn handle_menu_toggle(self, app: &mut App) -> Result<(), AppError> {
        if app.menu.is_open() {
            return AppHandler.handle_menu_close(app);
        }
        AppHandler.handle_menu_open(app, MenuContext::Root)
    }

    pub fn handle_menu_backtrack(self, app: &mut App) -> Result<(), AppError> {
        // TODO: this clearing of preview should be done cleanly
        theme::cancel_theme_preview();
        app.menu.back()?;
        if !app.menu.is_open() {
            app.restore_cursor_style();
            app.tracker.toggle_pause();
        }
        Ok(())
    }

    pub fn handle_menu_navigate(self, app: &mut App, motion: MenuMotion) -> Result<(), AppError> {
        app.menu.navigate(motion);
        app.try_preview()?;
        Ok(())
    }

    pub fn handle_menu_shortcut(self, app: &mut App, shortcut: char) -> Result<(), AppError> {
        if let Some(menu) = app.menu.current_menu_mut()
            && let Some((idx, _)) = menu.find_by_shortcut(shortcut)
        {
            menu.set_current_index(idx);
            return AppHandler.handle_menu_select(app);
        }
        Ok(())
    }

    pub fn handle_menu_select(self, app: &mut App) -> Result<(), AppError> {
        if let Ok(Some(action)) = app.menu.select(&app.config) {
            actions::handle_action(app, action)?;
            // note: the action above could've been a menu closing action.
            if !app.menu.is_open() {
                theme::cancel_theme_preview();
                app.restore_cursor_style();
                app.tracker.toggle_pause();
            }
        }
        Ok(())
    }

    pub fn handle_menu_exit_search(self, app: &mut App) -> Result<(), AppError> {
        // if we are in command palette we should close the whole menu
        if let Some(menu) = app.menu.current_menu()
            && menu.is_cmd_palette
        {
            return AppHandler.handle_menu_close(app);
        }
        // we are in the normal menu, just exit search and enter normal mode
        app.menu.exit_search();
        Ok(())
    }

    pub fn handle_menu_backspace_search(self, app: &mut App) -> Result<(), AppError> {
        app.menu.backspace_search();
        // app.try_preview()?;
        Ok(())
    }

    pub fn handle_menu_init_search(self, app: &mut App) -> Result<(), AppError> {
        app.menu.init_search();
        Ok(())
    }

    pub fn handle_menu_update_search(self, app: &mut App, query: String) -> Result<(), AppError> {
        let current_query = app.menu.search_query().to_string();
        let new_query = if query.is_empty() {
            String::new()
        } else {
            format!("{current_query}{query}")
        };
        app.menu.update_search(new_query);
        app.try_preview()?;

        Ok(())
    }

    pub fn handle_modal_open(self, app: &mut App, ctx: ModalContext) -> Result<(), AppError> {
        app.modal = Some(Modal::new(ctx));
        Ok(())
    }

    pub fn handle_modal_close(self, app: &mut App) -> Result<(), AppError> {
        app.modal = None;
        Ok(())
    }

    pub fn handle_modal_backspace(self, app: &mut App) -> Result<(), AppError> {
        if let Some(modal) = app.modal.as_mut() {
            modal.handle_backspace();
        }
        Ok(())
    }

    pub fn handle_modal_input(self, app: &mut App, chr: char) -> Result<(), AppError> {
        if let Some(modal) = app.modal.as_mut() {
            modal.handle_input(chr);
        }
        Ok(())
    }

    pub fn handle_modal_confirm(self, app: &mut App) -> Result<(), AppError> {
        if let Some(modal) = app.modal.as_mut() {
            // NOTE(ema): this would've been so clean, but unfortunately we don't know wich context
            // we currently at in `keymap_builder`. To what we would need to map `Action::ModalConfirm` to?
            // Maybe in the future i've grinded enough intellect xp to be able to tackle this
            // actions::handle_action(app, action);

            match modal.ctx {
                ModalContext::CustomTime => {
                    // TODO: find a cleaner way of doing this. Maybe have get_value handle the parsing inside?
                    if let Ok(val) = modal.get_value()
                        && let Ok(secs) = val.parse::<usize>()
                    {
                        app.config.change_mode(Mode::with_time(secs))?;
                        app.restart()?
                    }
                }
                ModalContext::CustomWordCount => {
                    // TODO: find a cleaner way of doing this. Maybe have get_value handle the parsing inside?
                    if let Ok(val) = modal.get_value()
                        && let Ok(count) = val.parse::<usize>()
                    {
                        app.config.change_mode(Mode::with_words(count))?;
                        app.restart()?
                    }
                }
                ModalContext::CustomLineCount => {
                    // TODO: find a cleaner way of doing this. Maybe have get_value handle the parsing inside?
                    if let Ok(val) = modal.get_value()
                        && let Ok(count) = val.parse::<u8>()
                    {
                        app.config.change_visible_lines_count(count);
                        app.restart()?
                    }
                }
                ModalContext::ExitConfirmation => app.quit()?,
            }
        }
        AppHandler.handle_modal_close(app)?;
        AppHandler.handle_menu_close(app)?;
        Ok(())
    }

    /// There may be nothing to delete, or it may not be allowed. Either way there is nothing to do
    pub fn handle_backspace(self, app: &mut App) -> Result<(), AppError> {
        let _ = app.tracker.backspace();
        Ok(())
    }

    pub fn handle_backspace_word(self, app: &mut App) -> Result<(), AppError> {
        let _ = app.tracker.backspace_word();
        Ok(())
    }

    pub fn handle_set_line_count(self, app: &mut App, line_count: u8) -> Result<(), AppError> {
        app.config.change_visible_lines_count(line_count);
        Ok(())
    }

    pub fn handle_set_cursor(self, app: &mut App, variant: CursorVariant) -> Result<(), AppError> {
        app.config.change_cursor_variant(variant);
        // app.restart()?;
        Ok(())
    }

    pub fn handle_set_picker(self, app: &mut App, variant: PickerVariant) -> Result<(), AppError> {
        app.config.change_picker_variant(variant);
        Ok(())
    }

    pub fn handle_set_result(self, app: &mut App, variant: ResultsVariant) -> Result<(), AppError> {
        app.config.change_results_variant(variant);
        Ok(())
    }

    pub fn handle_set_time(self, app: &mut App, secs: usize) -> Result<(), AppError> {
        app.config.change_mode(config::Mode::with_time(secs))?;
        app.restart()?;
        Ok(())
    }

    pub fn handle_set_words(self, app: &mut App, count: usize) -> Result<(), AppError> {
        app.config.change_mode(config::Mode::with_words(count))?;
        app.restart()?;
        Ok(())
    }

    pub fn handle_set_quote(self, app: &mut App, length: QuoteLength) -> Result<(), AppError> {
        app.config.change_mode(Mode::Quote(length))?;
        Self::explain_language(app);
        app.restart()
    }

    /// Somebody who chose a language wonders why the quote is in another one
    fn explain_language(app: &App) {
        let (wanted, language) = (app.config.current_language(), app.config.test_language());
        if app.config.current_mode().kind() == ModeKind::Quote && !wanted.starts_with(&language) {
            let wanted = wanted.replace('_', " ");
            notify_info!(format!(
                "no quotes in {wanted} yet, so here is one in {language}"
            ));
        }
    }

    pub fn handle_switch_mode(self, app: &mut App, is_next: bool) -> Result<(), AppError> {
        if Self::has_own_words(app) {
            return Ok(());
        }
        let mode = app.config.other_mode(is_next);
        app.config.change_mode(mode)?;
        Self::explain_language(app);
        app.restart()
    }

    /// Goes to the next or the previous one of the usual lengths of a test, and around at the end
    pub fn handle_cycle_length(self, app: &mut App, is_forward: bool) -> Result<(), AppError> {
        if Self::has_own_words(app) {
            return Ok(());
        }
        let mode = app.config.current_mode();
        let choices = mode.choices();
        let current = choices.iter().position(|choice| *choice == mode);
        let step = if is_forward { 1 } else { choices.len() - 1 };
        let mode = choices[(current.unwrap_or_default() + step) % choices.len()];
        app.config.change_mode(mode)?;
        app.restart()
    }

    /// A key that is so easy to press must not replace a text that nobody can bring back
    fn has_own_words(app: &App) -> bool {
        let has_own_words = app.config.has_own_words();
        if has_own_words {
            notify_info!("your words stay, the menu has other tests");
        }
        has_own_words
    }

    pub fn handle_set_language(self, app: &mut App, lang: String) -> Result<(), AppError> {
        app.config.change_language(lang);
        Self::explain_language(app);
        app.restart()?;
        Ok(())
    }

    pub fn handle_set_ascii_art(self, app: &mut App, art: String) -> Result<(), AppError> {
        // NOTE(ema): this feels a little bit to "side-effecty", but selecting an ascii art without
        // having the `ResultsVariant::Neofetch` as the current variant feels pointless, so yeah.
        if app.config.current_results_variant() != ResultsVariant::Neofetch {
            app.config.change_results_variant(ResultsVariant::Neofetch);
        }
        app.config.change_ascii_art(art);
        Ok(())
    }

    pub fn handle_set_opponent(self, app: &mut App, opponent: Opponent) -> Result<(), AppError> {
        app.config.change_opponent(opponent);
        app.restart()
    }

    pub fn handle_cycle_result(self, app: &mut App, is_forward: bool) -> Result<(), AppError> {
        let all = [
            ResultsVariant::Graph,
            ResultsVariant::Neofetch,
            ResultsVariant::Minimal,
        ];
        let current = app.config.current_results_variant();
        let current = all.iter().position(|variant| *variant == current);
        let step = if is_forward { 1 } else { all.len() - 1 };
        let next = (current.unwrap_or_default() + step) % all.len();
        self.handle_set_result(app, all[next])
    }

    pub fn handle_copy_result(self, app: &mut App) -> Result<(), AppError> {
        if copy_to_clipboard(&share::describe_result(app))? {
            notify_info!("result copied");
        } else {
            notify_info!("asked the terminal to copy it");
        }
        Ok(())
    }

    pub fn handle_stats_toggle(self, app: &mut App) -> Result<(), AppError> {
        if app.stats.is_some() {
            return self.handle_stats_close(app);
        }
        if app.modal.is_some() || app.leaderboard.is_some() {
            return Ok(());
        }
        let stats = app.open_db().map(|db| db.stats());
        match stats {
            Some(Ok(stats)) => {
                app.stats = Some(stats);
                app.tracker.pause();
            }
            Some(Err(err)) => log_error!("DB: Failed to read the stats: {err}"),
            None => {}
        }
        Ok(())
    }

    pub fn handle_stats_page(self, app: &mut App, is_next: bool) -> Result<(), AppError> {
        if let Some(stats) = &mut app.stats {
            stats.change_page(is_next);
        }
        Ok(())
    }

    pub fn handle_stats_filter(
        self,
        app: &mut App,
        part: FilterPart,
        is_next: bool,
    ) -> Result<(), AppError> {
        if let Some(stats) = &mut app.stats {
            stats.change_filter(part, is_next);
        }
        Ok(())
    }

    pub fn handle_stats_key(self, app: &mut App, is_next: bool) -> Result<(), AppError> {
        if let Some(stats) = &mut app.stats {
            stats.change_key(is_next);
        }
        Ok(())
    }

    pub fn handle_stats_order(self, app: &mut App) -> Result<(), AppError> {
        if let Some(stats) = &mut app.stats {
            stats.change_order();
        }
        Ok(())
    }

    pub fn handle_stats_close(self, app: &mut App) -> Result<(), AppError> {
        app.stats = None;
        if !app.menu.is_open() {
            app.tracker.unpause();
        }
        Ok(())
    }

    // TODO: refactor this two `handle_cycle` functions into a single one that receives
    // either `Direction::Next` or `Direction::Prev`
    pub fn handle_cycle_next_art(self, app: &mut App) -> Result<(), AppError> {
        let current = app.config.current_ascii_art();
        let list = ascii::list_ascii();
        if let Some(idx) = list.iter().position(|a| a == &current) {
            let next_idx = (idx + 1) % list.len();
            let next_art = list[next_idx].clone();
            app.config.change_ascii_art(next_art);
        }
        Ok(())
    }

    pub fn handle_cycle_prev_art(self, app: &mut App) -> Result<(), AppError> {
        let current = app.config.current_ascii_art();
        let list = ascii::list_ascii();
        if let Some(idx) = list.iter().position(|a| a == &current) {
            let prev_idx = if idx == 0 { list.len() - 1 } else { idx - 1 };
            let prev_art = list[prev_idx].clone();
            app.config.change_ascii_art(prev_art);
        }
        Ok(())
    }

    pub fn handle_leaderboard_open(self, app: &mut App) -> Result<(), AppError> {
        let Some(db) = app.open_db() else {
            log_warn!("Tried opening the leaderboard without a db instance");
            return Ok(());
        };

        let mut leaderboard = Leaderboard::new();
        leaderboard.open(db);
        app.leaderboard = Some(leaderboard);

        Ok(())
    }

    pub fn handle_leaderboard_close(self, app: &mut App) -> Result<(), AppError> {
        if let Some(ref mut leaderboard) = app.leaderboard {
            leaderboard.close();
            app.leaderboard = None;
        }
        Ok(())
    }

    pub fn handle_leaderboard_toggle(self, app: &mut App) -> Result<(), AppError> {
        // don't be opening wild leaderboard overlays if we have other overlays alreay opened.
        if app.modal.is_some() || app.menu.is_open() {
            return Ok(());
        }
        // the stats lead to the leaderboard
        app.stats = None;

        if app.leaderboard.take().is_some() {
            app.tracker.unpause();
            return Ok(());
        }

        app.handler.handle_leaderboard_open(app)?;
        if app.leaderboard.is_some() {
            app.tracker.pause();
        }
        Ok(())
    }

    pub fn handle_leaderboard_sort(self, app: &mut App, col: SortColumn) -> Result<(), AppError> {
        let Some(ref db) = app.db else {
            return Ok(());
        };

        if let Some(ref mut leaderboard) = app.leaderboard {
            leaderboard.sort(col, db);
        }

        Ok(())
    }

    pub fn handle_leaderboard_nav(
        self,
        app: &mut App,
        motion: LeaderboardMotion,
    ) -> Result<(), AppError> {
        let Some(ref db) = app.db else {
            return Ok(());
        };

        if let Some(ref mut leaderboard) = app.leaderboard {
            leaderboard.navigate(db, motion);
        }

        Ok(())
    }
}
