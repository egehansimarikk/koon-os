//! The search of the overview ([`koon_core::finder`]): programs, ranked by how
//! often they are used, what the shell can do, sums, commands, the web, the
//! clipboard and emoji, each with its prefix (`search.prefix.*`).
//!
//! What was found takes the place of the workspaces; without a word there is
//! only the field above them. The Waffle family has a start menu instead
//! ([`super::start`]).

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Duration;

use koon_core::config::Config;
use koon_core::connect;
use koon_core::dbus::session::SessionAction;
use koon_core::finder::{Deed, Hit, Mark, Order, Query, Topic};
use koon_core::icons::{glyph, symbolic};
use koon_core::pictures::{self, Pixels, Scalable};
use koon_core::ui::{refreshed, truncate};
use koon_m3::{Dispatch, Task};
use slint::{ComponentHandle, Image};

use super::{View, blocking, overview};
use crate::programs::Programs;
use crate::{
    Finder, FoundAction, FoundHeading, FoundRow, FoundTile, Message, OverviewWindow, Panel,
};

/// Heights in the list. A heading with the spacing below it is a grid step of
/// 28 px.
const HEADER_H: f32 = 24.0;
const ROW_HEIGHT: f32 = 48.0;
const ROW_SPACING: f32 = 4.0;
const ICON_SIZE: u32 = 28;
/// So many other actions have room in a row.
const MORE: usize = 4;

/// Distance of row `pos` from the top of the list: the rows and the
/// headings above it.
fn row_y(sections: &[Heading], pos: usize) -> f32 {
    let headers = sections.iter().filter(|s| s.0 <= pos).count();
    pos as f32 * (ROW_HEIGHT + ROW_SPACING) + headers as f32 * (HEADER_H + ROW_SPACING)
}

mod strings {
    koon_core::texts! {
        placeholder = "Search, calculate or run", "Ara, hesapla ya da çalıştır";
        no_results = "No results", "Sonuç yok";
        command_hint = "Type a command", "Bir komut yaz";
        clear = "Clear", "Temizle";
    }
}

/// First row and heading of a section of the results.
type Heading = (usize, &'static str);

#[derive(Debug, Clone)]
pub enum Event {
    Typed(String),
    /// What comes after the programs, for the search with this number.
    Rest(u32),
    /// Pictures that were copied.
    Pictures(Vec<(PathBuf, Pixels)>),
    Move(isize),
    /// The pointer is over this row, at this position.
    Pointer(usize, (f32, f32)),
    Activate,
    Pick(usize),
    /// Something else to do with the selected row.
    More(usize),
    /// Takes the selected row out of the clipboard's history.
    Forget,
}

fn event(event: Event) -> Message {
    overview::event(overview::Event::Search(event))
}

#[derive(Default)]
pub struct Search {
    query: String,
    /// The number of this search.
    number: u32,
    hits: Vec<Hit>,
    /// Sections `hits` falls into, in order.
    sections: Vec<Heading>,
    /// Position within `hits`.
    selected: usize,
    /// Copied pictures; `None` while one is read.
    pictures: HashMap<PathBuf, Option<Scalable>>,
    /// The selection has moved since the overview opened.
    glide: bool,
    /// Goes up when the selected row has to be in view.
    reveals: i32,
    /// Where the pointer was last seen.
    pointer: Option<(f32, f32)>,
    /// The pointer moved since the overview opened or a key was used. Rows
    /// that merely appear or scroll under a resting pointer aren't selected.
    pointing: bool,
}

impl Search {
    /// Nothing of it is seen when the overview opens again.
    pub fn clear(&mut self) {
        *self = Self {
            number: self.number.wrapping_add(1),
            reveals: self.reveals.wrapping_add(1),
            pictures: std::mem::take(&mut self.pictures),
            ..Self::default()
        };
    }

    /// There are results in the place of the workspaces.
    pub fn is_listing(&self) -> bool {
        !self.query.trim().is_empty()
    }

    /// Looks again; `whole`: also for what comes after the programs.
    fn rebuild(&mut self, programs: &Programs, config: &Config, whole: bool) {
        self.look(programs, config, whole);
        self.pointing = false;
        self.selected = 0;
        self.reveal();
    }

    /// As before, with the same row selected.
    fn look(&mut self, programs: &Programs, config: &Config, whole: bool) {
        self.hits = programs.library.find(&config.impulse, &self.query, whole);
        let mut apps = config.launcher.max_results.max(1);
        self.hits.retain(|hit| {
            let app = hit.kind == Topic::App;
            let fits = !app || apps > 0;
            apps -= usize::from(app && fits);
            fits
        });
        self.sections = self.find_sections();
        self.selected = self.selected.min(self.hits.len().saturating_sub(1));
    }

    /// Headings of `hits`: one wherever the kind of row changes.
    fn find_sections(&self) -> Vec<Heading> {
        let mut sections: Vec<Heading> = Vec::new();
        for (pos, hit) in self.hits.iter().enumerate() {
            let label = hit.kind.plural();
            if sections.last().is_none_or(|s| s.1 != label) {
                sections.push((pos, label));
            }
        }
        sections
    }

    fn row_y(&self, pos: usize) -> f32 {
        row_y(&self.sections, pos)
    }

    /// Has the window scroll just enough to show the selected row.
    fn reveal(&mut self) {
        self.glide = true;
        self.reveals = self.reveals.wrapping_add(1);
    }

    /// The selected row and what has to be seen with it: the heading above it
    /// if it is the first of its section, and a little space.
    fn revealed(&self) -> (f32, f32) {
        let row = self.row_y(self.selected);
        let first = self.sections.iter().any(|s| s.0 == self.selected);
        let top = row - ROW_SPACING - if first { HEADER_H } else { 0.0 };
        (top, row + ROW_HEIGHT - top)
    }

    /// Reads the copied pictures among the results.
    fn load_pictures(&mut self) -> Task<Message> {
        let mut paths = Vec::new();
        for hit in &self.hits {
            if let Mark::Picture(path) = &hit.mark
                && !self.pictures.contains_key(path)
            {
                self.pictures.insert(path.clone(), None);
                paths.push(path.clone());
            }
        }
        if paths.is_empty() {
            return Task::none();
        }
        let small = |path: PathBuf| {
            let picture = pictures::read(&path)?;
            Some((path, pictures::square(&picture, ICON_SIZE * 2)))
        };
        let read = blocking(move || paths.into_iter().filter_map(small).collect());
        Task::perform(read, |read: Option<Vec<_>>| {
            event(Event::Pictures(read.unwrap_or_default()))
        })
    }

    fn row(&self, programs: &Programs, pos: usize, hit: &Hit, scale: f32) -> FoundRow {
        let danger = matches!(
            hit.deed,
            Deed::Order(
                Order::WipeClipboard
                    | Order::Session(SessionAction::PowerOff | SessionAction::Reboot),
                _
            )
        );
        let fallback = || (FoundTile::Unknown, glyph(symbolic::APP_FALLBACK));
        let (tile, picture) = match &hit.mark {
            Mark::Icon(name) => match programs.scalable(name) {
                Some(icon) => (FoundTile::App, icon.at(ICON_SIZE as f32, scale)),
                None => fallback(),
            },
            Mark::Picture(path) => match self.pictures.get(path) {
                Some(Some(picture)) => (FoundTile::App, picture.at(ICON_SIZE as f32, scale)),
                _ => (FoundTile::Unknown, glyph(symbolic::IMAGE)),
            },
            Mark::Text(_) => (FoundTile::Text, Image::default()),
            Mark::Glyph(icon) => {
                let tile = match hit.kind {
                    _ if danger => FoundTile::Danger,
                    Topic::Action => FoundTile::Action,
                    Topic::Clip => FoundTile::Unknown,
                    _ => FoundTile::Typed,
                };
                (tile, glyph(icon))
            }
        };
        let detail = match hit.about.trim() {
            "" if hit.kind == Topic::Clip => hit.kind_name(),
            about => about.to_owned(),
        };
        FoundRow {
            title: truncate(&hit.name, 80).into(),
            detail: truncate(&detail, 120).into(),
            verb: hit.verb.into(),
            tile,
            emoji: match &hit.mark {
                Mark::Text(text) => text.into(),
                _ => Default::default(),
            },
            picture,
            y: self.row_y(pos),
        }
    }

    /// What else can be done with the selected row.
    fn more(&self, programs: &Programs, scale: f32) -> Vec<FoundAction> {
        let more = self.hits.get(self.selected).map(|hit| &hit.more);
        let more = more.into_iter().flatten().take(MORE);
        more.map(|more| {
            let icon = match &more.mark {
                Mark::Icon(name) => programs.scalable(name).map(|i| i.at(18., scale)),
                Mark::Glyph(icon) => Some(glyph(icon)),
                _ => None,
            };
            FoundAction {
                label: more.name.as_str().into(),
                tinted: !matches!(more.mark, Mark::Icon(ref name) if programs.scalable(name).is_some()),
                icon: icon.unwrap_or_else(|| glyph(symbolic::OPEN)),
            }
        })
        .collect()
    }
}

impl Panel {
    /// The programs or what was copied are others now.
    pub fn refresh_search(&mut self) -> Task<Message> {
        if !self.views.is_open(View::Overview) || self.look.waffle {
            return Task::none();
        }
        let search = &mut self.views.overview.search;
        search.look(&self.programs, &self.config, true);
        search.load_pictures()
    }

    pub(super) fn open_search(&mut self) -> Task<Message> {
        let search = &mut self.views.overview.search;
        search.clear();
        search.look(&self.programs, &self.config, true);
        Task::batch([self.follow_programs(), self.look_for_programs()])
    }

    pub(super) fn update_search(&mut self, message: Event) -> Task<Message> {
        let search = &mut self.views.overview.search;
        let (programs, config) = (&self.programs, &self.config);
        match message {
            Event::Typed(text) => {
                search.query = text;
                search.number = search.number.wrapping_add(1);
                let o = &config.impulse;
                let wait = o.number("search.nonAppResultDelay").clamp(0., 1000.);
                // With a prefix there is only one kind.
                let whole = wait == 0. || Query::of(o, &search.query).kind.is_some();
                search.rebuild(programs, config, whole);
                if whole {
                    return search.load_pictures();
                }
                let rest = event(Event::Rest(search.number));
                return Task::after(Duration::from_millis(wait as u64), rest);
            }
            Event::Rest(number) => {
                if number == search.number {
                    // Only adds to what is there.
                    search.look(programs, config, true);
                }
            }
            Event::Pictures(pictures) => {
                let pictures = pictures.into_iter();
                let pictures = pictures.map(|(path, p)| (path, Some(Scalable::new(&p))));
                search.pictures.extend(pictures);
            }
            Event::Move(by) => {
                if !search.hits.is_empty() {
                    search.pointing = false;
                    let last = search.hits.len() as isize - 1;
                    search.selected = (search.selected as isize + by).clamp(0, last) as usize;
                    search.reveal();
                }
            }
            Event::Pointer(pos, at) => {
                let moved = search.pointer.replace(at).is_some_and(|p| p != at);
                search.pointing |= moved;
                if search.pointing && pos < search.hits.len() {
                    // It is in view already.
                    search.selected = pos;
                    search.glide = true;
                }
            }
            Event::Activate | Event::Pick(_) => {
                let pos = match message {
                    Event::Pick(pos) => pos,
                    _ => search.selected,
                };
                if let Some(deed) = search.hits.get(pos).map(|hit| hit.deed.clone()) {
                    return self.do_deed(&deed);
                }
            }
            Event::More(index) => {
                let more = search.hits.get(search.selected);
                let more = more.and_then(|hit| hit.more.get(index));
                if let Some(deed) = more.map(|more| more.deed.clone()) {
                    return self.do_deed(&deed);
                }
            }
            Event::Forget => {
                let more = search.hits.get(search.selected).map(|hit| &hit.more);
                let mut deeds = more.into_iter().flatten().map(|more| &more.deed);
                let forget = deeds.find(|deed| matches!(deed, Deed::ForgetClip(_)));
                if let Some(deed) = forget.cloned() {
                    return self.do_deed(&deed);
                }
            }
        }
        Task::none()
    }

    pub(super) fn sync_search(&self, ui: &OverviewWindow) {
        let (search, programs, config) =
            (&self.views.overview.search, &self.programs, &self.config);
        let scale = ui.window().scale_factor();
        let ui = ui.global::<Finder>();
        ui.set_card_width(config.launcher.width as f32);
        ui.set_card_height(config.launcher.height as f32);
        ui.set_query(search.query.as_str().into());
        ui.set_listing(search.is_listing());
        let nothing = match Query::of(&config.impulse, &search.query).kind {
            Some(Topic::Command) => strings::command_hint(),
            _ => strings::no_results(),
        };
        ui.set_nothing(nothing.into());
        let hits = search.hits.iter().enumerate();
        let rows = hits.map(|(pos, hit)| search.row(programs, pos, hit, scale));
        ui.set_rows(refreshed(ui.get_rows(), rows.collect()));
        ui.set_more(refreshed(ui.get_more(), search.more(programs, scale)));
        let headings = search.sections.iter().map(|(pos, label)| FoundHeading {
            text: (*label).into(),
            y: search.row_y(*pos) - HEADER_H - ROW_SPACING,
        });
        ui.set_headings(refreshed(ui.get_headings(), headings.collect()));
        ui.set_list_height(match search.hits.len() {
            0 => 0.0,
            n => search.row_y(n - 1) + ROW_HEIGHT,
        });
        ui.set_glide(search.glide);
        ui.set_selected(search.selected as i32);
        let (y, height) = search.revealed();
        ui.set_reveal_y(y);
        ui.set_reveal_height(height);
        ui.set_reveals(search.reveals);

        ui.set_placeholder(strings::placeholder().into());
        ui.set_clear(strings::clear().into());
    }
}

pub(super) fn connect(ui: &OverviewWindow, dispatch: &Dispatch<Message>) {
    let ui = ui.global::<Finder>();
    ui.set_row_height(ROW_HEIGHT);
    ui.set_heading_height(HEADER_H);
    let index = |i: i32| usize::try_from(i).unwrap_or(usize::MAX);
    connect!(ui, dispatch, {
        on_typed(text) => event(Event::Typed(text.into())),
        on_step(rows) => event(Event::Move(rows as isize)),
        on_pointed(row, x, y) => event(Event::Pointer(index(row), (x, y))),
        on_pick(row) => event(Event::Pick(index(row))),
        on_pick_more(i) => event(Event::More(index(i))),
        on_forget() => event(Event::Forget),
        on_activate() => event(Event::Activate),
    });
}

#[cfg(test)]
mod tests {
    use koon_core::desktop::DesktopEntry;
    use koon_core::finder::Library;
    use koon_core::history::{self, History};
    use koon_m3::testing::Ui;
    use koon_theme::testing::settle;

    use super::super::overview::tests::{Shown, monitor};
    use super::*;
    use crate::views;

    fn app(name: &str, categories: &[&str]) -> DesktopEntry {
        DesktopEntry {
            id: name.to_lowercase(),
            name: name.into(),
            comment: Some(format!("About {name}")),
            categories: categories.iter().map(ToString::to_string).collect(),
            ..DesktopEntry::default()
        }
    }

    fn toggle(view: View) -> Message {
        Message::View(views::Event::Toggle(view))
    }

    /// The open overview with ten apps, the first of which has been used.
    fn open(options: &[(&str, serde_json::Value)]) -> Ui<Shown> {
        let mut apps = vec![app("Browser", &["Network"]), app("Editor", &["IDE"])];
        apps.extend((1..=8).map(|n| app(&format!("Game {n}"), &["Game"])));
        let mut history = History::default();
        history.record("browser", history::now_secs());
        let mut panel = crate::tests::panel();
        let delay = ("search.nonAppResultDelay", 0.into());
        for (key, value) in options.iter().chain([&delay]) {
            panel.config.impulse = panel.config.impulse.with(key, value.clone());
        }
        panel.programs.library = Library {
            apps,
            history,
            ..Library::default()
        };
        let mut ui = Ui::new(Shown(panel), |_, dispatch| overview::window(&dispatch));
        let size = slint::LogicalSize::new(1600.0, 900.0);
        ui.window.window().set_size(size);
        // What the launcher of the other family opens.
        ui.send(toggle(View::Start));
        let loaded = overview::Event::Loaded(vec![monitor(1)], Vec::new());
        ui.send(overview::event(loaded));
        ui.window.invoke_opening();
        settle();
        ui
    }

    fn search(ui: &Ui<Shown>) -> &Search {
        &ui.app.0.views.overview.search
    }

    fn selected(ui: &Ui<Shown>) -> String {
        let search = search(ui);
        let hit = search.hits.get(search.selected);
        hit.map_or_else(String::new, |hit| hit.name.clone())
    }

    fn typed(ui: &mut Ui<Shown>, text: &str) {
        ui.send(event(Event::Typed(text.into())));
        settle();
    }

    #[test]
    fn headings_push_the_rows_below_them_down() {
        let step = ROW_HEIGHT + ROW_SPACING;
        let header = HEADER_H + ROW_SPACING;
        let sections = [(0, "a"), (2, "b")];
        assert_eq!(row_y(&sections, 0), header);
        assert_eq!(row_y(&sections, 1), header + step);
        assert_eq!(row_y(&sections, 2), 2.0 * header + 2.0 * step);
    }

    #[test]
    fn results_take_the_place_of_the_workspaces() {
        let mut ui = open(&[]);
        assert!(ui.app.0.views.is_open(View::Overview));
        assert!(ui.shows("3") && !ui.shows("Editor"));
        // Without a word the keys find nothing either.
        ui.send(event(Event::Move(1)));
        ui.send(event(Event::Activate));
        assert!(ui.shows("3") && search(&ui).hits.is_empty());
        typed(&mut ui, "edi");
        assert_eq!(selected(&ui), "Editor");
        assert!(!ui.shows("3"));
        ui.shot("overview-search", 1920., 800.);
        typed(&mut ui, "");
        assert!(ui.shows("3") && !ui.shows("Editor"));
        // It was opened by the same key.
        ui.send(toggle(View::Overview));
        assert!(!ui.app.0.views.any_is_open());
    }

    #[test]
    fn without_workspaces_there_is_only_the_field() {
        let mut ui = open(&[("overview.enable", false.into())]);
        assert!(!ui.shows("3") && search(&ui).hits.is_empty());
        ui.shot("overview-field", 1920., 800.);
        typed(&mut ui, "brow");
        assert_eq!(selected(&ui), "Browser");
    }

    #[test]
    fn keys_scroll_the_selected_row_into_view() {
        let mut ui = open(&[]);
        let view = |ui: &Ui<Shown>| (ui.window.get_scrolled(), ui.window.get_view_height());
        typed(&mut ui, ":heart");
        ui.send(event(Event::Move(12)));
        settle();
        let (scrolled, height) = view(&ui);
        assert_eq!(scrolled, search(&ui).row_y(12) + ROW_HEIGHT - height);
        ui.send(event(Event::Move(-12)));
        settle();
        assert_eq!(view(&ui).0, 0.0, "with its heading");
        ui.send(event(Event::Move(1000)));
        settle();
        assert!(view(&ui).0 > 0.0);
        assert_eq!(search(&ui).selected, search(&ui).hits.len() - 1);
        // A search starts at the top again.
        typed(&mut ui, "game");
        assert_eq!((view(&ui).0, search(&ui).selected), (0.0, 0));
    }

    #[test]
    fn a_resting_pointer_selects_nothing() {
        let mut ui = open(&[]);
        typed(&mut ui, "game");
        let mut point = |row, x| {
            ui.send(event(Event::Pointer(row, (x, 500.0))));
            search(&ui).selected
        };
        point(3, 500.0);
        assert_eq!(point(3, 500.0), 0, "the row appeared below it");
        assert_eq!(point(3, 501.0), 3);
        // The list moves below it while the keys are used.
        ui.send(event(Event::Move(1)));
        ui.send(event(Event::Pointer(2, (501.0, 500.0))));
        assert_eq!(search(&ui).selected, 4);
    }

    #[test]
    fn a_prefix_says_what_it_finds() {
        let mut ui = open(&[]);
        let kind = |ui: &Ui<Shown>| search(ui).sections[0].1;
        typed(&mut ui, "128 * 4");
        ui.assert_shows("512");
        assert_eq!(kind(&ui), "Math");
        typed(&mut ui, "$htop");
        assert_eq!(search(&ui).hits[1].about, "In the terminal");
        assert_eq!(kind(&ui), "Commands");
        typed(&mut ui, "shut");
        assert_eq!(selected(&ui), "Shut Down");
        typed(&mut ui, "$ ");
        ui.assert_shows(strings::command_hint());
        typed(&mut ui, ":");
        assert!(search(&ui).hits.len() > 10);
        typed(&mut ui, ":heart");
        ui.shot("overview-emoji", 1920., 800.);
        typed(&mut ui, "/");
        ui.shot("overview-actions", 1920., 800.);
        typed(&mut ui, ":zzzz");
        ui.assert_shows(strings::no_results());
    }

    #[test]
    fn a_program_can_do_more() {
        let mut ui = open(&[]);
        let library = &mut ui.app.0.programs.library;
        library.apps[0].actions = vec![koon_core::desktop::AppAction {
            name: "New window".into(),
            icon: None,
            exec: "true".into(),
        }];
        typed(&mut ui, "brow");
        ui.click("New window");
        assert!(!ui.app.0.views.any_is_open());
    }

    #[test]
    fn it_opens_as_if_new_and_with_what_was_typed_elsewhere() {
        let mut ui = open(&[]);
        typed(&mut ui, "brow");
        ui.send(Message::View(views::Event::Close));
        // Input for the old surface.
        typed(&mut ui, "late");
        assert!(search(&ui).query.is_empty());
        ui.send(toggle(View::Overview));
        assert!(ui.shows("3"));
        ui.send(Message::View(views::Event::Close));
        for text in ["brow", ">zzzz"] {
            ui.send(Message::Ipc(format!("search {text}")));
            assert!(ui.app.0.views.is_open(View::Overview));
            assert_eq!(search(&ui).query, text);
        }
        ui.assert_shows(strings::no_results());
    }
}
