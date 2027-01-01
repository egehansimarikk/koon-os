//! koon-launcher: keyboard-driven launcher on the overlay layer.
//!
//! A full-screen, dimmed overlay with a centred glass card:
//!
//! * **Search** ([`koon_core::finder`]): programs, ranked by how often they
//!   are used, what the shell can do, sums, commands, the web, the clipboard
//!   and emoji, each with its prefix (`search.prefix.*`).
//! * **Sections**: the most used apps, all apps and every kind of result sit
//!   under a heading.
//! * **Category tabs** (All, Frequent, Internet, Development, Multimedia,
//!   System); `Tab` / `Shift+Tab` cycle them.
//!
//! In the Waffle family the start menu of the panel is the search: a toggle
//! then goes there.
//!
//! ↑/↓, Ctrl+N/Ctrl+P and PageUp/PageDown move the selection (the
//! highlight glides to it), Enter activates. The card slides in at full
//! opacity; Esc or a click on the dimmed backdrop closes it
//! instantly, together with its surface.
//! Running `koon-launcher` while it is open closes it, so one keybinding
//! toggles it.
//!
//! `koon-launcher --daemon` stays resident with no surface (started by the
//! `[autostart]` of `settings.ini`). Parsed `.desktop` entries and resolved icons stay in
//! memory, so each toggle only opens the layer surface; the entries are
//! re-read (off the UI thread) only when the application directories
//! change. A toggle arrives as `koon-launcher` (IPC socket `launcher`) or
//! as `SIGUSR1`. Without `--daemon` the process quits after the first close.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};

use std::path::PathBuf;
use std::time::Duration;

use futures::{SinkExt, Stream};
use koon_core::config::Config;
use koon_core::dbus::session::SessionAction;
use koon_core::desktop::DesktopEntry;
use koon_core::finder::{self, Deed, Found, Hit, Library, Mark, Order as Act, Query, Topic};
use koon_core::icons::{self, symbolic};
use koon_core::ipc;
use koon_core::look::{self, Look as ShellLook};
use koon_core::pictures::{self, Pixels, Scalable};
use koon_core::ui::{Overlay, refreshed, run_overlay, truncate};
use koon_m3::{Dispatch, Task};
use koon_wayland::LayerOptions;
use slint::{ComponentHandle, ModelRc, PlatformError, VecModel};

slint::include_modules!();
koon_core::ui_bindings!();

const IPC_NAME: &str = "launcher";
/// Set by `--daemon`: stay resident after the launcher closes.
static DAEMON: AtomicBool = AtomicBool::new(false);
/// Heights in the list. A heading with the spacing below it is a grid step of
/// 28 px.
const HEADER_H: f32 = 24.0;
const ROW_HEIGHT: f32 = 48.0;
const ROW_SPACING: f32 = 4.0;
/// What stays free below the last row.
const PAD: f32 = 8.0;
const ICON_SIZE: u32 = 28;
/// So many icons are read before the window gets them.
const ICONS_AT_ONCE: usize = 12;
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
        navigate = "Navigate", "Gez";
        category = "Category", "Kategori";
        clear = "Clear", "Temizle";
        actions = "Actions", "Eylemler";
        clipboard = "Clipboard", "Pano";
        emoji = "Emoji", "Emoji";
        frequent = "Frequent", "Sık kullanılan";
        all_apps = "All apps", "Tüm uygulamalar";
        all = "All", "Tümü";
        internet = "Internet", "İnternet";
        development = "Development", "Geliştirme";
        multimedia = "Multimedia", "Çoklu ortam";
        system = "System", "Sistem";
    }
}

/// The start menu of the panel is the search of the Waffle family. Whether it
/// took over.
fn hand_over(config: &Config, typed: Option<&str>) -> bool {
    if !config.impulse.waffle() {
        return false;
    }
    let message = match typed {
        Some(text) => format!("search {}", text.replace('\n', " ")),
        None => "start".to_owned(),
    };
    ipc::send("panel", &message).is_ok()
}

fn main() -> Result<(), String> {
    koon_core::init_logging();

    let args: Vec<String> = std::env::args().skip(1).collect();
    let daemon_mode = args.iter().any(|a| a == "--daemon");
    DAEMON.store(daemon_mode, Ordering::Relaxed);
    // What was typed before the launcher opened, e.g. in the overview.
    let typed = args.iter().position(|a| a == "--query");
    let typed = typed.and_then(|at| args.get(at + 1)).cloned();

    if !daemon_mode && hand_over(&Config::load(), typed.as_deref()) {
        return Ok(());
    }
    // Toggle: if an instance is running, ask it to open or close and exit.
    // (`--daemon` with a running instance is a no-op.)
    let message = match &typed {
        _ if daemon_mode => "ping".into(),
        Some(text) => format!("query {}", text.replace('\n', " ")),
        None => "toggle".to_owned(),
    };
    if ipc::send(IPC_NAME, &message).is_ok() {
        return Ok(());
    }
    if daemon_mode {
        spawn_signal_thread();
    }

    // Full screen: a click beside the card closes the launcher.
    let options = LayerOptions::overlay("koon-launcher");
    let result = run_overlay(
        options,
        |_| {
            let (mut launcher, task) = Launcher::new();
            let search = typed.map(|text| launcher.search(text));
            let tasks = Task::batch(search.into_iter().chain([task]));
            (launcher, tasks)
        },
        new_window,
    );
    ipc::cleanup(IPC_NAME);
    result
}

/// `SIGUSR1` toggles the launcher: the signal is blocked in every thread
/// (this runs before any other thread exists) and one thread waits for it
/// and forwards it to the IPC socket, so no code runs in a signal handler.
fn spawn_signal_thread() {
    // SAFETY: plain libc calls on a locally owned, initialised sigset.
    let set = unsafe {
        let mut set: libc::sigset_t = std::mem::zeroed();
        libc::sigemptyset(&mut set);
        libc::sigaddset(&mut set, libc::SIGUSR1);
        if libc::pthread_sigmask(libc::SIG_BLOCK, &set, std::ptr::null_mut()) != 0 {
            log::warn!("cannot block SIGUSR1; signal toggle disabled");
            return;
        }
        set
    };
    let spawned = std::thread::Builder::new()
        .name("koon-launcher-signal".into())
        .spawn(move || {
            loop {
                let mut sig = 0;
                // SAFETY: `set` is valid and `sig` outlives the call.
                if unsafe { libc::sigwait(&set, &mut sig) } == 0 && sig == libc::SIGUSR1 {
                    let _ = ipc::send(IPC_NAME, "toggle");
                }
            }
        });
    if let Err(err) = spawned {
        log::warn!("cannot start signal thread: {err}");
    }
}

// ---------------------------------------------------------------------------
// Model
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Category {
    All,
    Frequent,
    Internet,
    Development,
    Multimedia,
    System,
}

impl Category {
    const ALL: [Category; 6] = [
        Category::All,
        Category::Frequent,
        Category::Internet,
        Category::Development,
        Category::Multimedia,
        Category::System,
    ];

    fn label(self) -> &'static str {
        match self {
            Category::All => strings::all(),
            Category::Frequent => strings::frequent(),
            Category::Internet => strings::internet(),
            Category::Development => strings::development(),
            Category::Multimedia => strings::multimedia(),
            Category::System => strings::system(),
        }
    }

    /// freedesktop categories that put an app under this tab.
    fn categories(self) -> &'static [&'static str] {
        match self {
            Category::All | Category::Frequent => &[],
            Category::Internet => &[
                "Network",
                "WebBrowser",
                "Email",
                "Chat",
                "InstantMessaging",
                "FileTransfer",
                "P2P",
                "RemoteAccess",
                "News",
            ],
            Category::Development => &[
                "Development",
                "IDE",
                "Debugger",
                "RevisionControl",
                "Building",
                "TextEditor",
                "WebDevelopment",
            ],
            Category::Multimedia => &[
                "AudioVideo",
                "Audio",
                "Video",
                "Graphics",
                "Player",
                "Recorder",
                "Photography",
                "2DGraphics",
                "3DGraphics",
                "Music",
            ],
            Category::System => &[
                "System",
                "Settings",
                "Monitor",
                "TerminalEmulator",
                "FileManager",
                "PackageManager",
                "HardwareSettings",
                "Security",
                "DesktopSettings",
            ],
        }
    }

    fn index(self) -> usize {
        Category::ALL.iter().position(|t| *t == self).unwrap_or(0)
    }
}

/// First row and heading of a section of the results.
type Heading = (usize, &'static str);

#[derive(Debug, Clone)]
enum Message {
    /// What there is to look through has been read again.
    Found(Box<Found>),
    /// What comes after the programs, for the search with this number.
    Rest(u32),
    /// Pictures that were copied.
    Pictures(Vec<(PathBuf, Pixels)>),
    /// Icons by their names in the desktop entries.
    Icons(Vec<(String, Pixels)>),
    /// The launcher's surface was destroyed by the compositor.
    SurfaceClosed,
    /// `org.koon.Shell.ReloadConfig`.
    ReloadConfig,
    Look(Box<ShellLook>),
    Query(String),
    Move(isize),
    /// The pointer is over this row, at this position.
    Pointer(usize, (f32, f32)),
    Activate,
    Pick(usize),
    /// Something else to do with the selected row.
    More(usize),
    /// Takes the selected row out of the clipboard's history.
    Forget,
    SelectTab(usize),
    CycleTab(isize),
    Ipc(String),
    Saved,
    Done(Result<(), String>),
    Close,
}

struct Launcher {
    config: Config,
    look: ShellLook,
    library: Library,
    query: String,
    /// The number of this search.
    search: u32,
    tab: Category,
    items: Vec<Hit>,
    /// Sections `items` falls into, in order.
    sections: Vec<Heading>,
    /// Position within `items`.
    selected: usize,
    /// Icons of the apps, by their names in the desktop entries.
    icons: HashMap<String, Scalable>,
    /// Copied pictures; `None` while one is read.
    pictures: HashMap<PathBuf, Option<Scalable>>,
    /// History write in flight (a one-shot launcher waits for it).
    saving: bool,
    /// So much that was chosen is still being done.
    working: usize,
    /// The launcher is on the screen (daemon mode keeps no surface while
    /// hidden).
    open: bool,
    /// The selection has moved since the launcher opened.
    glide: bool,
    /// Goes up when the selected row has to be in view.
    reveals: i32,
    /// Where the pointer was last seen.
    pointer: Option<(f32, f32)>,
    /// The pointer moved since the launcher opened or a key was used. Rows
    /// that merely appear or scroll under a resting pointer aren't selected.
    pointing: bool,
}

impl Launcher {
    fn new() -> (Self, Task<Message>) {
        let mut launcher = Launcher::with(Config::load(), Library::load());
        // A daemon waits hidden and has every icon before it is needed; a
        // one-shot launcher opens straight away, and its icons follow.
        let open = if DAEMON.load(Ordering::Relaxed) {
            Task::none()
        } else {
            launcher.show()
        };
        let tasks = [
            open,
            launcher.load_icons(),
            Task::run(ipc::listen(&IPC_NAME), Message::Ipc),
            Task::run(look::stream(), |look| Message::Look(Box::new(look))),
            Task::run(koon_core::dbus::shell::reload_stream(), |()| {
                Message::ReloadConfig
            }),
        ];
        (launcher, Task::batch(tasks))
    }

    fn with(config: Config, library: Library) -> Self {
        Launcher {
            config,
            look: ShellLook::load(),
            library,
            query: String::new(),
            search: 0,
            tab: Category::All,
            items: Vec::new(),
            sections: Vec::new(),
            selected: 0,
            icons: HashMap::new(),
            pictures: HashMap::new(),
            saving: false,
            working: 0,
            open: false,
            glide: false,
            reveals: 0,
            pointer: None,
            pointing: false,
        }
    }

    /// Open the surface and reset the transient state. Programs and icons are
    /// kept; what has changed meanwhile is read in the background.
    fn show(&mut self) -> Task<Message> {
        self.open = true;
        self.query.clear();
        self.tab = Category::All;
        self.pointer = None;
        self.rebuild(true);
        self.glide = false;
        let look = finder::look_around(self.library.stamp, self.config.impulse.clone());
        Task::perform(look, |found| Message::Found(Box::new(found)))
    }

    /// As if this had been typed.
    fn search(&mut self, text: String) -> Task<Message> {
        self.query = text;
        self.search = self.search.wrapping_add(1);
        let o = &self.config.impulse;
        let wait = o.number("search.nonAppResultDelay").clamp(0., 1000.);
        // With a prefix there is only one kind.
        let whole = wait == 0. || Query::of(o, &self.query).kind.is_some();
        self.rebuild(whole);
        if whole {
            return self.load_pictures();
        }
        let search = self.search;
        Task::after(Duration::from_millis(wait as u64), Message::Rest(search))
    }

    /// Reads the icons of all apps, those in the results first.
    fn load_icons(&self) -> Task<Message> {
        let shown = self.items.iter().filter_map(|item| match &item.mark {
            Mark::Icon(name) => Some(name),
            _ => None,
        });
        let all = self.library.apps.iter();
        let actions = all.clone().flat_map(|app| &app.actions);
        let all = all.filter_map(|app| app.icon.as_ref());
        let all = all.chain(actions.filter_map(|action| action.icon.as_ref()));
        let mut names: Vec<String> = Vec::new();
        for name in shown.chain(all) {
            if !name.is_empty() && !names.contains(name) {
                names.push(name.clone());
            }
        }
        Task::run(read_icons(names), Message::Icons)
    }

    /// Reads the copied pictures among the results.
    fn load_pictures(&mut self) -> Task<Message> {
        let mut paths = Vec::new();
        for item in &self.items {
            if let Mark::Picture(path) = &item.mark
                && !self.pictures.contains_key(path)
            {
                self.pictures.insert(path.clone(), None);
                paths.push(path.clone());
            }
        }
        if paths.is_empty() {
            return Task::none();
        }
        let read = tokio::task::spawn_blocking;
        let pictures = async move {
            let small = |path: PathBuf| {
                let picture = pictures::read(&path)?;
                Some((path, pictures::square(&picture, ICON_SIZE * 2)))
            };
            read(move || paths.into_iter().filter_map(small).collect()).await
        };
        Task::perform(pictures, |read| Message::Pictures(read.unwrap_or_default()))
    }

    // -----------------------------------------------------------------------
    // Results
    // -----------------------------------------------------------------------

    /// Recompute `items` for the query and tab; `whole`: also what comes after
    /// the programs.
    fn rebuild(&mut self, whole: bool) {
        self.items = self.results(whole);
        self.sections = self.find_sections();
        self.pointing = false;
        self.selected = 0;
        self.reveal();
    }

    fn results(&self, whole: bool) -> Vec<Hit> {
        let (o, tab) = (&self.config.impulse, self.tab);
        let fits = |app: &DesktopEntry| match tab {
            Category::All => true,
            Category::Frequent => self.library.is_used(app),
            tab => app.has_category(tab.categories()),
        };
        if !self.query.trim().is_empty() {
            let mut hits = self.library.find(o, &self.query, whole);
            if tab != Category::All && Query::of(o, &self.query).kind.is_none() {
                hits.retain(|hit| match &hit.deed {
                    Deed::Open(id) => self.library.app(id).is_some_and(fits),
                    _ => tab == Category::System && hit.kind == Topic::Action,
                });
            }
            return hits;
        }
        let apps = self.library.browse().into_iter().filter(|app| fits(app));
        let apps = apps.take(self.config.launcher.max_results.max(1));
        let actions = match tab {
            Category::System => finder::session_hits(),
            _ => Vec::new(),
        };
        actions
            .into_iter()
            .chain(apps.map(finder::app_hit))
            .collect()
    }

    /// Headings of `items`: one wherever the kind of row changes. Without a
    /// query the ranking puts the used apps first, so they get their own.
    fn find_sections(&self) -> Vec<Heading> {
        let idle = self.query.trim().is_empty();
        let mut sections: Vec<Heading> = Vec::new();
        for (pos, hit) in self.items.iter().enumerate() {
            let used = |hit: &Hit| match &hit.deed {
                Deed::Open(id) => self
                    .library
                    .app(id)
                    .is_some_and(|app| self.library.is_used(app)),
                _ => false,
            };
            let label = match hit.kind {
                Topic::App if idle && used(hit) => strings::frequent(),
                Topic::App if idle && self.tab == Category::All => strings::all_apps(),
                Topic::App if idle => self.tab.label(),
                kind => kind.plural(),
            };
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
        (top, row + ROW_HEIGHT + PAD - top)
    }

    // -----------------------------------------------------------------------
    // Update
    // -----------------------------------------------------------------------

    fn handle(&mut self, message: Message) -> Task<Message> {
        // Hidden: ignore input that was queued for the old surface.
        if !self.open
            && matches!(
                message,
                Message::Query(_)
                    | Message::Move(_)
                    | Message::Pointer(..)
                    | Message::Activate
                    | Message::Pick(_)
                    | Message::More(_)
                    | Message::Forget
                    | Message::Rest(_)
                    | Message::SelectTab(_)
                    | Message::CycleTab(_)
                    | Message::Close
            )
        {
            return Task::none();
        }
        match message {
            Message::Found(found) => {
                let others = self.library.take(*found);
                let at = self.selected;
                self.rebuild(true);
                self.selected = at.min(self.items.len().saturating_sub(1));
                let icons = if others {
                    self.load_icons()
                } else {
                    Task::none()
                };
                return Task::batch([icons, self.load_pictures()]);
            }
            Message::Rest(search) => {
                if search == self.search {
                    // Only adds to what is there.
                    self.items = self.results(true);
                    self.sections = self.find_sections();
                }
            }
            Message::Pictures(pictures) => {
                let pictures = pictures.into_iter();
                let pictures = pictures.map(|(path, p)| (path, Some(Scalable::new(&p))));
                self.pictures.extend(pictures);
            }
            Message::Icons(icons) => {
                let icons = icons
                    .iter()
                    .map(|(name, i)| (name.clone(), Scalable::new(i)));
                self.icons.extend(icons);
            }
            Message::ReloadConfig => self.config = Config::load(),
            Message::Look(look) => self.look = *look,
            Message::SurfaceClosed => return self.close(),
            Message::Query(query) => return self.search(query),
            Message::Move(delta) => {
                if !self.items.is_empty() {
                    self.pointing = false;
                    let last = self.items.len() as isize - 1;
                    self.selected = (self.selected as isize + delta).clamp(0, last) as usize;
                    self.reveal();
                }
            }
            Message::Pointer(pos, at) => {
                let moved = self.pointer.replace(at).is_some_and(|p| p != at);
                self.pointing |= moved;
                if self.pointing && pos < self.items.len() {
                    // It is in view already.
                    self.selected = pos;
                    self.glide = true;
                }
            }
            Message::SelectTab(index) => {
                if let Some(tab) = Category::ALL.get(index) {
                    self.set_tab(*tab);
                }
            }
            Message::CycleTab(delta) => {
                let n = Category::ALL.len() as isize;
                let next = (self.tab.index() as isize + delta).rem_euclid(n) as usize;
                self.set_tab(Category::ALL[next]);
            }
            Message::Activate => return self.activate(self.selected),
            Message::Pick(pos) => return self.activate(pos),
            Message::More(index) => {
                let more = self.items.get(self.selected);
                let deed = more.and_then(|hit| hit.more.get(index));
                if let Some(deed) = deed.map(|more| more.deed.clone()) {
                    return self.perform(&deed);
                }
            }
            Message::Forget => {
                let hit = self.items.get(self.selected);
                let forget = hit.and_then(|hit| {
                    let mut deeds = hit.more.iter().map(|more| &more.deed);
                    deeds.find(|deed| matches!(deed, Deed::ForgetClip(_)))
                });
                if let Some(deed) = forget.cloned() {
                    return self.perform(&deed);
                }
            }
            Message::Ipc(line) => match line.as_str() {
                "toggle" if !self.open && hand_over(&self.config, None) => {}
                "toggle" | "show" if !self.open => return self.show(),
                "toggle" | "close" if self.open => return self.close(),
                line => {
                    if let Some(text) = line.strip_prefix("query") {
                        let opening = if self.open { Task::none() } else { self.show() };
                        let search = self.search(text.trim_start().to_owned());
                        return Task::batch([opening, search]);
                    }
                }
            },
            Message::Saved => {
                self.saving = false;
                return self.maybe_exit();
            }
            Message::Done(result) => {
                if let Err(err) = result {
                    log::warn!("{err}");
                }
                self.working = self.working.saturating_sub(1);
                return self.maybe_exit();
            }
            Message::Close => return self.close(),
        }
        Task::none()
    }

    fn set_tab(&mut self, tab: Category) {
        if tab != self.tab {
            self.tab = tab;
            self.rebuild(true);
        }
    }

    fn activate(&mut self, pos: usize) -> Task<Message> {
        match self.items.get(pos).map(|hit| hit.deed.clone()) {
            Some(deed) => self.perform(&deed),
            None => Task::none(),
        }
    }

    fn perform(&mut self, deed: &Deed) -> Task<Message> {
        let work = self.library.perform(deed, &self.config);
        let work = Task::perform(work, Message::Done);
        if matches!(deed, Deed::ForgetClip(_)) {
            // There may be more to delete.
            let at = self.selected;
            self.rebuild(true);
            self.selected = at.min(self.items.len().saturating_sub(1));
            return work;
        }
        self.working += 1;
        let save = match deed {
            Deed::Open(_) | Deed::OpenWith(..) => self.save_history(),
            _ => Task::none(),
        };
        Task::batch([work, save, self.close()])
    }

    fn save_history(&mut self) -> Task<Message> {
        self.saving = true;
        let history = self.library.history.clone();
        Task::perform(
            async move {
                let result = tokio::task::spawn_blocking(move || history.save()).await;
                if let Ok(Err(err)) = result {
                    log::warn!("cannot save launcher history: {err}");
                }
            },
            |()| Message::Saved,
        )
    }

    /// Hide at once: the layer surface (full-screen, exclusive keyboard)
    /// is destroyed after this update, never after an animation, so nothing
    /// invisible is left on the overlay layer to swallow pointer or
    /// keyboard input meant for the panel or the windows below.
    fn close(&mut self) -> Task<Message> {
        self.open = false;
        // Nothing of this search is seen when the launcher opens again.
        self.query.clear();
        self.items.clear();
        self.sections.clear();
        self.selected = 0;
        self.maybe_exit()
    }

    /// A one-shot launcher quits once it is hidden and the history is
    /// saved; a daemon keeps entries and icons for the next toggle.
    fn maybe_exit(&mut self) -> Task<Message> {
        if self.open || self.saving || self.working > 0 || DAEMON.load(Ordering::Relaxed) {
            return Task::none();
        }
        ipc::cleanup(IPC_NAME);
        Task::exit()
    }

    // -----------------------------------------------------------------------
    // View
    // -----------------------------------------------------------------------

    /// What the prefix of the query says, or that it is a sum.
    fn mode_label(&self) -> Option<&'static str> {
        let kind = Query::of(&self.config.impulse, &self.query).kind;
        let sum = || {
            let first = self.items.first();
            first
                .filter(|hit| hit.kind == Topic::Sum)
                .map(|hit| hit.kind)
        };
        kind.or_else(sum).map(Topic::plural)
    }

    fn entry(&self, pos: usize, hit: &Hit, scale: f32) -> Entry {
        let danger = matches!(
            hit.deed,
            Deed::Order(
                Act::WipeClipboard | Act::Session(SessionAction::PowerOff | SessionAction::Reboot),
                _
            )
        );
        let fallback = || (Tile::Unknown, icons::glyph(symbolic::APP_FALLBACK));
        let (tile, picture) = match &hit.mark {
            Mark::Icon(name) => match self.icons.get(name) {
                Some(icon) => (Tile::App, icon.at(ICON_SIZE as f32, scale)),
                None => fallback(),
            },
            Mark::Picture(path) => match self.pictures.get(path) {
                Some(Some(picture)) => (Tile::App, picture.at(ICON_SIZE as f32, scale)),
                _ => (Tile::Unknown, icons::glyph(symbolic::IMAGE)),
            },
            Mark::Text(_) => (Tile::Text, slint::Image::default()),
            Mark::Glyph(glyph) => {
                let tile = match hit.kind {
                    _ if danger => Tile::Danger,
                    Topic::Action => Tile::Action,
                    Topic::Clip => Tile::Unknown,
                    _ => Tile::Typed,
                };
                (tile, icons::glyph(glyph))
            }
        };
        // What it is, or at least which kind of app.
        let category = || match &hit.deed {
            Deed::Open(id) => {
                let app = self.library.app(id)?;
                let tab = |t: &&Category| app.has_category(t.categories());
                Category::ALL[2..].iter().find(tab).map(|t| t.label())
            }
            _ => None,
        };
        let detail = match hit.about.trim() {
            "" if hit.kind == Topic::Clip => hit.kind_name(),
            "" => category().unwrap_or_default().to_owned(),
            about => about.to_owned(),
        };
        Entry {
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
    fn more(&self, scale: f32) -> Vec<MoreAction> {
        let more = self.items.get(self.selected).map(|hit| &hit.more);
        let more = more.into_iter().flatten().take(MORE);
        more.map(|more| {
            let icon = match &more.mark {
                Mark::Icon(name) => self.icons.get(name).map(|i| i.at(18., scale)),
                Mark::Glyph(glyph) => Some(icons::glyph(glyph)),
                _ => None,
            };
            MoreAction {
                label: more.name.as_str().into(),
                tinted: !matches!(more.mark, Mark::Icon(ref name) if self.icons.contains_key(name)),
                icon: icon.unwrap_or_else(|| icons::glyph(symbolic::OPEN)),
            }
        })
        .collect()
    }
}

impl koon_m3::App for Launcher {
    type Message = Message;
    type Window = LauncherWindow;

    fn update(&mut self, message: Message) -> Task<Message> {
        self.handle(message)
    }

    fn sync(&self, ui: &LauncherWindow) {
        apply_look(ui, &self.look);
        ui.set_card_width(self.config.launcher.width as f32);
        ui.set_card_height(self.config.launcher.height as f32);
        ui.set_query(self.query.as_str().into());
        ui.set_mode(self.mode_label().unwrap_or_default().into());
        ui.set_tab(self.tab.index() as i32);
        let kind = Query::of(&self.config.impulse, &self.query).kind;
        let nothing = match kind {
            Some(Topic::Command) => strings::command_hint(),
            _ => strings::no_results(),
        };
        ui.set_nothing(nothing.into());

        let scale = ui.window().scale_factor();
        let items = self.items.iter().enumerate();
        let entries = items.map(|(pos, item)| self.entry(pos, item, scale));
        ui.set_entries(refreshed(ui.get_entries(), entries.collect()));
        ui.set_more(refreshed(ui.get_more(), self.more(scale)));
        let sections = self.sections.iter().map(|(pos, label)| Section {
            text: (*label).into(),
            y: self.row_y(*pos) - HEADER_H - ROW_SPACING,
        });
        ui.set_sections(refreshed(ui.get_sections(), sections.collect()));
        let height = match self.items.len() {
            0 => 0.0,
            n => self.row_y(n - 1) + ROW_HEIGHT + PAD,
        };
        ui.set_list_height(height);
        ui.set_glide(self.glide);
        ui.set_selected(self.selected as i32);
        let (y, height) = self.revealed();
        ui.set_reveal_y(y);
        ui.set_reveal_height(height);
        ui.set_reveals(self.reveals);
    }
}

impl Overlay for Launcher {
    fn is_open(&self) -> bool {
        self.open
    }

    fn closed() -> Message {
        Message::SurfaceClosed
    }

    fn opening(ui: &LauncherWindow) {
        ui.invoke_enter();
    }
}

fn new_window(
    launcher: &Launcher,
    dispatch: Dispatch<Message>,
) -> Result<LauncherWindow, PlatformError> {
    let ui = LauncherWindow::new()?;
    apply_look(&ui, &launcher.look);
    let text = ui.global::<Strings>();
    text.set_placeholder(strings::placeholder().into());
    text.set_clear(strings::clear().into());
    text.set_navigate(strings::navigate().into());
    text.set_category(strings::category().into());
    let hint = |kind: Topic, text: &str| KeyHint {
        key: launcher.config.impulse.text(kind.option()).into(),
        text: text.into(),
    };
    let hints = [
        hint(Topic::Action, strings::actions()),
        hint(Topic::Clip, strings::clipboard()),
        hint(Topic::Emoji, strings::emoji()),
    ];
    ui.set_hints(ModelRc::new(VecModel::from_iter(hints)));
    ui.set_row_height(ROW_HEIGHT);
    ui.set_heading_height(HEADER_H);
    let tabs = Category::ALL.map(|tab| Tab {
        text: tab.label().into(),
        ..Tab::default()
    });
    ui.set_tabs(ModelRc::new(VecModel::from_iter(tabs)));

    let index = |i: i32| usize::try_from(i).unwrap_or(usize::MAX);
    let send = dispatch.clone();
    ui.on_edited(move |text| send.send(Message::Query(text.into())));
    let send = dispatch.clone();
    ui.on_step(move |rows| send.send(Message::Move(rows as isize)));
    let send = dispatch.clone();
    ui.on_cycle_tab(move |steps| send.send(Message::CycleTab(steps as isize)));
    let send = dispatch.clone();
    ui.on_select_tab(move |i| send.send(Message::SelectTab(index(i))));
    let send = dispatch.clone();
    ui.on_pointed(move |row, x, y| send.send(Message::Pointer(index(row), (x, y))));
    let send = dispatch.clone();
    ui.on_pick(move |row| send.send(Message::Pick(index(row))));
    let send = dispatch.clone();
    ui.on_pick_more(move |i| send.send(Message::More(index(i))));
    let send = dispatch.clone();
    ui.on_forget(move || send.send(Message::Forget));
    let send = dispatch.clone();
    ui.on_activate(move || send.send(Message::Activate));
    ui.on_dismiss(move || dispatch.send(Message::Close));
    Ok(ui)
}

/// The icons with these names, a few at a time. Twice the size they are shown
/// in, for sharp screens.
fn read_icons(names: Vec<String>) -> impl Stream<Item = Vec<(String, Pixels)>> + Send + 'static {
    koon_core::stream::channel(2, async move |mut output| {
        for names in names.chunks(ICONS_AT_ONCE) {
            let names = names.to_vec();
            let read = move || {
                let icon = |name: String| Some((pictures::icon(&name, ICON_SIZE * 2)?, name));
                let icons = names.into_iter().filter_map(icon);
                icons.map(|(icon, name)| (name, icon)).collect::<Vec<_>>()
            };
            let icons = tokio::task::spawn_blocking(read).await.unwrap_or_default();
            if output.send(icons).await.is_err() {
                return;
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use koon_core::history::{self, History};
    use koon_m3::testing::Ui;
    use koon_theme::testing::settle;

    use super::*;

    fn app(name: &str, categories: &[&str]) -> DesktopEntry {
        DesktopEntry {
            id: name.to_lowercase(),
            name: name.into(),
            comment: Some(format!("About {name}")),
            categories: categories.iter().map(ToString::to_string).collect(),
            ..DesktopEntry::default()
        }
    }

    /// An open launcher with ten apps, the first of which has been used.
    fn ui() -> Ui<Launcher> {
        let mut apps = vec![app("Browser", &["Network"]), app("Editor", &["IDE"])];
        apps.extend((1..=8).map(|n| app(&format!("Game {n}"), &["Game"])));
        let mut history = History::default();
        history.record("browser", history::now_secs());
        koon_core::locale::set_language("en");
        let mut config = Config::default();
        config.impulse = config.impulse.with("search.nonAppResultDelay", 0.into());
        let library = Library {
            apps,
            history,
            ..Library::default()
        };
        let mut launcher = Launcher::with(config, library);
        let _ = launcher.show();
        let ui = Ui::new(launcher, new_window);
        ui.window
            .window()
            .set_size(slint::LogicalSize::new(1600.0, 900.0));
        settle();
        ui
    }

    fn selected(ui: &Ui<Launcher>) -> String {
        let row = ui.window.get_selected() as usize;
        slint::Model::row_data(&ui.window.get_entries(), row)
            .map_or_else(String::new, |e| e.title.into())
    }

    #[test]
    fn card_sits_at_28_percent_and_stays_on_screen() {
        let ui = ui();
        let top = |height: f32| {
            let size = slint::LogicalSize::new(1000.0, height);
            ui.window.window().set_size(size);
            ui.window.get_card_y()
        };
        assert_eq!(top(1000.0), 280.0);
        // Small screens: keep a margin below, then give up the top.
        assert_eq!(top(600.0), 600.0 - 480.0 - 8.0);
        assert_eq!(top(480.0), 0.0);
    }

    #[test]
    fn six_rows_and_a_heading_fit_the_default_card() {
        let one = [(0, "")];
        let height = ui().window.get_view_height();
        assert!(height >= row_y(&one, 5) + ROW_HEIGHT, "{height}");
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
    fn categories_cycle_in_order() {
        for (i, tab) in Category::ALL.iter().enumerate() {
            assert_eq!(tab.index(), i);
        }
        assert!(Category::Internet.categories().contains(&"WebBrowser"));
        assert!(Category::All.categories().is_empty());

        let mut ui = ui();
        ui.assert_shows(strings::frequent());
        ui.assert_shows(strings::all_apps());
        ui.click(strings::development());
        assert_eq!((selected(&ui).as_str(), ui.app.items.len()), ("Editor", 1));
        ui.send(Message::CycleTab(-1));
        assert_eq!(selected(&ui), "Browser");
        ui.send(Message::CycleTab(-3));
        assert_eq!(ui.app.tab, Category::System);
        assert_eq!(selected(&ui), "Lock");
    }

    #[test]
    fn keys_scroll_the_selected_row_into_view() {
        let mut ui = ui();
        ui.send(Message::Move(6));
        settle();
        let (row, view) = (ui.app.row_y(6), ui.window.get_view_height());
        assert_eq!(ui.window.get_scrolled(), row + ROW_HEIGHT + PAD - view);
        ui.send(Message::Move(-6));
        settle();
        assert_eq!(ui.window.get_scrolled(), 0.0, "with its heading");
        // A search starts at the top again.
        ui.send(Message::Move(20));
        settle();
        assert!(ui.window.get_scrolled() > 0.0 && selected(&ui) == "Game 8");
        ui.send(Message::Query("game".into()));
        settle();
        assert_eq!((ui.window.get_scrolled(), ui.app.selected), (0.0, 0));
    }

    #[test]
    fn a_resting_pointer_selects_nothing() {
        let mut ui = ui();
        ui.send(Message::Pointer(3, (500.0, 500.0)));
        ui.send(Message::Pointer(3, (500.0, 500.0)));
        assert_eq!(ui.app.selected, 0, "the row appeared below it");
        ui.send(Message::Pointer(3, (501.0, 500.0)));
        assert_eq!(ui.app.selected, 3);
        // The list moves below it while the keys are used.
        ui.send(Message::Move(1));
        ui.send(Message::Pointer(2, (501.0, 500.0)));
        assert_eq!(ui.app.selected, 4);
    }

    #[test]
    fn a_prefix_says_what_it_finds() {
        let mut ui = ui();
        ui.send(Message::Query("128 * 4".into()));
        ui.assert_shows("512");
        assert_eq!(ui.window.get_mode(), "Math");
        ui.shot("launcher-calc", 1000.0, 700.0);
        ui.send(Message::Query("$htop".into()));
        assert_eq!(ui.app.items[1].about, "In the terminal");
        assert_eq!(ui.window.get_mode(), "Commands");
        ui.send(Message::Query("shut".into()));
        assert_eq!(selected(&ui), "Shut Down");
        ui.shot("launcher-action", 1000.0, 700.0);
        ui.send(Message::Query("$ ".into()));
        ui.assert_shows(strings::command_hint());
        ui.send(Message::Query(":heart".into()));
        ui.shot("launcher-emoji", 1000.0, 700.0);
        assert!(ui.app.items.len() > 10);
        ui.send(Message::Query("/".into()));
        ui.shot("launcher-orders", 1000.0, 700.0);
        ui.send(Message::Query(":zzzz".into()));
        ui.assert_shows(strings::no_results());
    }

    #[test]
    fn a_program_can_do_more() {
        let mut ui = ui();
        ui.app.library.apps[0].actions = vec![koon_core::desktop::AppAction {
            name: "New window".into(),
            icon: None,
            exec: "true".into(),
        }];
        ui.send(Message::Query("brow".into()));
        ui.shot("launcher-more", 1000.0, 700.0);
        ui.assert_shows("New window");
        ui.click("New window");
        assert!(!ui.app.open);
    }

    #[test]
    fn it_opens_as_if_new() {
        let mut ui = ui();
        ui.shot("launcher", 1600.0, 900.0);
        ui.send(Message::SelectTab(2));
        ui.send(Message::Query("brow".into()));
        ui.send(Message::Close);
        assert!(!ui.app.open && ui.window.get_query().is_empty());
        // Input for the old surface.
        ui.send(Message::Query("late".into()));
        assert!(ui.app.query.is_empty());
        ui.send(Message::Ipc("toggle".into()));
        assert!(ui.app.open && ui.app.tab == Category::All);
        assert_eq!(selected(&ui), "Browser");
        ui.send(Message::Ipc("toggle".into()));
        assert!(!ui.app.open);
    }

    #[test]
    fn it_opens_with_what_was_typed_elsewhere() {
        let mut ui = ui();
        ui.send(Message::Close);
        ui.send(Message::Ipc("query brow".into()));
        assert!(ui.app.open);
        assert_eq!(ui.window.get_query(), "brow");
        assert_eq!(selected(&ui), "Browser");
        // Once more while it is open: it stays.
        ui.send(Message::Ipc("query >zzzz".into()));
        ui.assert_shows(strings::no_results());
    }
}
