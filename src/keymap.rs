//! All keys, what they do, and the ones that the user wants to have instead.
//!
//! Everything about keys comes from one list: what a key press does, the hints on the screen, the
//! list of keys in the menu, and the names in the settings file.

use crate::{
    actions::Action,
    input::InputContext::{self, *},
    leaderboard::{LeaderboardMotion, SortColumn},
    menu::{MenuContext, MenuMotion},
    stats::FilterPart,
    variants::ResultsVariant,
};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use std::{collections::HashMap, fmt, str::FromStr, sync::OnceLock};

const CTRL: KeyModifiers = KeyModifiers::CONTROL;
const ALT: KeyModifiers = KeyModifiers::ALT;
const SHIFT: KeyModifiers = KeyModifiers::SHIFT;

const MENU: InputContext = Menu { searching: false };
const SEARCH: InputContext = Menu { searching: true };
const CONTEXTS: [InputContext; 9] = [
    Idle,
    Typing,
    Completed,
    MENU,
    SEARCH,
    Modal,
    Leaderboard,
    Stats,
    Palette,
];

const fn place(ctx: InputContext) -> usize {
    match ctx {
        Idle => 0,
        Typing => 1,
        Completed => 2,
        MENU => 3,
        SEARCH => 4,
        Modal => 5,
        Leaderboard => 6,
        Stats => 7,
        Palette => 8,
    }
}

/// A key, together with the ones that are held down
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Key {
    modifiers: KeyModifiers,
    code: KeyCode,
}

impl Key {
    /// Capital letters are keys of their own, and not letters with shift. Terminals do not agree on
    /// whether they tell about shift.
    const fn new(modifiers: KeyModifiers, code: KeyCode) -> Self {
        let modifiers = match code {
            KeyCode::Char(_) | KeyCode::BackTab => modifiers.difference(SHIFT),
            _ => modifiers,
        };
        Self { modifiers, code }
    }

    /// Whether it writes something, or takes it back
    pub const fn is_text(self) -> bool {
        self.modifiers.is_empty() && matches!(self.code, KeyCode::Char(_) | KeyCode::Backspace)
    }

    const fn is_arrow(self) -> bool {
        self.modifiers.is_empty()
            && matches!(
                self.code,
                KeyCode::Left | KeyCode::Right | KeyCode::Up | KeyCode::Down
            )
    }
}

impl From<&KeyEvent> for Key {
    fn from(event: &KeyEvent) -> Self {
        Self::new(event.modifiers, event.code)
    }
}

const NAMES: [(&str, KeyCode); 16] = [
    ("enter", KeyCode::Enter),
    ("tab", KeyCode::Tab),
    ("esc", KeyCode::Esc),
    ("space", KeyCode::Char(' ')),
    ("backspace", KeyCode::Backspace),
    ("delete", KeyCode::Delete),
    ("insert", KeyCode::Insert),
    ("home", KeyCode::Home),
    ("end", KeyCode::End),
    ("pageup", KeyCode::PageUp),
    ("pagedown", KeyCode::PageDown),
    ("left", KeyCode::Left),
    ("right", KeyCode::Right),
    ("up", KeyCode::Up),
    ("down", KeyCode::Down),
    ("escape", KeyCode::Esc),
];

/// Such as `x`, `X`, `f5`, `ctrl+left` or `alt+x`
impl FromStr for Key {
    type Err = String;

    fn from_str(name: &str) -> Result<Self, Self::Err> {
        let mut modifiers = KeyModifiers::NONE;
        let mut rest = name.trim();
        'modifiers: loop {
            for (prefix, modifier) in [("ctrl+", CTRL), ("alt+", ALT), ("shift+", SHIFT)] {
                let start = rest.get(..prefix.len()).unwrap_or_default();
                if start.eq_ignore_ascii_case(prefix) && rest.len() > prefix.len() {
                    modifiers |= modifier;
                    rest = &rest[prefix.len()..];
                    continue 'modifiers;
                }
            }
            break;
        }
        let mut chars = rest.chars();
        let code = match (chars.next(), chars.next()) {
            (Some(chr), None) => KeyCode::Char(chr),
            _ => {
                let rest = rest.to_lowercase();
                let number = rest.strip_prefix('f').and_then(|rest| rest.parse().ok());
                match NAMES.iter().find(|(name, _)| *name == rest) {
                    Some((_, code)) => *code,
                    None => match number {
                        Some(number @ 1..=12) => KeyCode::F(number),
                        _ => return Err(format!("there is no key '{name}'")),
                    },
                }
            }
        };
        let is_ctrl = modifiers.contains(CTRL);
        let code = match code {
            // terminals send the same for some of them, and nothing at all for others
            KeyCode::Char('i' | 'I') if is_ctrl => return Err(same(name, "tab")),
            KeyCode::Char('m' | 'M') if is_ctrl => return Err(same(name, "enter")),
            KeyCode::Char('[') if is_ctrl => return Err(same(name, "esc")),
            KeyCode::Char(chr) if is_ctrl => {
                if !chr.is_ascii_alphabetic() && chr != ' ' {
                    return Err(format!("a terminal does not tell about {name}"));
                }
                if modifiers.contains(SHIFT) {
                    let chr = chr.to_ascii_lowercase();
                    return Err(same(name, &format!("ctrl+{chr}")));
                }
                KeyCode::Char(chr.to_ascii_lowercase())
            }
            KeyCode::Char(chr) if modifiers.contains(SHIFT) => {
                if !chr.is_alphabetic() {
                    return Err(format!(
                        "write what {name} types instead, as that depends on the keyboard"
                    ));
                }
                KeyCode::Char(chr.to_uppercase().next().unwrap_or(chr))
            }
            KeyCode::Tab if modifiers.contains(SHIFT) => KeyCode::BackTab,
            code => code,
        };
        Ok(Self::new(modifiers, code))
    }
}

fn same(name: &str, other: &str) -> String {
    format!("a terminal can not tell {name} from {other}")
}

impl fmt::Display for Key {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        for (modifier, name) in [(CTRL, "ctrl+"), (ALT, "alt+"), (SHIFT, "shift+")] {
            if self.modifiers.contains(modifier) {
                f.write_str(name)?;
            }
        }
        match self.code {
            KeyCode::BackTab => f.write_str("shift+tab"),
            KeyCode::Left => f.write_str("←"),
            KeyCode::Right => f.write_str("→"),
            KeyCode::Up => f.write_str("↑"),
            KeyCode::Down => f.write_str("↓"),
            KeyCode::F(number) => write!(f, "f{number}"),
            code => match NAMES.iter().find(|(_, other)| *other == code) {
                Some((name, _)) => f.write_str(name),
                None => write!(f, "{code}"),
            },
        }
    }
}

/// Something that keys can do
#[derive(Debug)]
struct Binding {
    /// How it is called in the settings file
    name: &'static str,
    /// The usual keys for it, separated by spaces
    keys: &'static str,
    /// What it does, for the list of keys
    about: &'static str,
    /// Only used if the full description would be cut off.
    compact: Option<&'static str>,
    /// Where it does what
    actions: &'static [(&'static [InputContext], Action)],
}

const fn binding(
    name: &'static str,
    keys: &'static str,
    about: &'static str,
    actions: &'static [(&'static [InputContext], Action)],
) -> Binding {
    Binding {
        name,
        keys,
        about,
        compact: None,
        actions,
    }
}

struct Section {
    /// Its part of `[keys]` in the settings file. The first one is `[keys]` itself
    name: &'static str,
    title: &'static str,
    /// Somebody types there, so letters can not do anything else
    is_for_typing: bool,
    bindings: &'static [Binding],
}

const TEST_AND_RESULTS: &[InputContext] = &[Idle, Typing, Completed];
const LISTS: &[InputContext] = &[MENU, SEARCH];

/// The more specific ones are later
#[rustfmt::skip]
static SECTIONS: [Section; 7] = [
    Section { name: "", title: "Anywhere", is_for_typing: true, bindings: &[
        binding("quit", "ctrl+c ctrl+z", "Quit", &[(&CONTEXTS, Action::Quit)]),
        binding("toggle_menu", "ctrl+space", "Open or close menu", &[(&CONTEXTS, Action::MenuToggle)]).compact("Toggle menu"),
        binding("toggle_stats", "ctrl+s", "Open or close stats", &[(&CONTEXTS, Action::StatsToggle)]).compact("Toggle stats"),
        binding("toggle_leaderboard", "ctrl+l", "Open or close leaderboard", &[(&CONTEXTS, Action::LeaderboardToggle)]).compact("Leaderboard"),
        binding("random_theme", "ctrl+t", "Random theme", &[(&CONTEXTS, Action::RandomizeTheme)]),
    ]},
    Section { name: "test", title: "Test", is_for_typing: true, bindings: &[
        binding("next_test", "tab", "Next test", &[(TEST_AND_RESULTS, Action::Restart)]),
        binding("menu", "esc", "Open the menu", &[(TEST_AND_RESULTS, Action::MenuOpen(MenuContext::Root))]),
        binding("commands", "ctrl+p", "Search for a command", &[(TEST_AND_RESULTS, Action::CommandPaletteOpen)]).compact("Commands"),
        binding("race", "ctrl+r", "Choose who to race", &[(TEST_AND_RESULTS, Action::MenuOpen(MenuContext::Race))]).compact("Pick opponent"),
        binding("previous_mode", "left", "Previous kind of test", &[(&[Idle], Action::SwitchMode(false))]).compact("Previous mode"),
        binding("next_mode", "right", "Next kind of test", &[(&[Idle], Action::SwitchMode(true))]).compact("Next mode"),
        binding("longer", "up", "Longer test", &[(&[Idle], Action::CycleNextLength)]),
        binding("shorter", "down", "Shorter test", &[(&[Idle], Action::CyclePreviousLength)]),
        // most terminals send ctrl+h for ctrl+backspace
        binding("delete_word", "ctrl+backspace alt+backspace ctrl+w ctrl+h", "Delete the word", &[(&[Typing], Action::BackspaceWord)]).compact("Delete word"),
    ]},
    Section { name: "results", title: "Results", is_for_typing: false, bindings: &[
        binding("repeat", "r R", "Repeat the test", &[(&[Completed], Action::Redo)]).compact("Repeat test"),
        binding("practice", "p", "Practice missed words", &[(&[Completed], Action::PracticeMissedWords)]).compact("Missed words"),
        binding("copy", "c", "Copy the result", &[(&[Completed], Action::CopyResult)]).compact("Copy result"),
        binding("next_test", "N", "Next test", &[(&[Completed], Action::Restart)]),
        binding("previous_view", "left", "Previous view", &[(&[Completed], Action::CyclePreviousResult)]),
        binding("next_view", "right", "Next view", &[(&[Completed], Action::CycleNextResult)]),
        binding("graph", "g", "Graph", &[(&[Completed], Action::SetResultVariant(ResultsVariant::Graph))]),
        binding("neofetch", "n", "Neofetch", &[(&[Completed], Action::SetResultVariant(ResultsVariant::Neofetch))]),
        binding("minimal", "m", "Minimal", &[(&[Completed], Action::SetResultVariant(ResultsVariant::Minimal))]),
        binding("banner", "b", "Banner", &[(&[Completed], Action::SetResultVariant(ResultsVariant::Banner))]),
        binding("flip_banner", "f", "Flip banner", &[(&[Completed], Action::FlipBanner)]),
        binding("share_banner", "s", "Preview banner", &[(&[Completed], Action::ShareBanner)]).compact("Share banner"),
        binding("badges", "a", "Go to badges", &[(&[Completed], Action::OpenBadges)]),
        binding("retry_challenge", "t", "Retry challenge", &[(&[Completed], Action::Challenge)]).compact("Retry test"),
        binding("next_art", "up", "Next ASCII art", &[(&[Completed], Action::CycleNextArt)]).compact("Next art"),
        binding("previous_art", "down", "Previous ASCII art", &[(&[Completed], Action::CyclePreviousArt)]).compact("Previous art"),
        binding("quit", "q", "Quit", &[(&[Completed], Action::Quit)]),
    ]},
    Section { name: "stats", title: "Stats", is_for_typing: false, bindings: &[
        binding("close", "esc q", "Close", &[(&[Stats], Action::StatsClose)]),
        binding("previous_page", "left", "Previous page or badge", &[(&[Stats], Action::StatsPage(false))]).compact("Move left"),
        binding("next_page", "right tab", "Next page or badge", &[(&[Stats], Action::StatsPage(true))]).compact("Move right"),
        binding("badges", "b", "Go to badges", &[(&[Stats], Action::OpenBadges)]),
        binding("badge_group", "space", "Next badge group", &[(&[Stats], Action::BadgeGroup)]).compact("Next group"),
        binding("challenge", "enter", "Try selected badge", &[(&[Stats], Action::Challenge)]).compact("Try badge"),
        binding("follow", "f", "Follow an unfinished goal", &[(&[Stats], Action::FollowBadge)]).compact("Follow goal"),
        binding("pin", "p", "Pin or unpin badge", &[(&[Stats], Action::PinBadge(None))]).compact("Pin badge"),
        binding("pin_first", "1", "Swap into first slot", &[(&[Stats], Action::PinBadge(Some(0)))]).compact("First slot"),
        binding("pin_second", "2", "Swap into second slot", &[(&[Stats], Action::PinBadge(Some(1)))]).compact("Second slot"),
        binding("pin_third", "3", "Swap into third slot", &[(&[Stats], Action::PinBadge(Some(2)))]).compact("Third slot"),
        binding("previous_key", "up", "Previous key or badge row", &[(&[Stats], Action::StatsKey(false))]).compact("Move up"),
        binding("next_key", "down", "Next key or badge row", &[(&[Stats], Action::StatsKey(true))]).compact("Move down"),
        binding("date", "r", "Filter by date", &[(&[Stats], Action::StatsFilter(FilterPart::Range, true))]).compact("Next period"),
        binding("date_back", "R", "The same backwards", &[(&[Stats], Action::StatsFilter(FilterPart::Range, false))]).compact("Prev period"),
        binding("length", "m", "Filter by test length", &[(&[Stats], Action::StatsFilter(FilterPart::Length, true))]).compact("Next length"),
        binding("length_back", "M", "The same backwards", &[(&[Stats], Action::StatsFilter(FilterPart::Length, false))]).compact("Prev length"),
        binding("language", "l", "Filter by language", &[(&[Stats], Action::StatsFilter(FilterPart::Language, true))]).compact("Next language"),
        binding("language_back", "L", "The same backwards", &[(&[Stats], Action::StatsFilter(FilterPart::Language, false))]).compact("Prev language"),
        binding("sort", "s", "Sort keys and words", &[(&[Stats], Action::StatsOrder)]).compact("Sort"),
    ]},
    Section { name: "leaderboard", title: "Leaderboard", is_for_typing: false, bindings: &[
        binding("close", "esc q", "Close", &[(&[Leaderboard], Action::LeaderboardClose)]),
        binding("up", "up k", "Previous result", &[(&[Leaderboard], Action::LeaderboardNav(LeaderboardMotion::Up))]).compact("Prev result"),
        binding("down", "down j", "Next result", &[(&[Leaderboard], Action::LeaderboardNav(LeaderboardMotion::Down))]),
        binding("page_up", "pageup", "Page up", &[(&[Leaderboard], Action::LeaderboardNav(LeaderboardMotion::PageUp))]),
        binding("page_down", "pagedown", "Page down", &[(&[Leaderboard], Action::LeaderboardNav(LeaderboardMotion::PageDown))]),
        binding("first", "g home", "First result", &[(&[Leaderboard], Action::LeaderboardNav(LeaderboardMotion::Home))]),
        binding("last", "G end", "Last result", &[(&[Leaderboard], Action::LeaderboardNav(LeaderboardMotion::End))]),
    ]},
    Section { name: "menu", title: "Menu", is_for_typing: false, bindings: &[
        binding("up", "up k ctrl+p", "Previous item", &[(LISTS, Action::MenuNav(MenuMotion::Up))]),
        binding("down", "down j ctrl+n", "Next item", &[(LISTS, Action::MenuNav(MenuMotion::Down))]),
        binding("page_up", "pageup", "Page up", &[(LISTS, Action::MenuNav(MenuMotion::PageUp))]),
        binding("page_down", "pagedown", "Page down", &[(LISTS, Action::MenuNav(MenuMotion::PageDown))]),
        binding("first", "home", "First item", &[(LISTS, Action::MenuNav(MenuMotion::Home))]),
        binding("last", "end", "Last item", &[(LISTS, Action::MenuNav(MenuMotion::End))]),
        binding("select", "enter space ctrl+y", "Select", &[(LISTS, Action::MenuSelect), (&[Modal], Action::ModalConfirm)]),
        binding("search", "/", "Search", &[(&[MENU], Action::MenuInitSearch)]),
        binding("back", "esc", "Go back", &[(&[MENU], Action::MenuGoBack), (&[SEARCH], Action::MenuExitSearch), (&[Modal], Action::ModalClose)]),
        binding("close", "q", "Close", &[(&[MENU], Action::MenuClose)]),
    ]},
    Section { name: "palette", title: "Command palette", is_for_typing: true, bindings: &[
        binding("up", "up shift+tab ctrl+p ctrl+k", "Previous item", &[(&[Palette], Action::PaletteNav(MenuMotion::Up))]),
        binding("down", "down tab ctrl+n ctrl+j", "Next item", &[(&[Palette], Action::PaletteNav(MenuMotion::Down))]),
        binding("page_up", "pageup", "Page up", &[(&[Palette], Action::PaletteNav(MenuMotion::PageUp))]),
        binding("page_down", "pagedown", "Page down", &[(&[Palette], Action::PaletteNav(MenuMotion::PageDown))]),
        binding("first", "home", "First item", &[(&[Palette], Action::PaletteNav(MenuMotion::Home))]),
        binding("last", "end", "Last item", &[(&[Palette], Action::PaletteNav(MenuMotion::End))]),
        binding("select", "enter ctrl+y", "Select", &[(&[Palette], Action::PaletteSelect)]),
        binding("back", "esc", "Go back", &[(&[Palette], Action::PaletteBack)]),
        binding("delete_word", "ctrl+backspace alt+backspace ctrl+w ctrl+h", "Delete the word", &[(&[Palette], Action::PaletteDeleteWord)]).compact("Delete word"),
        binding("clear", "ctrl+u", "Delete the search", &[(&[Palette], Action::PaletteClear)]).compact("Clear search"),
    ]},
];

/// Keys that nobody can change. They are first letters or belong to typing
#[rustfmt::skip]
static FIXED: [(&str, InputContext, Action); 12] = [
    ("backspace", Typing, Action::Backspace),
    ("backspace", SEARCH, Action::MenuBackspaceSearch),
    ("backspace", Modal, Action::ModalBackspace),
    ("backspace", Palette, Action::PaletteBackspace),
    ("m", Leaderboard, Action::LeaderboardSort(SortColumn::Mode)),
    ("l", Leaderboard, Action::LeaderboardSort(SortColumn::Language)),
    ("w", Leaderboard, Action::LeaderboardSort(SortColumn::Wpm)),
    ("r", Leaderboard, Action::LeaderboardSort(SortColumn::RawWpm)),
    ("a", Leaderboard, Action::LeaderboardSort(SortColumn::Accuracy)),
    ("c", Leaderboard, Action::LeaderboardSort(SortColumn::Consistency)),
    ("e", Leaderboard, Action::LeaderboardSort(SortColumn::ErrorCount)),
    ("d", Leaderboard, Action::LeaderboardSort(SortColumn::CreatedAt)),
];

/// Whatever else is changed, this one always gets you out
const EMERGENCY_EXIT: Key = Key::new(CTRL, KeyCode::Char('c'));

/// What the user wants to have instead of the usual keys
#[derive(Debug, Default, Clone, PartialEq)]
pub struct UserKeys {
    /// The place of the section, the place of the binding in it, and its keys
    bindings: Vec<(usize, usize, Vec<Key>)>,
}

impl UserKeys {
    /// Whether there is a part of `[keys]` with this name
    pub fn is_section(name: &str) -> bool {
        SECTIONS.iter().skip(1).any(|section| section.name == name)
    }

    /// Changes the keys of a binding in a section, which is an empty name for `[keys]` itself.
    /// What is wrong is left out and described.
    pub fn set(&mut self, section_name: &str, name: &str, keys: &[&str]) -> Vec<String> {
        let mut sections = SECTIONS.iter().enumerate();
        let found = sections.find(|(_, section)| section.name == section_name);
        let Some((section_idx, section)) = found else {
            return vec![format!("there is no section '{section_name}'")];
        };
        // Older files use the names of the sections as keys, which TOML only allows without the section.
        let binding_name = match (section_name, name) {
            ("", "stats") => "toggle_stats",
            ("", "leaderboard") => "toggle_leaderboard",
            _ => name,
        };
        let mut bindings = section.bindings.iter();
        let Some(idx) = bindings.position(|binding| binding.name == binding_name) else {
            return vec![format!("there is no '{name}'")];
        };
        if self
            .bindings
            .iter()
            .any(|(s, i, _)| (*s, *i) == (section_idx, idx))
        {
            return vec![format!(
                "{binding_name} is set twice, keeping the first binding"
            )];
        }
        let mut problems = Vec::new();
        let mut accepted = Vec::new();
        for text in keys {
            let key = match text.parse::<Key>() {
                Ok(key) => key,
                Err(problem) => {
                    problems.push(format!("{name}: {problem}"));
                    continue;
                }
            };
            let binding = &section.bindings[idx];
            let is_quit = section_idx == 0 && binding.name == "quit";
            let user = self.bindings.iter().find(|(other_section, other, keys)| {
                *other_section == section_idx
                    && keys.contains(&key)
                    && section.bindings[*other].is_next_to(binding)
            });
            if key == EMERGENCY_EXIT && !is_quit {
                problems.push(format!("{name}: {key} always quits"));
            } else if section.is_for_typing && key.is_text() {
                problems.push(format!("{name}: {text} is needed for typing"));
            } else if let Some((_, other, _)) = user {
                let other = section.bindings[*other].name;
                problems.push(format!("{name}: {text} is already used for {other}"));
            } else {
                accepted.push(key);
            }
        }
        // the usual keys are better than none, if none is not what was asked for
        if keys.is_empty() || !accepted.is_empty() {
            self.bindings.push((section_idx, idx, accepted));
        }
        problems
    }
}

impl Binding {
    const fn compact(mut self, label: &'static str) -> Self {
        self.compact = Some(label);
        self
    }

    /// Whether there is a place where both of them do something
    fn is_next_to(&self, other: &Self) -> bool {
        let places = |binding: &'static [(&'static [InputContext], Action)]| {
            binding.iter().flat_map(|(places, _)| places.iter())
        };
        places(self.actions).any(|place| places(other.actions).any(|other| place == other))
    }
}

/// What each key does in each place
#[derive(Debug)]
pub struct KeyMap {
    places: [HashMap<Key, Action>; CONTEXTS.len()],
    /// The keys of each binding that made it, in the order of the list. Those of the user may have
    /// taken away some of the others.
    keys: Vec<(&'static Binding, Vec<Key>)>,
}

impl KeyMap {
    pub fn new(user: &UserKeys) -> Self {
        let mut map = Self {
            places: Default::default(),
            keys: Vec::new(),
        };
        let mut all: Vec<Vec<Vec<Key>>> = Vec::new();
        for section in &SECTIONS {
            let usual = section.bindings.iter().map(|binding| {
                let keys = binding.keys.split(' ').map(str::parse);
                keys.map(|key| key.expect("a key that exists")).collect()
            });
            all.push(usual.collect());
        }
        let is_changed = |section: usize, idx: usize| {
            let mut bindings = user.bindings.iter();
            bindings.any(|(other_section, other, _)| (*other_section, *other) == (section, idx))
        };
        for (key, ctx, action) in &FIXED {
            let key = key.parse().expect("a key that exists");
            map.places[place(*ctx)].insert(key, action.clone());
        }
        // later ones replace earlier ones, so what the user wants comes last, and there the more
        // specific one
        for (section, keys) in all.iter().enumerate() {
            for (idx, keys) in keys.iter().enumerate() {
                if !is_changed(section, idx) {
                    map.bind(&SECTIONS[section].bindings[idx], keys);
                }
            }
        }
        let mut changes: Vec<_> = user.bindings.iter().collect();
        changes.sort_by_key(|(section, _, _)| *section);
        for (section, idx, keys) in changes {
            map.bind(&SECTIONS[*section].bindings[*idx], keys);
            all[*section][*idx].clone_from(keys);
        }
        for places in &mut map.places {
            places.insert(EMERGENCY_EXIT, Action::Quit);
        }
        let quit = &mut all[0][0];
        if !quit.contains(&EMERGENCY_EXIT) {
            quit.push(EMERGENCY_EXIT);
        }

        for (section, keys) in SECTIONS.iter().zip(all) {
            for (binding, mut keys) in section.bindings.iter().zip(keys) {
                keys.retain(|key| map.does(*key, binding));
                map.keys.push((binding, keys));
            }
        }
        map
    }

    fn bind(&mut self, binding: &Binding, keys: &[Key]) {
        for (contexts, action) in binding.actions {
            for ctx in *contexts {
                let is_for_typing = matches!(*ctx, SEARCH | Modal | Palette);
                for key in keys.iter().filter(|key| !(is_for_typing && key.is_text())) {
                    self.places[place(*ctx)].insert(*key, action.clone());
                }
            }
        }
    }

    /// Whether the key still does this somewhere
    fn does(&self, key: Key, binding: &Binding) -> bool {
        binding.actions.iter().any(|(contexts, action)| {
            let mut contexts = contexts.iter();
            contexts.any(|ctx| self.places[place(*ctx)].get(&key) == Some(action))
        })
    }

    pub fn get(&self, key: Key, ctx: InputContext) -> Option<&Action> {
        self.places[place(ctx)].get(&key)
    }

    /// The keys to show for something, for example `esc`, or `←→` for two things that belong together.
    /// Empty if there is no key for it
    pub fn hint(&self, ctx: InputContext, actions: &[Action]) -> String {
        let mut keys = Vec::new();
        for action in actions {
            let bindings = self.keys.iter().filter(|(binding, _)| {
                let mut actions = binding.actions.iter();
                actions.any(|(places, other)| other == action && places.contains(&ctx))
            });
            let found = bindings.flat_map(|(_, keys)| keys);
            let mut found = found.filter(|key| self.get(**key, ctx) == Some(action));
            let Some(first) = found.next() else {
                continue;
            };
            keys.push(*first);
        }
        let is_short = keys.iter().all(|key| key.is_arrow());
        let names: Vec<String> = keys.iter().map(Key::to_string).collect();
        names.join(if is_short { "" } else { " " })
    }

    /// The title of each section, and what there is in it with its keys
    pub fn sections(&self) -> impl Iterator<Item = (&'static str, Vec<(&'static str, String)>)> {
        self.sections_with(|about, _, keys| (about, keys))
    }

    /// Keep compact descriptions alongside the actions when building the menu.
    pub(crate) fn sections_with<T>(
        &self,
        describe: impl Fn(&'static str, Option<&'static str>, String) -> T,
    ) -> impl Iterator<Item = (&'static str, Vec<T>)> {
        let mut keys = self.keys.iter();
        SECTIONS.iter().map(move |section| {
            let bindings = keys.by_ref().take(section.bindings.len());
            let lines = bindings.map(|(binding, keys)| {
                let keys: Vec<String> = keys.iter().map(Key::to_string).collect();
                describe(binding.about, binding.compact, keys.join(" "))
            });
            (section.title, lines.collect())
        })
    }
}

static KEYMAP: OnceLock<KeyMap> = OnceLock::new();

/// Uses these keys from now on. It has to be called before anything asks for a key
pub fn init(user: &UserKeys) {
    if KEYMAP.set(KeyMap::new(user)).is_err() {
        crate::log_error!("The keys of the user came too late");
    }
}

pub fn keymap() -> &'static KeyMap {
    KEYMAP.get_or_init(|| KeyMap::new(&UserKeys::default()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(name: &str) -> Key {
        name.parse().unwrap()
    }

    #[test]
    fn test_names_of_keys() {
        for (name, modifiers, code) in [
            ("x", KeyModifiers::NONE, KeyCode::Char('x')),
            ("X", KeyModifiers::NONE, KeyCode::Char('X')),
            ("shift+x", KeyModifiers::NONE, KeyCode::Char('X')),
            ("+", KeyModifiers::NONE, KeyCode::Char('+')),
            ("Ctrl+X", CTRL, KeyCode::Char('x')),
            ("ctrl+space", CTRL, KeyCode::Char(' ')),
            ("alt+shift+left", ALT.union(SHIFT), KeyCode::Left),
            ("alt++", ALT, KeyCode::Char('+')),
            ("shift+tab", KeyModifiers::NONE, KeyCode::BackTab),
            ("F12", KeyModifiers::NONE, KeyCode::F(12)),
            ("Escape", KeyModifiers::NONE, KeyCode::Esc),
        ] {
            assert_eq!(key(name), Key { modifiers, code }, "{name}");
        }
        for name in [
            "",
            "hello",
            "f13",
            "f0",
            "ctrl+",
            "ctrl+i",
            "ctrl+m",
            "ctrl+[",
            "ctrl+1",
            "ctrl+/",
            "ctrl+shift+a",
            "shift+1",
            "super+x",
        ] {
            assert!(name.parse::<Key>().is_err(), "{name}");
        }
        for name in [
            "ctrl+x",
            "alt+f5",
            "shift+tab",
            "shift+f1",
            "space",
            "esc",
            "X",
        ] {
            assert_eq!(key(name).to_string(), name);
        }
        // whether there is shift or not depends on the terminal
        let event = KeyEvent::new(KeyCode::Char('?'), SHIFT);
        assert_eq!(Key::from(&event), key("?"));
    }

    /// Every usual key does what it is there for, and no two of them get in each other's way
    #[test]
    fn test_the_usual_keys_are_complete() {
        let map = KeyMap::new(&UserKeys::default());
        let mut kept = map.keys.iter();
        for section in &SECTIONS {
            let mut names: Vec<&str> = section.bindings.iter().map(|it| it.name).collect();
            names.sort_unstable();
            names.dedup();
            assert_eq!(names.len(), section.bindings.len());
            for binding in section.bindings {
                if section.name.is_empty() {
                    assert!(!UserKeys::is_section(binding.name), "{}", binding.name);
                }
                let expected: Vec<Key> = binding.keys.split(' ').map(key).collect();
                assert_eq!(kept.next().unwrap().1, expected, "{}", binding.name);
                if section.is_for_typing {
                    assert!(expected.iter().all(|key| !key.is_text()));
                }
            }
        }
        for (name, ctx, action) in &FIXED {
            assert_eq!(map.get(key(name), *ctx), Some(action));
        }
    }

    #[test]
    fn test_the_keys_of_the_user_come_first() {
        let mut user = UserKeys::default();
        assert!(user.set("results", "copy", &["r", "y"]).is_empty());
        assert!(user.set("", "stats", &["ctrl+p"]).is_empty());
        assert!(user.set("test", "race", &["ctrl+s"]).is_empty());
        assert!(user.set("results", "practice", &[]).is_empty());
        let map = KeyMap::new(&user);
        let get = |name, ctx| map.get(key(name), ctx);

        assert_eq!(get("r", Completed), Some(&Action::CopyResult));
        assert_eq!(get("y", Completed), Some(&Action::CopyResult));
        assert_eq!(get("c", Completed), None);
        assert_eq!(get("p", Completed), None);
        // it still has its other key, and the hint knows about that
        assert_eq!(get("R", Completed), Some(&Action::Redo));
        assert_eq!(map.hint(Completed, &[Action::Redo]), "R");
        assert_eq!(map.hint(Completed, &[Action::PracticeMissedWords]), "");
        // even in a place where the key usually does something more specific
        for ctx in CONTEXTS {
            assert_eq!(get("ctrl+p", ctx), Some(&Action::StatsToggle), "{ctx:?}");
        }
        let race = Action::MenuOpen(MenuContext::Race);
        assert_eq!(get("ctrl+s", Typing), Some(&race));
        assert_eq!(get("ctrl+s", MENU), None);
        assert_eq!(get("ctrl+r", Typing), None);
    }

    #[test]
    fn test_there_is_always_a_way_out() {
        let mut user = UserKeys::default();
        assert!(user.set("", "quit", &[]).is_empty());
        let problems = user.set("results", "copy", &["ctrl+c"]);
        assert_eq!(problems, ["copy: ctrl+c always quits"]);
        let map = KeyMap::new(&user);
        for ctx in CONTEXTS {
            assert_eq!(map.get(EMERGENCY_EXIT, ctx), Some(&Action::Quit));
            assert_eq!(map.get(key("ctrl+z"), ctx), None);
        }
    }

    #[test]
    fn test_what_is_wrong_is_left_out() {
        let mut user = UserKeys::default();
        for (section, name, keys, problem) in [
            (
                "test",
                "next_test",
                "n",
                "next_test: n is needed for typing",
            ),
            (
                "test",
                "menu",
                "backspace",
                "menu: backspace is needed for typing",
            ),
            ("", "stats", "S", "stats: S is needed for typing"),
            ("menu", "fly", "f", "there is no 'fly'"),
            ("moon", "up", "f", "there is no section 'moon'"),
            ("menu", "up", "hyper", "up: there is no key 'hyper'"),
        ] {
            assert_eq!(user.set(section, name, &[keys]), [problem]);
        }
        assert_eq!(user, UserKeys::default());

        assert!(user.set("results", "copy", &["y"]).is_empty());
        let problems = user.set("results", "practice", &["y", "x"]);
        assert_eq!(problems, ["practice: y is already used for copy"]);
        let map = KeyMap::new(&user);
        let action = Some(&Action::PracticeMissedWords);
        assert_eq!(map.get(key("x"), Completed), action);
        // these are never needed at the same time
        assert!(user.set("test", "longer", &["ctrl+f"]).is_empty());
        assert!(user.set("test", "delete_word", &["ctrl+f"]).is_empty());
    }

    /// A letter for the menu must not keep somebody from searching for a word with it
    #[test]
    fn test_letters_are_text_while_searching() {
        let mut user = UserKeys::default();
        assert!(user.set("menu", "select", &["l", "f2"]).is_empty());
        assert!(user.set("menu", "back", &["h", "backspace"]).is_empty());
        let map = KeyMap::new(&user);
        assert_eq!(map.get(key("l"), MENU), Some(&Action::MenuSelect));
        assert_eq!(map.get(key("backspace"), MENU), Some(&Action::MenuGoBack));
        for ctx in [SEARCH, Modal] {
            assert_eq!(map.get(key("l"), ctx), None);
            assert_eq!(map.get(key("h"), ctx), None);
        }
        let backspace = map.get(key("backspace"), SEARCH);
        assert_eq!(backspace, Some(&Action::MenuBackspaceSearch));
        assert_eq!(map.get(key("f2"), Modal), Some(&Action::ModalConfirm));
    }

    #[test]
    fn test_the_docs_know_all_keys() {
        // it is not part of the package, and does not have to be
        let Ok(docs) = std::fs::read_to_string("docs/config.md") else {
            return;
        };
        for section in &SECTIONS {
            for binding in section.bindings {
                let keys: Vec<String> = binding
                    .keys
                    .split(' ')
                    .map(|it| format!("`{it}`"))
                    .collect();
                let cells = [
                    format!("`{}`", binding.name),
                    keys.join(" "),
                    binding.about.to_string(),
                ];
                let is_there = docs.lines().any(|line| {
                    let line: Vec<&str> = line.split('|').map(str::trim).collect();
                    line.windows(3).any(|part| part == cells)
                });
                assert!(is_there, "{} {}", section.title, binding.name);
            }
        }
    }

    #[test]
    fn test_hints() {
        let map = KeyMap::new(&UserKeys::default());
        let modes = [false, true].map(Action::SwitchMode);
        assert_eq!(map.hint(Idle, &modes), "←→");
        let lengths = [Action::CycleNextLength, Action::CyclePreviousLength];
        assert_eq!(map.hint(Idle, &lengths), "↑↓");
        assert_eq!(map.hint(Idle, &[Action::Restart]), "tab");
        assert_eq!(map.hint(Stats, &[Action::LeaderboardToggle]), "ctrl+l");
        let ends = [LeaderboardMotion::Home, LeaderboardMotion::End];
        let ends = ends.map(Action::LeaderboardNav);
        assert_eq!(map.hint(Leaderboard, &ends), "g G");
    }
}
