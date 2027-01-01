use crate::{
    actions::{self, Action},
    app::App,
    ascii,
    config::{self, Mode, ModeKind, Setting},
    error::AppError,
    leaderboard::{Leaderboard, LeaderboardMotion, SortColumn},
    log_error, log_warn,
    menu::{MenuContext, MenuMotion},
    modal::{Modal, ModalContext},
    notify_error, notify_info,
    palette::{Palette, Selected},
    quotes::QuoteLength,
    race::Opponent,
    share::{self, copy_to_clipboard},
    stats::{FilterPart, Page, Stats},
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
            if app.config.makes_up_text() {
                app.restart()?;
            } else {
                Self::explain_text(app);
            }
        }
        if setting == Setting::SaveReplays && !app.config.can_save_replays() {
            notify_info!("no more replays, and the options can delete the old ones");
        }
        if matches!(setting, Setting::SaveResults | Setting::SaveReplays)
            && app.tracker.in_progress()
        {
            if !app.config.can_save_results() || !app.config.can_save_replays() {
                app.tracker.stop_recording();
            } else if !app.tracker.is_recording {
                notify_info!("replays will start with the next test");
            }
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
        if app.palette.is_some() {
            return Ok(());
        }
        // we don't want cmd palette and the actual menu to be open at the same time,
        // thus if the menu is currently opened, then close it
        if app.menu.is_open() {
            AppHandler.handle_menu_close(app)?;
        }
        app.palette = Some(Palette::new(&app.config, app.tracker.is_complete()));
        Self::update_pause(app);
        Ok(())
    }

    /// Changes something in the command palette, and shows what the new selection looks like
    pub fn handle_palette(
        self,
        app: &mut App,
        change: impl FnOnce(&mut Palette),
    ) -> Result<(), AppError> {
        if let Some(palette) = &mut app.palette {
            change(palette);
            app.try_preview()?;
        }
        Ok(())
    }

    pub fn handle_palette_select(self, app: &mut App) -> Result<(), AppError> {
        let Some(palette) = &mut app.palette else {
            return Ok(());
        };
        match palette.select(&mut app.config) {
            Selected::Nothing => app.try_preview(),
            Selected::Run(action) => {
                self.handle_palette_close(app)?;
                actions::handle_action(app, action)?;
                // it may be another one now
                app.restore_cursor_style();
                Ok(())
            }
            Selected::Value(ctx, value) => {
                self.handle_palette_close(app)?;
                self.apply_modal(app, ctx, value)
            }
        }
    }

    pub fn handle_palette_back(self, app: &mut App) -> Result<(), AppError> {
        if app.palette.as_mut().is_some_and(Palette::back) {
            app.try_preview()
        } else {
            self.handle_palette_close(app)
        }
    }

    pub fn handle_palette_close(self, app: &mut App) -> Result<(), AppError> {
        if app.palette.take().is_some() {
            theme::cancel_theme_preview();
            app.restore_cursor_style();
            Self::update_pause(app);
        }
        Ok(())
    }

    pub fn handle_menu_open(self, app: &mut App, ctx: MenuContext) -> Result<(), AppError> {
        if app.badges.result.preview.is_some() && ctx == MenuContext::Root {
            app.badges.result.preview = None;
            return Ok(());
        }
        app.menu.open(ctx, &app.config)?;
        app.try_preview()?;
        Self::update_pause(app);
        Ok(())
    }

    pub fn handle_menu_close(self, app: &mut App) -> Result<(), AppError> {
        // TODO: this clearing of preview should be done cleanly
        app.restore_cursor_style();
        app.menu.close()?;
        Self::update_pause(app);
        Ok(())
    }

    pub fn handle_menu_toggle(self, app: &mut App) -> Result<(), AppError> {
        if app.palette.is_some() {
            return self.handle_palette_close(app);
        }
        // The reports and the case take over the entire screen. Never open
        // the menu behind them or confirm a pending pin on the way out.
        if app.stats.take().is_some() {
            app.badges.slot = None;
        }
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
            Self::update_pause(app);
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
                Self::update_pause(app);
            }
        }
        Ok(())
    }

    pub fn handle_menu_exit_search(self, app: &mut App) -> Result<(), AppError> {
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
        app.modal = Some(Modal::with_current(ctx, &app.config));
        Self::update_pause(app);
        Ok(())
    }

    pub fn handle_modal_close(self, app: &mut App) -> Result<(), AppError> {
        app.modal = None;
        Self::update_pause(app);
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
        let Some(modal) = &app.modal else {
            return Ok(());
        };
        if modal.is_unfinished() {
            return Ok(());
        }
        let ctx = modal.ctx.clone();
        let text = modal.get_value().unwrap_or_default();
        AppHandler.handle_modal_close(app)?;
        if app.menu.is_open() {
            AppHandler.handle_menu_close(app)?;
        }
        self.apply_modal(app, ctx, text)
    }

    /// Does what a dialog was about, with the value that was entered if it asks for one
    fn apply_modal(self, app: &mut App, ctx: ModalContext, text: String) -> Result<(), AppError> {
        let number = text.parse::<usize>().ok();
        match (ctx, number) {
            (ModalContext::CustomTime, Some(secs)) => self.handle_set_time(app, secs),
            (ModalContext::CustomWordCount, Some(count)) => self.handle_set_words(app, count),
            (ModalContext::CustomLineCount, Some(count)) => {
                self.handle_set_line_count(app, count as u8)
            }
            (ModalContext::BannerName, _) => {
                app.config.set_banner_name(text.trim().to_string());
                Ok(())
            }
            (ModalContext::OwnWords, _) if !text.is_empty() => app.use_own_words(text),
            (ModalContext::DeleteReplays, _) => {
                app.delete_replays();
                Ok(())
            }
            (ModalContext::Reset, _) => {
                app.reset_everything();
                Ok(())
            }
            (ModalContext::ExitConfirmation, _) => app.quit(),
            // nothing was entered, so everything stays as it is
            _ => Ok(()),
        }
    }

    /// A test waits as long as something covers it
    fn update_pause(app: &mut App) {
        let is_covered = app.is_anything_open();
        if is_covered != app.tracker.is_paused() {
            app.tracker.toggle_pause();
        }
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
        app.badges.result.flipped = false;
        app.badges.result.preview = None;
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

    /// Some settings change nothing in a text that was not made up by us
    fn explain_text(app: &App) {
        if app.config.has_own_words() {
            notify_info!("your words stay as they are, this is for other tests");
        } else if app.config.challenge == Some(crate::badges::Badge::Prompt) {
            notify_info!("Prompt keeps the same mix of numbers and symbols");
        } else if !app.config.makes_up_text() {
            notify_info!("quotes stay as they are, this is for other tests");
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

    /// At either limit, keep the current text as well as the length.
    pub fn handle_cycle_length(self, app: &mut App, longer: bool) -> Result<(), AppError> {
        if Self::has_own_words(app) {
            return Ok(());
        }
        let mode = app.config.current_mode();
        let mut choices = mode.choices().into_iter();
        let next = if longer {
            choices.find(|choice| choice.value() > mode.value())
        } else {
            choices.rfind(|choice| choice.value() < mode.value())
        };
        let Some(mode) = next else {
            return Ok(());
        };
        app.config.change_mode(mode)?;
        app.restart()
    }

    /// A key that is so easy to press must not replace a text that nobody can bring back
    fn has_own_words(app: &App) -> bool {
        // A challenge temporarily hides the custom text. The arrows must
        // still protect it until the user deliberately chooses a new test.
        let has_own_words = app.config.cli.words.is_some();
        if has_own_words {
            notify_info!("your words stay, the menu has other tests");
        }
        has_own_words
    }

    pub fn handle_set_language(self, app: &mut App, lang: String) -> Result<(), AppError> {
        app.config.change_language(lang);
        if app.config.has_own_words() {
            Self::explain_text(app);
            return Ok(());
        }
        Self::explain_language(app);
        app.restart()?;
        Ok(())
    }

    pub fn handle_set_ascii_art(self, app: &mut App, art: String) -> Result<(), AppError> {
        // NOTE(ema): this feels a little bit to "side-effecty", but selecting an ascii art without
        // having the `ResultsVariant::Neofetch` as the current variant feels pointless, so yeah.
        if app.config.current_results_variant() != ResultsVariant::Neofetch {
            self.handle_set_result(app, ResultsVariant::Neofetch)?;
        }
        app.config.change_ascii_art(art);
        Ok(())
    }

    pub fn handle_set_opponent(self, app: &mut App, opponent: Opponent) -> Result<(), AppError> {
        app.config.change_opponent(opponent);
        app.restart()
    }

    pub fn handle_cycle_result(self, app: &mut App, is_forward: bool) -> Result<(), AppError> {
        let all = ResultsVariant::ALL;
        let current = app.config.current_results_variant();
        let current = all.iter().position(|variant| *variant == current);
        let step = if is_forward { 1 } else { all.len() - 1 };
        let next = (current.unwrap_or_default() + step) % all.len();
        self.handle_set_result(app, all[next])
    }

    pub fn handle_copy_result(self, app: &mut App) -> Result<(), AppError> {
        if !app.tracker.is_complete() {
            notify_info!("no result to copy yet");
            return Ok(());
        }
        let (text, message) = match app.badges.result.preview.take() {
            Some(text) => (text, "banner copied"),
            None => (share::describe_result(app), "result copied"),
        };
        if copy_to_clipboard(&text)? {
            notify_info!(message);
        } else {
            notify_info!("asked the terminal to copy it");
        }
        Ok(())
    }

    pub fn handle_stats_toggle(self, app: &mut App) -> Result<(), AppError> {
        if app.stats.is_some() {
            return self.handle_stats_close(app);
        }
        if app.modal.is_some() {
            return Ok(());
        }
        self.open_stats(app, Page::Overview);
        Ok(())
    }

    fn open_stats(self, app: &mut App, page: Page) {
        let Some(db) = app.open_db() else { return };
        let mut stats = if page == Page::Badges {
            // Opening the case directly needs no history or replay analysis.
            Stats::default()
        } else {
            match db.stats_for_display() {
                Ok(stats) => stats,
                Err(err) => {
                    log_error!("DB: Failed to read the stats: {err}");
                    notify_error!("could not read the stats");
                    return;
                }
            }
        };
        stats.page = page;
        match db.badges() {
            Ok(book) => app.update_badges(book),
            Err(err) => {
                log_error!("DB: Could not read badges: {err}");
                if page == Page::Badges {
                    notify_error!("could not read the badges");
                    return;
                }
            }
        }
        app.leaderboard = None;
        app.stats = Some(stats);
        Self::update_pause(app);
    }

    pub fn open_badges(self, app: &mut App) -> Result<(), AppError> {
        if app.modal.is_some() {
            return Ok(());
        }
        if let Some(stats) = &mut app.stats {
            if stats.page == Page::Badges {
                return self.handle_stats_close(app);
            }
            stats.before_case = Some(stats.page);
            stats.page = Page::Badges;
        } else {
            self.open_stats(app, Page::Badges);
            if app.stats.is_none() {
                return Ok(());
            }
        }
        app.badges.result.preview = None;
        let focus = app
            .badges
            .result
            .unlocked
            .first()
            .copied()
            .or(app.config.challenge)
            .or_else(|| app.badge_gap().map(|(badge, _)| badge))
            .or(app.config.badge_goal())
            .unwrap_or(app.badges.selected);
        app.badges.focus(focus);
        Ok(())
    }

    pub fn badge_action(self, app: &mut App, action: Action) -> Result<(), AppError> {
        if !app.stats.as_ref().is_some_and(|s| s.page == Page::Badges) {
            if app.stats.is_none()
                && action == Action::Challenge
                && app.tracker.is_complete()
                && let Some(badge) = app.config.challenge
            {
                return app.start_challenge(badge);
            }
            return Ok(());
        }
        let chosen = app.badges.selected;
        let action = match (action, app.badges.slot) {
            // Only Enter or an explicit slot can commit a replacement. In
            // particular, holding the pin key cannot overwrite the first pin.
            (Action::Challenge, Some(i)) => Action::PinBadge(Some(i)),
            (Action::PinBadge(Some(i)), _) => Action::PinBadge(Some(i)),
            (_, Some(_)) => return Ok(()),
            (other, None) => other,
        };
        match action {
            Action::Challenge => return app.start_challenge(chosen),
            Action::BadgeGroup => app.badges.select_row(true),
            Action::FollowBadge if !app.badges.collection.earned(chosen) => {
                let follow = (app.config.badge_goal() != Some(chosen)).then_some(chosen);
                app.config.follow_badge(follow);
            }
            Action::PinBadge(slot) => {
                let pins = app.visible_pins();
                if slot.is_none()
                    && pins.len() == 3
                    && !pins.contains(&chosen)
                    && app.badges.collection.earned(chosen)
                {
                    app.badges.slot = Some(0);
                    return Ok(());
                }
                app.badges.slot = None;
                match app
                    .config
                    .pins()
                    .change(chosen, slot, &app.badges.collection)
                {
                    Ok(pins) => app.config.set_pins(pins),
                    Err(reason) => notify_info!(reason),
                }
            }
            _ => {}
        }
        Ok(())
    }

    pub fn flip_banner(self, app: &mut App) -> Result<(), AppError> {
        if app.config.current_results_variant() == ResultsVariant::Banner
            && !app.banner_badges().is_empty()
        {
            app.badges.result.preview = None;
            app.badges.result.flipped = !app.badges.result.flipped;
        }
        Ok(())
    }

    pub fn share_banner(self, app: &mut App) -> Result<(), AppError> {
        if !app.tracker.is_complete() {
            return Ok(());
        }
        app.badges.result.preview = Some(share::describe_banner(app));
        Ok(())
    }

    pub fn handle_stats_page(self, app: &mut App, is_next: bool) -> Result<(), AppError> {
        if let Some(stats) = &mut app.stats {
            if stats.page == Page::Badges {
                app.badges.select(is_next);
            } else {
                stats.change_page(is_next);
            }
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
            if app.db.is_some() {
                stats.start_filter(part, is_next);
            } else {
                // An in-memory report has no database work scheduled by the event loop.
                stats.change_filter(part, is_next);
            }
        }
        Ok(())
    }

    pub fn handle_stats_key(self, app: &mut App, is_next: bool) -> Result<(), AppError> {
        if let Some(stats) = &mut app.stats {
            if stats.page == Page::Badges {
                app.badges.select_row(is_next);
            } else {
                stats.change_key(is_next);
            }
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
        if let Some(stats) = app.stats.as_mut()
            && stats.page == Page::Badges
        {
            if app.badges.slot.take().is_some() {
                return Ok(());
            }
            if let Some(page) = stats.before_case.take() {
                stats.page = page;
                return Ok(());
            }
        }
        app.stats = None;
        Self::update_pause(app);
        Ok(())
    }

    pub fn handle_cycle_art(self, app: &mut App, is_forward: bool) -> Result<(), AppError> {
        if app.config.current_results_variant() != ResultsVariant::Neofetch {
            return Ok(());
        }
        let current = app.config.current_ascii_art();
        let list = ascii::list_ascii();
        if let Some(idx) = list.iter().position(|a| a == &current) {
            let next = if is_forward {
                (idx + 1) % list.len()
            } else if idx == 0 {
                list.len() - 1
            } else {
                idx - 1
            };
            app.config.change_ascii_art(list[next].clone());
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
        if !leaderboard.is_open() {
            notify_error!("could not read the leaderboard");
            return Ok(());
        }
        // Switch views only after the first page loaded successfully.
        app.stats = None;
        app.badges.slot = None;
        app.leaderboard = Some(leaderboard);
        Self::update_pause(app);

        Ok(())
    }

    pub fn handle_leaderboard_close(self, app: &mut App) -> Result<(), AppError> {
        if let Some(ref mut leaderboard) = app.leaderboard {
            leaderboard.close();
            app.leaderboard = None;
        }
        Self::update_pause(app);
        Ok(())
    }

    pub fn handle_leaderboard_toggle(self, app: &mut App) -> Result<(), AppError> {
        // don't be opening wild leaderboard overlays if we have other overlays alreay opened.
        if app.modal.is_some() || app.menu.is_open() || app.palette.is_some() {
            return Ok(());
        }
        if app.leaderboard.take().is_some() {
            Self::update_pause(app);
            return Ok(());
        }

        app.handler.handle_leaderboard_open(app)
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
