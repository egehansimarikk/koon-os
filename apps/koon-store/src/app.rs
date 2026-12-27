//! The state of the store and what happens when something occurs.
//!
//! The shape is koon-m3's: all state lives in [`App`]; the window and
//! background work send [`Message`]s; [`App::update`] changes the state and
//! returns [`Task`]s (network, `flatpak`, disk) whose results come back as more
//! messages. Nothing here blocks: every request, process and file access is a
//! task on the runtime, and the window is brought up to date from the state
//! by `view.rs` after each batch of messages.

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use futures::stream::{AbortHandle, abortable};
use koon_i18n::Lang;
use koon_m3::appearance::{Shared, theme_updates};
use koon_m3::koon_theme::{Mode, Palette, ThemeFile};
use koon_m3::{Kind, Task};
use slint::{Rgba8Pixel, SharedPixelBuffer};

use crate::builtin;
use crate::cache::{Cache, Fresh};
use crate::desktop::{self, Meta};
use crate::flathub::{self, Apps};
use crate::flatpak::{self, Availability, Flathub, FlatpakError, InstalledApp, Op, Scope, Update};
use crate::images;
use crate::install::{self, Dirs, InstalledKoon, Registry};
use crate::koon_manifest::{self, Loaded, ManifestError};
use crate::models::{
    AppEntry, AppKey, AppSource, Asset, AssetKind, InstallState, InstalledInfo, TaskKind, TaskPhase, TaskStatus,
    koon_state, unified_search,
};
use crate::net::NetError;
use crate::self_update::{self, Button, CheckError, Checked, Report};
use crate::settings::{Accent, Settings, ThemeMode};
use crate::strings::{tf, tr};
use crate::system_apps::{self, Lookup, SystemApp, SystemApps};

/// How long a message stays on screen.
const TOAST_TIME: Duration = Duration::from_secs(6);
/// Typing pauses this long before Flathub is asked.
const SEARCH_DELAY: Duration = Duration::from_millis(280);
/// Screenshots fetched for the detail page.
const MAX_SHOTS: usize = 4;
/// How many finished tasks the activity list keeps.
const KEEP_FINISHED: usize = 12;
/// Lines of a command's output kept to explain a failure.
const KEEP_OUTPUT: usize = 40;

/// Hands an `https://` address to the user's browser through `xdg-open`.
fn open_in_browser(url: String) -> Task<Message> {
    if !crate::net::is_https(&url) {
        return Task::none();
    }
    Task::perform(
        async move {
            koon_sys::run("xdg-open", &[&url], Duration::from_secs(10))
                .await
                .map_err(|e| e.to_string())
                .and_then(|out| if out.success() { Ok(()) } else { Err(out.detail().to_owned()) })
        },
        Message::WebsiteOpened,
    )
}

// --- loading states ---

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailKind {
    /// No source for the list is set up. The Kōon apps never end up here
    /// (they have a built-in list), but the window has a state for it.
    Unconfigured,
    Offline,
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure {
    pub kind: FailKind,
    pub detail: String,
}

/// A list that is on its way, here, or failed.
#[derive(Debug, Clone, PartialEq)]
pub enum Load<T> {
    Loading,
    Ready { value: T, stale: bool },
    Failed(Failure),
}

impl<T> Load<T> {
    pub fn value(&self) -> Option<&T> {
        match self {
            Self::Ready { value, .. } => Some(value),
            _ => None,
        }
    }

    pub fn is_stale(&self) -> bool {
        matches!(self, Self::Ready { stale: true, .. })
    }
}

impl<T> Load<Vec<T>> {
    /// The state number the window shows lists by: 0 shown, 1 loading,
    /// 2 not set up, 3 offline, 4 failed, 5 empty.
    pub fn code(&self) -> i32 {
        match self {
            Self::Loading => 1,
            Self::Ready { value, .. } if value.is_empty() => 5,
            Self::Ready { .. } => 0,
            Self::Failed(Failure { kind: FailKind::Unconfigured, .. }) => 2,
            Self::Failed(Failure { kind: FailKind::Offline, .. }) => 3,
            Self::Failed(Failure { kind: FailKind::Other, .. }) => 4,
        }
    }

    pub fn items(&self) -> &[T] {
        self.value().map_or(&[], Vec::as_slice)
    }
}

fn failure_of_net(err: &NetError) -> Failure {
    let kind = if matches!(err, NetError::Offline | NetError::Timeout) { FailKind::Offline } else { FailKind::Other };
    Failure { kind, detail: err.to_string() }
}

fn failure_of_manifest(err: &ManifestError) -> Failure {
    match err {
        ManifestError::Unconfigured => Failure { kind: FailKind::Unconfigured, detail: String::new() },
        ManifestError::Net(net) => failure_of_net(net),
        other => Failure { kind: FailKind::Other, detail: other.to_string() },
    }
}

fn failure_of_flathub(err: &flathub::FlathubError) -> Failure {
    match err {
        flathub::FlathubError::Net(net) => failure_of_net(net),
        other => Failure { kind: FailKind::Other, detail: other.to_string() },
    }
}

fn apps_load(result: Result<Apps, flathub::FlathubError>) -> Load<Vec<AppEntry>> {
    match result {
        Ok(Apps { apps, stale }) => Load::Ready { value: apps, stale },
        Err(err) => Load::Failed(failure_of_flathub(&err)),
    }
}

// --- the pieces of state ---

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Page {
    #[default]
    Discover,
    Koon,
    Categories,
    Installed,
    Settings,
}

impl Page {
    pub fn index(self) -> i32 {
        match self {
            Self::Discover => 0,
            Self::Koon => 1,
            Self::Categories => 2,
            Self::Installed => 3,
            Self::Settings => 4,
        }
    }

    pub fn from_index(index: i32) -> Option<Self> {
        [Self::Discover, Self::Koon, Self::Categories, Self::Installed, Self::Settings]
            .into_iter()
            .find(|p| p.index() == index)
    }
}

/// How an app is installed, updated or removed.
#[derive(Debug, Clone)]
pub enum Backend {
    /// A download of the manifest; `None` when only removing files.
    Koon(Option<Asset>),
    Flatpak {
        id: String,
        scope: Scope,
    },
}

struct Job {
    status: TaskStatus,
    backend: Backend,
    entry: AppEntry,
    abort: Option<AbortHandle>,
    output: Vec<String>,
}

pub struct Search {
    pub query: String,
    pub flathub: Load<Vec<AppEntry>>,
}

struct DetailState {
    key: AppKey,
    entry: AppEntry,
    loading: bool,
    shots: Vec<Option<slint::Image>>,
}

/// A question the user has to answer first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Confirm {
    Uninstall(AppKey),
    Package(AppKey),
}

pub struct Toast {
    pub text: String,
    pub kind: Kind,
}

/// Where the program keeps and finds things; tests give it temporary folders.
#[derive(Clone)]
pub struct Env {
    pub settings_file: PathBuf,
    pub cache: Cache,
    pub dirs: Dirs,
    /// Where the system's own copies of the Kōon apps are looked for.
    pub system: Lookup,
    /// `x86_64`, `aarch64`.
    pub arch: &'static str,
    /// Where an update of the store itself is downloaded to.
    pub update_dir: PathBuf,
}

impl Env {
    pub fn standard() -> Self {
        let dirs = Dirs::standard();
        Self {
            settings_file: Settings::file(),
            cache: Cache::standard(),
            system: Lookup::standard(&dirs.data),
            dirs,
            arch: std::env::consts::ARCH,
            update_dir: koon_sys::cache_dir().join("koon-store/self-update"),
        }
    }
}

/// What the program starts with.
pub struct Launch {
    pub env: Env,
    pub settings: Settings,
    pub settings_problem: Option<String>,
    /// An app to open at once: `koon-store org.mozilla.firefox`.
    pub open: Option<String>,
}

#[derive(Debug, Clone)]
pub enum Message {
    // --- from the window ---
    Navigate(i32),
    SearchEdited(String),
    OpenApp(String),
    CloseDetail,
    AppAction(String),
    DetailPrimary,
    DetailOpenApp,
    DetailUninstall,
    DetailCancel,
    DetailWebsite,
    CancelTask(i32),
    ClearFinished,
    SelectCategory(String),
    UpdateAll,
    UpdateApp(String),
    OpenInstalled(String),
    UninstallApp(String),
    Refresh,
    SetTheme(i32),
    SetAccent(i32),
    SetScope(i32),
    ApplyManifest(String),
    ResetManifest,
    ClearCache,
    CheckUpdates,
    SetCheckUpdates(bool),
    UpdatePress(UpdateSlot),
    DismissUpdate,
    ConfirmAccepted,
    ConfirmDismissed,
    DismissToast,
    NextAppearance,

    // --- from background work ---
    ManifestLoaded(Result<Loaded, ManifestError>),
    PopularLoaded(Result<Apps, flathub::FlathubError>),
    CategoryLoaded(String, Result<Apps, flathub::FlathubError>),
    SearchDue(u64),
    SearchLoaded(u64, Result<Apps, flathub::FlathubError>),
    DetailLoaded(AppKey, Box<Result<AppEntry, flathub::FlathubError>>),
    FlatpakProbed(Flathub),
    SystemApps(SystemApps),
    /// Missing menu entries have been added.
    MenuRepaired,
    InstalledLoaded(Scope, Result<Vec<InstalledApp>, FlatpakError>),
    UpdatesLoaded(Scope, Result<Vec<Update>, FlatpakError>),
    Theme(ThemeFile),
    Image(String, Option<SharedPixelBuffer<Rgba8Pixel>>),
    Shot(AppKey, usize, Option<SharedPixelBuffer<Rgba8Pixel>>),
    FlatpakEvent(u64, flatpak::Event),
    KoonEvent(u64, install::Event),
    KoonRemoved(u64, Result<(), String>),
    SettingsSaved(Result<(), String>),
    RegistrySaved(Result<(), String>),
    CacheSize(u64),
    CacheCleared(Result<u64, String>),
    ToastExpired(u64),
    /// The desktop was told the menu changed.
    MenuRefreshed,
    WebsiteOpened(Result<(), String>),
    /// Whether the check was asked for by the user, and what it found.
    UpdateChecked(bool, Result<Checked, CheckError>),
    InstallDetected(Option<(self_update::Method, PathBuf)>),
    UpdateEvent(self_update::Event),
}

/// Which button of the notice about a new store version was pressed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateSlot {
    Main,
    Second,
    /// The one on the Settings page.
    Settings,
}

pub struct App {
    pub(crate) env: Env,
    pub(crate) settings: Settings,
    pub(crate) shared: Shared,
    /// The colours of the other Kōon apps.
    pub(crate) wallpaper: Palette,
    /// Light or dark in the other Kōon apps.
    shared_mode: Mode,

    pub(crate) page: Page,
    pub(crate) search_text: String,
    pub(crate) search_gen: u64,
    pub(crate) search: Option<Search>,
    detail: Option<DetailState>,
    pending_open: Option<String>,

    pub(crate) koon: Load<Vec<AppEntry>>,
    pub(crate) popular: Load<Vec<AppEntry>>,
    pub(crate) category: Option<(String, Load<Vec<AppEntry>>)>,
    pub(crate) availability: Option<Availability>,
    /// The Flatpak installation in use: the saved one, else the detected one.
    pub(crate) scope: Scope,
    /// Where Flathub is set up, once `flatpak` has said.
    pub(crate) flathub: Option<Flathub>,
    /// The Kōon apps that are part of the system.
    pub(crate) system: SystemApps,
    pub(crate) flatpak_installed: Load<Vec<InstalledApp>>,
    pub(crate) flatpak_updates: Vec<Update>,
    pub(crate) registry: Registry,

    pub(crate) icons: HashMap<String, slint::Image>,
    icon_requests: HashSet<String>,

    jobs: Vec<Job>,
    next_job: u64,
    pub(crate) confirm: Option<Confirm>,
    pub(crate) toast: Option<Toast>,
    toast_gen: u64,
    pub(crate) cache_size: Option<u64>,
    /// The store's own updates.
    pub(crate) updater: self_update::State,
    pub(crate) models: crate::view::Models,
}

impl App {
    pub fn new(launch: Launch) -> (Self, Task<Message>) {
        let Launch { env, settings, settings_problem, open } = launch;
        let arch = env.arch;
        let theme = ThemeFile::load();
        let (wallpaper, shared_mode) = (theme.palette(), theme.mode());
        let lang = Lang::detect();
        let shared = Shared {
            lang: Rc::new(Cell::new(lang)),
            mode: settings.mode.mode(shared_mode),
            palette: settings.accent.palette(&wallpaper),
        };
        let registry = Registry::load(&env.dirs.registry_file());
        // A few file checks, done at once so that no card ever offers to install
        // what the system already has.
        let system = env.system.find();
        let scope = settings.scope.unwrap_or_default();
        let mut app = Self {
            env,
            settings,
            shared,
            wallpaper,
            shared_mode,
            page: Page::Discover,
            search_text: String::new(),
            search_gen: 0,
            search: None,
            detail: None,
            pending_open: None,
            koon: Load::Loading,
            popular: Load::Loading,
            category: None,
            availability: None,
            scope,
            flathub: None,
            system,
            flatpak_installed: Load::Loading,
            flatpak_updates: Vec::new(),
            registry,
            icons: HashMap::new(),
            icon_requests: HashSet::new(),
            jobs: Vec::new(),
            next_job: 1,
            confirm: None,
            toast: None,
            toast_gen: 0,
            cache_size: None,
            updater: self_update::State::new(arch),
            models: crate::view::Models::default(),
        };
        // Both sources start at once, so Discover has the Kōon apps and
        // Flathub's popular ones as soon as the answers come in.
        let mut boot = vec![
            app.load_manifest(Fresh::Use),
            app.load_popular(Fresh::Use),
            app.load_flatpak(),
            Task::perform(system_apps::identify(app.system.clone()), Message::SystemApps),
            Task::run(theme_updates(), Message::Theme),
            app.load_cache_size(),
            Task::perform(self_update::detect(), Message::InstallDetected),
            app.repair_menu(),
        ];
        // Off the UI thread, quietly, and only if the user did not switch it off.
        if app.settings.check_updates {
            boot.push(app.check_updates(Fresh::Use, false));
        }
        if let Some(problem) = settings_problem {
            boot.push(app.show_toast(Kind::Warn, tf(lang, "toast.settings_problem", &[("error", &problem)])));
        }
        if let Some(target) = open {
            boot.push(app.open_by_name(&target));
        }
        (app, Task::batch(boot))
    }

    pub(crate) fn t(&self, key: &str) -> String {
        tr(self.shared.lang(), key)
    }

    pub(crate) fn tf(&self, key: &str, args: &[(&str, &str)]) -> String {
        tf(self.shared.lang(), key, args)
    }

    // --- background work that starts here ---

    fn load_manifest(&self, fresh: Fresh) -> Task<Message> {
        let (cache, custom, lang) = (self.env.cache.clone(), self.settings.manifest_address(), self.shared.lang());
        Task::perform(async move { builtin::load(&custom, &cache, fresh, lang).await }, Message::ManifestLoaded)
    }

    fn load_popular(&self, fresh: Fresh) -> Task<Message> {
        let cache = self.env.cache.clone();
        Task::perform(async move { flathub::popular(&cache, fresh).await }, Message::PopularLoaded)
    }

    fn load_category(&self, id: &str, fresh: Fresh) -> Task<Message> {
        let (cache, id) = (self.env.cache.clone(), id.to_owned());
        Task::perform(
            async move {
                let result = flathub::in_category(&cache, &id, fresh).await;
                (id, result)
            },
            |(id, result)| Message::CategoryLoaded(id, result),
        )
    }

    /// Where Flathub is set up; what is installed and what has an update follow,
    /// once the scope is known (see [`Self::flatpak_probed`]).
    fn load_flatpak(&self) -> Task<Message> {
        Task::perform(flatpak::probe(), Message::FlatpakProbed)
    }

    fn load_installed(&self) -> Task<Message> {
        let scope = self.scope;
        Task::perform(flatpak::list_installed(scope), move |r| Message::InstalledLoaded(scope, r))
    }

    fn flatpak_probed(&mut self, flathub: Flathub) -> Task<Message> {
        let scope = flathub.scope(self.settings.scope);
        if scope != self.scope {
            self.scope = scope;
            self.flatpak_installed = Load::Loading;
            self.flatpak_updates.clear();
        }
        self.flathub = Some(flathub);
        self.availability = Some(flathub.availability(scope));
        Task::batch([
            self.load_installed(),
            Task::perform(flatpak::list_updates(scope), move |r| Message::UpdatesLoaded(scope, r)),
        ])
    }

    fn load_system(&self) -> Task<Message> {
        let lookup = self.env.system.clone();
        Task::perform(async move { system_apps::identify(lookup.find()).await }, Message::SystemApps)
    }

    /// Installed Kōon apps without a menu entry (installed by an older store).
    fn repair_menu(&self) -> Task<Message> {
        let lang = self.shared.lang();
        let apps = self.registry.apps.iter().map(|app| {
            let meta = match builtin::find(&app.id) {
                Some(spec) => Meta { id: app.id.clone(), ..Meta::of(&builtin::offline_entry(spec, lang)) },
                None => Meta::of(&AppEntry { id: app.id.clone(), name: app.id.clone(), ..AppEntry::default() }),
            };
            (meta, app.clone())
        });
        Task::perform(install::repair_menu(self.env.dirs.clone(), apps.collect()), |()| Message::MenuRepaired)
    }

    fn load_cache_size(&self) -> Task<Message> {
        let cache = self.env.cache.clone();
        Task::perform(async move { cache.size().await }, Message::CacheSize)
    }

    fn save_settings(&self) -> Task<Message> {
        let (settings, file) = (self.settings.clone(), self.env.settings_file.clone());
        Task::perform(async move { settings.save(&file).await }, Message::SettingsSaved)
    }

    fn save_registry(&self) -> Task<Message> {
        let (registry, file) = (self.registry.clone(), self.env.dirs.registry_file());
        Task::perform(async move { registry.save(&file).await }, Message::RegistrySaved)
    }

    pub(crate) fn show_toast(&mut self, kind: Kind, text: String) -> Task<Message> {
        self.toast_gen += 1;
        self.toast = Some(Toast { text, kind });
        let generation = self.toast_gen;
        Task::perform(
            async move {
                tokio::time::sleep(TOAST_TIME).await;
                generation
            },
            Message::ToastExpired,
        )
    }

    /// Starts fetching the icons of every app that is listed and has none yet.
    fn want_icons(&mut self) -> Task<Message> {
        let mut wanted: Vec<(String, Option<String>)> = Vec::new();
        let entries = self.known_entries().map(|e| (e.id.clone(), e.icon_url.clone())).collect::<Vec<_>>();
        for (id, url) in entries {
            match url {
                Some(url) => wanted.push((url.clone(), Some(url))),
                None => wanted.push((format!("local:{id}"), None)),
            }
        }
        let installed = self.flatpak_installed.items().iter().map(|a| a.id.clone()).collect::<Vec<_>>();
        wanted.extend(installed.into_iter().map(|id| (format!("local:{id}"), None)));
        let mut tasks = Vec::new();
        for (key, url) in wanted {
            if self.icons.contains_key(&key) || !self.icon_requests.insert(key.clone()) {
                continue;
            }
            let cache = self.env.cache.clone();
            tasks.push(Task::perform(
                async move {
                    match url {
                        Some(url) => images::load(&cache, &url, images::ICON_SIDE).await,
                        None => match key.strip_prefix("local:") {
                            Some(id) => images::load_local_icon(id).await,
                            None => None,
                        },
                    }
                    .map(|buffer| (key, buffer))
                },
                |found| match found {
                    Some((key, buffer)) => Message::Image(key, Some(buffer)),
                    None => Message::Image(String::new(), None),
                },
            ));
        }
        Task::batch(tasks)
    }

    fn want_shots(&mut self) -> Task<Message> {
        let Some(detail) = &mut self.detail else { return Task::none() };
        let urls: Vec<String> = detail.entry.screenshots.iter().take(MAX_SHOTS).cloned().collect();
        detail.shots.resize(urls.len(), None);
        let key = detail.key.clone();
        let tasks = urls.into_iter().enumerate().map(|(index, url)| {
            let (cache, key) = (self.env.cache.clone(), key.clone());
            Task::perform(async move { images::load(&cache, &url, images::SHOT_SIDE).await }, move |buffer| {
                Message::Shot(key.clone(), index, buffer)
            })
        });
        Task::batch(tasks.collect::<Vec<_>>())
    }

    // --- looking things up ---

    /// Every app the lists hold, once each place.
    pub(crate) fn known_entries(&self) -> impl Iterator<Item = &AppEntry> {
        let search = self.search.iter().flat_map(|s| s.flathub.items());
        let category = self.category.iter().flat_map(|(_, load)| load.items());
        self.detail
            .iter()
            .map(|d| &d.entry)
            .chain(self.koon.items())
            .chain(self.popular.items())
            .chain(category)
            .chain(search)
    }

    /// An app by its key, from the lists, or made up from what is installed.
    pub(crate) fn find_entry(&self, key: &AppKey) -> Option<AppEntry> {
        if let Some(entry) = self.known_entries().find(|e| e.key() == *key) {
            return Some(entry.clone());
        }
        match key.source {
            AppSource::Flathub => self.flatpak_installed.items().iter().find(|a| a.id == key.id).map(|a| AppEntry {
                id: a.id.clone(),
                source: Some(AppSource::Flathub),
                name: a.name.clone(),
                version: a.version.clone(),
                flatpak_id: Some(a.id.clone()),
                ..AppEntry::default()
            }),
            AppSource::Koon => match self.registry.get(&key.id) {
                Some(a) => Some(AppEntry {
                    id: a.id.clone(),
                    source: Some(AppSource::Koon),
                    name: a.id.clone(),
                    version: a.version.clone(),
                    ..AppEntry::default()
                }),
                None => builtin::find(&key.id)
                    .filter(|spec| self.system.contains_key(spec.id))
                    .map(|spec| builtin::offline_entry(spec, self.shared.lang())),
            },
        }
    }

    /// The Flatpak id an app is installed under, if it is.
    fn flatpak_id_of<'a>(&self, entry: &'a AppEntry) -> Option<&'a str> {
        match entry.source() {
            AppSource::Flathub => Some(entry.id.as_str()),
            AppSource::Koon => entry.flatpak_id.as_deref(),
        }
    }

    fn flatpak_info(&self, id: &str) -> Option<&InstalledApp> {
        self.flatpak_installed.items().iter().find(|a| a.id == id)
    }

    fn flatpak_update(&self, id: &str) -> Option<&Update> {
        self.flatpak_updates.iter().find(|u| u.id == id)
    }

    /// The system's copy of `entry`, when that is what the store shows: a copy
    /// the store installed itself comes first, so it can be removed.
    pub(crate) fn system_copy(&self, entry: &AppEntry) -> Option<&SystemApp> {
        if entry.source() != AppSource::Koon || self.registry.get(&entry.id).is_some() {
            return None;
        }
        builtin::find(&entry.id).and_then(|spec| self.system.get(spec.id))
    }

    /// What is installed of `entry` and whether a newer version is known.
    pub(crate) fn install_state(&self, entry: &AppEntry) -> (InstallState, Option<String>) {
        if entry.source() == AppSource::Koon
            && let Some(app) = self.registry.get(&entry.id)
        {
            let info = InstalledInfo { version: app.version.clone(), update: None };
            return (koon_state(Some(&info), entry.version.as_deref()), app.version.clone());
        }
        if let Some(app) = self.system_copy(entry) {
            // The system updates its own copy, so there is nothing to offer,
            // except for an app that may be newer in the home folder.
            let over = builtin::find(&entry.id).is_some_and(|spec| spec.over_system);
            let archive = entry.pick_asset(self.env.arch).is_some_and(|a| a.kind != AssetKind::Rpm);
            let info = InstalledInfo { version: app.version.clone(), update: None };
            let state = if over && archive {
                koon_state(Some(&info), entry.version.as_deref())
            } else {
                InstallState::Installed
            };
            return (state, app.version.clone());
        }
        match self.flatpak_id_of(entry).and_then(|id| self.flatpak_info(id)) {
            Some(app) if self.flatpak_update(&app.id).is_some() => (InstallState::UpdateAvailable, app.version.clone()),
            Some(app) => (InstallState::Installed, app.version.clone()),
            None => (InstallState::NotInstalled, None),
        }
    }

    /// Whether a newer release of `entry` can go over the system's copy.
    pub(crate) fn updates_system_copy(&self, entry: &AppEntry) -> bool {
        self.system_copy(entry).is_some() && self.install_state(entry).0 == InstallState::UpdateAvailable
    }

    /// How `entry` would be installed here, or why it cannot be.
    pub(crate) fn install_route(&self, entry: &AppEntry) -> Result<Backend, &'static str> {
        if self.system_copy(entry).is_some() && !self.updates_system_copy(entry) {
            return Err("toast.system_app");
        }
        let flatpak = |id: &str| match &self.availability {
            // Until flatpak has answered, the scope is not yet known.
            None if self.settings.scope.is_none() => Err("toast.flatpak_checking"),
            Some(Availability::Missing) => Err("toast.no_flatpak"),
            Some(Availability::NoFlathub) => Err("toast.no_flathub"),
            _ => Ok(Backend::Flatpak { id: id.to_owned(), scope: self.scope }),
        };
        match entry.source() {
            AppSource::Flathub => flatpak(&entry.id),
            AppSource::Koon => match entry.pick_asset(self.env.arch) {
                Some(asset) => Ok(Backend::Koon(Some(asset.clone()))),
                None => match &entry.flatpak_id {
                    Some(id) => flatpak(id),
                    None => Err("toast.no_asset"),
                },
            },
        }
    }

    /// How an installed `entry` is removed; `None` when the store does not remove it.
    pub(crate) fn removal_route(&self, entry: &AppEntry) -> Option<Backend> {
        if entry.source() == AppSource::Koon && self.registry.get(&entry.id).is_some() {
            return Some(Backend::Koon(None));
        }
        if self.system_copy(entry).is_some() {
            return None;
        }
        let id = self.flatpak_id_of(entry)?;
        self.flatpak_info(id).map(|_| Backend::Flatpak { id: id.to_owned(), scope: self.scope })
    }

    /// The task that is queued or running for `key`.
    pub(crate) fn active_job(&self, key: &AppKey) -> Option<&TaskStatus> {
        self.jobs.iter().map(|j| &j.status).rfind(|s| s.key == *key && s.is_active())
    }

    pub(crate) fn statuses(&self) -> impl Iterator<Item = &TaskStatus> {
        self.jobs.iter().rev().map(|j| &j.status)
    }

    pub(crate) fn detail_key(&self) -> Option<&AppKey> {
        self.detail.as_ref().map(|d| &d.key)
    }

    pub(crate) fn detail_entry(&self) -> Option<(&AppEntry, bool)> {
        self.detail.as_ref().map(|d| (&d.entry, d.loading))
    }

    pub(crate) fn detail_shots(&self) -> Vec<slint::Image> {
        self.detail.iter().flat_map(|d| d.shots.iter().flatten().cloned()).collect()
    }

    /// Updates anywhere: Flatpaks with a newer version, and Kōon apps whose
    /// manifest version is newer.
    pub(crate) fn pending_updates(&self) -> Vec<AppEntry> {
        let mut found = Vec::new();
        for app in self.flatpak_installed.items().iter().filter(|a| self.flatpak_update(&a.id).is_some()) {
            let key = AppKey::new(AppSource::Flathub, app.id.clone());
            if let Some(entry) = self.find_entry(&key) {
                found.push(entry);
            }
        }
        for installed in &self.registry.apps {
            let key = AppKey::new(AppSource::Koon, installed.id.clone());
            let Some(entry) = self.find_entry(&key) else { continue };
            if self.install_state(&entry).0 == InstallState::UpdateAvailable
                && entry.pick_asset(self.env.arch).is_some()
            {
                found.push(entry);
            }
        }
        for spec in &builtin::APPS {
            if let Some(entry) = self.find_entry(&AppKey::new(AppSource::Koon, spec.id))
                && self.updates_system_copy(&entry)
            {
                found.push(entry);
            }
        }
        found
    }

    // --- tasks ---

    fn enqueue(&mut self, entry: &AppEntry, kind: TaskKind, backend: Backend) -> Task<Message> {
        let id = self.next_job;
        self.next_job += 1;
        let status = TaskStatus {
            id,
            key: entry.key(),
            name: entry.name.clone(),
            kind,
            phase: TaskPhase::Queued,
            progress: None,
            detail: self.t("task.queued"),
        };
        self.jobs.push(Job { status, backend, entry: entry.clone(), abort: None, output: Vec::new() });
        self.trim_finished();
        self.pump()
    }

    fn trim_finished(&mut self) {
        let finished = self.jobs.iter().filter(|j| !j.status.is_active()).count();
        let mut drop = finished.saturating_sub(KEEP_FINISHED);
        self.jobs.retain(|j| {
            if drop > 0 && !j.status.is_active() {
                drop -= 1;
                false
            } else {
                true
            }
        });
    }

    /// Starts what can start: Kōon downloads at once, Flatpak operations one
    /// after another (Flatpak takes a lock on its installation).
    fn pump(&mut self) -> Task<Message> {
        let mut flatpak_busy = self
            .jobs
            .iter()
            .any(|j| j.status.phase == TaskPhase::Running && matches!(j.backend, Backend::Flatpak { .. }));
        let mut tasks = Vec::new();
        for index in 0..self.jobs.len() {
            if self.jobs[index].status.phase != TaskPhase::Queued {
                continue;
            }
            if matches!(self.jobs[index].backend, Backend::Flatpak { .. }) {
                if flatpak_busy {
                    continue;
                }
                flatpak_busy = true;
            }
            tasks.push(self.start(index));
        }
        Task::batch(tasks)
    }

    fn start(&mut self, index: usize) -> Task<Message> {
        let dirs = self.env.dirs.clone();
        let starting = self.t("task.starting");
        let job = &mut self.jobs[index];
        job.status.phase = TaskPhase::Running;
        job.status.detail = starting;
        let (id, kind) = (job.status.id, job.status.kind);
        match job.backend.clone() {
            Backend::Flatpak { id: app, scope } => {
                let op = match kind {
                    TaskKind::Install => Op::Install(app),
                    TaskKind::Update => Op::Update(Some(app)),
                    TaskKind::Uninstall => Op::Uninstall(app),
                };
                let (stream, handle) = abortable(flatpak::run(&op, scope));
                job.abort = Some(handle);
                Task::run(stream, move |event| Message::FlatpakEvent(id, event))
            }
            Backend::Koon(Some(asset)) => {
                let (stream, handle) = abortable(install::install(&job.entry, asset, dirs));
                job.abort = Some(handle);
                Task::run(stream, move |event| Message::KoonEvent(id, event))
            }
            Backend::Koon(None) => {
                let app = job.entry.id.clone();
                Task::perform(async move { install::uninstall(&dirs, &app).await }, move |r| {
                    Message::KoonRemoved(id, r)
                })
            }
        }
    }

    fn job_mut(&mut self, id: u64) -> Option<&mut Job> {
        self.jobs.iter_mut().find(|j| j.status.id == id && j.status.phase == TaskPhase::Running)
    }

    /// Ends a running task and starts what was waiting.
    fn finish(&mut self, id: u64, phase: TaskPhase, detail: String) -> Task<Message> {
        // A task that was cancelled (or already ended) stays as it is, whatever a late event says.
        let Some(job) = self.jobs.iter_mut().find(|j| j.status.id == id && j.status.phase == TaskPhase::Running) else {
            return Task::none();
        };
        job.status.phase = phase;
        job.status.detail = detail;
        job.abort = None;
        if phase == TaskPhase::Done {
            job.status.progress = Some(1.0);
        }
        let (name, kind, backend) = (job.status.name.clone(), job.status.kind, job.backend.clone());
        let text = job.status.detail.clone();
        let mut tasks = vec![self.pump()];
        match phase {
            TaskPhase::Done => {
                let key = match kind {
                    TaskKind::Install => "toast.installed",
                    TaskKind::Update => "toast.updated",
                    TaskKind::Uninstall => "toast.removed",
                };
                let message = self.tf(key, &[("name", &name)]);
                tasks.push(self.show_toast(Kind::Ok, message));
                if matches!(backend, Backend::Flatpak { .. }) {
                    tasks.push(self.load_flatpak());
                    let dirs = self.env.dirs.clone();
                    tasks
                        .push(Task::perform(async move { desktop::refresh(&dirs).await }, |()| Message::MenuRefreshed));
                }
            }
            TaskPhase::Failed => {
                let message = self.tf("toast.failed", &[("name", &name), ("error", &text)]);
                tasks.push(self.show_toast(Kind::Err, message));
                if matches!(backend, Backend::Flatpak { .. }) {
                    tasks.push(self.load_installed());
                }
            }
            _ => {}
        }
        Task::batch(tasks)
    }

    fn request_install(&mut self, entry: AppEntry, kind: TaskKind) -> Task<Message> {
        match self.install_route(&entry) {
            Ok(Backend::Koon(Some(asset))) if asset.kind == AssetKind::Rpm => {
                // A system package: only after the user has agreed to what it means.
                self.confirm = Some(Confirm::Package(entry.key()));
                Task::none()
            }
            Ok(backend) => self.enqueue(&entry, kind, backend),
            Err(key) => {
                let text = self.tf(key, &[("name", &entry.name)]);
                self.show_toast(Kind::Warn, text)
            }
        }
    }

    fn act_on(&mut self, key: &AppKey) -> Task<Message> {
        let Some(entry) = self.find_entry(key) else { return Task::none() };
        if self.active_job(key).is_some() {
            return Task::none();
        }
        match self.install_state(&entry).0 {
            InstallState::NotInstalled => self.request_install(entry, TaskKind::Install),
            InstallState::UpdateAvailable => self.request_update(entry),
            // The card of a system copy has "Open" where others have "Install".
            InstallState::Installed if self.system_copy(&entry).is_some() => self.launch(key),
            InstallState::Installed => Task::none(),
        }
    }

    fn request_update(&mut self, entry: AppEntry) -> Task<Message> {
        if self.registry.get(&entry.id).is_some() && entry.source() == AppSource::Koon {
            return self.request_install(entry, TaskKind::Update);
        }
        if self.system_copy(&entry).is_some() {
            return match self.updates_system_copy(&entry) {
                true => self.request_install(entry, TaskKind::Update),
                false => Task::none(),
            };
        }
        match self.flatpak_id_of(&entry).map(str::to_owned) {
            Some(id) => {
                let backend = Backend::Flatpak { id, scope: self.scope };
                self.enqueue(&entry, TaskKind::Update, backend)
            }
            None => Task::none(),
        }
    }

    fn remove(&mut self, key: &AppKey) -> Task<Message> {
        let Some(entry) = self.find_entry(key) else { return Task::none() };
        match self.removal_route(&entry) {
            Some(backend) if self.active_job(key).is_none() => self.enqueue(&entry, TaskKind::Uninstall, backend),
            _ => Task::none(),
        }
    }

    fn launch(&mut self, key: &AppKey) -> Task<Message> {
        let Some(entry) = self.find_entry(key) else { return Task::none() };
        let system = self.system_copy(&entry).map(|app| InstalledKoon {
            id: entry.id.clone(),
            version: app.version.clone(),
            exec: Some(app.exec.clone()),
        });
        let result = match (system, self.removal_route(&entry)) {
            (Some(app), _) => install::launch(&app),
            (None, Some(Backend::Koon(_))) => match self.registry.get(&entry.id) {
                Some(app) => install::launch(app),
                None => Err("not installed".to_owned()),
            },
            (None, Some(Backend::Flatpak { id, .. })) => flatpak::launch(&id),
            (None, None) => Err("not installed".to_owned()),
        };
        match result {
            Ok(()) => Task::none(),
            Err(error) => {
                let text = self.tf("toast.launch_failed", &[("name", &entry.name), ("error", &error)]);
                self.show_toast(Kind::Err, text)
            }
        }
    }

    // --- opening apps ---

    fn open_detail(&mut self, entry: AppEntry) -> Task<Message> {
        let key = entry.key();
        let from_flathub = entry.source() == AppSource::Flathub;
        self.detail = Some(DetailState { key, entry: entry.clone(), loading: from_flathub, shots: Vec::new() });
        let mut tasks = vec![self.want_shots(), self.want_icons()];
        if from_flathub {
            let cache = self.env.cache.clone();
            tasks.push(Task::perform(
                async move {
                    let result = flathub::details(&cache, &entry, Fresh::Use).await;
                    (entry.key(), result)
                },
                |(key, result)| Message::DetailLoaded(key, Box::new(result)),
            ));
        }
        Task::batch(tasks)
    }

    /// `koon-store ID`: a Flatpak id, a Kōon app id, or `koon:ID` / `flathub:ID`.
    fn open_by_name(&mut self, name: &str) -> Task<Message> {
        if let Some(key) = AppKey::parse(name) {
            return self.open_key(&key);
        }
        if flatpak::is_valid_app_id(name) {
            return self.open_key(&AppKey::new(AppSource::Flathub, name));
        }
        // A short Kōon id: wait for the manifest.
        self.pending_open = Some(name.to_owned());
        Task::none()
    }

    fn open_key(&mut self, key: &AppKey) -> Task<Message> {
        let entry = self.find_entry(key).unwrap_or_else(|| AppEntry {
            id: key.id.clone(),
            source: Some(key.source),
            name: key.id.clone(),
            flatpak_id: (key.source == AppSource::Flathub).then(|| key.id.clone()),
            ..AppEntry::default()
        });
        self.open_detail(entry)
    }

    // --- the update function ---

    pub fn update_message(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Navigate(index) => self.navigate(index),
            Message::SearchEdited(text) => self.search_edited(text),
            Message::SearchDue(generation) => self.search_due(generation),
            Message::SearchLoaded(generation, result) => {
                if generation == self.search_gen
                    && let Some(search) = &mut self.search
                {
                    search.flathub = apps_load(result);
                }
                self.want_icons()
            }
            Message::OpenApp(text) => match AppKey::parse(&text) {
                Some(key) => self.open_key(&key),
                None => Task::none(),
            },
            Message::CloseDetail => {
                self.detail = None;
                Task::none()
            }
            Message::DetailLoaded(key, result) => self.detail_loaded(&key, *result),
            Message::AppAction(text) => match AppKey::parse(&text) {
                Some(key) => self.act_on(&key),
                None => Task::none(),
            },
            Message::DetailPrimary => match self.detail_key().cloned() {
                Some(key) => self.act_on(&key),
                None => Task::none(),
            },
            Message::DetailOpenApp => match self.detail_key().cloned() {
                Some(key) => self.launch(&key),
                None => Task::none(),
            },
            Message::DetailUninstall => {
                self.confirm = self.detail_key().cloned().map(Confirm::Uninstall);
                Task::none()
            }
            Message::DetailCancel => match self.detail_key().and_then(|k| self.active_job(k)).map(|s| s.id) {
                Some(id) => self.cancel(id),
                None => Task::none(),
            },
            Message::DetailWebsite => self.open_website(),
            Message::CancelTask(id) => self.cancel(u64::try_from(id).unwrap_or(0)),
            Message::ClearFinished => {
                self.jobs.retain(|j| j.status.is_active());
                Task::none()
            }
            Message::SelectCategory(id) => {
                if flathub::category(&id).is_none() {
                    return Task::none();
                }
                self.category = Some((id.clone(), Load::Loading));
                self.load_category(&id, Fresh::Use)
            }
            Message::CategoryLoaded(id, result) => {
                if let Some((selected, load)) = &mut self.category
                    && *selected == id
                {
                    *load = apps_load(result);
                }
                self.want_icons()
            }
            Message::UpdateAll => {
                let mut tasks = Vec::new();
                for entry in self.pending_updates() {
                    if self.active_job(&entry.key()).is_none() {
                        tasks.push(self.request_update(entry));
                    }
                }
                Task::batch(tasks)
            }
            Message::UpdateApp(text) => match AppKey::parse(&text).and_then(|k| self.find_entry(&k)) {
                Some(entry) if self.active_job(&entry.key()).is_none() => self.request_update(entry),
                _ => Task::none(),
            },
            Message::OpenInstalled(text) => match AppKey::parse(&text) {
                Some(key) => self.launch(&key),
                None => Task::none(),
            },
            Message::UninstallApp(text) => {
                self.confirm = AppKey::parse(&text).map(Confirm::Uninstall);
                Task::none()
            }
            Message::Refresh => self.refresh(),
            Message::SetTheme(index) => match ThemeMode::from_index(index) {
                Some(mode) => {
                    self.settings.mode = mode;
                    self.recolor();
                    self.save_settings()
                }
                None => Task::none(),
            },
            Message::NextAppearance => {
                let modes = ThemeMode::ALL;
                let at = modes.iter().position(|m| *m == self.settings.mode).unwrap_or(0);
                self.settings.mode = modes[(at + 1) % modes.len()];
                self.recolor();
                self.save_settings()
            }
            Message::SetAccent(index) => match Accent::from_index(index) {
                Some(accent) => {
                    self.settings.accent = accent;
                    self.recolor();
                    self.save_settings()
                }
                None => Task::none(),
            },
            Message::SetScope(index) => {
                let scope = if index == 1 { Scope::System } else { Scope::User };
                if self.settings.scope == Some(scope) {
                    return Task::none();
                }
                // Choosing the detected scope saves it as the user's own choice.
                self.settings.scope = Some(scope);
                if scope == self.scope {
                    return self.save_settings();
                }
                self.scope = scope;
                self.availability = None;
                self.flatpak_installed = Load::Loading;
                self.flatpak_updates.clear();
                Task::batch([self.save_settings(), self.load_flatpak()])
            }
            Message::ApplyManifest(text) => self.apply_manifest(&text),
            Message::ResetManifest => self.reset_manifest(),
            Message::ClearCache => {
                let cache = self.env.cache.clone();
                Task::perform(async move { cache.clear().await }, Message::CacheCleared)
            }
            Message::CheckUpdates => self.check_updates(Fresh::Reload, true),
            Message::SetCheckUpdates(on) => {
                self.settings.check_updates = on;
                let save = self.save_settings();
                // Switching it on looks right away, unless it already has.
                if on && !self.updater.checking && matches!(self.updater.status, self_update::Status::Unchecked) {
                    Task::batch([save, self.check_updates(Fresh::Use, false)])
                } else {
                    save
                }
            }
            Message::UpdatePress(slot) => self.press_update(slot),
            Message::DismissUpdate => {
                self.updater.dismiss();
                Task::none()
            }
            Message::UpdateChecked(manual, result) => self.update_checked(manual, result),
            Message::InstallDetected(found) => {
                if let Some((method, exe)) = found {
                    self.updater.method = Some(method);
                    self.updater.exe = Some(exe);
                }
                Task::none()
            }
            Message::UpdateEvent(event) => self.update_event(event),
            Message::ConfirmAccepted => self.confirmed(),
            Message::ConfirmDismissed => {
                self.confirm = None;
                Task::none()
            }
            Message::DismissToast => {
                self.toast = None;
                Task::none()
            }
            Message::MenuRefreshed => Task::none(),
            Message::ToastExpired(generation) => {
                if generation == self.toast_gen {
                    self.toast = None;
                }
                Task::none()
            }
            Message::ManifestLoaded(result) => self.manifest_loaded(result),
            Message::PopularLoaded(result) => {
                self.popular = apps_load(result);
                self.want_icons()
            }
            Message::FlatpakProbed(flathub) => self.flatpak_probed(flathub),
            Message::SystemApps(found) => {
                self.system = found;
                self.want_icons()
            }
            Message::InstalledLoaded(scope, result) => {
                if scope != self.scope {
                    return Task::none();
                }
                self.flatpak_installed = match result {
                    Ok(apps) => Load::Ready { value: apps, stale: false },
                    Err(FlatpakError::Missing) => Load::Ready { value: Vec::new(), stale: false },
                    Err(err) => Load::Failed(Failure { kind: FailKind::Other, detail: err.to_string() }),
                };
                self.want_icons()
            }
            Message::UpdatesLoaded(scope, result) => {
                if scope == self.scope {
                    self.flatpak_updates = result.unwrap_or_default();
                }
                Task::none()
            }
            Message::Theme(theme) => {
                self.wallpaper = theme.palette();
                self.shared_mode = theme.mode();
                self.recolor();
                Task::none()
            }
            Message::Image(key, buffer) => {
                if let Some(buffer) = buffer {
                    self.icons.insert(key, slint::Image::from_rgba8(buffer));
                }
                Task::none()
            }
            Message::Shot(key, index, buffer) => {
                if let (Some(detail), Some(buffer)) = (&mut self.detail, buffer)
                    && detail.key == key
                    && index < detail.shots.len()
                {
                    detail.shots[index] = Some(slint::Image::from_rgba8(buffer));
                }
                Task::none()
            }
            Message::FlatpakEvent(id, event) => self.flatpak_event(id, event),
            Message::KoonEvent(id, event) => self.koon_event(id, event),
            Message::KoonRemoved(id, result) => match result {
                Ok(()) => {
                    let removed = self.jobs.iter().find(|j| j.status.id == id).map(|j| j.entry.id.clone());
                    if let Some(app) = removed {
                        self.registry.remove(&app);
                    }
                    let done = self.finish(id, TaskPhase::Done, String::new());
                    Task::batch([done, self.save_registry()])
                }
                Err(why) => self.finish(id, TaskPhase::Failed, why),
            },
            Message::SettingsSaved(result) => match result {
                Ok(()) => Task::none(),
                Err(error) => {
                    let text = self.tf("toast.settings_failed", &[("error", &error)]);
                    self.show_toast(Kind::Err, text)
                }
            },
            Message::RegistrySaved(result) => match result {
                Ok(()) => Task::none(),
                Err(error) => {
                    let text = self.tf("toast.registry_failed", &[("error", &error)]);
                    self.show_toast(Kind::Err, text)
                }
            },
            Message::MenuRepaired => Task::none(),
            Message::CacheSize(size) => {
                self.cache_size = Some(size);
                Task::none()
            }
            Message::CacheCleared(result) => match result {
                Ok(freed) => {
                    let text = self.tf("toast.cache_cleared", &[("size", &format_size(self.shared.lang(), freed))]);
                    Task::batch([self.show_toast(Kind::Ok, text), self.load_cache_size()])
                }
                Err(error) => self.show_toast(Kind::Err, error),
            },
            Message::WebsiteOpened(result) => match result {
                Ok(()) => Task::none(),
                Err(error) => {
                    let text = self.tf("toast.website_failed", &[("error", &error)]);
                    self.show_toast(Kind::Err, text)
                }
            },
        }
    }

    fn navigate(&mut self, index: i32) -> Task<Message> {
        let Some(page) = Page::from_index(index) else { return Task::none() };
        self.page = page;
        self.detail = None;
        self.search = None;
        self.search_text.clear();
        self.search_gen += 1;
        match page {
            Page::Installed => Task::batch([self.load_flatpak(), self.load_system()]),
            Page::Settings => self.load_cache_size(),
            _ => Task::none(),
        }
    }

    fn search_edited(&mut self, text: String) -> Task<Message> {
        self.search_text = text.clone();
        self.search_gen += 1;
        let generation = self.search_gen;
        let query = text.trim().to_owned();
        if query.is_empty() {
            self.search = None;
            return Task::none();
        }
        // Kōon apps answer at once; Flathub after the typing pauses.
        self.detail = None;
        self.search = Some(Search { query, flathub: Load::Loading });
        Task::perform(
            async move {
                tokio::time::sleep(SEARCH_DELAY).await;
                generation
            },
            Message::SearchDue,
        )
    }

    fn search_due(&mut self, generation: u64) -> Task<Message> {
        if generation != self.search_gen {
            return Task::none();
        }
        let Some(search) = &self.search else { return Task::none() };
        let (cache, query) = (self.env.cache.clone(), search.query.clone());
        Task::perform(async move { flathub::search(&cache, &query, Fresh::Use).await }, move |result| {
            Message::SearchLoaded(generation, result)
        })
    }

    /// What the search page lists: the manifest's matches, then Flathub's.
    pub(crate) fn search_results(&self) -> Vec<AppEntry> {
        let Some(search) = &self.search else { return Vec::new() };
        unified_search(&search.query, self.koon.items(), search.flathub.items().to_vec())
    }

    fn detail_loaded(&mut self, key: &AppKey, result: Result<AppEntry, flathub::FlathubError>) -> Task<Message> {
        let Some(detail) = &mut self.detail else { return Task::none() };
        if detail.key != *key {
            return Task::none();
        }
        detail.loading = false;
        if let Ok(entry) = result {
            detail.entry = entry;
        }
        Task::batch([self.want_shots(), self.want_icons()])
    }

    fn manifest_loaded(&mut self, result: Result<Loaded, ManifestError>) -> Task<Message> {
        let mut tasks = Vec::new();
        match result {
            Ok(Loaded { manifest, stale }) => {
                if manifest.skipped > 0 {
                    let text = self.tf("toast.manifest_skipped", &[("n", &manifest.skipped.to_string())]);
                    tasks.push(self.show_toast(Kind::Warn, text));
                }
                self.koon = Load::Ready { value: manifest.apps, stale };
                if let Some(name) = self.pending_open.take() {
                    let found = self.koon.items().iter().find(|e| e.id.eq_ignore_ascii_case(&name)).cloned();
                    if let Some(entry) = found {
                        tasks.push(self.open_detail(entry));
                    }
                }
            }
            Err(err) => self.koon = Load::Failed(failure_of_manifest(&err)),
        }
        tasks.push(self.want_icons());
        Task::batch(tasks)
    }

    /// Saves the optional manifest address and loads the Kōon apps again. An
    /// empty address is the same as the default: the built-in list.
    fn apply_manifest(&mut self, text: &str) -> Task<Message> {
        let text = text.trim();
        if text.is_empty() {
            return self.reset_manifest();
        }
        if koon_manifest::locate(text).is_err() {
            let text = self.t("toast.manifest_invalid");
            return self.show_toast(Kind::Warn, text);
        }
        self.settings.manifest_url = text.to_owned();
        self.koon = Load::Loading;
        let applied = self.t("toast.manifest_applied");
        Task::batch([self.save_settings(), self.load_manifest(Fresh::Reload), self.show_toast(Kind::Ok, applied)])
    }

    /// Forgets the custom address; the Kōon apps come from the built-in list again.
    fn reset_manifest(&mut self) -> Task<Message> {
        self.settings.manifest_url.clear();
        self.koon = Load::Loading;
        let text = self.t("toast.manifest_reset");
        Task::batch([self.save_settings(), self.load_manifest(Fresh::Reload), self.show_toast(Kind::Ok, text)])
    }

    fn refresh(&mut self) -> Task<Message> {
        let mut tasks = vec![
            self.load_manifest(Fresh::Reload),
            self.load_popular(Fresh::Reload),
            self.load_flatpak(),
            self.load_system(),
            // Quiet: a saved answer under a minute old is reused.
            self.check_updates(Fresh::Reload, false),
        ];
        if !matches!(self.koon, Load::Ready { .. }) {
            self.koon = Load::Loading;
        }
        if !matches!(self.popular, Load::Ready { .. }) {
            self.popular = Load::Loading;
        }
        if let Some((id, load)) = &mut self.category {
            let id = id.clone();
            if !matches!(load, Load::Ready { .. }) {
                *load = Load::Loading;
            }
            tasks.push(self.load_category(&id, Fresh::Reload));
        }
        if let Some(search) = &mut self.search {
            let (cache, query, generation) = (self.env.cache.clone(), search.query.clone(), self.search_gen);
            tasks.push(Task::perform(
                async move { flathub::search(&cache, &query, Fresh::Reload).await },
                move |result| Message::SearchLoaded(generation, result),
            ));
        }
        Task::batch(tasks)
    }

    // --- updates of the store itself ---

    /// Asks GitHub for the latest release. `manual`: the user asked, so the
    /// answer is told; otherwise only a found update shows.
    fn check_updates(&mut self, fresh: Fresh, manual: bool) -> Task<Message> {
        if self.updater.checking {
            return Task::none();
        }
        self.updater.checking = true;
        let cache = self.env.cache.clone();
        Task::perform(async move { self_update::check(&cache, fresh).await }, move |result| {
            Message::UpdateChecked(manual, result)
        })
    }

    fn update_checked(&mut self, manual: bool, result: Result<Checked, CheckError>) -> Task<Message> {
        self.updater.checking = false;
        let report = self.updater.checked(&self_update::current(), result);
        if !manual {
            return Task::none();
        }
        match report {
            Report::UpToDate => {
                let text = self.tf("update.toast.up_to_date", &[("version", &self_update::current().to_string())]);
                self.show_toast(Kind::Ok, text)
            }
            Report::Failed(error) => {
                let text = self.t("update.toast.cannot_check");
                let text = format!("{text} {}", self.check_error_text(&error));
                self.show_toast(Kind::Info, text)
            }
            // The notice says it.
            Report::Available(_) => Task::none(),
        }
    }

    pub(crate) fn check_error_text(&self, error: &CheckError) -> String {
        match error {
            CheckError::Offline => self.t("update.err.offline"),
            CheckError::RateLimited => self.t("update.err.rate_limited"),
            CheckError::Other(why) => self.tf("update.err.check", &[("detail", why)]),
        }
    }

    fn press_update(&mut self, slot: UpdateSlot) -> Task<Message> {
        let (main, second) = self.updater.buttons();
        let button = match slot {
            UpdateSlot::Main => main,
            UpdateSlot::Second => second,
            UpdateSlot::Settings => self.updater.settings_button(),
        };
        match button {
            Some(Button::Update | Button::Retry) => self.start_update(),
            Some(Button::Restart) => self.restart(),
            Some(Button::ViewRelease) => self.open_release(),
            Some(Button::CheckNow) => self.check_updates(Fresh::Reload, true),
            None => Task::none(),
        }
    }

    fn start_update(&mut self) -> Task<Message> {
        let data_home = self.env.dirs.data.parent().map_or_else(koon_sys::data_dir, std::path::Path::to_path_buf);
        let Some(plan) = self.updater.plan(self.env.update_dir.clone(), data_home) else { return Task::none() };
        self.updater.apply = self_update::Apply::Working { step: self_update::Step::Downloading, done: 0, total: None };
        Task::run(self_update::apply(plan), Message::UpdateEvent)
    }

    fn update_event(&mut self, event: self_update::Event) -> Task<Message> {
        use self_update::{Apply, Event};
        match event {
            Event::Step(step) => {
                if let Apply::Working { done, total, .. } = self.updater.apply {
                    self.updater.apply = Apply::Working { step, done, total };
                }
            }
            Event::Progress { done, total } => {
                if let Apply::Working { step, .. } = self.updater.apply {
                    self.updater.apply = Apply::Working { step, done, total };
                }
            }
            Event::Finished(exe) => self.updater.apply = Apply::Done(exe),
            Event::Failed(failure) => {
                tracing::warn!("the update failed: {failure:?}");
                self.updater.apply = Apply::Failed(failure);
            }
        }
        Task::none()
    }

    /// Starts the program again, which is the new version, and closes this one.
    fn restart(&mut self) -> Task<Message> {
        let self_update::Apply::Done(exe) = &self.updater.apply else { return Task::none() };
        match koon_sys::spawn_detached(&exe.to_string_lossy(), &[]) {
            Ok(_) => Task::exit(),
            Err(why) => {
                let text = self.tf("update.toast.restart_failed", &[("error", &why.to_string())]);
                self.show_toast(Kind::Err, text)
            }
        }
    }

    /// Opens the page of the release (or the list of releases) in the browser.
    fn open_release(&self) -> Task<Message> {
        open_in_browser(self.updater.release_page())
    }

    fn cancel(&mut self, id: u64) -> Task<Message> {
        let Some(job) = self.jobs.iter_mut().find(|j| j.status.id == id && j.status.is_active()) else {
            return Task::none();
        };
        if let Some(handle) = job.abort.take() {
            // Ending the stream drops the process it was running.
            handle.abort();
        }
        job.status.phase = TaskPhase::Cancelled;
        job.status.detail.clear();
        let name = job.status.name.clone();
        let text = self.tf("toast.cancelled", &[("name", &name)]);
        Task::batch([self.pump(), self.show_toast(Kind::Info, text)])
    }

    fn confirmed(&mut self) -> Task<Message> {
        match self.confirm.take() {
            Some(Confirm::Uninstall(key)) => self.remove(&key),
            Some(Confirm::Package(key)) => {
                let Some(entry) = self.find_entry(&key) else { return Task::none() };
                match entry.pick_asset(self.env.arch).cloned() {
                    Some(asset) if self.active_job(&key).is_none() && self.system_copy(&entry).is_none() => {
                        self.enqueue(&entry, TaskKind::Install, Backend::Koon(Some(asset)))
                    }
                    _ => Task::none(),
                }
            }
            None => Task::none(),
        }
    }

    fn open_website(&mut self) -> Task<Message> {
        let Some(url) = self.detail.as_ref().and_then(|d| d.entry.homepage.clone()) else { return Task::none() };
        open_in_browser(url)
    }

    /// Applies the theme mode and the accent.
    fn recolor(&mut self) {
        self.shared.mode = self.settings.mode.mode(self.shared_mode);
        self.shared.palette = self.settings.accent.palette(&self.wallpaper);
    }

    fn flatpak_event(&mut self, id: u64, event: flatpak::Event) -> Task<Message> {
        match event {
            flatpak::Event::Progress(progress) => {
                if let Some(job) = self.job_mut(id) {
                    job.status.progress = progress.fraction().or(job.status.progress);
                    let text = progress.describe();
                    if !text.is_empty() {
                        job.status.detail = text;
                    }
                }
                Task::none()
            }
            flatpak::Event::Line { text, .. } => {
                if let Some(job) = self.job_mut(id) {
                    job.output.push(text);
                    if job.output.len() > KEEP_OUTPUT {
                        job.output.remove(0);
                    }
                }
                Task::none()
            }
            flatpak::Event::Done(code) => {
                let output = self.jobs.iter().find(|j| j.status.id == id).map(|j| j.output.clone()).unwrap_or_default();
                if code == 0 {
                    self.finish(id, TaskPhase::Done, String::new())
                } else {
                    let why = flatpak::error_summary(output.iter().map(String::as_str));
                    let why = if why.is_empty() { format!("flatpak exited with code {code}") } else { why };
                    self.finish(id, TaskPhase::Failed, why)
                }
            }
            flatpak::Event::SpawnFailed(why) => self.finish(id, TaskPhase::Failed, why),
        }
    }

    fn koon_event(&mut self, id: u64, event: install::Event) -> Task<Message> {
        let lang = self.shared.lang();
        match event {
            install::Event::Step(step) => {
                let key = match step {
                    install::Step::Downloading => "task.downloading",
                    install::Step::Verifying => "task.verifying",
                    install::Step::Unpacking => "task.unpacking",
                };
                let text = self.t(key);
                if let Some(job) = self.job_mut(id) {
                    job.status.detail = text;
                    if step != install::Step::Downloading {
                        job.status.progress = None;
                    }
                }
                Task::none()
            }
            install::Event::Progress { done, total } => {
                let text = match total {
                    Some(total) if total > 0 => tf(
                        lang,
                        "task.downloading_of",
                        &[("done", &format_size(lang, done)), ("total", &format_size(lang, total))],
                    ),
                    _ => tf(lang, "task.downloading_size", &[("done", &format_size(lang, done))]),
                };
                if let Some(job) = self.job_mut(id) {
                    job.status.progress = total.filter(|t| *t > 0).map(|t| (done as f32 / t as f32).clamp(0.0, 1.0));
                    job.status.detail = text;
                }
                Task::none()
            }
            install::Event::Finished(install::Outcome::Installed(app)) => {
                self.registry.upsert(app);
                Task::batch([self.finish(id, TaskPhase::Done, String::new()), self.save_registry()])
            }
            install::Event::Finished(install::Outcome::Downloaded(path)) => {
                let path = path.display().to_string();
                let done = self.finish(id, TaskPhase::Done, String::new());
                let text = self.tf("toast.package_saved", &[("path", &path)]);
                Task::batch([done, self.show_toast(Kind::Ok, text)])
            }
            install::Event::Failed(why) => self.finish(id, TaskPhase::Failed, why),
        }
    }
}

/// `12.3 MB`, with the decimal separator of `lang`.
pub fn format_size(lang: Lang, bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1000.0 && unit < UNITS.len() - 1 {
        value /= 1000.0;
        unit += 1;
    }
    if unit == 0 { format!("{bytes} B") } else { format!("{} {}", lang.decimal(&format!("{value:.1}")), UNITS[unit]) }
}

impl koon_m3::App for App {
    type Message = Message;
    type Window = crate::StoreWindow;

    fn update(&mut self, message: Message) -> Task<Message> {
        self.update_message(message)
    }

    fn sync(&self, window: &crate::StoreWindow) {
        self.sync_window(window);
    }
}

impl InstalledKoon {
    /// Whether the app can be started.
    pub fn can_launch(&self) -> bool {
        self.exec.as_deref().is_some_and(std::path::Path::is_file)
    }
}
