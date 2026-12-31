use crate::{
    actions::{self, Action},
    builders::menu_builder,
    common::strings::match_rank,
    config::Config,
    error::AppError,
    theme,
};

#[derive(Clone, Debug, PartialEq)]
pub enum MenuContext {
    Root,
    Options,
    Themes,
    Time,
    Words,
    Quote,
    Language,
    Cursor,
    Ascii,
    VisibleLines,
    Results,
    Race,
    Keys,
    About,
    CommandPalette,
}

#[derive(Debug, Clone, PartialEq)]
pub enum MenuMotion {
    Up,
    Down,
    PageUp,
    PageDown,
    Home,
    End,
    Back,
}

#[derive(Clone, Debug, PartialEq)]
pub enum MenuAction {
    Action(actions::Action),
    SubMenu(MenuContext),
    Info(String, String),
}

impl MenuAction {
    /// Checks if this menu action opens a submenu or not
    pub fn is_submenu(&self) -> bool {
        matches!(self, MenuAction::SubMenu(_))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct MenuItem {
    label: String,
    pub is_disabled: bool,
    pub has_preview: bool,
    pub close_on_select: bool,
    pub action: MenuAction,
    pub tag: Option<String>,
    pub shortcut: Option<char>,
    pub description: Option<String>,
}

impl MenuItem {
    pub fn new<S: Into<String>>(label: S, action: MenuAction) -> Self {
        Self {
            label: label.into(),
            is_disabled: false,
            has_preview: false,
            close_on_select: false,
            action,
            tag: None,
            shortcut: None,
            description: None,
        }
    }
    // TODO: when doing the builder for this, ensure you only allow either action() or submenu()

    pub fn action<S: Into<String>>(label: S, action: actions::Action) -> Self {
        Self::new(label, MenuAction::Action(action))
    }

    pub fn submenu<S: Into<String>>(label: S, context: MenuContext) -> Self {
        Self::new(label, MenuAction::SubMenu(context))
    }

    pub fn info<S: Into<String>>(key: S, value: S) -> Self {
        let key = key.into();
        let value = value.into();
        Self::new(format!("{key} {value}"), MenuAction::Info(key, value))
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.is_disabled = disabled;
        self
    }

    pub fn get_tag(&self) -> String {
        self.tag.clone().unwrap_or("".to_string())
    }

    pub fn get_shortcut(&self) -> char {
        self.shortcut.unwrap_or_default()
    }

    pub fn shortcut(mut self, shortcut: char) -> Self {
        self.shortcut = Some(shortcut);
        self
    }

    pub fn preivew(mut self) -> Self {
        self.has_preview = true;
        self
    }

    pub fn get_description(&self) -> String {
        self.description.as_ref().unwrap_or(&self.label).to_string()
    }

    pub fn name(&self) -> &str {
        &self.label
    }

    /// The name together with the key for it
    pub fn get_label(&self) -> String {
        if let Some(shortcut) = self.shortcut {
            format!("{} [{}]", self.label, shortcut)
        } else {
            self.label.clone()
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum MenuVisualizer {
    ThemeVisualizer,
    CursorVisualizer,
    AsciiVisualizer,
}

#[derive(Clone, Debug)]
pub struct MenuContent {
    items: Vec<MenuItem>,
    current_index: usize,
    pub title: String,
    pub ctx: MenuContext,
    pub scroll_offset: usize,
    pub visualizer: Option<MenuVisualizer>,
    pub is_informational: bool,
    pub is_cmd_palette: bool,
}

impl Default for MenuContent {
    fn default() -> Self {
        Self::new("Root", MenuContext::Root, Vec::new(), None, false)
    }
}

impl MenuContent {
    pub fn new<S: Into<String>>(
        title: S,
        ctx: MenuContext,
        items: Vec<MenuItem>,
        visualizer: Option<MenuVisualizer>,
        is_informational: bool,
    ) -> Self {
        Self {
            title: title.into(),
            ctx: ctx.clone(),
            items,
            current_index: 0,
            scroll_offset: 0,
            visualizer,
            is_informational,
            is_cmd_palette: matches!(ctx, MenuContext::CommandPalette),
        }
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn current_index(&self) -> usize {
        self.current_index
    }

    pub fn set_current_index(&mut self, idx: usize) {
        self.current_index = idx;
    }

    pub fn current_item(&self) -> Option<&MenuItem> {
        self.items.get(self.current_index)
    }

    pub fn items(&self, query: &str) -> Vec<&MenuItem> {
        let matches = self.matches(query);
        matches.into_iter().map(|idx| &self.items[idx]).collect()
    }

    /// Where the items are that match a search, the best ones first
    fn matches(&self, query: &str) -> Vec<usize> {
        if query.is_empty() {
            return (0..self.items.len()).collect();
        }
        let query = query.to_lowercase();
        // one for all items, there are hundreds of them in the command palette
        let mut text = String::new();
        let mut matches: Vec<(u8, usize)> = self
            .items
            .iter()
            .enumerate()
            .filter(|(_, item)| !item.is_disabled)
            .filter_map(|(idx, item)| Some((self.rank(item, &query, &mut text)?, idx)))
            .collect();
        // keeps the order of those that match equally well
        matches.sort_by_key(|(rank, _)| *rank);
        matches.into_iter().map(|(_, idx)| idx).collect()
    }

    /// How well an item matches a search in lower case. The best ones have the lowest rank.
    /// `text` is only there to be used again
    fn rank(&self, item: &MenuItem, query: &str, text: &mut String) -> Option<u8> {
        // whoever searches for a name wants that, and not everything that has something to do with
        // it. So anything else comes after the names.
        const OTHER: u8 = 10;
        let mut rank_of = |parts: &[&str]| {
            text.clear();
            text.extend(parts.iter().copied());
            if text.is_ascii() {
                text.make_ascii_lowercase();
            } else {
                *text = text.to_lowercase();
            }
            match_rank(text, query)
        };
        let label = match &item.description {
            Some(description) if self.is_cmd_palette => description,
            _ => &item.label,
        };
        let label_rank = match item.shortcut {
            Some(key) if !self.is_cmd_palette => {
                rank_of(&[label, " [", key.encode_utf8(&mut [0; 4]), "]"])
            }
            _ => rank_of(&[label]),
        };
        if label_rank.is_some() {
            return label_rank;
        }
        let tag = item.tag.as_deref().unwrap_or_default();
        let tag_rank = rank_of(&[tag]);
        let full_rank = if self.is_cmd_palette {
            rank_of(&[tag, ": ", label])
        } else {
            None
        };
        let other_rank = [tag_rank, full_rank].into_iter().flatten().min();
        other_rank.map(|rank| rank + OTHER)
    }

    pub fn find_by_shortcut(&self, shortcut: char) -> Option<(usize, &MenuItem)> {
        self.items
            .iter()
            .enumerate()
            .find(|(_, item)| item.shortcut == Some(shortcut) && !item.is_disabled)
    }

    pub fn has_visualizer(&self) -> bool {
        self.visualizer.is_some()
    }

    /// While searching there are only the `matches` to move through
    pub fn nav(&mut self, motion: MenuMotion, ui_height: usize, matches: Option<&[usize]>) {
        let Some(matches) = matches else {
            if self.items.is_empty() {
                return;
            }

            let len = self.items.len();
            self.current_index =
                Self::calculate_new_index(motion, self.current_index, len, ui_height);

            Self::update_scroll_offset(self, self.current_index, ui_height);
            return;
        };
        if matches.is_empty() {
            return;
        }
        let is_current = |idx: &usize| *idx == self.current_index;
        let position = matches.iter().position(is_current).unwrap_or(0);
        let new_position = Self::calculate_new_index(motion, position, matches.len(), ui_height);
        self.current_index = matches[new_position];
        Self::update_scroll_offset(self, position, ui_height);
    }

    fn calculate_new_index(
        motion: MenuMotion,
        current_index: usize,
        len: usize,
        viewport_height: usize,
    ) -> usize {
        if len == 0 {
            return 0;
        }

        match motion {
            MenuMotion::Up => {
                if current_index == 0 {
                    len.saturating_sub(1)
                } else {
                    current_index.saturating_sub(1)
                }
            }
            MenuMotion::Down => {
                if current_index + 1 >= len {
                    0
                } else {
                    current_index + 1
                }
            }
            MenuMotion::PageUp => {
                let scroll = viewport_height.saturating_sub(1) / 2;
                current_index.saturating_sub(scroll)
            }
            MenuMotion::PageDown => {
                let scroll = viewport_height.saturating_sub(1) / 2;
                (current_index + scroll).min(len.saturating_sub(1))
            }
            MenuMotion::Home => 0,
            MenuMotion::End => len.saturating_sub(1),
            MenuMotion::Back => current_index,
        }
    }

    pub fn update_scroll_offset(
        menu: &mut MenuContent,
        current_filtered_index: usize,
        viewport_height: usize,
    ) {
        if current_filtered_index < menu.scroll_offset {
            menu.scroll_offset = current_filtered_index;
        } else if current_filtered_index >= menu.scroll_offset + viewport_height {
            menu.scroll_offset = current_filtered_index - viewport_height + 1;
        }
    }

    pub fn reset_selection(&mut self, ui_height: usize) {
        self.current_index = 0;
        self.scroll_offset = 0;
        Self::update_scroll_offset(self, self.current_index, ui_height);
    }
}

#[derive(Clone, Debug)]
pub struct Menu {
    stack: Vec<MenuContent>,
    search_query: String,
    search_mode: bool,
    /// What the search finds in the current menu, as every frame needs that. The items of a menu
    /// never change, so this only does when there is something else to search for or another menu
    /// on top. Out of date while there is no search query, as nothing uses it then
    matches: Vec<usize>,
    pub ui_height: usize,
}

impl Default for Menu {
    fn default() -> Self {
        Self::new()
    }
}

impl Menu {
    pub fn new() -> Self {
        Self {
            stack: Vec::new(),
            search_query: String::new(),
            search_mode: false,
            matches: Vec::new(),
            ui_height: 10,
        }
    }

    fn find_matches(&mut self) {
        let menu = self.stack.last();
        self.matches = menu.map_or_else(Vec::new, |menu| menu.matches(&self.search_query));
    }

    pub fn is_open(&self) -> bool {
        !self.stack.is_empty()
    }

    pub fn open(&mut self, ctx: MenuContext, config: &Config) -> Result<(), AppError> {
        let is_cmd_palette = ctx == MenuContext::CommandPalette;
        let menu = menu_builder::build_menu_from_context(ctx, config);
        self.stack.push(menu);
        let ui_height = self.ui_height;
        if let Some(current_menu) = self.current_menu_mut() {
            if is_cmd_palette {
                current_menu.set_current_index(0);
            }
            MenuContent::update_scroll_offset(current_menu, current_menu.current_index, ui_height);
        }
        if is_cmd_palette {
            self.init_search();
        }
        self.find_matches();
        Ok(())
    }

    pub fn close(&mut self) -> Result<(), AppError> {
        theme::cancel_theme_preview();
        self.stack.clear();
        if self.is_searching() {
            self.exit_search();
        }
        Ok(())
    }

    pub fn back(&mut self) -> Result<(), AppError> {
        // TODO: handle clear previews
        if !self.stack.is_empty() {
            self.stack.pop();
        } else {
            self.stack.clear();
        }
        self.find_matches();
        Ok(())
    }

    pub fn is_empty(&self) -> bool {
        self.current_items().len() == 0
    }

    pub fn current_menu(&self) -> Option<&MenuContent> {
        self.stack.last()
    }

    pub fn current_menu_mut(&mut self) -> Option<&mut MenuContent> {
        self.stack.last_mut()
    }

    /// None if nothing was found
    pub fn current_item(&self) -> Option<&MenuItem> {
        if self.has_search_query() && self.matches.is_empty() {
            return None;
        }
        self.current_menu()?.current_item()
    }

    pub fn current_index(&self) -> Option<usize> {
        let current_menu = self.current_menu()?;
        if !self.has_search_query() {
            return Some(current_menu.current_index());
        }
        let is_current = |idx: &usize| *idx == current_menu.current_index;
        self.matches.iter().position(is_current).or(Some(0))
    }

    pub fn current_items(&self) -> Vec<&MenuItem> {
        let Some(menu) = self.current_menu() else {
            return Vec::new();
        };
        if !self.has_search_query() {
            return menu.items.iter().collect();
        }
        debug_assert_eq!(self.matches, menu.matches(&self.search_query));
        self.matches.iter().map(|idx| &menu.items[*idx]).collect()
    }

    pub fn search_query(&self) -> &str {
        &self.search_query
    }

    pub fn clear_search(&mut self) {
        self.search_query.clear();
        self.search_mode = false;
        let ui_height = self.ui_height;
        // in the command palette we want to reset to index 0, is cleaner that way
        if let Some(menu) = self.current_menu_mut()
            && menu.is_cmd_palette
        {
            menu.reset_selection(ui_height);
        }
    }

    pub fn init_search(&mut self) {
        self.search_mode = true;
        self.search_query.clear();
    }

    pub fn exit_search(&mut self) {
        self.search_mode = false;
        self.search_query.clear();
        // in the command palette we want to reset to index 0, is cleaner that way
        if let Some(menu) = self.current_menu_mut()
            && menu.is_cmd_palette
        {
            let _ = self.close();
            // menu.set_current_index(0);
            // menu.scroll_offset = 0;
        }
    }

    pub fn is_searching(&self) -> bool {
        self.search_mode
    }

    pub fn has_search_query(&self) -> bool {
        !self.search_query().is_empty()
    }

    pub fn update_search(&mut self, query: String) {
        self.search_query = query;
        self.find_matches();
        let best = self.matches.first().copied().unwrap_or(0);
        if let Some(menu) = self.stack.last_mut() {
            if menu.is_cmd_palette {
                // enter runs the best match, whatever that is by now
                menu.reset_selection(self.ui_height);
                menu.set_current_index(best);
            } else {
                // when the search changes try to keep the current selection
                if !self.matches.contains(&menu.current_index) {
                    menu.set_current_index(best);
                }
                menu.scroll_offset = 0;
            }
        }
    }

    pub fn backspace_search(&mut self) {
        if !self.search_query.is_empty() {
            self.search_query.pop();
            self.update_search(self.search_query.clone());
        }
    }

    pub fn navigate(&mut self, motion: MenuMotion) {
        let matches = self.has_search_query().then_some(self.matches.as_slice());
        if let Some(menu) = self.stack.last_mut() {
            menu.nav(motion, self.ui_height, matches);
        }
    }

    pub fn select(&mut self, config: &Config) -> Result<Option<Action>, AppError> {
        if let Some(item) = self.current_item().cloned() {
            if self.is_searching() {
                self.clear_search();
            }
            let action = item.action.clone();
            match action {
                MenuAction::Action(act) => {
                    let is_cmd_palette = self.stack.last().is_some_and(|m| m.is_cmd_palette);
                    if item.close_on_select || is_cmd_palette {
                        self.close()?;
                    }
                    return Ok(Some(act));
                }
                MenuAction::SubMenu(ctx) => self.open(ctx, config)?,
                MenuAction::Info(_, _) => {} // No action for info items
            }
        }
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        actions::Action,
        app::App,
        config::Setting,
        theme::{self},
    };
    use rand::{Rng, SeedableRng, rngs::StdRng, seq::IndexedRandom};

    #[test]
    fn test_open_menu() {
        let config = Config::default();
        let mut menu = Menu::new();
        assert!(!menu.is_open());
        menu.open(MenuContext::Root, &config).unwrap();
        assert!(menu.is_open());
    }

    #[test]
    fn test_close_menu() {
        let config = Config::default();
        let mut menu = Menu::new();
        menu.open(MenuContext::Root, &config).unwrap();
        assert!(menu.is_open());
        menu.close().unwrap();
        assert!(!menu.is_open());
    }

    #[test]
    fn test_menu_action_is_submenu() {
        let action = MenuAction::Action(actions::Action::Quit);
        assert!(!action.is_submenu());

        let submenu = MenuAction::SubMenu(MenuContext::Root);
        assert!(submenu.is_submenu());
    }

    #[test]
    fn test_menu_item_new() {
        let item = MenuItem::new("Test", MenuAction::Action(actions::Action::Quit));
        assert_eq!(item.label, "Test");
        assert!(!item.is_disabled);
        assert_eq!(item.shortcut, None);
        assert_eq!(item.description, None);
    }

    #[test]
    fn test_menu_item_submenu() {
        let item = MenuItem::submenu("Options", MenuContext::Options);
        assert_eq!(item.label, "Options");
        assert!(matches!(
            item.action,
            MenuAction::SubMenu(MenuContext::Options)
        ));
    }

    #[test]
    fn test_menu_item_label() {
        let item = MenuItem::new("Test", MenuAction::Action(actions::Action::Quit));
        assert_eq!(item.get_label(), "Test");

        let item_with_shortcut = item.shortcut('T');
        assert_eq!(item_with_shortcut.get_label(), "Test [T]");
    }

    #[test]
    fn test_menu_content_new() {
        let items = vec![MenuItem::new(
            "Item1",
            MenuAction::Action(actions::Action::Quit),
        )];
        let content = MenuContent::new("Title", MenuContext::Root, items, None, false);
        assert_eq!(content.title, "Title");
        assert_eq!(content.ctx, MenuContext::Root);
        assert_eq!(content.len(), 1);
        assert_eq!(content.current_index, 0);
        assert_eq!(content.scroll_offset, 0);
    }

    #[test]
    fn test_menu_content_len_and_is_empty() {
        let empty_content = MenuContent::new("Empty", MenuContext::Root, vec![], None, false);
        assert_eq!(empty_content.len(), 0);
        assert!(empty_content.is_empty());

        let items = vec![MenuItem::new(
            "Item1",
            MenuAction::Action(actions::Action::Quit),
        )];
        let content = MenuContent::new("Title", MenuContext::Root, items, None, false);
        assert_eq!(content.len(), 1);
        assert!(!content.is_empty());
    }

    #[test]
    fn test_menu_content_current_item() {
        let items = vec![
            MenuItem::new("Item1", MenuAction::Action(actions::Action::Quit)),
            MenuItem::new("Item2", MenuAction::Action(actions::Action::Quit)),
        ];
        let mut content = MenuContent::new("Title", MenuContext::Root, items, None, false);
        assert_eq!(content.current_item().unwrap().label, "Item1");

        content.current_index = 1;
        assert_eq!(content.current_item().unwrap().label, "Item2");

        content.current_index = 2;
        assert!(content.current_item().is_none());
    }

    #[test]
    fn test_menu_content_nav() {
        let items = vec![
            MenuItem::new("1", MenuAction::Action(Action::NoOp)),
            MenuItem::new("2", MenuAction::Action(Action::NoOp)),
            MenuItem::new("3", MenuAction::Action(Action::NoOp)),
            MenuItem::new("4", MenuAction::Action(Action::NoOp)),
            MenuItem::new("5", MenuAction::Action(Action::NoOp)),
        ];
        let mut content = MenuContent::new("Title", MenuContext::Root, items, None, false);

        content.nav(MenuMotion::Down, 10, None);
        assert_eq!(content.current_index, 1);

        content.nav(MenuMotion::Up, 10, None);
        assert_eq!(content.current_index, 0);

        content.nav(MenuMotion::End, 10, None);
        assert_eq!(content.current_index, 4);

        content.nav(MenuMotion::Home, 10, None);
        assert_eq!(content.current_index, 0);

        content.nav(MenuMotion::PageDown, 3, None); // ui_height=3, scroll=1
        assert_eq!(content.current_index, 1);

        content.nav(MenuMotion::PageUp, 3, None);
        assert_eq!(content.current_index, 0);

        content.nav(MenuMotion::Up, 10, None);
        assert_eq!(content.current_index, 4); // wraps

        content.nav(MenuMotion::Down, 10, None);
        assert_eq!(content.current_index, 0); // wraps
    }

    #[test]
    fn test_menu_content_nav_wrap_with_query() {
        let items = vec![
            MenuItem::new("termitype", MenuAction::Action(Action::NoOp)),
            MenuItem::new("test", MenuAction::Action(Action::NoOp)),
            MenuItem::new("hello", MenuAction::Action(Action::NoOp)),
        ];
        let mut content = MenuContent::new("Title", MenuContext::Root, items, None, false);

        content.nav(MenuMotion::Up, 10, Some(&content.matches("t")));
        assert_eq!(content.current_index, 1); // wraps to last filtered item (`test`)

        content.nav(MenuMotion::Down, 10, Some(&content.matches("t")));
        assert_eq!(content.current_index, 0); // wraps back to first filtered item (`termitype`)
    }

    #[test]
    fn test_menu_content_find_by_shortcut() {
        let items = vec![
            MenuItem::new("1", MenuAction::Action(actions::Action::Quit)).shortcut('A'),
            MenuItem::new("2", MenuAction::Action(actions::Action::Quit))
                .shortcut('B')
                .disabled(true),
            MenuItem::new("3", MenuAction::Action(actions::Action::Quit)).shortcut('C'),
        ];
        let content = MenuContent::new("Title", MenuContext::Root, items, None, false);

        let found = content.find_by_shortcut('A');
        assert!(found.is_some());
        assert_eq!(found.unwrap().0, 0);

        let not_found = content.find_by_shortcut('B'); // disabled
        assert!(not_found.is_none());

        let not_found2 = content.find_by_shortcut('D');
        assert!(not_found2.is_none());
    }

    #[test]
    fn test_menu_back() {
        let config = Config::default();
        let mut menu = Menu::new();
        menu.open(MenuContext::Root, &config).unwrap();
        assert!(menu.is_open());
        menu.back().unwrap();
        assert!(!menu.is_open());
    }

    #[test]
    fn test_menu_current_menu() {
        let config = Config::default();
        let mut menu = Menu::new();
        assert!(menu.current_menu().is_none());
        menu.open(MenuContext::Root, &config).unwrap();
        assert!(menu.current_menu().is_some());
    }

    #[test]
    fn test_menu_current_item() {
        let config = Config::default();
        let mut menu = Menu::new();
        assert!(menu.current_item().is_none());
        menu.open(MenuContext::Root, &config).unwrap();
        assert!(menu.current_item().is_some()); // root must always have items
    }

    #[test]
    fn test_menu_current_items() {
        let config = Config::default();
        let mut menu = Menu::new();
        assert!(menu.current_items().is_empty());
        menu.open(MenuContext::Root, &config).unwrap();
        assert!(!menu.current_items().is_empty());
    }

    #[test]
    fn test_menu_search_query() {
        let mut menu = Menu::new();
        assert_eq!(menu.search_query(), "");
        menu.search_query = "test".to_string();
        assert_eq!(menu.search_query(), "test");
    }

    #[test]
    fn test_menu_is_searching() {
        let mut menu = Menu::new();
        assert!(!menu.is_searching());
        menu.init_search();
        menu.update_search("test".to_string());
        assert!(menu.is_searching());
        assert_eq!(menu.search_query(), "test".to_string());
    }

    #[test]
    fn test_menu_search_confirm_should_clear_search_query() {
        let mut menu = Menu::new();
        let config = Config::default();
        menu.open(MenuContext::Root, &config).unwrap();
        menu.init_search();
        menu.update_search("theme".to_string());
        assert_eq!(menu.search_query(), "theme");

        menu.select(&config).unwrap();
        assert_eq!(menu.search_query(), "");
    }

    #[test]
    fn test_menu_go_back() {
        let config = Config::default();
        let mut menu = Menu::new();
        assert!(menu.stack.is_empty());
        menu.open(MenuContext::Root, &config).unwrap();
        assert!(menu.stack.len() == 1);
        menu.select(&config).unwrap();
        assert!(menu.stack.len() == 2);
        menu.back().unwrap();
        assert!(menu.stack.len() == 1);
        menu.back().unwrap();
        assert!(menu.stack.is_empty());
    }

    #[test]
    fn test_menu_content_items_with_query() {
        let items = vec![
            MenuItem::new("termitype", MenuAction::Action(Action::NoOp)),
            MenuItem::new("test", MenuAction::Action(Action::NoOp)),
            MenuItem::new("hi", MenuAction::Action(Action::NoOp)).disabled(true),
        ];
        let content = MenuContent::new("Title", MenuContext::Root, items, None, false);

        let all_items = content.items("");
        assert_eq!(all_items.len(), 3);

        let filtered = content.items("t");
        assert_eq!(filtered.len(), 2); // termitype and test
        assert_eq!(filtered[0].label, "termitype");
        assert_eq!(filtered[1].label, "test");

        let no_match = content.items("xyz");
        assert!(no_match.is_empty());
    }

    #[test]
    fn test_menu_content_cmd_palette_full_display_matching() {
        let mut theme_item = MenuItem::new("Monkeytype", MenuAction::Action(Action::NoOp));
        theme_item.tag = Some("theme".to_string());
        theme_item.description = Some("Monkeytype".to_string());

        let mut option_item = MenuItem::new("Symbols", MenuAction::Action(Action::NoOp));
        option_item.tag = Some("option".to_string());
        option_item.description = Some("Enable Symbols".to_string());
        option_item.description = Some("Disable Symbols".to_string());

        let items = vec![theme_item, option_item];
        let content = MenuContent::new("CP", MenuContext::CommandPalette, items, None, true);

        // match tag
        let filtered_theme = content.items("th");
        assert_eq!(filtered_theme.len(), 1);

        // match description
        let filtered_monkey = content.items("Mnk");
        assert_eq!(filtered_monkey.len(), 1);

        // match full display `theme: Monkeytype`
        let filtered_combo = content.items("thMonk");
        assert_eq!(filtered_combo.len(), 1);
    }

    #[test]
    fn test_menu_content_nav_with_query() {
        let items = vec![
            MenuItem::new("termitype", MenuAction::Action(Action::NoOp)),
            MenuItem::new("test", MenuAction::Action(Action::NoOp)),
            MenuItem::new("hi", MenuAction::Action(Action::NoOp)),
        ];
        let mut content = MenuContent::new("Title", MenuContext::Root, items, None, false);

        content.nav(MenuMotion::Down, 10, Some(&content.matches("t")));
        // must only have `termitype` and `test` as items, in that order
        assert_eq!(content.current_index, 1); // move to `test`

        content.nav(MenuMotion::Down, 10, Some(&content.matches("r")));
        assert_eq!(content.current_index, 0); // termitype
    }

    #[test]
    fn test_menu_navigate() {
        let config = Config::default();
        let mut menu = Menu::new();
        menu.open(MenuContext::Root, &config).unwrap();
        menu.navigate(MenuMotion::Down);
        if let Some(current_menu) = menu.current_menu() {
            assert_eq!(current_menu.current_index(), 1);
        }
    }

    #[test]
    fn test_menu_item_preview() {
        let item = MenuItem::new("Test", MenuAction::Action(Action::NoOp)).preivew();
        assert!(item.has_preview);
    }

    #[test]
    fn test_menu_item_action_with_search() {
        let config = Config::default();
        let mut app = App::new(&config);
        let theme_name = "Termitype Dark";
        theme::set_as_current_theme("Fallback").unwrap();
        assert!(!theme::is_using_preview_theme());

        assert_eq!(
            theme::current_theme().id().to_string(),
            "Fallback".to_string()
        );

        app.handler
            .handle_menu_open(&mut app, MenuContext::Themes)
            .unwrap();
        assert!(app.menu.is_open());
        assert!(!app.menu.is_empty());
        app.handler.handle_menu_init_search(&mut app).unwrap();
        app.handler
            .handle_menu_update_search(&mut app, theme_name.to_string())
            .unwrap();
        assert!(!app.menu.is_empty());

        let current_item = app.menu.current_item().unwrap();
        assert!(current_item.label == theme_name);

        let select_action = app.menu.select(&config).unwrap();
        assert_eq!(
            select_action,
            Some(Action::SetTheme(theme_name.to_string()))
        );
    }

    #[test]
    fn test_menu_search_no_matches_keeps_menu_open() {
        let config = Config::default();
        let mut menu = Menu::new();
        menu.open(MenuContext::Root, &config).unwrap();
        assert!(menu.is_open());
        assert!(!menu.current_items().is_empty());

        menu.init_search();
        menu.update_search("nonexistent".to_string());
        assert!(menu.is_open());
        assert!(menu.current_items().is_empty());
        assert!(menu.is_searching());
        assert_eq!(menu.search_query(), "nonexistent");
    }

    #[test]
    fn test_menu_exit_search_clears_query_and_mode() {
        let config = Config::default();
        let mut menu = Menu::new();
        menu.open(MenuContext::Root, &config).unwrap();

        menu.init_search();
        menu.update_search("test".to_string());
        assert!(menu.is_searching());
        assert_eq!(menu.search_query(), "test");

        menu.exit_search();
        assert!(!menu.is_searching());
        assert_eq!(menu.search_query(), "");
    }

    #[test]
    fn test_menu_backspace_while_searching() {
        let config = Config::default();
        let mut menu = Menu::new();
        menu.open(MenuContext::Root, &config).unwrap();
        menu.init_search();

        menu.update_search("t2".to_string());
        assert!(menu.is_searching());
        assert_eq!(menu.search_query(), "t2");

        menu.backspace_search();
        assert_eq!(menu.search_query(), "t");

        menu.backspace_search();
        menu.backspace_search();
        assert!(menu.is_searching()); // backspace should *not* take us out of search mode
        assert!(menu.search_query().is_empty());
    }

    #[test]
    fn test_keep_menu_open_when_selecting_item_without_close_on_select() {
        let config = Config::default();
        let mut menu = Menu::new();
        menu.open(MenuContext::Options, &config).unwrap();
        assert!(menu.is_open());
        assert!(!menu.current_items().is_empty());
        let current_item = menu.current_item().unwrap();

        assert!(!current_item.close_on_select);

        menu.select(&config).unwrap();

        assert!(menu.is_open());
    }

    #[test]
    fn test_close_after_selection_with_close_on_select() {
        let config = Config::default();
        let mut menu = Menu::new();
        menu.open(MenuContext::Themes, &config).unwrap();
        assert!(menu.is_open());
        assert!(!menu.current_items().is_empty());
        let current_item = menu.current_item().unwrap();

        assert!(current_item.close_on_select);

        menu.select(&config).unwrap();

        assert!(!menu.is_open());
    }

    #[test]
    fn test_close_after_cmd_selection_in_command_palette() {
        let config = Config::default();
        let mut menu = Menu::new();
        menu.open(MenuContext::CommandPalette, &config).unwrap();
        menu.update_search("Enable symbols".to_string());
        assert!(menu.is_open());
        assert_eq!(menu.current_items().len(), 1);
        let current_item = menu.current_item().unwrap();
        let target_action = MenuAction::Action(Action::Enable(Setting::Symbols));

        assert_eq!(current_item.action, target_action);
        assert!(!current_item.close_on_select);

        // on command palette we ALWAYS want to close the palette after selection no matter what
        menu.select(&config).unwrap();

        assert!(!menu.is_open());
    }

    #[test]
    fn test_close_menu_while_searching_should_clear_search() {
        let config = Config::default();
        let mut menu = Menu::new();
        menu.open(MenuContext::Root, &config).unwrap();
        let text = "test string".to_string();
        assert!(!menu.is_searching());
        menu.init_search(); // NOTE(ema) is annoying having to init search rather than automatically starting on search
        menu.update_search(text.clone());
        assert!(menu.is_searching());
        assert_eq!(menu.search_query(), text);

        menu.close().unwrap();
        menu.open(MenuContext::Root, &config).unwrap();
        assert!(!menu.is_searching());
    }

    /// The search the simple way: ranks everything again whenever somebody asks, and compares whole
    /// items instead of where they are
    mod simple {
        use super::*;
        use crate::common::strings::fuzzy_match;

        fn match_rank(text: &str, pattern: &str) -> Option<u8> {
            let (text, pattern) = (text.to_lowercase(), pattern.to_lowercase());
            let mut found = text.match_indices(&pattern);
            let is_word_start = |(at, _)| !text[..at].ends_with(char::is_alphanumeric);
            if text == pattern {
                Some(0)
            } else if text.starts_with(&pattern) {
                Some(1)
            } else if found.any(is_word_start) {
                Some(2)
            } else if text.contains(&pattern) {
                Some(3)
            } else {
                fuzzy_match(&text, &pattern).then_some(4)
            }
        }

        pub fn items<'a>(menu: &'a MenuContent, query: &str) -> Vec<&'a MenuItem> {
            if query.is_empty() {
                return menu.items.iter().collect();
            }
            let rank = |item: &MenuItem| {
                let tag = item.get_tag();
                let (label, full) = if menu.is_cmd_palette {
                    let label = item.get_description();
                    (label.clone(), format!("{tag}: {label}"))
                } else {
                    (item.get_label(), tag.clone())
                };
                let other = [tag, full].map(|text| match_rank(&text, query).map(|rank| rank + 10));
                let ranks = [match_rank(&label, query), other[0], other[1]];
                ranks.into_iter().flatten().min()
            };
            let items = menu.items.iter().filter(|item| !item.is_disabled);
            let mut items: Vec<_> = items.filter(|item| rank(item).is_some()).collect();
            items.sort_by_key(|item| rank(item));
            items
        }

        pub fn current_index(menu: &MenuContent, query: &str) -> usize {
            let current = menu.current_item().unwrap();
            let mut items = items(menu, query).into_iter();
            items.position(|item| item == current).unwrap_or(0)
        }

        /// Selects an item, or the first one if there is none
        fn select(menu: &mut MenuContent, item: Option<MenuItem>) {
            let is_item = |other: &MenuItem| Some(other) == item.as_ref();
            menu.current_index = menu.items.iter().position(is_item).unwrap_or(0);
        }

        pub fn search(menu: &mut MenuContent, query: &str) {
            let items = items(menu, query);
            let is_gone = !items.contains(&menu.current_item().unwrap());
            let best = items.first().copied().cloned();
            if is_gone || menu.is_cmd_palette {
                select(menu, best);
            }
            menu.scroll_offset = 0;
        }

        pub fn navigate(menu: &mut MenuContent, motion: MenuMotion, height: usize, query: &str) {
            let items = items(menu, query);
            if items.is_empty() {
                return;
            }
            let position = current_index(menu, query);
            let new = MenuContent::calculate_new_index(motion, position, items.len(), height);
            let item = items[new].clone();
            select(menu, Some(item));
            let position = if query.is_empty() { new } else { position };
            MenuContent::update_scroll_offset(menu, position, height);
        }
    }

    const ALL_MENUS: [MenuContext; 13] = [
        MenuContext::Root,
        MenuContext::Options,
        MenuContext::Themes,
        MenuContext::Time,
        MenuContext::Words,
        MenuContext::Language,
        MenuContext::Cursor,
        MenuContext::Ascii,
        MenuContext::VisibleLines,
        MenuContext::Results,
        MenuContext::Race,
        MenuContext::About,
        MenuContext::CommandPalette,
    ];

    /// Items that are harder to search than the real ones
    fn odd_items() -> Vec<MenuItem> {
        let names = [
            "ΟΔΟΣ",
            "ΟΔΟΣ Σ",
            "İstanbul",
            "Straße",
            "ÑANDÚ",
            "日本語",
            "\u{212a}",
            "",
            " ",
            "a",
            "A: a",
            "é",
        ];
        let mut items = Vec::new();
        for (idx, name) in names.into_iter().enumerate() {
            let mut item = MenuItem::action(name, Action::SetTime(idx as u16));
            item.tag = [None, Some("Σ"), Some("tag"), Some("")][idx % 4].map(String::from);
            item.description = (idx % 3 == 0).then(|| format!("{name} Tag: ΑΣ"));
            item.shortcut = [None, Some('Σ'), Some('T')][idx % 3];
            items.push(item.disabled(idx % 5 == 4));
        }
        items
    }

    /// Mostly parts of what is there, but in any case, with letters missing or with some too many
    fn random_query(rng: &mut StdRng, items: &[MenuItem]) -> String {
        let mut query = String::new();
        for _ in 0..rng.random_range(1..=3) {
            let item = items.choose(rng).unwrap();
            let text = [item.get_label(), item.get_description(), item.get_tag()];
            let chars: Vec<char> = text.choose(rng).unwrap().chars().collect();
            let start = rng.random_range(0..=chars.len());
            let end = rng.random_range(start..=chars.len());
            let keep = [0.5, 1.0].choose(rng).copied().unwrap();
            let kept = chars[start..end].iter().filter(|_| rng.random_bool(keep));
            query.extend(kept);
            if rng.random_bool(0.3) {
                query.push(random_char(rng));
            }
            if rng.random_bool(0.5) {
                break;
            }
        }
        match rng.random_range(0..6) {
            0 => query.to_uppercase(),
            1 => query.to_lowercase(),
            2 if rng.random_bool(0.1) => query.repeat(200),
            _ => query,
        }
    }

    fn random_char(rng: &mut StdRng) -> char {
        let chars: Vec<char> = "aeinorstDTL  :-_[]19éÉσςΣİıß\u{212a}日\u{307}\u{200b}😀"
            .chars()
            .collect();
        *chars.choose(rng).unwrap()
    }

    #[test]
    fn searches_find_the_same_as_the_simple_way() {
        let mut rng = StdRng::seed_from_u64(1);
        let config = Config::default();
        let mut menus: Vec<MenuContent> = ALL_MENUS
            .map(|ctx| menu_builder::build_menu_from_context(ctx, &config))
            .into();
        for ctx in [MenuContext::Root, MenuContext::CommandPalette] {
            menus.push(MenuContent::new("Odd", ctx, odd_items(), None, false));
        }
        for menu in menus {
            for _ in 0..60 {
                let query = random_query(&mut rng, &menu.items);
                let (found, expected) = (menu.items(&query), simple::items(&menu, &query));
                assert_eq!(found, expected, "{query:?} in {}", menu.title);
            }
        }
    }

    /// We only look at where an item is, which is not enough if there are two of the same
    #[test]
    fn no_menu_has_an_item_twice() {
        let config = Config::default();
        for ctx in ALL_MENUS {
            let menu = menu_builder::build_menu_from_context(ctx, &config);
            for (idx, item) in menu.items.iter().enumerate() {
                let is_same =
                    |other: &MenuItem| other.label == item.label && other.action == item.action;
                assert_eq!(menu.items.iter().position(is_same), Some(idx), "{item:?}");
            }
        }
    }

    /// Whatever somebody does in the menus, it always shows what a new search would
    #[test]
    fn the_matches_are_never_out_of_date() {
        let mut rng = StdRng::seed_from_u64(2);
        let config = Config::default();
        let mut menu = Menu::new();
        for step in 0..1500 {
            if !menu.is_open() {
                let ctx = ALL_MENUS.choose(&mut rng).unwrap();
                menu.open(ctx.clone(), &config).unwrap();
            }
            menu.ui_height = rng.random_range(1..20);
            let height = menu.ui_height;
            // what only touches the current menu is done once more, the simple way
            let mut expected = menu.current_menu().unwrap().clone();
            let mut is_same_menu = true;
            let action = rng.random_range(0..100);
            match action {
                0..30 => {
                    let letter = if rng.random_bool(0.8) {
                        random_query(&mut rng, &expected.items).chars().next()
                    } else {
                        Some(random_char(&mut rng))
                    };
                    let mut query = menu.search_query().to_string();
                    query.extend(letter);
                    simple::search(&mut expected, &query);
                    menu.update_search(query);
                }
                30..45 => {
                    let mut query = menu.search_query().to_string();
                    if query.pop().is_some() {
                        simple::search(&mut expected, &query);
                    }
                    menu.backspace_search();
                }
                45..85 => {
                    let motion = [
                        MenuMotion::Up,
                        MenuMotion::Down,
                        MenuMotion::PageUp,
                        MenuMotion::PageDown,
                        MenuMotion::Home,
                        MenuMotion::End,
                    ];
                    let motion = motion.choose(&mut rng).unwrap().clone();
                    simple::navigate(&mut expected, motion.clone(), height, menu.search_query());
                    menu.navigate(motion);
                }
                _ => {
                    is_same_menu = false;
                    match action {
                        // whether or not there is still something in the search field
                        85..88 => {
                            let ctx = ALL_MENUS.choose(&mut rng).unwrap();
                            menu.open(ctx.clone(), &config).unwrap();
                        }
                        88..91 => menu.back().unwrap(),
                        91..93 => menu.init_search(),
                        93..95 => menu.exit_search(),
                        95..97 => menu.clear_search(),
                        97 => menu.close().unwrap(),
                        _ => _ = menu.select(&config).unwrap(),
                    }
                }
            }

            let query = menu.search_query();
            let Some(content) = menu.current_menu() else {
                assert!(menu.current_items().is_empty());
                assert_eq!(menu.current_index(), None);
                continue;
            };
            let context = format!("{query:?} in {}, step {step}", content.title);
            if is_same_menu {
                assert_eq!(content.current_index, expected.current_index, "{context}");
                assert_eq!(content.scroll_offset, expected.scroll_offset, "{context}");
            }
            let items = simple::items(content, query);
            assert_eq!(menu.current_items(), items, "{context}");
            let index = simple::current_index(content, query);
            assert_eq!(menu.current_index(), Some(index), "{context}");
        }
    }
}
