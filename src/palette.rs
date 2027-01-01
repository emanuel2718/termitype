//! The command palette: everything there is to do and to change, to be found by typing.
//!
//! At first it shows groups such as `theme…`, which lead to a list of their own. A search looks at
//! everything in all of them, so there is no need to know where something is.

use crate::{
    actions::Action,
    badges::Badge,
    builders::menu_builder::{build_menu_from_context, current_value, is_current},
    common::fuzzy::{Matcher, Query, Rating, Text},
    config::{Config, Setting},
    constants::{
        MAX_CUSTOM_LINE_COUNT, MAX_CUSTOM_TIME, MAX_CUSTOM_WORD_COUNT, MIN_CUSTOM_LINE_COUNT,
        MIN_CUSTOM_TIME, MIN_CUSTOM_WORD_COUNT,
    },
    menu::{MenuAction, MenuContext, MenuItem, MenuMotion},
    modal::{Modal, ModalContext},
};
use std::cmp::Reverse;

/// Between a group and what is in it
pub const SEPARATOR: &str = " › ";
/// A search that starts with it is only about what is in the groups
const FLAT: char = '>';

/// How many of the last commands are at the top
const MAX_RECENT: usize = 3;
/// How many commands are remembered
const MAX_REMEMBERED: usize = 30;
/// Whoever searches for the same again wants the same again
const SAME_SEARCH: i32 = 40;

enum Source {
    /// Everything from a menu
    Menu(MenuContext),
    /// On or off
    Setting(Setting),
    Challenges,
    Command(Action),
    /// It is about a result, so there has to be one
    ResultCommand(Action),
}

use Source::{Command, Menu, ResultCommand, Setting as Switch};

/// What there is, with other words that somebody may look for
#[rustfmt::skip]
static LIST: &[(&str, &str, Source)] = &[
    ("next test", "restart start begin new type typing", ResultCommand(Action::Restart)),
    ("repeat the test", "redo again retry same", ResultCommand(Action::Redo)),
    ("practice missed words", "mistakes errors wrong", ResultCommand(Action::PracticeMissedWords)),
    ("copy the result", "share clipboard", ResultCommand(Action::CopyResult)),
    ("time", "seconds duration length timer mode", Menu(MenuContext::Time)),
    ("words", "count length mode", Menu(MenuContext::Words)),
    ("quote", "book passage length mode", Menu(MenuContext::Quote)),
    ("language", "dictionary code", Menu(MenuContext::Language)),
    ("race", "ghost bot opponent against pace", Menu(MenuContext::Race)),
    ("punctuation", "commas dots", Switch(Setting::Punctuation)),
    ("numbers", "digits", Switch(Setting::Numbers)),
    ("symbols", "special characters", Switch(Setting::Symbols)),
    ("theme", "color colour scheme", Menu(MenuContext::Themes)),
    ("random theme", "shuffle color colour scheme", Command(Action::RandomizeTheme)),
    ("results", "view screen", Menu(MenuContext::Results)),
    ("ascii art", "picture logo", Menu(MenuContext::Ascii)),
    ("lines", "visible height rows", Menu(MenuContext::VisibleLines)),
    ("cursor", "caret", Menu(MenuContext::Cursor)),
    ("live wpm", "speed", Switch(Setting::LiveWPM)),
    ("animations", "motion smooth", Switch(Setting::Animations)),
    ("notifications", "messages toasts", Switch(Setting::ShowNotifications)),
    ("hostname", "neofetch computer", Switch(Setting::ShowHostname)),
    ("save results", "history", Switch(Setting::SaveResults)),
    ("save replays", "recordings", Switch(Setting::SaveReplays)),
    ("next test", "restart start begin new type typing", Command(Action::Restart)),
    ("repeat the test", "redo again retry same", Command(Action::Redo)),
    ("leaderboard", "scores history best", Command(Action::LeaderboardOpen)),
    ("stats", "statistics progress history", Command(Action::StatsToggle)),
    ("badges", "case achievement goals pin follow stats", Command(Action::OpenBadges)),
    ("challenge", "try badge fresh", Source::Challenges),
    ("banner name", "handle profile alias", Command(Action::ModalOpen(ModalContext::BannerName))),
    ("show pinned badges", "neofetch badges", Switch(Setting::ShowBadges)),
    ("share banner", "preview copy pins", ResultCommand(Action::ShareBanner)),
    ("keys", "help shortcuts bindings hotkeys", Command(Action::MenuOpen(MenuContext::Keys))),
    ("about", "version info", Command(Action::MenuOpen(MenuContext::About))),
    ("delete all replays", "remove clear recordings", Command(Action::ModalOpen(ModalContext::DeleteReplays))),
    ("reset everything", "delete remove clear wipe", Command(Action::ModalOpen(ModalContext::Reset))),
    ("exit termitype", "quit close leave", Command(Action::ModalOpen(ModalContext::ExitConfirmation))),
];

#[derive(Debug, Clone, PartialEq)]
pub enum Kind {
    /// Leads to what is in it
    Group,
    Run(Action),
    /// Asks for a value, right where the search is
    Ask(ModalContext),
}

#[derive(Debug, Clone)]
pub struct Entry {
    pub kind: Kind,
    /// The place of the group that it belongs to
    pub group: Option<usize>,
    pub name: String,
    /// What a group is set to, or more about something else
    pub about: String,
    pub is_current: bool,
    /// The group and the name, to be searched
    text: Text,
    other_names: Text,
    /// Settings with only two values have both of them in the search, so there is no need to go to them
    is_switch: bool,
    /// Made from a number in the search. It is not there without one
    number: Option<Number>,
    is_available: bool,
}

#[derive(Debug, Clone, Copy)]
struct Number {
    unit: &'static str,
    min: usize,
    max: usize,
    to_action: fn(usize) -> Action,
}

const TIME: Number = Number {
    unit: "second",
    min: MIN_CUSTOM_TIME,
    max: MAX_CUSTOM_TIME,
    to_action: |secs| Action::SetTime(secs as u16),
};
const WORDS: Number = Number {
    unit: "word",
    min: MIN_CUSTOM_WORD_COUNT,
    max: MAX_CUSTOM_WORD_COUNT,
    to_action: |count| Action::SetWords(count as u16),
};
const LINES: Number = Number {
    unit: "visible line",
    min: MIN_CUSTOM_LINE_COUNT,
    max: MAX_CUSTOM_LINE_COUNT,
    to_action: |count| Action::SetLineCount(count as u8),
};

impl Entry {
    fn new(
        kind: Kind,
        name: impl Into<String>,
        other_names: &str,
        group: Option<(usize, &str)>,
    ) -> Self {
        let name = name.into();
        Self {
            kind,
            group: group.map(|(idx, _)| idx),
            text: Text::new(group.map_or("", |(_, name)| name), &name),
            name,
            about: String::new(),
            is_current: false,
            other_names: Text::new("", other_names),
            is_switch: false,
            number: None,
            is_available: true,
        }
    }

    /// Where the name starts in the text that is searched
    pub const fn name_start(&self) -> usize {
        self.text.name_start()
    }
}

/// What somebody chose before, and what they had typed for it. The last one is first
#[derive(Debug, Clone, Default, PartialEq)]
struct History {
    choices: Vec<(String, String)>,
}

impl History {
    const BETWEEN_CHOICES: char = '|';
    const AFTER_SEARCH: char = ':';

    fn parse(text: &str) -> Self {
        let choices = text.split(Self::BETWEEN_CHOICES);
        let choices = choices.filter_map(|choice| choice.split_once(Self::AFTER_SEARCH));
        Self {
            choices: choices
                .map(|(query, name)| (query.to_string(), name.to_string()))
                .take(MAX_REMEMBERED)
                .collect(),
        }
    }

    fn add(&mut self, query: &str, name: String) {
        let is_special = |chr: char| {
            chr == Self::BETWEEN_CHOICES || chr == Self::AFTER_SEARCH || chr.is_control()
        };
        if name.contains(is_special) {
            return;
        }
        let query = query.trim().to_lowercase().replace(is_special, " ");
        self.choices.retain(|(_, other)| *other != name);
        self.choices.insert(0, (query, name));
        self.choices.truncate(MAX_REMEMBERED);
    }

    fn write(&self) -> String {
        let choices = self.choices.iter();
        let choices: Vec<String> = choices
            .map(|(query, name)| format!("{query}{}{name}", Self::AFTER_SEARCH))
            .collect();
        choices.join(&Self::BETWEEN_CHOICES.to_string())
    }
}

/// What happens when something is selected
#[derive(Debug, Clone, PartialEq)]
pub enum Selected {
    /// It is still open, there may be something else to see now
    Nothing,
    Run(Action),
    /// A value was entered. It may be empty, if everything should stay as it is
    Value(ModalContext, String),
}

#[derive(Debug, Clone)]
pub struct Palette {
    entries: Vec<Entry>,
    /// The entries that were chosen before, with where they are in the history
    remembered: Vec<(usize, usize)>,
    history: History,
    group: Option<usize>,
    query: String,
    /// The same, taken apart
    search: Query,
    allows_typos: bool,
    /// The entries in the list, the best ones first
    found: Vec<usize>,
    selected: usize,
    /// Whether somebody chose what is selected, or at least could have
    is_deliberate: bool,
    /// The value to enter, if there is one
    pub input: Option<Modal>,
    /// How many entries are visible
    pub height: usize,
    matcher: Matcher,
}

impl Palette {
    pub fn new(config: &Config, has_result: bool) -> Self {
        let mut palette = Self {
            entries: Vec::with_capacity(700),
            remembered: Vec::new(),
            history: History::parse(config.command_history()),
            group: None,
            query: String::new(),
            search: Query::default(),
            allows_typos: false,
            found: Vec::new(),
            selected: 0,
            is_deliberate: false,
            input: None,
            height: 10,
            matcher: Matcher::default(),
        };
        for (name, other_names, source) in LIST {
            palette.add(config, has_result, name, other_names, source);
        }
        for (place, (_, name)) in palette.history.choices.iter().enumerate() {
            let mut entries = palette.entries.iter();
            if let Some(idx) = entries.position(|entry| palette.has_name(entry, name)) {
                palette.remembered.push((idx, place));
            }
        }
        palette.find();
        palette
    }

    fn add(
        &mut self,
        config: &Config,
        has_result: bool,
        name: &'static str,
        other_names: &str,
        source: &Source,
    ) {
        let idx = self.entries.len();
        match source {
            Command(action) | ResultCommand(action) => {
                // after a test they are at the top, and there is no need for them twice
                let is_for_result = matches!(source, ResultCommand(_));
                let is_for_both = matches!(action, Action::Restart | Action::Redo);
                if is_for_result == has_result || !(is_for_result || is_for_both) {
                    let kind = Kind::Run(action.clone());
                    self.entries.push(Entry::new(kind, name, other_names, None));
                }
            }
            Switch(setting) => {
                let is_on = config.is_enabled(setting.clone());
                let value = if is_on { "on" } else { "off" };
                let mut group = Entry::new(Kind::Group, name, other_names, None);
                group.about = value.to_string();
                group.is_switch = true;
                self.entries.push(group);
                for (value, other_names, action) in [
                    ("off", "disable hide no", Action::Disable(setting.clone())),
                    ("on", "enable show yes", Action::Enable(setting.clone())),
                ] {
                    let mut entry =
                        Entry::new(Kind::Run(action), value, other_names, Some((idx, name)));
                    entry.is_current = is_on == (value == "on");
                    entry.is_switch = true;
                    self.entries.push(entry);
                }
            }
            Source::Challenges => {
                self.entries
                    .push(Entry::new(Kind::Group, name, other_names, None));
                for badge in Badge::all() {
                    let action = Kind::Run(Action::StartChallenge(badge));
                    let aliases = format!("badge {} {}", badge.discipline(), badge.name());
                    let mut entry = Entry::new(action, badge.id(), &aliases, Some((idx, name)));
                    entry.about = badge.rule();
                    entry.is_current = config.challenge == Some(badge);
                    self.entries.push(entry);
                }
            }
            Menu(ctx) => {
                let mut group = Entry::new(Kind::Group, name, other_names, None);
                let group_value = current_value(config, ctx);
                group.about.clone_from(&group_value);
                self.entries.push(group);
                let menu = build_menu_from_context(ctx.clone(), config);
                for item in menu.items("") {
                    if let Some(mut entry) = to_entry(item, ctx, (idx, name)) {
                        entry.is_current = match &item.action {
                            MenuAction::Action(Action::SetTheme(name)) => *name == group_value,
                            MenuAction::Action(action) => is_current(config, action),
                            _ => false,
                        };
                        if entry.is_current && matches!(entry.kind, Kind::Ask(_)) {
                            entry.about.clone_from(&group_value);
                        }
                        self.entries.push(entry);
                    }
                }
                let number = match ctx {
                    MenuContext::Time => TIME,
                    MenuContext::Words => WORDS,
                    MenuContext::VisibleLines => LINES,
                    _ => return,
                };
                let mut entry = Entry::new(Kind::Run(Action::NoOp), "", "", Some((idx, name)));
                entry.number = Some(number);
                entry.is_available = false;
                self.entries.push(entry);
            }
        }
    }

    /// The group and the name, which is what stays the same from one session to the next
    fn full_name(&self, entry: &Entry) -> String {
        match entry.group {
            Some(group) => format!("{} {}", self.entries[group].name, entry.name),
            None => entry.name.clone(),
        }
    }

    /// Compare a history item without allocating the full name of every candidate.
    fn has_name(&self, entry: &Entry, name: &str) -> bool {
        match entry.group {
            Some(group) => {
                name.strip_prefix(self.entries[group].name.as_str())
                    .and_then(|rest| rest.strip_prefix(' '))
                    == Some(entry.name.as_str())
            }
            None => entry.name == name,
        }
    }

    pub fn query(&self) -> &str {
        &self.query
    }

    pub fn group(&self) -> Option<&Entry> {
        Some(&self.entries[self.group?])
    }

    /// The group of an entry, if it is not clear from where we are
    pub fn group_of(&self, entry: &Entry) -> Option<&Entry> {
        let group = entry.group.filter(|_| self.group.is_none())?;
        Some(&self.entries[group])
    }

    /// How many entries there are in the list
    pub fn len(&self) -> usize {
        self.found.len()
    }

    pub fn is_empty(&self) -> bool {
        self.found.is_empty()
    }

    pub const fn selected(&self) -> usize {
        self.selected
    }

    pub fn entry(&self, place: usize) -> Option<&Entry> {
        Some(&self.entries[*self.found.get(place)?])
    }

    /// Everything in the list
    pub fn entries(&self) -> impl Iterator<Item = &Entry> {
        self.found.iter().map(|idx| &self.entries[*idx])
    }

    /// What is selected, unless that is only because something has to be
    pub fn previewed(&self) -> Option<&Action> {
        if !self.is_deliberate || self.input.is_some() {
            return None;
        }
        match &self.entry(self.selected)?.kind {
            Kind::Run(action) => Some(action),
            _ => None,
        }
    }

    /// Which characters of an entry are the ones that were searched for, counted from the start of its
    /// group
    pub fn highlight(&mut self, place: usize, positions: &mut Vec<usize>) {
        positions.clear();
        if let Some(idx) = self.found.get(place)
            && !self.search.is_empty()
        {
            let entry = &self.entries[*idx];
            let start = self.group.map_or(0, |_| entry.name_start());
            self.matcher.highlight(
                &self.search,
                &entry.text,
                start,
                self.allows_typos,
                positions,
            );
        }
    }

    pub fn type_char(&mut self, chr: char) {
        self.type_chars(std::iter::once(chr));
    }

    /// Only the last search in a batch will be shown or previewed.
    pub(crate) fn type_chars(&mut self, chars: impl Iterator<Item = char>) {
        if let Some(input) = &mut self.input {
            for chr in chars {
                input.handle_input(chr);
            }
        } else {
            let old_len = self.query.len();
            self.query.extend(chars.filter(|chr| !chr.is_control()));
            if self.query.len() != old_len {
                self.find();
            }
        }
    }

    pub fn backspace(&mut self) {
        if let Some(input) = &mut self.input {
            input.handle_backspace();
        } else if self.query.pop().is_some() {
            self.find();
        } else {
            self.leave_group();
        }
    }

    pub fn delete_word(&mut self) {
        if self.input.is_some() {
            self.clear();
        } else if self.query.is_empty() {
            self.leave_group();
        } else {
            let query = self.query.trim_end();
            let end = query.rfind(char::is_whitespace).map_or(0, |at| at + 1);
            self.query.truncate(end);
            self.find();
        }
    }

    /// Deletes everything that was typed
    pub fn clear(&mut self) {
        if let Some(input) = &mut self.input {
            while input.buffer.as_ref().is_some_and(|it| !it.input.is_empty()) {
                input.handle_backspace();
            }
        } else {
            self.query.clear();
            self.find();
        }
    }

    /// One step back. False if there is none, so it is time to close
    pub fn back(&mut self) -> bool {
        self.input.take().is_some() || self.leave_group()
    }

    fn leave_group(&mut self) -> bool {
        let Some(group) = self.group.take() else {
            return false;
        };
        self.query.clear();
        self.find();
        // the last one, as it may be one of the recent ones too
        self.selected = self
            .found
            .iter()
            .rposition(|idx| *idx == group)
            .unwrap_or(0);
        self.is_deliberate = true;
        true
    }

    pub fn navigate(&mut self, motion: MenuMotion) {
        let Some(last) = self.found.len().checked_sub(1) else {
            return;
        };
        let page = self.height.saturating_sub(1).max(1);
        self.selected = match motion {
            MenuMotion::Up => self.selected.checked_sub(1).unwrap_or(last),
            MenuMotion::Down if self.selected >= last => 0,
            MenuMotion::Down => self.selected + 1,
            MenuMotion::PageUp => self.selected.saturating_sub(page),
            MenuMotion::PageDown => (self.selected + page).min(last),
            MenuMotion::Home => 0,
            MenuMotion::End => last,
            MenuMotion::Back => self.selected,
        };
        self.is_deliberate = true;
    }

    pub fn select(&mut self, config: &mut Config) -> Selected {
        if let Some(input) = &self.input {
            if input.is_unfinished() {
                return Selected::Nothing;
            }
            let value = input.get_value().unwrap_or_default();
            return Selected::Value(input.ctx.clone(), value);
        }
        let Some(idx) = self.found.get(self.selected).copied() else {
            return Selected::Nothing;
        };
        match self.entries[idx].kind.clone() {
            Kind::Group => {
                self.group = Some(idx);
                self.query.clear();
                self.find();
                Selected::Nothing
            }
            Kind::Ask(ctx) => {
                self.input = Some(Modal::with_current(ctx, config));
                Selected::Nothing
            }
            Kind::Run(action) => {
                // nobody should delete everything only because of pressing enter
                let is_risky = matches!(action, Action::ModalOpen(_));
                let entry = &self.entries[idx];
                if !is_risky && entry.number.is_none() {
                    let name = self.full_name(entry);
                    self.history.add(&self.query, name);
                    config.change_command_history(self.history.write());
                }
                Selected::Run(action)
            }
        }
    }

    /// Fills the list with what fits to the search
    fn find(&mut self) {
        let is_flat = self.group.is_none() && self.query.starts_with(FLAT);
        let query = if is_flat {
            &self.query[1..]
        } else {
            &self.query
        };
        let query = query.trim().to_lowercase();
        self.search = Query::new(&query);
        self.selected = 0;
        self.is_deliberate = !self.search.is_empty() || self.group.is_some();
        self.find_number();
        self.found.clear();

        if self.search.is_empty() {
            let is_shown = |entry: &Entry| {
                let is_here = match self.group {
                    Some(_) => entry.group == self.group,
                    None if is_flat => entry.kind != Kind::Group,
                    None => entry.group.is_none(),
                };
                is_here && entry.is_available
            };
            if self.group.is_none() && !is_flat {
                // what is in use already is nothing to go back to
                let recent = self.remembered.iter().map(|(idx, _)| *idx);
                let recent = recent.filter(|idx| !self.entries[*idx].is_current);
                self.found.extend(recent.take(MAX_RECENT));
            }
            let entries = self.entries.iter().enumerate();
            let shown = entries.filter(|(_, entry)| is_shown(entry));
            self.found.extend(shown.map(|(idx, _)| idx));
            if self.group.is_some() {
                let mut found = self.found.iter();
                let current = found.position(|idx| self.entries[*idx].is_current);
                self.selected = current.unwrap_or(0);
            }
            return;
        }

        self.allows_typos = false;
        let (mut rated, is_convincing) = self.rate(&query, is_flat);
        if !is_convincing {
            self.allows_typos = true;
            rated = self.rate(&query, is_flat).0;
        }
        rated.sort_unstable_by_key(|(rating, idx)| {
            let entry = &self.entries[*idx];
            let length = entry.text.len();
            // whatever is shorter has more of it that matches. If that is only the group, then
            // everything in it matches equally well, and is in the same order as there
            let order = if entry.is_switch {
                // the value that is not in use is the one to switch to
                (entry.name_start() + usize::from(entry.is_current), 0)
            } else if !rating.is_in_group {
                (length, 0)
            } else if rating.is_in_name {
                (entry.name_start(), length)
            } else {
                (entry.name_start(), usize::MAX)
            };
            (Reverse(rating.score), entry.number.is_some(), order, *idx)
        });
        self.found.extend(rated.iter().map(|(_, idx)| *idx));
    }

    /// Everything that matches with its score, and whether something of it really is what was searched for
    fn rate(&mut self, query: &str, is_flat: bool) -> (Vec<(Rating, usize)>, bool) {
        let mut rated = Vec::with_capacity(self.entries.len());
        let mut unlikely = Vec::new();
        let mut best = 0;
        for (idx, entry) in self.entries.iter().enumerate() {
            let is_group = entry.kind == Kind::Group;
            let is_here = match self.group {
                Some(_) => entry.group == self.group,
                None => !(is_group && (is_flat || entry.is_switch)),
            };
            if !is_here || !entry.is_available {
                continue;
            }
            // in a group its name says nothing, as everything there has it
            let (start, group) = match self.group {
                Some(_) => (entry.name_start(), None),
                None => (0, entry.group),
            };
            let group_names = group.map(|idx| &self.entries[idx].other_names);
            let rating = self.matcher.rate(
                &self.search,
                &entry.text,
                start,
                &entry.other_names,
                group_names,
                self.allows_typos,
            );
            if let Some(rating) = rating {
                best = best.max(rating.score);
                let list = match rating.is_convincing {
                    true => &mut rated,
                    false => &mut unlikely,
                };
                list.push((rating, idx));
            }
        }
        // letters that only happen to be there say nothing if there is something that really matches
        let is_convincing = !rated.is_empty();
        let limit = if is_convincing { best * 3 / 4 } else { 0 };
        rated.extend(
            unlikely
                .into_iter()
                .filter(|(rating, _)| rating.score >= limit),
        );
        for (rating, idx) in &mut rated {
            // the name of a group leads to the group, and not to something in it
            if !rating.is_in_name {
                continue;
            }
            // whoever turned something on with this search now wants to turn it off
            if self.entries[*idx].is_switch && self.entries[*idx].is_current {
                continue;
            }
            let mut remembered = self.remembered.iter();
            if let Some((_, place)) = remembered.find(|(other, _)| other == idx) {
                // the last ones only win if nothing else matches better
                rating.score += 8_i32.saturating_sub(*place as i32).max(1);
                if self.history.choices[*place].0 == query {
                    rating.score += SAME_SEARCH;
                }
            }
        }
        (rated, is_convincing)
    }

    /// `time 45` is all it takes to get there
    fn find_number(&mut self) {
        let mut words = self.query.split([' ', FLAT]);
        let number = words.find_map(|word| {
            let is_number = word.bytes().all(|byte| byte.is_ascii_digit());
            word.parse::<usize>().ok().filter(|_| is_number)
        });
        for idx in 0..self.entries.len() {
            let Some(kind) = self.entries[idx].number else {
                continue;
            };
            let number = number.filter(|number| (kind.min..=kind.max).contains(number));
            let action = number.map(kind.to_action);
            let group = self.entries[idx].group;
            // the usual ones are there anyway
            let is_new = action.as_ref().is_some_and(|action| {
                let mut others = self.entries.iter();
                !others.any(|other| {
                    other.group == group
                        && other.number.is_none()
                        && matches!(&other.kind, Kind::Run(other) if other == action)
                })
            });
            self.entries[idx].is_available = is_new;
            if let (Some(number), Some(action), Some(group), true) = (number, action, group, is_new)
            {
                let (name, about) = (&self.entries[group].name, &self.entries[group].about);
                let is_current = *about == number.to_string();
                let ending = if number == 1 { "" } else { "s" };
                let value = format!("{number} {}{ending}", kind.unit);
                let mut entry = Entry::new(Kind::Run(action), value, "", Some((group, name)));
                entry.number = Some(kind);
                entry.is_current = is_current;
                self.entries[idx] = entry;
            }
        }
    }
}

/// The same as in the menu, but with names that make sense on their own
fn to_entry(item: &MenuItem, ctx: &MenuContext, group: (usize, &str)) -> Option<Entry> {
    let MenuAction::Action(action) = &item.action else {
        return None;
    };
    let is_value = matches!(
        ctx,
        MenuContext::Time | MenuContext::Words | MenuContext::VisibleLines
    );
    let name = if is_value {
        item.get_description()
    } else {
        item.name().to_string()
    };
    let new = |kind, name: String, names: &str| Entry::new(kind, name, names, Some(group));
    let entry = match action {
        Action::ModalOpen(
            ctx @ (ModalContext::CustomTime
            | ModalContext::CustomWordCount
            | ModalContext::CustomLineCount),
        ) => new(
            Kind::Ask(ctx.clone()),
            "custom".to_owned(),
            "other own number",
        ),
        Action::ModalOpen(_) => new(
            Kind::Run(action.clone()),
            name.to_lowercase(),
            "custom text",
        ),
        // others chose these names
        Action::SetTheme(_) => new(Kind::Run(action.clone()), name, ""),
        Action::SetAsciiArt(art) => {
            let keywords = match art.as_str() {
                "Launch" => "speed rocket terminal",
                "Slipstream" => "speed wpm digits",
                "Tiers" => "speed tierlist rank grade",
                "Featured" => "badge pinned favorite",
                _ => "",
            };
            new(Kind::Run(action.clone()), name.to_lowercase(), keywords)
        }
        Action::SetOpponent(opponent) => {
            let mut entry = new(Kind::Run(action.clone()), name, "");
            entry.about = opponent.description();
            entry
        }
        _ => new(Kind::Run(action.clone()), name.to_lowercase(), ""),
    };
    Some(entry)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{config::Mode, menu::MenuContent, theme};

    /// Whatever the menu can do, the palette has to find
    #[test]
    fn test_the_palette_has_everything() {
        fn collect(menu: &MenuContent, config: &Config, actions: &mut Vec<Action>) {
            for item in menu.items("") {
                match &item.action {
                    MenuAction::Action(Action::Toggle(setting)) => actions.extend([
                        Action::Enable(setting.clone()),
                        Action::Disable(setting.clone()),
                    ]),
                    MenuAction::Action(action) => actions.push(action.clone()),
                    MenuAction::SubMenu(ctx) => {
                        let menu = build_menu_from_context(ctx.clone(), config);
                        if menu.is_informational {
                            actions.push(Action::MenuOpen(ctx.clone()));
                        }
                        collect(&menu, config, actions);
                    }
                    MenuAction::Info(..) => {}
                }
            }
        }
        let config = Config::default();
        let mut expected = Vec::new();
        let root = build_menu_from_context(MenuContext::Root, &config);
        collect(&root, &config, &mut expected);
        let found: Vec<Action> = Palette::new(&config, true)
            .entries
            .into_iter()
            .filter_map(|entry| match entry.kind {
                Kind::Run(action) => Some(action),
                Kind::Ask(ctx) => Some(Action::ModalOpen(ctx)),
                Kind::Group => None,
            })
            .collect();

        assert!(expected.len() > 100);
        for action in expected {
            assert!(found.contains(&action), "{action:?}");
        }
    }

    fn search(palette: &mut Palette, query: &str) {
        palette.clear();
        query.chars().for_each(|chr| palette.type_char(chr));
    }

    fn names(palette: &Palette) -> Vec<String> {
        let entries = palette.entries();
        entries.map(|entry| palette.full_name(entry)).collect()
    }

    fn selected(palette: &Palette) -> String {
        palette.full_name(palette.entry(palette.selected()).unwrap())
    }

    /// What people type, and what they want
    #[test]
    fn test_the_best_match_is_the_first_one() {
        let mut palette = Palette::new(&Config::default(), false);
        for (query, expected) in [
            // groups come before what is in them
            ("theme", "theme"),
            ("the", "theme"),
            ("lang", "language"),
            ("time", "time"),
            ("cur", "cursor"),
            // other words for them
            ("color", "theme"),
            ("caret", "cursor"),
            ("quit", "exit termitype"),
            ("restart", "next test"),
            ("help", "keys"),
            // names, their first letters, and any order
            ("dracula", "theme Dracula"),
            ("grdh", "theme Gruvbox Dark Hard"),
            ("mocha", "theme Catppuccin Mocha"),
            ("mocha cat", "theme Catppuccin Mocha"),
            ("cat-moc", "theme Catppuccin Mocha"),
            ("th drac", "theme Dracula"),
            ("spanish", "language spanish"),
            ("typescript", "language code_typescript"),
            ("neofetch", "results neofetch"),
            ("launch", "ascii art launch"),
            ("slipstream", "ascii art slipstream"),
            ("tiers", "ascii art tiers"),
            ("tierlist", "ascii art tiers"),
            // values
            ("60", "time 60 seconds"),
            ("60s", "time 60 seconds"),
            ("time 60", "time 60 seconds"),
            ("30 time", "time 30 seconds"),
            ("50 words", "words 50 words"),
            ("time custom", "time custom"),
            ("time 45", "time 45 seconds"),
            ("words 7", "words 7 words"),
            ("lines 7", "lines 7 visible lines"),
            // the value that is not in use yet
            ("punct", "punctuation on"),
            ("live wpm", "live wpm off"),
            ("enable sym", "symbols on"),
            ("disable anim", "animations off"),
            // typos
            ("dracual", "theme Dracula"),
            ("langauge", "language"),
            ("tehme", "theme"),
            ("spansih", "language spanish"),
            ("puncuation", "punctuation on"),
            ("leadrboard", "leaderboard"),
            // no groups
            (">theme random", "random theme"),
            (">stats", "stats"),
        ] {
            search(&mut palette, query);
            let found = names(&palette);
            let first = found.first().map_or("", String::as_str);
            let best = &found[..found.len().min(5)];
            assert_eq!(
                first.to_lowercase(),
                expected.to_lowercase(),
                "{query}: {best:?}"
            );
        }
        for query in ["klingon", "xqz", "'dracual", "time 9999", "🦀"] {
            search(&mut palette, query);
            assert!(palette.is_empty(), "{query}: {:?}", names(&palette));
        }
    }

    #[test]
    fn test_groups() {
        let mut config = Config::default();
        config.change_mode(Mode::with_time(60)).unwrap();
        let mut palette = Palette::new(&config, false);
        assert!(palette.previewed().is_none());
        search(&mut palette, "time");
        assert_eq!(palette.select(&mut config), Selected::Nothing);
        // it starts at what is in use, and only has what belongs to it
        assert_eq!(palette.query(), "");
        assert_eq!(selected(&palette), "time 60 seconds");
        assert_eq!(palette.len(), 5);
        assert!(palette.entries().all(|entry| entry.group == palette.group));
        // the name of the group is not what is searched for there
        search(&mut palette, "time");
        assert!(palette.is_empty());
        search(&mut palette, "15");
        assert_eq!(names(&palette), ["time 15 seconds"]);
        assert_eq!(
            palette.select(&mut config),
            Selected::Run(Action::SetTime(15))
        );

        // back to where we came from
        assert!(palette.back());
        assert_eq!(selected(&palette), "time");
        assert_eq!(palette.query(), "");
        assert!(!palette.back());
        palette.select(&mut config);
        palette.backspace();
        assert!(palette.group().is_none());
        // no matter how long somebody holds the key
        palette.backspace();
        assert_eq!(selected(&palette), "time");
    }

    #[test]
    fn test_moving_around() {
        let mut palette = Palette::new(&Config::default(), false);
        let last = palette.len() - 1;
        palette.height = 5;
        for (motion, expected) in [
            (MenuMotion::Up, last),
            (MenuMotion::Down, 0),
            (MenuMotion::PageUp, 0),
            (MenuMotion::PageDown, 4),
            (MenuMotion::Down, 5),
            (MenuMotion::End, last),
            (MenuMotion::PageDown, last),
            (MenuMotion::Home, 0),
        ] {
            palette.navigate(motion.clone());
            assert_eq!(palette.selected(), expected, "{motion:?}");
        }
        // whatever was selected before, enter runs the best match
        palette.navigate(MenuMotion::End);
        palette.type_char('s');
        assert_eq!(palette.selected(), 0);
        search(&mut palette, "xqz");
        palette.navigate(MenuMotion::Down);
        assert_eq!(palette.select(&mut Config::default()), Selected::Nothing);
    }

    #[test]
    fn test_values_are_entered_in_the_same_place() {
        let mut config = Config::default();
        let mut palette = Palette::new(&config, false);
        search(&mut palette, "time custom");
        assert_eq!(palette.select(&mut config), Selected::Nothing);
        assert!(palette.input.is_some());
        for chr in "4x5".chars() {
            palette.type_char(chr);
        }
        assert_eq!(
            palette.select(&mut config),
            Selected::Value(ModalContext::CustomTime, "45".to_string())
        );
        // nothing is not a time
        palette.clear();
        assert_eq!(palette.select(&mut config), Selected::Nothing);
        assert!(palette.back());
        assert!(palette.input.is_none() && palette.query() == "time custom");
    }

    #[test]
    fn current_custom_line_count_is_visible_and_editable() {
        let mut config = Config::default();
        config.change_visible_lines_count(10);
        let mut palette = Palette::new(&config, false);
        search(&mut palette, "lines");
        assert_eq!(palette.select(&mut config), Selected::Nothing);
        assert_eq!(selected(&palette), "lines custom");
        let current = palette.entry(palette.selected()).unwrap();
        assert!(current.is_current);
        assert_eq!(current.about, "10");
        assert_eq!(palette.select(&mut config), Selected::Nothing);
        for chr in "12".chars() {
            palette.type_char(chr);
        }
        assert_eq!(palette.select(&mut config), Selected::Nothing);
        palette.backspace();
        assert_eq!(
            palette.select(&mut config),
            Selected::Value(ModalContext::CustomLineCount, "1".to_string())
        );
    }

    #[test]
    fn test_what_is_in_use_has_a_mark() {
        let config = Config::default();
        let palette = Palette::new(&config, false);
        for (idx, group) in palette.entries.iter().enumerate() {
            // a time says nothing about how many words there are
            if group.kind != Kind::Group || group.about.is_empty() {
                continue;
            }
            // the settings may have the theme of the desktop or none that exists
            let within = palette.entries.iter().filter(|it| it.group == Some(idx));
            let marks = within.filter(|it| it.is_current).count();
            let is_known =
                group.name != "theme" || theme::available_themes().contains(&group.about);
            assert_eq!(marks, usize::from(is_known), "{}", group.name);
        }
    }

    #[test]
    fn test_deleting() {
        let mut palette = Palette::new(&Config::default(), false);
        search(&mut palette, "gruv dark  ");
        palette.delete_word();
        assert_eq!(palette.query(), "gruv ");
        palette.delete_word();
        assert_eq!(palette.query(), "");
        search(&mut palette, "日本");
        palette.backspace();
        assert_eq!(palette.query(), "日");
    }

    #[test]
    fn test_commands_for_results() {
        let count = |has_result, name: &str| {
            let palette = Palette::new(&Config::default(), has_result);
            let names = names(&palette);
            (
                names[0] == "next test",
                names.iter().filter(|it| *it == name).count(),
            )
        };
        assert_eq!(count(true, "copy the result"), (true, 1));
        assert_eq!(count(false, "copy the result"), (false, 0));
        assert_eq!(count(true, "next test"), (true, 1));
        assert_eq!(count(false, "next test"), (false, 1));
    }

    #[test]
    fn test_everything_at_once() {
        let mut palette = Palette::new(&Config::default(), false);
        search(&mut palette, ">");
        assert!(palette.len() > 400);
        assert!(palette.entries().all(|entry| entry.kind != Kind::Group));
        assert!(names(&palette).contains(&"theme Dracula".to_string()));
    }

    #[test]
    fn test_what_was_chosen_before() {
        let mut config = Config::default();
        let mut choose = |query: &str, steps: usize| {
            let mut palette = Palette::new(&config, false);
            search(&mut palette, query);
            (0..steps).for_each(|_| palette.navigate(MenuMotion::Down));
            let name = selected(&palette);
            palette.select(&mut config);
            name
        };
        // the same search leads to the same place the next time
        let third = choose("dark", 2);
        assert_eq!(choose("dark", 0), third);
        choose("exit", 0);
        choose("time 45", 0);
        choose("stats", 0);
        let mut palette = Palette::new(&config, false);
        let shown = names(&palette);
        assert_eq!(shown[..3], ["stats".to_string(), third, "time".to_string()]);
        // opening it must not change how anything looks
        assert!(palette.previewed().is_none());
        palette.navigate(MenuMotion::Down);
        assert!(matches!(palette.previewed(), Some(Action::SetTheme(_))));
        // a name that says it better is still better
        search(&mut palette, "dracula");
        assert_eq!(selected(&palette), "theme Dracula");
    }

    #[test]
    fn test_the_same_search_switches_back() {
        let mut config = Config::default();
        for expected in [true, false, true] {
            let mut palette = Palette::new(&config, false);
            search(&mut palette, "punct");
            match palette.select(&mut config) {
                Selected::Run(Action::Enable(setting) | Action::Disable(setting)) => {
                    config.toggle(&setting).unwrap();
                }
                other => panic!("{other:?}"),
            }
            assert_eq!(config.is_enabled(Setting::Punctuation), expected);
        }
    }

    #[test]
    fn test_the_name_of_a_group_keeps_its_order() {
        let mut config = Config::default();
        let mut palette = Palette::new(&config, false);
        search(&mut palette, "dracula");
        palette.select(&mut config);

        // even if something in it was chosen before
        let mut palette = Palette::new(&config, false);
        search(&mut palette, "the");
        let found = names(&palette);
        assert_eq!(found[0], "theme");
        // these are about more than the group
        let is_about_name = |name: &&String| name.to_lowercase().contains(" the");
        let count = found[1..].iter().take_while(is_about_name).count();
        assert!(count > 0);
        let themes: Vec<String> = theme::available_themes()
            .into_iter()
            .map(|name| format!("theme {name}"))
            .filter(|name| !is_about_name(&name))
            .collect();
        // there are too many of them to show
        assert!(found[1 + count..][..themes.len()] == themes);

        search(&mut palette, "time");
        let expected = [
            "time",
            "time 15 seconds",
            "time 30 seconds",
            "time 60 seconds",
        ];
        assert_eq!(names(&palette)[..4], expected);
    }

    #[test]
    fn test_history() {
        let mut history = History::default();
        history.add("A|b:c", "theme Dracula".to_string());
        history.add("", "stats".to_string());
        history.add("x", "odd|name".to_string());
        history.add("drac", "theme Dracula".to_string());
        let text = history.write();
        assert_eq!(text, "drac:theme Dracula|:stats");
        assert_eq!(History::parse(&text), history);
        assert_eq!(History::parse(""), History::default());
        assert_eq!(History::parse("||x|:"), History::parse(":"));
        for idx in 0..100 {
            history.add("", format!("command {idx}"));
        }
        assert_eq!(history.choices.len(), MAX_REMEMBERED);
        assert_eq!(history.choices[0].1, "command 99");
    }

    /// The names are what gets remembered
    #[test]
    fn test_names_are_unique() {
        let palette = Palette::new(&Config::default(), true);
        let entries = palette.entries.iter().filter(|entry| entry.is_available);
        let mut names: Vec<String> = entries.map(|entry| palette.full_name(entry)).collect();
        names.sort();
        let count = names.len();
        names.dedup();
        assert_eq!(names.len(), count);
        assert!(count > theme::available_themes().len());
    }
}
