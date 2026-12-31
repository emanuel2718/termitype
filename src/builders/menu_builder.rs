use crate::actions::Action;
use crate::ascii;
use crate::config::{Config, Setting};
use crate::keymap::keymap;
use crate::menu::{MenuContent, MenuContext, MenuItem, MenuVisualizer};
use crate::modal::ModalContext;
use crate::quotes::QuoteLength;
use crate::race::Opponent;
use crate::theme;

pub struct MenuBuilder {
    title: String,
    ctx: MenuContext,
    items: Vec<MenuItem>,
    visualizer: Option<MenuVisualizer>,
    is_informational: bool,
}

impl Default for MenuBuilder {
    fn default() -> Self {
        Self::new("Menu", MenuContext::Root)
    }
}

impl MenuBuilder {
    pub fn new<S: Into<String>>(title: S, ctx: MenuContext) -> Self {
        Self {
            ctx,
            title: title.into(),
            items: Vec::new(),
            visualizer: None,
            is_informational: false,
        }
    }

    pub fn build(self) -> MenuContent {
        MenuContent::new(
            self.title,
            self.ctx,
            self.items,
            self.visualizer,
            self.is_informational,
        )
    }

    pub fn action<S: Into<String>>(mut self, label: S, action: Action) -> Self {
        self.items.push(MenuItem::action(label, action));
        self
    }

    pub fn submenu<S: Into<String>>(mut self, label: S, ctx: MenuContext) -> Self {
        self.items.push(MenuItem::submenu(label, ctx));
        self
    }

    pub fn items<I>(mut self, items: I) -> Self
    where
        I: IntoIterator<Item = MenuItem>,
    {
        self.items.extend(items);
        self
    }

    pub fn shortcut(mut self, shortcut: char) -> Self {
        if let Some(item) = self.items.last_mut() {
            item.shortcut = Some(shortcut);
        }
        self
    }

    pub fn preivew(mut self) -> Self {
        if let Some(item) = self.items.last_mut() {
            item.has_preview = true;
        }
        self
    }

    pub fn close_on_select(mut self) -> Self {
        if let Some(item) = self.items.last_mut() {
            item.close_on_select = true;
        }
        self
    }

    pub fn description<S: Into<String>>(mut self, desc: S) -> Self {
        if let Some(item) = self.items.last_mut() {
            item.description = Some(desc.into());
        }
        self
    }

    pub fn tag<S: Into<String>>(mut self, tag: S) -> Self {
        if let Some(item) = self.items.last_mut() {
            item.tag = Some(tag.into())
        }
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        if let Some(item) = self.items.last_mut() {
            item.is_disabled = disabled
        }
        self
    }

    pub fn add_visualizer(mut self, visualizer: MenuVisualizer) -> Self {
        self.visualizer = Some(visualizer);
        self
    }

    pub fn informational(mut self) -> Self {
        self.is_informational = true;
        self
    }

    pub fn info<S: Into<String>>(mut self, key: S, value: S) -> Self {
        self.items.push(MenuItem::info(key, value));
        self
    }
}

pub fn build_menu_from_context(ctx: MenuContext, config: &Config) -> MenuContent {
    match ctx {
        MenuContext::Root => build_root_menu(config),
        MenuContext::Options => build_options_menu(config),
        MenuContext::Themes => build_themes_menu(config),
        MenuContext::Time => build_time_menu(config),
        MenuContext::Words => build_words_menu(config),
        MenuContext::Quote => build_quote_menu(config),
        MenuContext::Language => build_language_menu(config),
        MenuContext::Cursor => build_cursor_menu(config),
        MenuContext::VisibleLines => build_visible_lines_menu(config),
        MenuContext::Ascii => build_ascii_menu(config),
        MenuContext::Leaderboard => build_leaderboard_menu(config),
        MenuContext::Race => build_race_menu(config),
        MenuContext::Keys => build_keys_menu(config),
        MenuContext::About => build_about_menu(config),
        MenuContext::CommandPalette => build_cmd_palette(config),
    }
}

#[rustfmt::skip]
fn build_root_menu(_config: &Config) -> MenuContent {
    MenuBuilder::new("Menu", MenuContext::Root)
        .submenu("Time", MenuContext::Time).shortcut('t').description("Set test duration")
        .submenu("Words", MenuContext::Words).shortcut('w').description("Set word count")
        .submenu("Quote", MenuContext::Quote).shortcut('e').description("Type a passage from a book")
        .submenu("Race", MenuContext::Race).shortcut('r').description("Race against ghosts and bots")
        .submenu("Language", MenuContext::Language).shortcut('L').description("Select language")
        .submenu("Options", MenuContext::Options).shortcut('o').description("Configure typing preferences")
        .submenu("Theme", MenuContext::Themes).shortcut('T').description("Available Themes")
        .submenu("Ascii Art", MenuContext::Ascii).shortcut('a').description("View ASCII Arts")
        .submenu("Lines", MenuContext::VisibleLines).shortcut('n').description("Visible Lines")
        .submenu("Cursor", MenuContext::Cursor).shortcut('c').description("Available Cursors")
        .action("Leaderboard", Action::LeaderboardOpen).shortcut('l').description("Open Leaderboard").tag("leaderboard")
        .action("Stats", Action::StatsToggle).shortcut('s').description("Open stats").tag("stats").close_on_select()
        .submenu("Keys", MenuContext::Keys).shortcut('K').description("All keys")
        .submenu("About", MenuContext::About).shortcut('A').description("About termitype")
        .action("Exit", Action::ModalOpen(ModalContext::ExitConfirmation)).description("Exit termitype").tag("exit").shortcut('Q')
        .build()
}

#[rustfmt::skip]
fn build_options_menu(_config: &Config) -> MenuContent {
    MenuBuilder::new("Options", MenuContext::Options)
        .action("Use symbols", Action::Toggle(Setting::Symbols)).shortcut('s').description("Symbols").tag("option")
        .action("Use numbers", Action::Toggle(Setting::Numbers)).shortcut('n').description("Numbers").tag("option")
        .action("Use punctuation", Action::Toggle(Setting::Punctuation)).shortcut('p').description("Punctuation").tag("option")
        .action("Show live WPM", Action::Toggle(Setting::LiveWPM)).shortcut('w').description("Live WPM").tag("option")
        .action("Show notifications", Action::Toggle(Setting::ShowNotifications)).shortcut('N').description("Notifications").tag("option")
        .action("Show animations", Action::Toggle(Setting::Animations)).shortcut('a').description("Animations").tag("option")
        .action("Show hostname (Neofetch results)", Action::Toggle(Setting::ShowHostname)).shortcut('h').description("Hostname (neofetch)").tag("option")
        .action("Save results", Action::Toggle(Setting::SaveResults)).shortcut('r').description("Save Results").tag("option")
        .action("Save replays", Action::Toggle(Setting::SaveReplays)).shortcut('R').description("Save Replays").tag("option")
        .build()
}

#[rustfmt::skip]
fn build_cmd_palette_options_menu(_config: &Config) -> MenuContent {
    MenuBuilder::new("Options", MenuContext::Options)
        .action("Enable Symbols", Action::Enable(Setting::Symbols)).description("Enable Symbols").tag("option")
        .action("Disable Symbols", Action::Disable(Setting::Symbols)).description("Disable Symbols").tag("option")
        .action("Enable Numbers", Action::Enable(Setting::Numbers)).description("Enable Numbers").tag("option")
        .action("Disable Numbers", Action::Disable(Setting::Numbers)).description("Disable Numbers").tag("option")
        .action("Enable Punctuation", Action::Enable(Setting::Punctuation)).description("Enable Punctuation").tag("option")
        .action("Disable Punctuation", Action::Disable(Setting::Punctuation)).description("Disable Punctuation").tag("option")
        .action("Enable Live WPM", Action::Enable(Setting::LiveWPM)).description("Enable Live WPM").tag("option")
        .action("Disable Live WPM", Action::Disable(Setting::LiveWPM)).description("Disable Live WPM").tag("option")
        .action("Enable Notifications", Action::Enable(Setting::ShowNotifications)).description("Enable Notifications").tag("option")
        .action("Disable Notifications", Action::Disable(Setting::ShowNotifications)).description("Disable Notifications").tag("option")
        .action("Enable Animations", Action::Enable(Setting::Animations)).description("Enable Animations").tag("option")
        .action("Disable Animations", Action::Disable(Setting::Animations)).description("Disable Animations").tag("option")
        .action("Show Hostname", Action::Enable(Setting::ShowHostname)).description("Show Hostname").tag("option")
        .action("Hide Hostname", Action::Disable(Setting::ShowHostname)).description("Hide Hostname").tag("option")
        .action("Enable Result Saving", Action::Enable(Setting::SaveResults)).description("Enable Result Saving").tag("option")
        .action("Disable Result Saving", Action::Disable(Setting::SaveResults)).description("Disable Result Saving").tag("option")
        .action("Enable Replays", Action::Enable(Setting::SaveReplays)).description("Enable Replays").tag("option")
        .action("Disable Replays", Action::Disable(Setting::SaveReplays)).description("Disable Replays").tag("option")
        .build()
}

fn build_themes_menu(_config: &Config) -> MenuContent {
    let themes = theme::available_themes();
    let mut builder = MenuBuilder::new("Select Theme", MenuContext::Themes);
    for name in &themes {
        builder = builder
            .action(name, Action::SetTheme(name.clone()))
            .preivew()
            .description(name)
            .tag("theme")
            .add_visualizer(MenuVisualizer::ThemeVisualizer)
            .close_on_select();
    }

    let mut menu = builder.build();
    let curr = theme::current_theme();
    if let Some(idx) = themes.iter().position(|name| name.as_str() == curr.id()) {
        menu.set_current_index(idx);
    }
    menu
}

#[rustfmt::skip]
fn build_time_menu(_config: &Config) -> MenuContent {
    MenuBuilder::new("Select Time", MenuContext::Time)
        .action("15", Action::SetTime(15)).description("15 seconds").tag("time").close_on_select()
        .action("30", Action::SetTime(30)).description("30 seconds").tag("time").close_on_select()
        .action("60", Action::SetTime(60)).description("60 seconds").tag("time").close_on_select()
        .action("120", Action::SetTime(120)).description("120 seconds").tag("time").close_on_select()
        .action("Custom", Action::ModalOpen(ModalContext::CustomTime)).shortcut('c').description("Custom time").tag("time")
        .build()
}

#[rustfmt::skip]
fn build_words_menu(_config: &Config) -> MenuContent {
    MenuBuilder::new("Select Words", MenuContext::Words)
        .action("10", Action::SetWords(10)).description("10 words").tag("words").close_on_select()
        .action("25", Action::SetWords(25)).description("25 words").tag("words").close_on_select()
        .action("50", Action::SetWords(50)).description("50 words").tag("words").close_on_select()
        .action("100", Action::SetWords(100)).description("100 words").tag("words").close_on_select()
        .action("Custom", Action::ModalOpen(ModalContext::CustomWordCount)).shortcut('c').description("Custom word count").tag("words")
        .build()
}

fn build_quote_menu(_config: &Config) -> MenuContent {
    let mut builder = MenuBuilder::new("Select Quote", MenuContext::Quote);
    for length in QuoteLength::ALL {
        builder = builder
            .action(length.name(), Action::SetQuote(length))
            .description(match length {
                QuoteLength::Any => "Quote of any length".to_string(),
                length => format!("A {} quote", length.name()),
            })
            .tag("quote")
            .close_on_select();
    }
    builder.build()
}

fn build_language_menu(config: &Config) -> MenuContent {
    use crate::builders::lexicon_builder::LexiconBuilder;
    let languages = LexiconBuilder::available_languages();
    let mut builder = MenuBuilder::new("Select Language", MenuContext::Language);
    for lang in languages {
        builder = builder
            .action(lang.clone(), Action::SetLanguage(lang.clone()))
            .description(lang)
            .tag("language")
            .close_on_select();
    }
    let mut menu = builder.build();

    if let Some(idx) = languages
        .iter()
        .position(|lang| lang.clone() == config.current_language())
    {
        menu.set_current_index(idx);
    }

    menu
}

fn build_cursor_menu(config: &Config) -> MenuContent {
    use crate::variants::CursorVariant;
    let variants = CursorVariant::all();
    let mut builder = MenuBuilder::new("Select Cursor", MenuContext::Cursor)
        .add_visualizer(MenuVisualizer::CursorVisualizer);

    for &variant in variants {
        builder = builder
            .action(variant.label(), Action::SetCursorVariant(variant))
            .preivew()
            .description(variant.label())
            .tag("cursor")
            .close_on_select();
    }

    let mut menu = builder.build();

    let current_variant = config.current_cursor_variant();
    if let Some(idx) = variants.iter().position(|&v| v == current_variant) {
        menu.set_current_index(idx);
    }

    menu
}

#[rustfmt::skip]
fn build_visible_lines_menu(config: &Config) -> MenuContent {
    let builder = MenuBuilder::new("Select Line Count", MenuContext::VisibleLines)
        .action("1", Action::SetLineCount(1)).shortcut('1').description("1 visible lines").tag("line count").close_on_select()
        .action("2", Action::SetLineCount(2)).shortcut('2').description("2 visible lines").tag("line count").close_on_select()
        .action("3", Action::SetLineCount(3)).shortcut('3').description("3 visible lines").tag("line count").close_on_select()
        .action("4", Action::SetLineCount(4)).shortcut('4').description("4 visible lines").tag("line count").close_on_select()
        .action("5", Action::SetLineCount(5)).shortcut('5').description("5 visible lines").tag("line count").close_on_select()
        .action("Custom", Action::ModalOpen(ModalContext::CustomLineCount)).shortcut('c').description("Custom line count").tag("line count");

    let mut menu = builder.build();
    let current_line_count = config.current_line_count();
    if let Some(idx) = [1, 2, 3, 4, 5].iter().position(|count| *count == current_line_count) {
        menu.set_current_index(idx);

    }
    menu
}

fn build_ascii_menu(config: &Config) -> MenuContent {
    let arts = ascii::list_ascii();
    let mut builder = MenuBuilder::new("Select ASCII Art", MenuContext::Ascii)
        .add_visualizer(MenuVisualizer::AsciiVisualizer);
    for name in &arts {
        builder = builder
            .action(name.clone(), Action::SetAsciiArt(name.to_string()))
            .description(name)
            .tag("ascii")
            .preivew()
            .close_on_select();
    }
    let mut menu = builder.build();
    let current_art = config.current_ascii_art();
    if let Some(idx) = arts.iter().position(|art| *art == current_art) {
        menu.set_current_index(idx);
    }
    menu
}

fn build_race_menu(config: &Config) -> MenuContent {
    let mut builder = MenuBuilder::new("Race against", MenuContext::Race);
    for opponent in Opponent::all() {
        builder = builder
            .action(opponent.name(), Action::SetOpponent(opponent))
            .description(format!("Race against {}", opponent.name()))
            .tag("race")
            .close_on_select();
    }
    let mut menu = builder.build();
    let current = config.current_opponent();
    if let Some(idx) = Opponent::all().position(|opponent| opponent == current) {
        menu.set_current_index(idx);
    }
    menu
}

fn build_stats_menu(_config: &Config) -> MenuContent {
    MenuBuilder::new("Stats", MenuContext::Root)
        .action("Stats", Action::StatsToggle)
        .tag("stats")
        .description("Open stats")
        .close_on_select()
        .build()
}

fn build_leaderboard_menu(_config: &Config) -> MenuContent {
    MenuBuilder::new("Leaderboard", MenuContext::Leaderboard)
        .action("Leaderboard", Action::LeaderboardOpen)
        .shortcut('l')
        .tag("leaderboard")
        .description("Open leaderboard")
        .build()
}

fn build_keys_menu(_config: &Config) -> MenuContent {
    let mut builder = MenuBuilder::new("Keys", MenuContext::Keys).informational();
    for (idx, (title, keys)) in keymap().sections().enumerate() {
        if idx > 0 {
            builder = builder.info("", "");
        }
        builder = builder.info("", title);
        for (about, keys) in keys {
            let keys = if keys.is_empty() { "none" } else { &keys };
            builder = builder.info(about, keys);
        }
    }
    builder.build()
}

fn build_about_menu(config: &Config) -> MenuContent {
    let settings = config.settings_file().shown_path().unwrap_or_default();
    MenuBuilder::new("About", MenuContext::About)
        .informational()
        .info("Name", "termitype")
        .info("Version", env!("CARGO_PKG_VERSION"))
        .info("License", env!("CARGO_PKG_LICENSE"))
        .info("Description", "TUI typing game")
        .info("Source", "https://github.com/emanuel2718/termitype")
        .info("Settings", &settings)
        .description("Show about")
        .tag("about")
        .build()
}

fn build_cmd_palette(config: &Config) -> MenuContent {
    // NOTE: order matters here, we want the same order as `build_root_menu`
    let menu_builders_fns = [
        build_time_menu,
        build_words_menu,
        build_quote_menu,
        build_language_menu,
        build_cmd_palette_options_menu,
        build_themes_menu,
        build_ascii_menu,
        build_visible_lines_menu,
        build_cursor_menu,
        build_leaderboard_menu,
        build_stats_menu,
        build_race_menu,
    ];

    let mut builder = MenuBuilder::new("Command Palette", MenuContext::CommandPalette);

    for builder_fn in menu_builders_fns {
        let menu = builder_fn(config);
        builder = builder.items(menu.items("").into_iter().cloned());
    }

    builder.build()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::menu::{MenuAction, MenuVisualizer};

    #[test]
    fn test_build_from_context() {
        let ctx = MenuContext::Root;
        let config = Config::default();
        let content_from_ctx = build_menu_from_context(ctx, &config);
        let root_content = build_root_menu(&config);
        assert_eq!(content_from_ctx.title, root_content.title);
        assert_eq!(content_from_ctx.ctx, root_content.ctx);
        assert_eq!(
            content_from_ctx.current_index(),
            root_content.current_index()
        );
    }

    /// Keys that move around in the menu come first, so such a shortcut would do nothing
    #[test]
    fn test_shortcuts_are_unique() {
        let config = Config::default();
        for ctx in [
            MenuContext::Root,
            MenuContext::Options,
            MenuContext::Time,
            MenuContext::Words,
            MenuContext::VisibleLines,
        ] {
            let menu = build_menu_from_context(ctx.clone(), &config);
            let mut used = Vec::new();
            for shortcut in menu.items("").iter().filter_map(|item| item.shortcut) {
                let key = shortcut.to_string().parse().unwrap();
                let place = crate::input::InputContext::Menu { searching: false };
                assert_eq!(keymap().get(key, place), None, "{ctx:?} {shortcut}");
                assert!(!used.contains(&shortcut), "{ctx:?} {shortcut}");
                used.push(shortcut);
            }
        }
    }

    #[test]
    fn test_new_builder() {
        let title = "termitype";
        let builder = MenuBuilder::new(title, MenuContext::Root);
        assert_eq!(builder.title, title);
        assert_eq!(builder.ctx, MenuContext::Root);
        assert!(builder.items.is_empty());
    }

    #[test]
    fn test_default_builder() {
        let builder = MenuBuilder::default();
        assert_eq!(builder.title, "Menu");
        assert_eq!(builder.ctx, MenuContext::Root);
        assert!(builder.items.is_empty());
    }

    #[test]
    fn test_builder_item_action() {
        let builder = MenuBuilder::default().action("Quit", Action::Quit);
        let item = &builder.items[0];
        assert_eq!(item.get_label(), "Quit");
        assert_eq!(item.action, MenuAction::Action(Action::Quit));
    }

    #[test]
    fn test_builder_item_shortcut() {
        let builder = MenuBuilder::default()
            .action("Quit", Action::Quit)
            .shortcut('q');
        let item = &builder.items[0];
        assert_eq!(item.shortcut, Some('q'))
    }

    #[test]
    fn test_builder_item_disabled() {
        let builder = MenuBuilder::default()
            .action("Quit", Action::Quit)
            .disabled(true);
        let item = &builder.items[0];
        assert!(item.is_disabled);
    }

    #[test]
    fn test_builder_menu_visualizer() {
        let builder = MenuBuilder::default().add_visualizer(MenuVisualizer::ThemeVisualizer);
        let menu = builder.build();
        assert!(menu.has_visualizer());
        assert_eq!(menu.visualizer, Some(MenuVisualizer::ThemeVisualizer))
    }
}
