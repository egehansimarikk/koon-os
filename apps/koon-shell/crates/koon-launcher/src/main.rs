//! koon-launcher: keyboard-driven launcher on the overlay layer.
//!
//! A full-screen, dimmed overlay with a centred glass card:
//!
//! * **Search** with fuzzy matching over `Name`, `GenericName`, `Keywords`
//!   and `Comment`, ranked by launch frecency (most used apps first when
//!   the query is empty; history in `~/.local/state/koon-shell`).
//! * **Sections**: the most used apps, all apps, system actions and
//!   calculator results each sit under a heading.
//! * **Category tabs** (All, Frequent, Internet, Development, Multimedia,
//!   System); `Tab` / `Shift+Tab` cycle them.
//! * **Calculator**: typing an expression (`128 * 4`, `15% of 240`) shows
//!   a live result card; Enter copies it with `wl-copy`.
//! * **Commands**: `> htop` runs a command directly or in the terminal.
//! * **System actions**: Lock, Log Out, Suspend, Restart, Shut Down.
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

use futures::{SinkExt, Stream};
use koon_core::config::Config;
use koon_core::dbus::session::{self, SessionAction};
use koon_core::desktop::{self, DesktopEntry};
use koon_core::history::{self, History};
use koon_core::icons::{self, symbolic};
use koon_core::look::{self, Look as ShellLook};
use koon_core::pictures::{self, Pixels, Scalable};
use koon_core::ui::{Overlay, refreshed, run_overlay, truncate};
use koon_core::{calc, ipc};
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

/// Distance of row `pos` from the top of the list: the rows and the
/// headings above it.
fn row_y(sections: &[Heading], pos: usize) -> f32 {
    let headers = sections.iter().filter(|s| s.0 <= pos).count();
    pos as f32 * (ROW_HEIGHT + ROW_SPACING) + headers as f32 * (HEADER_H + ROW_SPACING)
}

/// UI strings.
mod strings {
    pub const PLACEHOLDER: &str = "Search apps or calculate…";
    pub const NO_RESULTS: &str = "No results";
    pub const COMMAND_HINT: &str = "Type a command after >, e.g. > htop";
    pub const MODE_CALC: &str = "Calculator";
    pub const MODE_RUN: &str = "Run";
    pub const RUN: &str = "Run";
    pub const RUN_SUBTITLE: &str = "Run the command directly";
    pub const RUN_TERMINAL: &str = "Run in terminal";
    pub const RUN_TERMINAL_SUBTITLE: &str = "Open the terminal and keep the output";
    pub const BADGE_COMMAND: &str = "Command";
    pub const NAVIGATE: &str = "Navigate";
    pub const OPEN: &str = "Open";
    pub const COPY: &str = "Copy";
    pub const CATEGORY: &str = "Category";
    pub const CLOSE: &str = "Close";
    pub const CLEAR: &str = "Clear";
    pub const RUN_COMMAND: &str = "Run a command";

    pub const SECTION_FREQUENT: &str = "Frequent";
    pub const SECTION_ALL: &str = "All apps";
    pub const SECTION_APPS: &str = "Apps";
    pub const SECTION_ACTIONS: &str = "Actions";

    pub const TAB_ALL: &str = "All";
    pub const TAB_FREQUENT: &str = "Frequent";
    pub const TAB_INTERNET: &str = "Internet";
    pub const TAB_DEVELOPMENT: &str = "Development";
    pub const TAB_MULTIMEDIA: &str = "Multimedia";
    pub const TAB_SYSTEM: &str = "System";

    pub const LOCK: &str = "Lock Screen";
    pub const LOGOUT: &str = "Log Out";
    pub const SUSPEND: &str = "Suspend";
    pub const REBOOT: &str = "Restart";
    pub const POWEROFF: &str = "Shut Down";
    pub const LOCK_SUBTITLE: &str = "Lock the session (koon-lock)";
    pub const LOGOUT_SUBTITLE: &str = "End the Kōon session";
    pub const SUSPEND_SUBTITLE: &str = "Sleep, keeping the session in memory";
    pub const REBOOT_SUBTITLE: &str = "Restart the computer";
    pub const POWEROFF_SUBTITLE: &str = "Turn the computer off";
}

fn main() -> Result<(), String> {
    koon_core::init_logging();

    let args: Vec<String> = std::env::args().skip(1).collect();
    let daemon_mode = args.iter().any(|a| a == "--daemon");
    DAEMON.store(daemon_mode, Ordering::Relaxed);
    // What was typed before the launcher opened, e.g. in the overview.
    let typed = args.iter().position(|a| a == "--query");
    let typed = typed.and_then(|at| args.get(at + 1)).cloned();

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
            if let Some(text) = typed {
                launcher.search(text);
            }
            (launcher, task)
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
            Category::All => strings::TAB_ALL,
            Category::Frequent => strings::TAB_FREQUENT,
            Category::Internet => strings::TAB_INTERNET,
            Category::Development => strings::TAB_DEVELOPMENT,
            Category::Multimedia => strings::TAB_MULTIMEDIA,
            Category::System => strings::TAB_SYSTEM,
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

/// System actions offered in results, with their search words.
const ACTIONS: [(SessionAction, &str, &str, &str); 5] = [
    (
        SessionAction::Lock,
        strings::LOCK,
        strings::LOCK_SUBTITLE,
        "lock screen koon-lock",
    ),
    (
        SessionAction::Logout,
        strings::LOGOUT,
        strings::LOGOUT_SUBTITLE,
        "log out logout sign out exit session",
    ),
    (
        SessionAction::Suspend,
        strings::SUSPEND,
        strings::SUSPEND_SUBTITLE,
        "suspend sleep",
    ),
    (
        SessionAction::Reboot,
        strings::REBOOT,
        strings::REBOOT_SUBTITLE,
        "restart reboot",
    ),
    (
        SessionAction::PowerOff,
        strings::POWEROFF,
        strings::POWEROFF_SUBTITLE,
        "shut down shutdown power off poweroff",
    ),
];

fn action_info(action: SessionAction) -> (&'static str, &'static str, &'static [u8]) {
    let (_, label, subtitle, _) = ACTIONS
        .iter()
        .find(|(a, ..)| *a == action)
        .copied()
        .unwrap_or(ACTIONS[0]);
    let icon = match action {
        SessionAction::Lock => symbolic::LOCK,
        SessionAction::Logout => symbolic::LOGOUT,
        SessionAction::Suspend => symbolic::SUSPEND,
        SessionAction::Reboot | SessionAction::Firmware => symbolic::RESTART,
        SessionAction::Hibernate => symbolic::MOON,
        SessionAction::PowerOff => symbolic::POWER,
    };
    (label, subtitle, icon)
}

fn action_matches(label: &str, words: &str, q: &str) -> bool {
    let label = label.to_lowercase();
    label.contains(q)
        || words.split(' ').any(|w| w.starts_with(q))
        || desktop::fuzzy_score(&label, q).is_some_and(|s| s >= 60)
}

#[derive(Debug, Clone, PartialEq)]
enum Item {
    Calc { expr: String, value: String },
    Command { cmd: String, terminal: bool },
    Link(String, String),
    Action(SessionAction),
    App(usize),
}

impl Item {
    /// What Enter does with it.
    fn verb(&self) -> &'static str {
        match self {
            Item::Calc { .. } => strings::COPY,
            Item::Command { .. } | Item::Action(_) => strings::RUN,
            Item::Link(..) | Item::App(_) => strings::OPEN,
        }
    }
}

/// First row and heading of a section of the results.
type Heading = (usize, &'static str);

#[derive(Debug, Clone)]
enum Message {
    /// Application directories changed: freshly parsed entries.
    Entries(u64, Vec<DesktopEntry>),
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
    entries: Vec<DesktopEntry>,
    history: History,
    query: String,
    tab: Category,
    items: Vec<Item>,
    /// Sections `items` falls into, in order.
    sections: Vec<Heading>,
    /// Position within `items`.
    selected: usize,
    /// Icons of the apps, by their names in the desktop entries.
    icons: HashMap<String, Scalable>,
    /// History write in flight (a one-shot launcher waits for it).
    saving: bool,
    /// The launcher is on the screen (daemon mode keeps no surface while
    /// hidden).
    open: bool,
    /// The selection has moved since the launcher opened.
    glide: bool,
    /// Goes up when the selected row has to be in view.
    reveals: i32,
    /// [`desktop::apps_stamp`] of the loaded `entries`.
    stamp: u64,
    /// Where the pointer was last seen.
    pointer: Option<(f32, f32)>,
    /// The pointer moved since the launcher opened or a key was used. Rows
    /// that merely appear or scroll under a resting pointer aren't selected.
    pointing: bool,
}

impl Launcher {
    fn new() -> (Self, Task<Message>) {
        let stamp = desktop::apps_stamp();
        let mut launcher = Launcher::with(Config::load(), desktop::load_all(), History::load());
        launcher.stamp = stamp;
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

    fn with(config: Config, entries: Vec<DesktopEntry>, history: History) -> Self {
        Launcher {
            config,
            look: ShellLook::load(),
            entries,
            history,
            query: String::new(),
            tab: Category::All,
            items: Vec::new(),
            sections: Vec::new(),
            selected: 0,
            icons: HashMap::new(),
            saving: false,
            open: false,
            glide: false,
            reveals: 0,
            stamp: 0,
            pointer: None,
            pointing: false,
        }
    }

    /// Open the surface and reset the transient state. The parsed entries
    /// and icons are kept; a background check reloads the entries only if the
    /// application directories changed.
    fn show(&mut self) -> Task<Message> {
        self.open = true;
        self.query.clear();
        self.tab = Category::All;
        self.pointer = None;
        self.rebuild();
        self.glide = false;

        let known = self.stamp;
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || {
                    let stamp = desktop::apps_stamp();
                    (stamp != known).then(|| (stamp, desktop::load_all()))
                })
                .await
                .ok()
                .flatten()
            },
            |loaded| match loaded {
                Some((stamp, entries)) => Message::Entries(stamp, entries),
                None => Message::Done(Ok(())),
            },
        )
    }

    /// As if this had been typed.
    fn search(&mut self, text: String) {
        self.query = text;
        self.rebuild();
    }

    /// Reads the icons of all apps, those in the results first.
    fn load_icons(&self) -> Task<Message> {
        let shown = self.items.iter().filter_map(|item| match item {
            Item::App(i) => Some(*i),
            _ => None,
        });
        let mut names: Vec<String> = Vec::new();
        for i in shown.chain(0..self.entries.len()) {
            if let Some(name) = &self.entries[i].icon
                && !names.contains(name)
            {
                names.push(name.clone());
            }
        }
        Task::run(read_icons(names), Message::Icons)
    }

    // -----------------------------------------------------------------------
    // Results
    // -----------------------------------------------------------------------

    /// Recompute `items` for the query and tab.
    fn rebuild(&mut self) {
        let raw = self.query.trim();
        let mut items = Vec::new();

        let o = &self.config.impulse;
        let query = |key: &str| {
            let prefix = o.text(key);
            if prefix.is_empty() {
                None
            } else {
                raw.strip_prefix(prefix).map(str::trim)
            }
        };
        if let Some(search) = query("search.prefix.webSearch") {
            let mut terms = search.to_string();
            for site in o.strings("search.excludedSites").filter(|id| {
                !id.is_empty()
                    && id
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-'))
            }) {
                terms.push_str(" -site:");
                terms.push_str(site);
            }
            let url = format!(
                "{}{}",
                o.text("search.engineBaseUrl"),
                koon_core::services::encode(&terms)
            );
            if url.starts_with("https://") && !search.is_empty() {
                items.push(Item::Link(
                    format!("Search for {search}"),
                    format!("xdg-open {}", koon_core::launch::shell_quote(&url)),
                ));
            }
        } else if query("search.prefix.clipboard").is_some() {
            items.push(Item::Link(
                "Clipboard history".into(),
                "koon-clip --toggle".into(),
            ));
        } else if let Some(text) = query("search.prefix.emojis") {
            for (keyword, emoji) in [
                ("smile", "😄"),
                ("wave", "👋"),
                ("heart", "❤️"),
                ("ok", "👌"),
                ("check", "✅"),
                ("fire", "🔥"),
                ("star", "⭐"),
                ("party", "🎉"),
                ("eyes", "👀"),
                ("idea", "💡"),
                ("rocket", "🚀"),
                ("laugh", "😂"),
            ] {
                if keyword.contains(text) {
                    items.push(Item::Calc {
                        expr: keyword.into(),
                        value: emoji.into(),
                    });
                }
            }
        } else if let Some(cmd) = query("search.prefix.shellCommand")
            .or_else(|| self.query.trim_start().strip_prefix("> "))
        {
            let cmd = cmd.trim();
            if !cmd.is_empty() {
                items.push(Item::Command {
                    cmd: cmd.to_string(),
                    terminal: false,
                });
                items.push(Item::Command {
                    cmd: cmd.to_string(),
                    terminal: true,
                });
            }
        } else {
            let raw = query("search.prefix.app")
                .or_else(|| query("search.prefix.math"))
                .or_else(|| query("search.prefix.action"))
                .unwrap_or(raw);
            let q = raw.to_lowercase();
            if calc::looks_like_math(raw)
                && let Some(value) = calc::evaluate(raw)
            {
                items.push(Item::Calc {
                    expr: raw.to_string(),
                    value: calc::format(value),
                });
            }

            if matches!(self.tab, Category::All | Category::System)
                && (o.enabled("search.prefix.showDefaultActionsWithoutPrefix")
                    || query("search.prefix.action").is_some()
                    || self.tab == Category::System)
            {
                for (action, label, _, words) in ACTIONS {
                    let shown = if q.is_empty() {
                        self.tab == Category::System
                    } else {
                        action_matches(label, words, &q)
                    };
                    if shown {
                        items.push(Item::Action(action));
                    }
                }
            }

            let now = history::now_secs();
            let history = &self.history;
            let entries = &self.entries;
            let ranked =
                desktop::search_ranked(entries, raw, |i| history.score(&entries[i].id, now));
            let tab = self.tab;
            let apps = ranked
                .into_iter()
                .filter(|&i| match tab {
                    Category::All => true,
                    Category::Frequent => history.score(&entries[i].id, now) > 0.0,
                    t => entries[i].has_category(t.categories()),
                })
                .take(self.config.launcher.max_results.max(1));
            items.extend(apps.map(Item::App));
        }

        self.items = items;
        self.sections = self.find_sections(raw.is_empty());
        self.pointing = false;
        self.selected = 0;
        self.reveal();
    }

    /// Headings of `items`: one wherever the kind of row changes. Without a
    /// query the ranking puts the used apps first, so they get their own.
    fn find_sections(&self, idle: bool) -> Vec<Heading> {
        let now = history::now_secs();
        let mut sections: Vec<Heading> = Vec::new();
        for (pos, item) in self.items.iter().enumerate() {
            let label = match item {
                Item::Calc { .. } => strings::MODE_CALC,
                Item::Link(..) | Item::Command { .. } => strings::BADGE_COMMAND,
                Item::Action(_) => strings::SECTION_ACTIONS,
                Item::App(_) if !idle => strings::SECTION_APPS,
                Item::App(i) if self.history.score(&self.entries[*i].id, now) > 0.0 => {
                    strings::SECTION_FREQUENT
                }
                Item::App(_) if self.tab == Category::All => strings::SECTION_ALL,
                Item::App(_) => self.tab.label(),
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
                    | Message::SelectTab(_)
                    | Message::CycleTab(_)
                    | Message::Close
            )
        {
            return Task::none();
        }
        match message {
            Message::Entries(stamp, entries) => {
                self.stamp = stamp;
                self.entries = entries;
                self.rebuild();
                return self.load_icons();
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
            Message::Query(query) => self.search(query),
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
            Message::Ipc(line) => match line.as_str() {
                "toggle" | "show" if !self.open => return self.show(),
                "toggle" | "close" if self.open => return self.close(),
                line => {
                    if let Some(text) = line.strip_prefix("query") {
                        let opening = if self.open { Task::none() } else { self.show() };
                        self.search(text.trim_start().to_owned());
                        return opening;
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
            }
            Message::Close => return self.close(),
        }
        Task::none()
    }

    fn set_tab(&mut self, tab: Category) {
        if tab != self.tab {
            self.tab = tab;
            self.rebuild();
        }
    }

    fn activate(&mut self, pos: usize) -> Task<Message> {
        let Some(item) = self.items.get(pos).cloned() else {
            return Task::none();
        };
        let mut tasks = Vec::new();
        match item {
            Item::App(idx) => {
                let entry = &self.entries[idx];
                if let Err(err) = koon_core::launch::launch_entry(entry, &self.config.terminal) {
                    log::error!("failed to launch {}: {err}", entry.id);
                } else {
                    self.history.record(&entry.id, history::now_secs());
                    tasks.push(self.save_history());
                }
            }
            Item::Calc { value, .. } => {
                if let Err(err) = koon_core::launch::copy_to_clipboard(&value) {
                    log::error!("cannot copy result: {err}");
                }
            }
            Item::Link(_, cmd) => {
                if let Err(err) = koon_core::launch::spawn_shell(&cmd, None) {
                    log::error!("{err}");
                }
            }
            Item::Command { cmd, terminal } => {
                if let Err(err) =
                    koon_core::launch::run_command(&cmd, terminal, &self.config.terminal)
                {
                    log::error!("cannot run `{cmd}`: {err}");
                }
            }
            Item::Action(action) => {
                let lock = self.config.lock_command.clone();
                tasks.push(Task::perform(
                    async move { session::perform(action, &lock).await },
                    Message::Done,
                ));
            }
        }
        tasks.push(self.close());
        Task::batch(tasks)
    }

    fn save_history(&mut self) -> Task<Message> {
        self.saving = true;
        let history = self.history.clone();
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
        if self.open || self.saving || DAEMON.load(Ordering::Relaxed) {
            return Task::none();
        }
        ipc::cleanup(IPC_NAME);
        Task::exit()
    }

    // -----------------------------------------------------------------------
    // View
    // -----------------------------------------------------------------------

    /// What Enter does while the query is not an app search.
    fn mode_label(&self) -> Option<&'static str> {
        if self.query.trim().starts_with('>') {
            Some(strings::MODE_RUN)
        } else if matches!(self.items.first(), Some(Item::Calc { .. })) {
            Some(strings::MODE_CALC)
        } else {
            None
        }
    }

    fn entry(&self, pos: usize, item: &Item, scale: f32) -> Entry {
        let glyph = |bytes| icons::glyph(bytes);
        let (tile, picture, title, detail) = match item {
            Item::App(idx) => {
                let entry = &self.entries[*idx];
                let icon = entry.icon.as_ref().and_then(|name| self.icons.get(name));
                let category = || {
                    let tab = |t: &&Category| entry.has_category(t.categories());
                    Category::ALL[2..].iter().find(tab).map(|t| t.label())
                };
                // What it is, or at least which kind of app.
                let detail = entry
                    .comment
                    .as_deref()
                    .or(entry.generic_name.as_deref())
                    .filter(|s| !s.trim().is_empty())
                    .or_else(category)
                    .unwrap_or("");
                let (tile, picture) = match icon {
                    Some(icon) => (Tile::App, icon.at(ICON_SIZE as f32, scale)),
                    None => (Tile::Unknown, glyph(symbolic::APP_FALLBACK)),
                };
                (tile, picture, entry.name.clone(), detail.to_string())
            }
            Item::Calc { expr, value } => {
                let icon = glyph(symbolic::EQUALS);
                (Tile::Typed, icon, value.clone(), expr.clone())
            }
            Item::Command { cmd, terminal } => {
                let (icon, label, detail) = if *terminal {
                    let label = strings::RUN_TERMINAL;
                    (symbolic::TERMINAL, label, strings::RUN_TERMINAL_SUBTITLE)
                } else {
                    let label = strings::RUN;
                    (symbolic::ARROW_RIGHT, label, strings::RUN_SUBTITLE)
                };
                let title = format!("{label}: {cmd}");
                (Tile::Typed, glyph(icon), title, detail.to_string())
            }
            Item::Link(label, _) => (
                Tile::Typed,
                glyph(symbolic::SEARCH),
                label.clone(),
                String::new(),
            ),
            Item::Action(action) => {
                let (label, detail, icon) = action_info(*action);
                let ends = matches!(action, SessionAction::PowerOff | SessionAction::Reboot);
                let tile = if ends { Tile::Danger } else { Tile::Action };
                (tile, glyph(icon), label.to_string(), detail.to_string())
            }
        };
        Entry {
            title: truncate(&title, 80).into(),
            detail: truncate(&detail, 120).into(),
            verb: item.verb().into(),
            tile,
            picture,
            y: self.row_y(pos),
        }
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
        let nothing = if self.query.trim().starts_with('>') {
            strings::COMMAND_HINT
        } else {
            strings::NO_RESULTS
        };
        ui.set_nothing(nothing.into());

        let scale = ui.window().scale_factor();
        let items = self.items.iter().enumerate();
        let entries = items.map(|(pos, item)| self.entry(pos, item, scale));
        ui.set_entries(refreshed(ui.get_entries(), entries.collect()));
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
    text.set_placeholder(strings::PLACEHOLDER.into());
    text.set_clear(strings::CLEAR.into());
    text.set_navigate(strings::NAVIGATE.into());
    text.set_open(strings::OPEN.into());
    text.set_category(strings::CATEGORY.into());
    text.set_close(strings::CLOSE.into());
    text.set_run_command(strings::RUN_COMMAND.into());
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
        let mut launcher = Launcher::with(Config::default(), apps, history);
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
    fn system_actions_match_words_and_fuzzy() {
        let (_, label, _, words) = ACTIONS[4];
        assert!(action_matches(label, words, "shut"));
        assert!(action_matches(label, words, "power"));
        assert!(!action_matches(label, words, "firefox"));
        let (_, label, _, words) = ACTIONS[0];
        assert!(action_matches(label, words, "lock"));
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
        ui.assert_shows(strings::SECTION_FREQUENT);
        ui.assert_shows(strings::SECTION_ALL);
        ui.click(strings::TAB_DEVELOPMENT);
        assert_eq!((selected(&ui).as_str(), ui.app.items.len()), ("Editor", 1));
        ui.send(Message::CycleTab(-1));
        assert_eq!(selected(&ui), "Browser");
        ui.send(Message::CycleTab(-3));
        assert_eq!(ui.app.tab, Category::System);
        assert_eq!(selected(&ui), strings::LOCK);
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
    fn a_calculation_and_a_command_say_what_they_are() {
        let mut ui = ui();
        ui.send(Message::Query("128 * 4".into()));
        ui.assert_shows("512");
        assert_eq!(ui.window.get_mode(), strings::MODE_CALC);
        ui.shot("launcher-calc", 1000.0, 700.0);
        ui.send(Message::Query("> htop".into()));
        ui.assert_shows("Run: htop");
        assert_eq!(ui.window.get_mode(), strings::MODE_RUN);
        ui.send(Message::Query("shut".into()));
        assert_eq!(selected(&ui), strings::POWEROFF);
        ui.shot("launcher-action", 1000.0, 700.0);
        ui.send(Message::Query("> ".into()));
        ui.assert_shows(strings::COMMAND_HINT);
        ui.send(Message::Query("zzzz".into()));
        ui.assert_shows(strings::NO_RESULTS);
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
        ui.send(Message::Ipc("query zzzz".into()));
        ui.assert_shows(strings::NO_RESULTS);
    }
}
