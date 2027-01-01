//! The start menu of the Waffle family: programs, and the search that the
//! overview of the other one has too ([`koon_core::finder`]).

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Duration;

use koon_core::connect;
use koon_core::dbus::session::SessionAction;
use koon_core::desktop::DesktopEntry;
use koon_core::finder::{Deed, Hit, Mark, Query, Topic};
use koon_core::icons::{glyph, symbolic};
use koon_core::locale::text;
use koon_core::pictures::{self, Pixels, Scalable};
use koon_core::ui::{Popover, refreshed, truncate};
use koon_m3::{Dispatch, Task};
use slint::{ComponentHandle, Image, PlatformError};

use super::{blocking, quietly, waffle};
use crate::{Message, Panel, PopItem, StartApp, StartFolder, StartHit, StartWindow, apply_look};

const PINS: &str = "launcher.pinnedApps";
/// So many of a kind, unless only that kind is looked for.
const OF_A_KIND: usize = 4;
const MOST: usize = 20;
const BEST: f32 = 62.;
const ROW: f32 = 36.;
const HEADING: f32 = 32.;

/// The folders, with the categories of freedesktop.org that go into them. What
/// fits nowhere is in the last one.
const FOLDERS: [(&str, &str, &[&str]); 5] = [
    (
        "Productivity",
        "Üretkenlik",
        &["Development", "Education", "Network", "Office"],
    ),
    ("Utilities & Tools", "Araçlar", &["Utility", "Science"]),
    ("Creativity", "Yaratıcılık", &["AudioVideo", "Graphics"]),
    ("System", "Sistem", &["Settings", "System"]),
    ("Other", "Diğer", &["Game"]),
];

#[derive(Debug, Clone)]
pub enum Event {
    Gone,
    /// Opens it with something typed.
    Search(String),
    Typed(String),
    Clear,
    /// What comes after the programs, for the search with this number.
    Rest(u32),
    Pictures(Vec<(PathBuf, Pixels)>),
    Move(i32),
    Select(usize),
    Run(Option<usize>),
    /// Something to do with the selected result.
    Act(usize),
    Tab(usize),
    TurnTab(i32),
    Open(String),
    Folder(i32),
    /// With the place of the menu.
    AppMenu(String, bool, (f32, f32)),
    UserMenu((f32, f32)),
    PowerMenu((f32, f32)),
    Picked(usize),
    MenuLeft,
}

/// What a row of a menu does.
#[derive(Debug, Clone)]
enum Action {
    Run,
    More(Deed),
    PinStart(String),
    /// To this place among the pinned ones.
    Shift(String, usize),
    PinBar(String),
    Session(SessionAction),
    Account,
}

struct Item {
    icon: &'static [u8],
    label: String,
    parted: bool,
    action: Action,
}

impl Item {
    fn new(icon: &'static [u8], label: impl Into<String>, action: Action) -> Self {
        Self {
            icon,
            label: label.into(),
            parted: false,
            action,
        }
    }

    fn show(&self) -> PopItem {
        PopItem {
            icon: glyph(self.icon),
            colourful: false,
            label: truncate(&self.label, 60).into(),
            parted: self.parted,
        }
    }
}

#[derive(Default)]
pub struct Start {
    pub popover: Popover,
    query: String,
    /// Goes up when `query` was not typed.
    writes: i32,
    search: u32,
    hits: Vec<Hit>,
    selected: usize,
    reveals: i32,
    folder: Option<usize>,
    menu: Vec<Item>,
    menu_at: (f32, f32),
    pictures: HashMap<PathBuf, Option<Scalable>>,
}

impl Start {
    /// The best result, then the others by their kind.
    fn arrange(hits: Vec<Hit>, all: bool) -> Vec<Hit> {
        let mut hits = hits.into_iter();
        let Some(best) = hits.next() else {
            return Vec::new();
        };
        let mut kinds: Vec<(Topic, Vec<Hit>)> = Vec::new();
        for hit in hits {
            match kinds.iter_mut().find(|(kind, _)| *kind == hit.kind) {
                Some((_, of_kind)) => of_kind.push(hit),
                None => kinds.push((hit.kind, vec![hit])),
            }
        }
        let most = if all { MOST } else { OF_A_KIND };
        let others = kinds
            .into_iter()
            .flat_map(|(_, hits)| hits.into_iter().take(most));
        std::iter::once(best).chain(others).take(MOST).collect()
    }

    /// Something is looked for.
    pub fn is_searching(&self) -> bool {
        !self.query.is_empty()
    }

    fn write(&mut self, query: String) {
        self.query = query;
        self.writes = self.writes.wrapping_add(1);
    }
}

fn event(event: Event) -> Message {
    Message::View(super::Event::Start(event))
}

pub fn window(dispatch: &Dispatch<Message>) -> Result<StartWindow, PlatformError> {
    let ui = StartWindow::new()?;
    connect!(ui, dispatch, {
        on_leave() => Message::View(super::Event::Close),
        on_typed(text) => event(Event::Typed(text.into())),
        on_clear() => event(Event::Clear),
        on_move(by) => event(Event::Move(by)),
        on_run_selected() => event(Event::Run(None)),
        on_run_hit(i) => event(Event::Run(Some(i as usize))),
        on_select(i) => event(Event::Select(i as usize)),
        on_act(i) => event(Event::Act(i as usize)),
        on_pick_tab(i) => event(Event::Tab(i as usize)),
        on_turn_tab(by) => event(Event::TurnTab(by)),
        on_run(id) => event(Event::Open(id.into())),
        on_open_folder(i) => event(Event::Folder(i)),
        on_app_menu(id, pinned, x, y) => event(Event::AppMenu(id.into(), pinned, (x, y))),
        on_user_menu(x, y) => event(Event::UserMenu((x, y))),
        on_power_menu(x, y) => event(Event::PowerMenu((x, y))),
        on_menu_picked(i) => event(Event::Picked(i as usize)),
        on_menu_left() => event(Event::MenuLeft),
    });
    Ok(ui)
}

/// The folder a program is in.
fn folder(app: &DesktopEntry) -> usize {
    let fits = |(_, _, categories): &(_, _, &[&str])| app.has_category(categories);
    FOLDERS.iter().position(fits).unwrap_or(FOLDERS.len() - 1)
}

impl Panel {
    pub(super) fn open_start(&mut self) -> Task<Message> {
        let start = &mut self.views.start;
        start.popover.open();
        start.write(String::new());
        start.hits.clear();
        start.folder = None;
        start.menu.clear();
        Task::batch([self.follow_programs(), self.look_for_programs()])
    }

    pub(super) fn close_start(&mut self) -> Task<Message> {
        let start = &mut self.views.start;
        start.menu.clear();
        start.popover.close_far(self.look.pace, event(Event::Gone))
    }

    /// The programs or what was copied are others now.
    pub fn refresh_hits(&mut self) -> Task<Message> {
        Task::batch([self.refresh_start(), self.refresh_search()])
    }

    fn refresh_start(&mut self) -> Task<Message> {
        if self.views.is_open(super::View::Start) && !self.views.start.query.is_empty() {
            let at = self.views.start.selected;
            self.find_hits(true);
            let start = &mut self.views.start;
            start.selected = at.min(start.hits.len().saturating_sub(1));
            return self.read_copied();
        }
        Task::none()
    }

    fn find_hits(&mut self, rest: bool) {
        let o = &self.config.impulse;
        let start = &mut self.views.start;
        if start.query.trim().is_empty() {
            start.hits.clear();
            return;
        }
        let one_kind = Query::of(o, &start.query).kind.is_some();
        let hits = self.programs.library.find(o, &start.query, rest);
        start.hits = Start::arrange(hits, one_kind);
    }

    /// Looks for what `query` is now.
    fn search_start(&mut self) -> Task<Message> {
        let o = &self.config.impulse;
        let start = &mut self.views.start;
        start.search = start.search.wrapping_add(1);
        start.selected = 0;
        start.reveals = start.reveals.wrapping_add(1);
        start.menu.clear();
        start.folder = None;
        let wait = o.number("search.nonAppResultDelay").clamp(0., 1000.);
        let whole = wait == 0. || Query::of(o, &start.query).kind.is_some();
        let search = start.search;
        self.find_hits(whole);
        if whole {
            return self.read_copied();
        }
        Task::after(
            Duration::from_millis(wait as u64),
            event(Event::Rest(search)),
        )
    }

    /// Reads the copied pictures among the results.
    fn read_copied(&mut self) -> Task<Message> {
        let start = &mut self.views.start;
        let mut paths = Vec::new();
        for hit in &start.hits {
            if let Mark::Picture(path) = &hit.mark
                && !start.pictures.contains_key(path)
            {
                start.pictures.insert(path.clone(), None);
                paths.push(path.clone());
            }
        }
        if paths.is_empty() {
            return Task::none();
        }
        let small = |path: PathBuf| {
            let picture = pictures::read(&path)?;
            Some((path, pictures::square(&picture, 128)))
        };
        let read = blocking(move || paths.into_iter().filter_map(small).collect());
        Task::perform(read, |read: Option<Vec<_>>| {
            event(Event::Pictures(read.unwrap_or_default()))
        })
    }

    fn pinned_apps(&self) -> Vec<String> {
        let pins = self.config.impulse.strings(PINS);
        let found = pins.filter_map(|name| self.programs.library.pinned(name));
        found.map(|app| app.id.clone()).collect()
    }

    fn save_start_pins(&mut self, pins: &[String]) -> Task<Message> {
        let names: Vec<&str> = pins
            .iter()
            .map(|id| id.strip_suffix(".desktop").unwrap_or(id))
            .collect();
        self.save_option(PINS, names.into())
    }

    /// What can be done with a program besides running it.
    fn app_items(&self, id: &str) -> Vec<Item> {
        let on_start = self.pinned_apps().iter().any(|pin| pin == id);
        let on_bar = self.programs.pins.iter().any(|pin| pin == id);
        vec![
            Item::new(
                symbolic::PIN,
                if on_start {
                    text("Unpin from Start", "Başlat'tan çıkar")
                } else {
                    text("Pin to Start", "Başlat'a sabitle")
                },
                Action::PinStart(id.into()),
            ),
            Item::new(
                symbolic::PIN,
                if on_bar {
                    text("Unpin from taskbar", "Görev çubuğundan çıkar")
                } else {
                    text("Pin to taskbar", "Görev çubuğuna sabitle")
                },
                Action::PinBar(id.into()),
            ),
        ]
    }

    /// What can be done with the selected result.
    fn hit_items(&self) -> Vec<Item> {
        let start = &self.views.start;
        let Some(hit) = start.hits.get(start.selected) else {
            return Vec::new();
        };
        let mut items = vec![Item::new(symbolic::OPEN, hit.verb, Action::Run)];
        if let Deed::Open(id) = &hit.deed {
            items.extend(self.app_items(id));
        }
        let more = hit.more.iter().map(|more| {
            let icon = match &more.mark {
                Mark::Glyph(glyph) => glyph,
                _ => symbolic::OPEN,
            };
            Item::new(icon, more.name.as_str(), Action::More(more.deed.clone()))
        });
        items.extend(more);
        items
    }

    pub(crate) fn do_deed(&mut self, deed: &Deed) -> Task<Message> {
        let work = quietly(self.programs.library.perform(deed, &self.config));
        match deed {
            // There may be more to delete.
            Deed::ForgetClip(_) => Task::batch([work, self.refresh_hits()]),
            Deed::Open(_) | Deed::OpenWith(..) => {
                let history = self.programs.library.history.clone();
                let save = async move {
                    let saved = blocking(move || history.save()).await;
                    saved.ok_or("panicked")?.map_err(|err| err.to_string())
                };
                Task::batch([work, quietly(save), self.close_view()])
            }
            _ => Task::batch([work, self.close_view()]),
        }
    }

    fn act(&mut self, action: Action) -> Task<Message> {
        match action {
            Action::Run => self.update_start(Event::Run(None)),
            Action::More(deed) => self.do_deed(&deed),
            Action::PinStart(id) => {
                let mut pins = self.pinned_apps();
                if pins.contains(&id) {
                    pins.retain(|pin| *pin != id);
                } else {
                    pins.push(id);
                }
                self.save_start_pins(&pins)
            }
            Action::Shift(id, to) => {
                let mut pins = self.pinned_apps();
                pins.retain(|pin| *pin != id);
                pins.insert(to.min(pins.len()), id);
                self.save_start_pins(&pins)
            }
            Action::PinBar(id) => self.toggle_pin(&id),
            Action::Session(action) => self.end_session(action),
            Action::Account => {
                self.start(self.config.impulse.text("apps.manageUser"));
                self.close_view()
            }
        }
    }

    fn open_menu_of(&mut self, items: Vec<Item>, at: (f32, f32)) {
        let start = &mut self.views.start;
        (start.menu, start.menu_at) = (items, at);
    }

    pub(super) fn update_start(&mut self, message: Event) -> Task<Message> {
        let start = &mut self.views.start;
        match message {
            Event::Gone => {
                start.popover.gone();
                if !start.popover.is_shown() {
                    // Nothing of this search is kept.
                    start.write(String::new());
                    start.hits.clear();
                    start.pictures.clear();
                }
            }
            Event::Search(text) => {
                let opening = if self.views.is_open(super::View::Start) {
                    Task::none()
                } else {
                    self.update_view(super::Event::Toggle(super::View::Start))
                };
                self.views.start.write(text);
                return Task::batch([opening, self.search_start()]);
            }
            Event::Typed(text) => {
                start.query = text;
                return self.search_start();
            }
            Event::Clear => {
                start.write(String::new());
                return self.search_start();
            }
            Event::Rest(search) => {
                if search == start.search {
                    self.find_hits(true);
                    return self.read_copied();
                }
            }
            Event::Pictures(read) => {
                let read = read.into_iter();
                let read = read.map(|(path, p)| (path, Some(Scalable::new(&p))));
                start.pictures.extend(read);
            }
            Event::Move(by) => {
                let last = start.hits.len().saturating_sub(1) as i32;
                start.selected = (start.selected as i32 + by).clamp(0, last) as usize;
                start.reveals = start.reveals.wrapping_add(1);
            }
            Event::Select(i) => start.selected = i.min(start.hits.len().saturating_sub(1)),
            Event::Run(i) => {
                let hit = start.hits.get(i.unwrap_or(start.selected));
                if let Some(deed) = hit.map(|hit| hit.deed.clone()) {
                    return self.do_deed(&deed);
                }
            }
            Event::Act(i) => {
                let mut items = self.hit_items();
                if i < items.len() {
                    return self.act(items.swap_remove(i).action);
                }
            }
            Event::Tab(i) => {
                let o = &self.config.impulse;
                let words = Query::of(o, &start.query).words.to_owned();
                let prefix = match i.checked_sub(1).and_then(|i| Topic::ALL.get(i)) {
                    Some(kind) => o.text(kind.option()),
                    None => "",
                };
                // Without anything typed this would be the first page again.
                if prefix.is_empty() && words.is_empty() {
                    return Task::none();
                }
                start.write(format!("{prefix}{words}"));
                return self.search_start();
            }
            Event::TurnTab(by) => {
                let tabs = Topic::ALL.len() as i32 + 1;
                let next = (self.start_tab() as i32 + by).rem_euclid(tabs);
                return self.update_start(Event::Tab(next as usize));
            }
            Event::Open(id) => return self.do_deed(&Deed::Open(id)),
            Event::Folder(i) => start.folder = usize::try_from(i).ok(),
            Event::AppMenu(id, pinned, at) => {
                let mut items = Vec::new();
                let pins = self.pinned_apps();
                if let Some(place) = pins.iter().position(|pin| *pin == id).filter(|_| pinned) {
                    if place > 0 {
                        let front = text("Move to front", "Başa taşı");
                        let left = text("Move left", "Sola taşı");
                        items.push(Item::new(
                            symbolic::HOME,
                            front,
                            Action::Shift(id.clone(), 0),
                        ));
                        items.push(Item::new(
                            symbolic::CHEVRON_LEFT,
                            left,
                            Action::Shift(id.clone(), place - 1),
                        ));
                    }
                    if place + 1 < pins.len() {
                        let right = text("Move right", "Sağa taşı");
                        items.push(Item::new(
                            symbolic::CHEVRON_RIGHT,
                            right,
                            Action::Shift(id.clone(), place + 1),
                        ));
                    }
                }
                let parted = !items.is_empty();
                let mut pinning = self.app_items(&id);
                pinning[0].parted = parted;
                items.extend(pinning);
                self.open_menu_of(items, at);
            }
            Event::UserMenu(at) => {
                let logout = SessionAction::Logout;
                let items = vec![
                    Item::new(
                        symbolic::USER,
                        text("Manage my account", "Hesabımı yönet"),
                        Action::Account,
                    ),
                    Item::new(symbolic::LOGOUT, logout.label(), Action::Session(logout)),
                ];
                self.open_menu_of(items, at);
            }
            Event::PowerMenu(at) => {
                let actions = [
                    (symbolic::LOCK, SessionAction::Lock),
                    (symbolic::SUSPEND, SessionAction::Suspend),
                    (symbolic::POWER, SessionAction::PowerOff),
                    (symbolic::RESTART, SessionAction::Reboot),
                ];
                let item = |(icon, action): (_, SessionAction)| {
                    Item::new(icon, action.label(), Action::Session(action))
                };
                self.open_menu_of(actions.map(item).into(), at);
            }
            Event::Picked(i) => {
                let mut items = std::mem::take(&mut start.menu);
                if i < items.len() {
                    return self.act(items.swap_remove(i).action);
                }
            }
            Event::MenuLeft => start.menu.clear(),
        }
        Task::none()
    }

    /// 0 is everything, then each kind.
    fn start_tab(&self) -> usize {
        let kind = Query::of(&self.config.impulse, &self.views.start.query).kind;
        let at = |kind| Topic::ALL.iter().position(|known| *known == kind);
        kind.and_then(at).map_or(0, |i| i + 1)
    }

    fn start_hit(&self, i: usize, hit: &Hit, y: f32, heading: &str, scale: f32) -> StartHit {
        let size = if i == 0 { 32. } else { 24. };
        let (icon, plain) = self.hit_picture(hit, size, scale);
        StartHit {
            name: truncate(&hit.name.replace('\n', " "), 120).into(),
            about: if hit.about.is_empty() {
                hit.kind_name()
            } else {
                truncate(&hit.about, 120)
            }
            .into(),
            heading: heading.into(),
            icon,
            plain,
            emoji: match &hit.mark {
                Mark::Text(emoji) => emoji.into(),
                _ => Default::default(),
            },
            y,
            height: if i == 0 { BEST } else { ROW },
        }
    }

    /// And whether it takes the colour of the text.
    fn hit_picture(&self, hit: &Hit, size: f32, scale: f32) -> (Image, bool) {
        match &hit.mark {
            Mark::Icon(name) => (self.programs.icon(name, size, scale), false),
            Mark::Glyph(icon) => (glyph(icon), true),
            Mark::Text(_) => (Image::default(), false),
            Mark::Picture(path) => match self.views.start.pictures.get(path) {
                Some(Some(picture)) => (picture.at(size, scale), false),
                _ => (glyph(symbolic::IMAGE), true),
            },
        }
    }

    pub fn sync_start(&self, ui: &StartWindow) {
        apply_look(ui, &self.look);
        waffle::fill(ui);
        let start = &self.views.start;
        let programs = &self.programs;
        let scale = ui.window().scale_factor();
        ui.set_open(start.popover.is_open());
        let smooth = self
            .config
            .impulse
            .enabled("waffles.tweaks.smootherSearchBar");
        ui.global::<crate::Tweaks>().set_smooth_search(smooth);
        ui.set_bottom(self.config.impulse.enabled("waffles.bar.bottom"));
        ui.set_query(start.query.as_str().into());
        ui.set_writes(start.writes);

        let app = |app: &DesktopEntry| StartApp {
            id: app.id.as_str().into(),
            name: truncate(&app.name, 60).into(),
            icon: programs.icon(app.icon.as_deref().unwrap_or_default(), 34., scale),
        };
        let pins = self.pinned_apps();
        let pins = pins.iter().filter_map(|id| programs.library.app(id));
        ui.set_pins(refreshed(ui.get_pins(), pins.map(app).collect()));
        let mut folders: [Vec<StartApp>; FOLDERS.len()] = Default::default();
        for entry in programs.library.browse() {
            folders[folder(entry)].push(app(entry));
        }
        // Each row has a list of its own, which is kept if it is the same.
        let before = ui.get_folders();
        let folders = folders.into_iter().zip(FOLDERS);
        let folders = folders
            .enumerate()
            .filter(|(_, (apps, _))| !apps.is_empty());
        let folders: Vec<_> = folders
            .map(|(_, (apps, (en, tr, _)))| (text(en, tr), apps))
            .enumerate()
            .map(|(row, (name, apps))| {
                use slint::Model;
                let old = before.row_data(row).map(|old| old.apps);
                StartFolder {
                    name: name.into(),
                    apps: refreshed(old.unwrap_or_default(), apps),
                }
            })
            .collect();
        let open = start.folder.filter(|i| *i < folders.len());
        ui.set_folders(refreshed(before, folders));
        ui.set_folder(open.map_or(-1, |i| i as i32));

        let all = [text("All", "Tümü")].into_iter();
        let tabs = all.chain(Topic::ALL.map(Topic::plural));
        ui.set_tabs(refreshed(ui.get_tabs(), tabs.map(Into::into).collect()));
        ui.set_tab(self.start_tab() as i32);
        let mut y = 0.;
        let mut kind = None;
        let hits = start.hits.iter().enumerate().map(|(i, hit)| {
            let heading = match i {
                0 => text("Best match", "En iyi eşleşme"),
                _ if kind != Some(hit.kind) => hit.kind.plural(),
                _ => "",
            };
            if i > 0 {
                kind = Some(hit.kind);
            }
            if !heading.is_empty() {
                y += HEADING;
            }
            let row = self.start_hit(i, hit, y, heading, scale);
            y += row.height + 2.;
            row
        });
        let hits: Vec<StartHit> = hits.collect();
        ui.set_list_height(y);
        ui.set_hits(refreshed(ui.get_hits(), hits));
        ui.set_selected(start.selected as i32);
        ui.set_reveals(start.reveals);
        if let Some(hit) = start.hits.get(start.selected) {
            use slint::Model;
            if let Some(row) = ui.get_hits().row_data(start.selected) {
                ui.set_chosen(row);
            }
            ui.set_chosen_icon(self.hit_picture(hit, 64., scale).0);
            ui.set_chosen_kind(hit.kind_name().into());
        }
        let items = |items: &[Item]| items.iter().map(Item::show).collect();
        ui.set_actions(refreshed(ui.get_actions(), items(&self.hit_items())));
        ui.set_menu(refreshed(ui.get_menu(), items(&start.menu)));
        ui.set_menu_x(start.menu_at.0);
        ui.set_menu_y(start.menu_at.1);
        let user = programs.user.as_ref();
        ui.set_user(user.map_or("", |user| &user.real_name).into());
        ui.set_initial(user.map_or('?', |user| user.initial()).into());
        ui.set_avatar(programs.avatar(32., scale));
    }
}

#[cfg(test)]
mod tests {
    use koon_core::finder::Library;
    use koon_core::users::UserAccount;
    use koon_m3::App;
    use koon_m3::testing::Ui;
    use koon_theme::testing::settle;

    use super::super::View;
    use super::*;
    use crate::programs;

    struct Shown(Panel);

    impl App for Shown {
        type Message = Message;
        type Window = StartWindow;
        fn update(&mut self, message: Message) -> Task<Message> {
            self.0.update(message)
        }
        fn sync(&self, ui: &StartWindow) {
            self.0.sync_start(ui);
        }
    }

    fn app(name: &str, category: &str) -> DesktopEntry {
        DesktopEntry {
            id: format!("{}.desktop", name.to_lowercase()),
            name: name.into(),
            comment: Some(format!("About {name}")),
            categories: vec![category.into()],
            ..DesktopEntry::default()
        }
    }

    fn open() -> Ui<Shown> {
        let mut panel = crate::tests::waffle();
        panel.config.impulse = panel
            .config
            .impulse
            .with(PINS, serde_json::json!(["kitty", "gone", "files"]));
        let mut apps = vec![
            app("Kitty", "System"),
            app("Files", "Utility"),
            app("Gimp", "Graphics"),
        ];
        apps.extend((1..=15).map(|n| app(&format!("Office {n}"), "Office")));
        let library = Library {
            apps,
            stamp: 1,
            ..Library::default()
        };
        let user = UserAccount {
            name: "deniz".into(),
            real_name: "Deniz Kaya".into(),
            uid: 1000,
            home: PathBuf::from("/home/deniz"),
            avatar: None,
        };
        let _ = panel.update(Message::Programs(programs::Event::Loaded(
            Vec::new(),
            Box::new((library, Some(user))),
        )));
        let _ = panel.update_view(super::super::Event::Toggle(View::Start));
        let ui = Ui::new(Shown(panel), |_, dispatch| window(&dispatch));
        ui.sync();
        ui.window.invoke_opening();
        settle();
        ui
    }

    #[test]
    fn programs_are_pinned_or_in_folders() {
        let mut ui = open();
        ui.shot("start", 856., 960.);
        assert!(ui.can_click("Kitty") && ui.can_click("Productivity"));
        assert!(!ui.shows("Office 9"), "only in its folder");
        ui.click("Productivity");
        ui.shot("start-folder", 856., 960.);
        assert!(ui.can_click("Office 9") && !ui.shows("Office 13"));
        ui.click("Next page");
        assert!(ui.can_click("Office 13"));
        ui.send(event(Event::Folder(-1)));
        ui.send(event(Event::AppMenu(
            "files.desktop".into(),
            true,
            (200., 300.),
        )));
        ui.shot("start-menu", 856., 960.);
        assert!(ui.can_click("Move left") && !ui.shows("Move right"));
        ui.click("Unpin from Start");
        assert_eq!(ui.app.0.pinned_apps(), ["kitty.desktop"]);
        ui.click("Power");
        assert!(ui.can_click("Restart"));
        ui.send(event(Event::MenuLeft));
        assert!(!ui.shows("Restart"));
    }

    #[test]
    fn the_best_result_is_above_the_others() {
        let mut ui = open();
        ui.send(event(Event::Search("office 1".into())));
        let search = ui.app.0.views.start.search;
        ui.send(event(Event::Rest(search)));
        ui.shot("start-search", 856., 960.);
        assert!(ui.shows("Best match") && ui.shows("About Office 1"));
        let start = &ui.app.0.views.start;
        let apps = start.hits.iter().filter(|hit| hit.kind == Topic::App);
        assert_eq!(apps.count(), 1 + OF_A_KIND);
        ui.send(event(Event::Move(1)));
        assert_eq!(ui.app.0.views.start.selected, 1);
        ui.click("Emojis");
        assert!(ui.app.0.views.start.query.starts_with(':'));
        ui.send(event(Event::Search(":heart".into())));
        ui.shot("start-emoji", 856., 960.);
        assert_eq!(ui.app.0.start_tab(), 4);
        ui.click("Back");
        assert!(ui.can_click("Kitty"));
    }
}
