//! koon-settings: the Kōon settings app.
//!
//! A regular xdg window (app id `koon-settings`) with a sidebar of twelve
//! pages (`--page <id>`):
//!
//! * `network`: Wi-Fi, adapter addresses (NetworkManager) and Bluetooth
//!   (BlueZ), over the D-Bus services `nmcli` and `bluetoothctl` talk to.
//! * `display`: per-monitor mode and scale (`wlr-randr`, saved in
//!   `settings.ini`)
//!   and the night light (`wlsunset`).
//! * `sound`: output and input device, volume, mute (`wpctl`) and the
//!   PipeWire buffer size.
//! * `power`: power profile (TuneD or power-profiles-daemon), brightness and
//!   the screen-off timeout (Hyprland's `[idle]`).
//! * `datetime`: time zone, network time, setting the clock and the hardware
//!   clock's time (systemd-timedated).
//! * `input`: keyboard layout, mouse and touchpad (Hyprland's `[input]`).
//! * `appearance`: performance mode, wallpaper, light / dark apps, accent,
//!   blur, glass opacity, animations and the language.
//! * `panel`: clock, top-bar modules, Do Not Disturb (live, over
//!   `org.koon.Notify`), popup duration and corner.
//! * `dock`: icon size, wave magnification, intelli-hide and pinned apps.
//! * `startup`: apps started by the session's `autostart` script.
//! * `shortcuts`: the bindings of `settings.ini`.
//! * `about`: versions, hardware, Secure Boot key enrolment, project links.
//!
//! Shell settings are written to `~/.config/koon/shell.toml` with
//! [`config::save_patch`] (comments survive), then
//! `org.koon.Shell.ReloadConfig` is broadcast so the running panel, dock
//! and notification centre apply them without a new login. Dock pins go to
//! the dock's own pins file. Every system call is async; nothing blocks
//! `update()`. A page loads its data when it is opened ([`App::enter`]), so
//! the window starts fast on slow machines.
//!
//! The pages describe themselves in Rust ([`pages`], [`form`]); `ui/` draws
//! the window and the kinds of rows they are made of.
//!
//! Single instance: a second `koon-settings` asks the open window (IPC
//! socket `settings`) to come to the front (on the page it was given) and
//! exits.

mod datetime;
mod form;
mod pages;
mod strings;
mod system;

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::PathBuf;
use std::process::ExitCode;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use koon_core::config::{self, Accent, Config, ConfigEdit, Motion, NotifyPosition};
use koon_core::dbus::bluetooth::{self, BluetoothState};
use koon_core::dbus::network::{self, AccessPoint, Link, NetworkStatus};
use koon_core::dbus::notify_center::{self, CenterState};
use koon_core::desktop::{self, DesktopEntry};
use koon_core::display::{self, Output};
use koon_core::icons::{self, symbolic};
use koon_core::keybinds::{self, Keybind};
use koon_core::look::{self, Look as ShellLook};
use koon_core::night_light::{self, NightLight};
use koon_core::pictures::{self, Pixels, Scalable};
use koon_core::setup::{self, Input, Libinput};
use koon_core::sysinfo::{self, SystemInfo};
use koon_core::{autostart, dock_pins, ipc, launch, perf};
use koon_m3::task::WindowCommand;
use koon_m3::{Dispatch, Job, Task, sync_model, ticks};
use koon_theme::{Seed, ThemeFile};
use slint::{Color, ComponentHandle, Image, PlatformError, VecModel};

use datetime::{Clock, ClockMessage};
use system::{Level, Power, Sound, SystemMessage};

slint::include_modules!();
koon_core::ui_bindings!();

const IPC_NAME: &str = "settings";
const APP_ID: &str = "koon-settings";
const SECURE_BOOT_COMMAND: &str = "ujust enroll-secure-boot-key";
const GITHUB_URL: &str = "https://github.com/egehansimarikk/koon-shell";
const KOFI_URL: &str = "https://ko-fi.com/egehansimarikk";
const KREOSUS_URL: &str = "https://kreosus.com/egehansimarikk";
/// Bluetooth discovery runs this long per "Search for devices".
const SCAN_WINDOW: Duration = Duration::from_secs(30);
/// Refresh of the Network, Sound, Power and Date & time pages while they are shown.
const REFRESH: Duration = Duration::from_secs(3);
/// Wi-Fi scan results arrive a few seconds after the request.
const WIFI_SCAN: Duration = Duration::from_secs(4);
/// Pinned apps' icons are read in this size, enough for a scale of 2.
const PIN_ICON: u32 = 56;
/// Size of a wallpaper preview and its corners, as in `ui/rows.slint`.
const THUMBNAIL: (f32, f32, f32) = (143.0, 80.0, 10.0);
/// Popup duration slider range (seconds).
const TOAST_SECS: (f32, f32) = (3.0, 10.0);
/// Dock icon size slider range (px).
const ICON_SIZES: (f32, f32) = (36.0, 64.0);

fn main() -> ExitCode {
    // The wallpaper previews decode full-size images.
    perf::release_big_buffers();
    koon_core::init_logging();

    let args: Vec<String> = std::env::args().skip(1).collect();
    let page = args
        .iter()
        .position(|a| a == "--page")
        .and_then(|i| args.get(i + 1))
        .and_then(|id| Page::from_id(id));

    // Single instance: raise the open window (on the asked page) instead.
    let request = match page {
        Some(page) => format!("page:{}", page.id()),
        None => "focus".into(),
    };
    if ipc::send(IPC_NAME, &request).is_ok() {
        log::info!("koon-settings is already open");
        return ExitCode::SUCCESS;
    }

    strings::init();
    koon_core::ui::init_fonts();
    let mut app = App::new(page.unwrap_or(Page::Quick), Config::load());
    app.shell_language();
    let boot = app.boot();
    let result = koon_m3::run(APP_ID, app, boot, new_window);
    ipc::cleanup(IPC_NAME);
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            log::error!("{err}");
            ExitCode::FAILURE
        }
    }
}

fn new_window(app: &App, dispatch: Dispatch<Message>) -> Result<SettingsWindow, PlatformError> {
    let window = SettingsWindow::new()?;
    window.set_logo(icons::glyph(symbolic::LOGO));
    window.set_pages(app.tabs.clone().into());
    let controls = window.global::<Controls>();
    controls.set_lock(icons::glyph(symbolic::LOCK));
    controls.set_check(icons::glyph(symbolic::CHECK));
    app.shown.attach(&window, &dispatch);
    window.on_open(move |index| {
        let page = usize::try_from(index).ok().and_then(|i| Page::ALL.get(i));
        if let Some(page) = page {
            dispatch.send(Message::Page(*page));
        }
    });
    Ok(window)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Quick,
    General,
    Bar,
    Background,
    Interface,
    Services,
    Advanced,
    Network,
    Display,
    Sound,
    Power,
    DateTime,
    Input,
    Appearance,
    Panel,
    Dock,
    Startup,
    Shortcuts,
    About,
}

impl Page {
    pub const ALL: [Page; 19] = [
        Page::Quick,
        Page::General,
        Page::Bar,
        Page::Background,
        Page::Interface,
        Page::Services,
        Page::Advanced,
        Page::About,
        Page::Network,
        Page::Display,
        Page::Sound,
        Page::Power,
        Page::DateTime,
        Page::Input,
        Page::Appearance,
        Page::Panel,
        Page::Dock,
        Page::Startup,
        Page::Shortcuts,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Page::Quick => strings::PAGE_QUICK,
            Page::General => strings::PAGE_GENERAL,
            Page::Bar => strings::PAGE_BAR,
            Page::Background => strings::PAGE_BACKGROUND,
            Page::Interface => strings::PAGE_INTERFACE,
            Page::Services => strings::PAGE_SERVICES,
            Page::Advanced => strings::PAGE_ADVANCED,
            Page::Network => strings::PAGE_NETWORK,
            Page::Display => strings::PAGE_DISPLAY,
            Page::Sound => strings::PAGE_SOUND,
            Page::Power => strings::PAGE_POWER,
            Page::DateTime => strings::PAGE_DATETIME,
            Page::Input => strings::PAGE_INPUT,
            Page::Appearance => strings::PAGE_APPEARANCE,
            Page::Panel => strings::PAGE_PANEL,
            Page::Dock => strings::PAGE_DOCK,
            Page::Startup => strings::PAGE_STARTUP,
            Page::Shortcuts => strings::PAGE_SHORTCUTS,
            Page::About => strings::PAGE_ABOUT,
        }
        .get()
    }

    /// Command-line / IPC id.
    pub fn id(self) -> &'static str {
        match self {
            Page::Quick => "quick",
            Page::General => "general",
            Page::Bar => "bar",
            Page::Background => "background",
            Page::Interface => "interface",
            Page::Services => "services",
            Page::Advanced => "advanced",
            Page::Network => "network",
            Page::Display => "display",
            Page::Sound => "sound",
            Page::Power => "power",
            Page::DateTime => "datetime",
            Page::Input => "input",
            Page::Appearance => "appearance",
            Page::Panel => "panel",
            Page::Dock => "dock",
            Page::Startup => "startup",
            Page::Shortcuts => "shortcuts",
            Page::About => "about",
        }
    }

    pub fn from_id(id: &str) -> Option<Page> {
        Page::ALL.into_iter().find(|p| p.id() == id.trim())
    }

    pub fn icon(self) -> &'static [u8] {
        match self {
            Page::Quick => symbolic::APPS,
            Page::General => symbolic::CLOCK,
            Page::Bar => symbolic::BELL,
            Page::Background => symbolic::DISPLAY,
            Page::Interface => symbolic::PALETTE,
            Page::Services => symbolic::WIFI,
            Page::Advanced => symbolic::KEYBOARD,
            Page::Network => symbolic::WIFI,
            Page::Display => symbolic::DISPLAY,
            Page::Sound => symbolic::VOLUME,
            Page::Power => symbolic::POWER,
            Page::DateTime => symbolic::CLOCK,
            Page::Input => symbolic::MOUSE,
            Page::Appearance => symbolic::PALETTE,
            Page::Panel => symbolic::BELL,
            Page::Dock => symbolic::APPS,
            Page::Startup => symbolic::PLAY,
            Page::Shortcuts => symbolic::KEYBOARD,
            Page::About => symbolic::INFO,
        }
    }
}

/// Top-bar module switches (`[panel].show_*`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Module {
    Workspaces,
    Tray,
    Battery,
    Network,
    Volume,
}

impl Module {
    pub const ALL: [Module; 5] = [
        Module::Workspaces,
        Module::Tray,
        Module::Battery,
        Module::Network,
        Module::Volume,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Module::Workspaces => strings::MODULE_WORKSPACES,
            Module::Tray => strings::MODULE_TRAY,
            Module::Battery => strings::MODULE_BATTERY,
            Module::Network => strings::MODULE_NETWORK,
            Module::Volume => strings::MODULE_VOLUME,
        }
        .get()
    }

    fn key(self) -> &'static str {
        match self {
            Module::Workspaces => "show_workspaces",
            Module::Tray => "show_tray",
            Module::Battery => "show_battery_percent",
            Module::Network => "show_network",
            Module::Volume => "show_volume",
        }
    }

    pub fn get(self, panel: &config::PanelConfig) -> bool {
        match self {
            Module::Workspaces => panel.show_workspaces,
            Module::Tray => panel.show_tray,
            Module::Battery => panel.show_battery_percent,
            Module::Network => panel.show_network,
            Module::Volume => panel.show_volume,
        }
    }

    fn set(self, panel: &mut config::PanelConfig, on: bool) {
        match self {
            Module::Workspaces => panel.show_workspaces = on,
            Module::Tray => panel.show_tray = on,
            Module::Battery => panel.show_battery_percent = on,
            Module::Network => panel.show_network = on,
            Module::Volume => panel.show_volume = on,
        }
    }
}

/// Keyboard layouts offered (`XKB_DEFAULT_LAYOUT`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layout {
    Turkish,
    Us,
}

impl Layout {
    fn xkb(self) -> &'static str {
        match self {
            Layout::Turkish => "tr",
            Layout::Us => "us",
        }
    }

    fn from_xkb(value: &str) -> Option<Self> {
        match value.split(',').next()?.trim() {
            "tr" => Some(Layout::Turkish),
            "us" => Some(Layout::Us),
            _ => None,
        }
    }
}

/// `strftime` clock format for the two switches.
pub fn clock_format(h24: bool, seconds: bool) -> &'static str {
    match (h24, seconds) {
        (true, false) => "%H:%M",
        (true, true) => "%H:%M:%S",
        (false, false) => "%I:%M %p",
        (false, true) => "%I:%M:%S %p",
    }
}

/// Whether a clock format is 24-hour / shows seconds.
pub fn clock_flags(format: &str) -> (bool, bool) {
    let h12 = format.contains("%I") || format.contains("%l") || format.contains("%r");
    let seconds = format.contains("%S") || format.contains("%T") || format.contains("%r");
    (!h12, seconds)
}

/// A wallpaper candidate and its (lazily decoded) thumbnail.
pub struct Wallpaper {
    pub path: PathBuf,
    pub thumb: Option<Image>,
}

/// The chosen mode and scale of one monitor before "Apply".
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OutputChoice {
    pub resolution: (u32, u32),
    pub hz: u32,
    pub scale: f64,
}

/// Wi-Fi and Bluetooth state, fetched together.
#[derive(Debug, Clone, Default)]
pub struct NetSnapshot {
    pub wifi_enabled: Option<bool>,
    pub has_wifi: bool,
    pub status: Option<NetworkStatus>,
    pub bluetooth: BluetoothState,
    /// Wired and Wi-Fi adapters with their addresses.
    pub links: Vec<Link>,
}

async fn fetch_net() -> NetSnapshot {
    let (wifi_enabled, has_wifi, status, bluetooth, links) = futures::join!(
        network::wifi_enabled(),
        network::has_wifi_device(),
        network::status(),
        bluetooth::state(),
        network::links(),
    );
    NetSnapshot {
        wifi_enabled,
        has_wifi,
        status: Some(status),
        bluetooth,
        links,
    }
}

/// What to do with a Bluetooth device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BtAction {
    Connect,
    Disconnect,
    Pair,
    Forget,
}

#[derive(Debug, Clone)]
pub enum Message {
    Filter(String),
    Deferred(bool),
    Draft(&'static str, String),
    SaveOption(&'static str, String),
    OptionSaved(Result<Box<Config>, String>),
    Effects(HashMap<String, String>),
    /// The colours changed ([`look::stream`]), and what they come from.
    Look(Box<(ShellLook, ThemeFile)>),
    /// Light mode turned on or off ([`koon_core::perf`]).
    Light(bool),
    /// Sound, Power and Startup pages, night light.
    System(SystemMessage),
    /// Date & time page.
    Clock(ClockMessage),
    Page(Page),
    Ipc(String),
    Exit,
    /// `shell.toml` written and the reload broadcast sent.
    Saved(Result<(), String>),
    /// A system call finished; failures are shown in the status line.
    Done(Result<(), String>),
    /// [`Message::Done`] for one that changes the Network page.
    NetDone(Result<(), String>),

    // Appearance
    EnvLoaded(HashMap<String, String>),
    WallpapersListed(Vec<PathBuf>),
    Thumbnail(PathBuf, Option<Pixels>),
    PickWallpaper(PathBuf),
    WallpaperSet(PathBuf, Result<(), String>),
    WallpaperPath(String),
    WallpaperPathSubmit,
    ChooseFile,
    FileChosen(Option<PathBuf>),
    Accent(Accent),
    AccentInput(String),
    AccentSubmit,
    Blur(bool),
    Glass(f32),
    GlassRelease,
    Motion(Motion),
    PerformanceMode(bool),
    DarkLoaded(Option<bool>),
    Dark(bool),
    Language(bool),

    // Panel & notifications
    Clock24(bool),
    ClockSeconds(bool),
    ShowDate(bool),
    Module(Module, bool),
    Center(Option<CenterState>),
    Dnd(bool),
    ToastSecs(f32),
    ToastRelease,
    Position(NotifyPosition),

    // Dock
    IconSize(f32),
    IconSizeRelease,
    Magnification(bool),
    IntelliHide(bool),
    EntriesLoaded(Arc<Vec<DesktopEntry>>),
    PinMove(usize, bool),
    PinRemove(usize),
    PinsSaved(Result<(), String>),
    PinIcon(String, Option<Pixels>),

    // Display, mouse & keyboard
    Outputs(Result<Vec<Output>, String>),
    OutputResolution(String, (u32, u32)),
    OutputRefresh(String, u32),
    OutputScale(String, f64),
    OutputApply(String),
    OutputApplied(Result<(), String>),
    Layout(Layout),
    LayoutSaved(Result<PathBuf, String>),
    InputLoaded(Input),
    /// Change the shown pointer settings without saving (slider drag).
    PointerPreview(Libinput),
    Pointer(Libinput),
    PointerSave,

    // Shortcuts
    KeybindsLoaded(Vec<Keybind>),
    KeyEdit(usize),
    KeyInput(String),
    KeyCancel,
    KeySave,
    KeySaved(Result<(), String>),

    // Network & Bluetooth
    NetRefresh,
    Net(Box<NetSnapshot>),
    WifiToggle(bool),
    WifiScan,
    AccessPoints(Vec<AccessPoint>),
    ApPick(String),
    Password(String),
    WifiConnect,
    WifiForget(String),
    WifiForgotten(Result<(), String>),
    WifiResult(Result<(), String>),
    BtPower(bool),
    BtScan,
    BtScanStop(u64),
    BtDevice(String, BtAction),
    BtPaired(String, Result<(), String>),
    BtResult(String, Result<(), String>),

    // About
    SysInfo(Box<SystemInfo>),
    EnrollKey,
    OpenUrl(&'static str),
}

/// Last save / action result shown under the sidebar.
#[derive(Debug, Clone)]
pub enum Status {
    Stored,
    Idle,
    Saved,
    Failed(String),
}

pub struct App {
    pub page: Page,
    /// Refreshes the page while it is open.
    refresh: Option<Job>,
    look: ShellLook,
    theme: ThemeFile,
    /// The accents already made into a dark and a light colour.
    swatches: RefCell<Vec<(Accent, Color, Color)>>,
    /// The window's scale factor when it was last brought up to date.
    scale: Cell<f32>,
    shown: form::Shown,
    tabs: Rc<VecModel<Tab>>,
    pub config: Config,
    pub drafts: HashMap<&'static str, String>,
    pub filter: String,
    pub deferred: bool,
    pub effects: HashMap<String, String>,
    pending: std::collections::VecDeque<(&'static str, String)>,
    pub status: Status,
    pub terminal: String,

    /// Light mode is on, whatever the reason.
    pub light: bool,

    pub wallpapers: Vec<Wallpaper>,
    pub wallpapers_loaded: bool,
    /// A thumbnail is being decoded.
    pub decoding: bool,
    pub wallpaper: Option<PathBuf>,
    pub wallpaper_input: String,
    /// `zenity` or `kdialog`, whichever is installed.
    pub file_chooser: Option<&'static str>,

    /// The custom accent field (`#rrggbb`).
    pub accent_input: String,

    /// Apps prefer their dark style; `None` without `gsettings`.
    pub dark: Option<bool>,

    pub center: Option<CenterState>,

    pub entries: Arc<Vec<DesktopEntry>>,
    /// `None` for an app without an icon, and while it is being read.
    pub pin_icons: HashMap<String, Option<Scalable>>,
    pub pins: Vec<String>,

    pub outputs: Option<Result<Vec<Output>, String>>,
    pub output_choice: HashMap<String, OutputChoice>,
    pub applying_output: Option<String>,
    pub night: NightLight,
    pub has_wlsunset: bool,
    /// `None` for a layout that is not offered here.
    pub layout: Option<Layout>,
    pub libinput: Libinput,

    pub keybinds: Vec<Keybind>,
    /// Shortcut being rebound: index into `keybinds` and the typed key.
    pub key_edit: Option<(usize, String)>,

    pub net: NetSnapshot,
    pub access_points: Vec<AccessPoint>,
    pub selected_ap: Option<String>,
    pub password: String,
    pub wifi_busy: bool,
    pub wifi_error: Option<String>,
    /// Device paths with an operation running.
    pub bt_busy: Vec<String>,
    /// Bumped per scan so a stale "stop" timer is ignored.
    pub bt_scan: u64,
    pub bt_scanning: bool,

    pub sound: Sound,
    pub sound_loaded: bool,
    pub power: Power,
    pub power_loaded: bool,
    /// Levels being applied right now.
    pub levels_busy: Vec<Level>,
    pub clock: Clock,
    /// Bumped with every sound, power or clock change, to drop older snapshots.
    pub revision: u64,

    pub startup: Vec<autostart::App>,
    pub startup_query: String,

    pub sys: Option<SystemInfo>,
    pub has_ujust: bool,
}

impl App {
    fn new(page: Page, config: Config) -> Self {
        let theme = ThemeFile::load();
        let pins = dock_pins::load().unwrap_or_else(|| config.dock.pinned.clone());
        let accent_input = match config.appearance.accent {
            accent @ Accent::Custom(_) => accent.to_string(),
            _ => String::new(),
        };
        App {
            drafts: Default::default(),
            filter: String::new(),
            deferred: false,
            effects: Default::default(),
            pending: Default::default(),
            page,
            refresh: None,
            look: ShellLook::new(&config, &theme, false),
            theme,
            swatches: RefCell::default(),
            scale: Cell::new(1.0),
            shown: form::Shown::default(),
            tabs: Rc::default(),
            terminal: config.terminal.clone(),
            config,
            status: Status::Idle,
            light: false,
            wallpapers: Vec::new(),
            wallpapers_loaded: false,
            decoding: false,
            wallpaper: std::env::var_os(setup::WALLPAPER).map(PathBuf::from),
            wallpaper_input: String::new(),
            file_chooser: ["zenity", "kdialog"]
                .into_iter()
                .find(|c| launch::find_in_path(c).is_some()),
            accent_input,
            dark: None,
            center: None,
            entries: Arc::default(),
            pin_icons: HashMap::new(),
            pins,
            outputs: None,
            output_choice: HashMap::new(),
            applying_output: None,
            night: NightLight::default(),
            has_wlsunset: night_light::installed(),
            layout: None,
            libinput: Libinput::default(),
            keybinds: Vec::new(),
            key_edit: None,
            net: NetSnapshot::default(),
            access_points: Vec::new(),
            selected_ap: None,
            password: String::new(),
            wifi_busy: false,
            wifi_error: None,
            bt_busy: Vec::new(),
            bt_scan: 0,
            bt_scanning: false,
            sound: Sound::default(),
            sound_loaded: false,
            power: Power::default(),
            power_loaded: false,
            levels_busy: Vec::new(),
            clock: Clock::default(),
            revision: 0,
            startup: Vec::new(),
            startup_query: String::new(),
            sys: None,
            has_ujust: launch::find_in_path("ujust").is_some(),
        }
    }

    /// What runs from start to end, and the data of the first page.
    fn boot(&mut self) -> Task<Message> {
        let look = |look| Message::Look(Box::new((look, ThemeFile::load())));
        Task::batch([
            Task::run(ipc::listen(&IPC_NAME), Message::Ipc),
            Task::run(notify_center::stream(), Message::Center),
            Task::run(look::stream(), look),
            Task::run(perf::stream(), Message::Light),
            self.enter(self.page),
        ])
    }

    /// Load what `page` shows. Data that can't change behind our back is
    /// loaded only once.
    fn enter(&mut self, page: Page) -> Task<Message> {
        let system = |m| Task::done(Message::System(m));
        let refresh = match page {
            Page::Network => Some(Message::NetRefresh),
            Page::Sound => Some(Message::System(SystemMessage::SoundRefresh)),
            Page::Power => Some(Message::System(SystemMessage::PowerRefresh)),
            Page::DateTime => Some(Message::Clock(ClockMessage::Refresh)),
            _ => None,
        };
        let refresh = refresh.map(|m| Task::job(ticks(REFRESH), move |()| m.clone()));
        let (refresh, job) = refresh.map_or((Task::none(), None), |(task, job)| (task, Some(job)));
        self.refresh = job;
        let load = match page {
            Page::Network => Task::batch([
                Task::done(Message::NetRefresh),
                Task::done(Message::WifiScan),
            ]),
            Page::Display => Task::batch([
                Task::perform(display::outputs(), Message::Outputs),
                Task::perform(night_light::read(), |n| {
                    Message::System(SystemMessage::NightLoaded(n))
                }),
            ]),
            Page::Sound => system(SystemMessage::SoundRefresh),
            Page::Power => system(SystemMessage::PowerRefresh),
            Page::DateTime => self.enter_clock(),
            Page::Input => Task::perform(setup::read_input(), Message::InputLoaded),
            Page::Appearance | Page::Quick | Page::Background => {
                let wallpapers = if self.wallpapers_loaded {
                    self.next_thumbnail()
                } else {
                    Task::batch([
                        Task::perform(setup::read_environment(), Message::EnvLoaded),
                        Task::perform(setup::list_wallpapers(), Message::WallpapersListed),
                    ])
                };
                Task::batch([
                    wallpapers,
                    Task::perform(setup::prefers_dark(), Message::DarkLoaded),
                ])
            }
            Page::Dock => self.load_entries(),
            Page::Startup => Task::batch([
                self.load_entries(),
                Task::perform(autostart::read(), |apps| {
                    Message::System(SystemMessage::StartupLoaded(apps))
                }),
            ]),
            Page::Shortcuts => Task::perform(keybinds::read(), Message::KeybindsLoaded),
            Page::About if self.sys.is_none() => {
                Task::perform(sysinfo::gather(), |s| Message::SysInfo(Box::new(s)))
            }
            Page::About
            | Page::Panel
            | Page::General
            | Page::Bar
            | Page::Services
            | Page::Interface => Task::none(),
            Page::Advanced => Task::perform(
                async {
                    tokio::task::spawn_blocking(pages::impulse::effects)
                        .await
                        .unwrap_or_default()
                },
                Message::Effects,
            ),
        };
        Task::batch([load, refresh])
    }

    fn load_entries(&self) -> Task<Message> {
        if self.entries.is_empty() {
            Task::perform(load_entries(), Message::EntriesLoaded)
        } else {
            Task::none()
        }
    }

    fn shell_language(&self) {
        match self.config.impulse.text("language.ui") {
            "en" => strings::set_turkish(false),
            "tr" => strings::set_turkish(true),
            _ => strings::init(),
        }
    }

    // Serialise disk writes so two rapid gestures cannot commit in reverse order.
    fn save_next(&self) -> Task<Message> {
        let Some((key, raw)) = self.pending.front().cloned() else {
            return Task::none();
        };
        Task::perform(
            async move {
                let config = tokio::task::spawn_blocking(move || {
                    pages::impulse::save(key, &raw)?;
                    Ok::<_, std::io::Error>(Box::new(Config::load()))
                })
                .await
                .map_err(|e| e.to_string())?
                .map_err(|e| e.to_string())?;
                if koon_core::impulse::activation(key) != koon_core::impulse::Activation::Stored {
                    koon_core::dbus::shell::emit_reload().await?;
                }
                Ok(config)
            },
            Message::OptionSaved,
        )
    }

    /// Shows a change of the appearance at once, before it is saved.
    fn restyle(&mut self) {
        self.look = ShellLook::new(&self.config, &self.theme, self.light);
    }

    /// The colour that stands for `accent`.
    pub fn swatch(&self, accent: Accent, dark: bool) -> Color {
        let mut made = self.swatches.borrow_mut();
        let at = made
            .iter()
            .position(|(a, ..)| *a == accent)
            .unwrap_or_else(|| {
                let palette = accent.palette(&self.theme);
                made.push((accent, palette.dark.primary, palette.light.primary));
                made.len() - 1
            });
        let (_, on_dark, on_light) = made[at];
        if dark { on_dark } else { on_light }
    }

    /// Write `edits` to shell.toml off-thread, then tell the shell.
    fn save(&mut self, edits: Vec<ConfigEdit>) -> Task<Message> {
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || config::save_patch(&edits))
                    .await
                    .map_err(|e| e.to_string())??;
                koon_core::dbus::shell::emit_reload().await
            },
            Message::Saved,
        )
    }

    /// [`App::save`] for a setting that also switches compositor effects.
    /// koon-panel does that too when it gets the signal; here it also works
    /// without a running panel.
    fn save_effects(edit: ConfigEdit) -> Task<Message> {
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || config::save_patch(&[edit]))
                    .await
                    .map_err(|e| e.to_string())??;
                perf::sync_compositor().await?;
                koon_core::dbus::shell::emit_reload().await
            },
            Message::Saved,
        )
    }

    /// Tell the shell after a change that is not in shell.toml.
    fn broadcast() -> Task<Message> {
        Task::perform(koon_core::dbus::shell::emit_reload(), Message::Done)
    }

    fn adapter(&self) -> Option<String> {
        self.net.bluetooth.adapter.clone()
    }

    /// End a running Bluetooth scan (BlueZ discovery is per client) and send
    /// `then` afterwards; at once if there is none.
    fn stop_scan(&mut self, then: fn(Result<(), String>) -> Message) -> Task<Message> {
        let scanning = std::mem::take(&mut self.bt_scanning);
        match self.adapter().filter(|_| scanning) {
            Some(adapter) => {
                self.bt_scan += 1;
                Task::perform(
                    async move { bluetooth::stop_discovery(&adapter).await },
                    then,
                )
            }
            None => Task::done(then(Ok(()))),
        }
    }

    /// Decode the next missing wallpaper thumbnail (one at a time and only
    /// while the page is shown, so a folder of 4K images never keeps a slow
    /// CPU busy in the background).
    fn next_thumbnail(&mut self) -> Task<Message> {
        if self.decoding || !matches!(self.page, Page::Appearance | Page::Quick | Page::Background)
        {
            return Task::none();
        }
        match self.wallpapers.iter().find(|w| w.thumb.is_none()) {
            Some(w) => {
                self.decoding = true;
                let thumbnail = decode_thumbnail(w.path.clone(), self.scale.get());
                Task::perform(thumbnail, |(p, h)| Message::Thumbnail(p, h))
            }
            None => Task::none(),
        }
    }

    fn failed(&mut self, err: String) {
        log::warn!("{err}");
        self.status = Status::Failed(err);
    }

    fn handle(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Look(new) => {
                (self.look, self.theme) = *new;
                self.swatches.take();
                Task::none()
            }
            Message::Light(on) => {
                self.light = on;
                Task::none()
            }
            Message::System(message) => self.update_system(message),
            Message::Clock(message) => self.update_clock(message),
            Message::Page(page) => {
                if page == self.page {
                    return Task::none();
                }
                let leave = if self.page == Page::Network {
                    self.stop_scan(Message::Done)
                } else {
                    Task::none()
                };
                self.filter.clear();
                self.deferred = false;
                self.page = page;
                Task::batch([leave, self.enter(page)])
            }
            Message::Ipc(line) => {
                let focus = Task::window(WindowCommand::Attention);
                match line.trim().strip_prefix("page:").and_then(Page::from_id) {
                    Some(page) => Task::batch([self.handle(Message::Page(page)), focus]),
                    None => focus,
                }
            }
            Message::Exit => Task::exit(),
            Message::Deferred(on) => {
                self.deferred = on;
                Task::none()
            }
            Message::Filter(s) => {
                self.filter = s;
                Task::none()
            }
            Message::Effects(values) => {
                self.effects = values;
                Task::none()
            }
            Message::Draft(key, s) => {
                self.drafts.insert(key, s);
                Task::none()
            }
            Message::SaveOption(key, s) => {
                self.pending.push_back((key, s));
                if self.pending.len() == 1 {
                    self.save_next()
                } else {
                    Task::none()
                }
            }
            Message::OptionSaved(result) => {
                if let Some((key, raw)) = self.pending.pop_front() {
                    match result {
                        Ok(config) => {
                            self.config = *config;
                            if self.drafts.get(key) == Some(&raw) {
                                self.drafts.remove(key);
                            }
                            if key.starts_with("effects.") {
                                self.effects.insert(key.into(), raw);
                            }
                            if key == "language.ui" {
                                self.shell_language();
                            }
                            self.restyle();
                            self.status = if koon_core::impulse::activation(key)
                                == koon_core::impulse::Activation::Stored
                            {
                                Status::Stored
                            } else {
                                Status::Saved
                            };
                        }
                        Err(e) => self.failed(e),
                    }
                }
                self.save_next()
            }
            Message::Saved(result) => {
                match result {
                    Ok(()) => self.status = Status::Saved,
                    Err(err) => self.failed(err),
                }
                Task::none()
            }
            Message::Done(result) => {
                if let Err(err) = result {
                    self.failed(err);
                }
                Task::none()
            }
            Message::NetDone(result) => Task::batch([
                self.handle(Message::Done(result)),
                Task::done(Message::NetRefresh),
            ]),
            message => self.update_page(message),
        }
    }

    fn update_page(&mut self, message: Message) -> Task<Message> {
        match message {
            // -------------------------------------------------------------
            // Appearance
            // -------------------------------------------------------------
            Message::EnvLoaded(env) => {
                if let Some(path) = env.get(setup::WALLPAPER).filter(|p| !p.is_empty()) {
                    self.wallpaper = Some(PathBuf::from(path));
                }
                Task::none()
            }
            Message::WallpapersListed(paths) => {
                self.wallpapers_loaded = true;
                self.wallpapers = paths
                    .into_iter()
                    .map(|path| Wallpaper { path, thumb: None })
                    .collect();
                self.next_thumbnail()
            }
            Message::Thumbnail(path, handle) => {
                self.decoding = false;
                match handle {
                    Some(pixels) => {
                        if let Some(w) = self.wallpapers.iter_mut().find(|w| w.path == path) {
                            w.thumb = Some(pictures::image(pixels));
                        }
                    }
                    // Undecodable: drop it from the grid.
                    None => self.wallpapers.retain(|w| w.path != path),
                }
                self.next_thumbnail()
            }
            Message::PickWallpaper(path) => {
                let p = path.clone();
                Task::perform(setup::set_wallpaper(path), move |r| {
                    Message::WallpaperSet(p.clone(), r)
                })
            }
            Message::WallpaperSet(path, result) => {
                match result {
                    Ok(()) => {
                        self.status = Status::Saved;
                        self.wallpaper = Some(path);
                    }
                    Err(err) => self.failed(err),
                }
                Task::none()
            }
            Message::WallpaperPath(value) => {
                self.wallpaper_input = value;
                Task::none()
            }
            Message::WallpaperPathSubmit => {
                let path = PathBuf::from(self.wallpaper_input.trim());
                if !setup::is_image(&path) {
                    self.failed(format!(
                        "{}: {}",
                        path.display(),
                        strings::NOT_AN_IMAGE.get()
                    ));
                    return Task::none();
                }
                Task::done(Message::PickWallpaper(path))
            }
            Message::ChooseFile => match self.file_chooser {
                Some(tool) => Task::perform(choose_file(tool), Message::FileChosen),
                None => Task::none(),
            },
            Message::FileChosen(Some(path)) => {
                self.wallpaper_input = path.to_string_lossy().into_owned();
                Task::done(Message::PickWallpaper(path))
            }
            Message::FileChosen(None) => Task::none(),
            Message::Accent(accent) => {
                self.config.appearance.accent = accent;
                self.restyle();
                self.save(vec![ConfigEdit::new(
                    "appearance",
                    "accent",
                    accent.to_string(),
                )])
            }
            Message::Glass(value) => {
                self.config.appearance.glass_opacity = value;
                self.restyle();
                Task::none()
            }
            Message::GlassRelease => {
                let v = f64::from(self.config.appearance.glass());
                self.save(vec![ConfigEdit::new("appearance", "glass_opacity", v)])
            }
            Message::Motion(motion) => {
                self.config.appearance.motion = motion;
                self.restyle();
                self.save(vec![ConfigEdit::new(
                    "appearance",
                    "motion",
                    motion.as_str(),
                )])
            }
            Message::AccentInput(value) => {
                self.accent_input = value;
                Task::none()
            }
            Message::AccentSubmit => match typed_accent(&self.accent_input) {
                Some(accent) => Task::done(Message::Accent(accent)),
                None => Task::none(),
            },
            Message::Blur(on) => {
                self.config.appearance.blur = on;
                self.restyle();
                Self::save_effects(ConfigEdit::new("appearance", "blur", on))
            }
            Message::PerformanceMode(on) => {
                self.config.appearance.performance_mode = on;
                self.restyle();
                Self::save_effects(ConfigEdit::new("appearance", "performance_mode", on))
            }
            Message::DarkLoaded(dark) => {
                self.dark = dark;
                Task::none()
            }
            Message::Dark(dark) => {
                self.dark = Some(dark);
                Task::perform(setup::set_prefers_dark(dark), Message::Saved)
            }
            Message::Language(turkish) => {
                strings::set_turkish(turkish);
                let locale = if turkish {
                    "tr_TR.UTF-8"
                } else {
                    "en_US.UTF-8"
                };
                let vars = vec![(setup::LANG.to_string(), locale.to_string())];
                Task::perform(setup::write_environment(vars), |r| {
                    Message::Saved(r.map(|_| ()))
                })
            }

            // -------------------------------------------------------------
            // Panel & notifications
            // -------------------------------------------------------------
            Message::Clock24(h24) => {
                let (_, seconds) = clock_flags(&self.config.panel.clock_format);
                self.set_clock(h24, seconds)
            }
            Message::ClockSeconds(seconds) => {
                let (h24, _) = clock_flags(&self.config.panel.clock_format);
                self.set_clock(h24, seconds)
            }
            Message::ShowDate(on) => {
                self.config.panel.show_date = on;
                self.save(vec![ConfigEdit::new("panel", "show_date", on)])
            }
            Message::Module(module, on) => {
                module.set(&mut self.config.panel, on);
                self.save(vec![ConfigEdit::new("panel", module.key(), on)])
            }
            Message::Center(center) => {
                self.center = center;
                Task::none()
            }
            Message::Dnd(on) => {
                if let Some(c) = &mut self.center {
                    c.dnd = on;
                }
                Task::perform(notify_center::set_dnd(on), Message::Done)
            }
            Message::ToastSecs(secs) => {
                self.config.notify.default_timeout_ms =
                    (secs.clamp(TOAST_SECS.0, TOAST_SECS.1).round() * 1000.0) as u32;
                Task::none()
            }
            Message::ToastRelease => {
                let ms = i64::from(self.config.notify.default_timeout_ms);
                self.save(vec![ConfigEdit::new("notify", "default_timeout_ms", ms)])
            }
            Message::Position(position) => {
                self.config.notify.position = position;
                self.save(vec![ConfigEdit::new(
                    "notify",
                    "position",
                    position.as_str(),
                )])
            }

            // -------------------------------------------------------------
            // Dock
            // -------------------------------------------------------------
            Message::IconSize(size) => {
                self.config.dock.icon_size = size.clamp(ICON_SIZES.0, ICON_SIZES.1).round() as u16;
                Task::none()
            }
            Message::IconSizeRelease => {
                let size = i64::from(self.config.dock.icon_size);
                self.save(vec![ConfigEdit::new("dock", "icon_size", size)])
            }
            Message::Magnification(on) => {
                self.config.dock.magnification = on;
                self.save(vec![ConfigEdit::new("dock", "magnification", on)])
            }
            Message::IntelliHide(on) => {
                self.config.dock.intelli_hide = on;
                self.save(vec![ConfigEdit::new("dock", "intelli_hide", on)])
            }
            Message::EntriesLoaded(entries) => {
                self.entries = entries;
                // `shell.toml` pins may list alternatives: show the one the
                // dock shows.
                let installed = |id: &str| self.entries.iter().any(|e| e.id == id);
                self.pins = dock_pins::resolve(&self.pins, installed);
                self.load_pin_icons()
            }
            Message::PinIcon(id, icon) => {
                self.pin_icons.insert(id, icon.as_ref().map(Scalable::new));
                Task::none()
            }
            Message::PinMove(i, up) => {
                let j = if up { i.checked_sub(1) } else { Some(i + 1) };
                match j {
                    Some(j) if j < self.pins.len() && i < self.pins.len() => {
                        self.pins.swap(i, j);
                        self.save_pins()
                    }
                    _ => Task::none(),
                }
            }
            Message::PinRemove(i) => {
                if i < self.pins.len() {
                    self.pins.remove(i);
                    return self.save_pins();
                }
                Task::none()
            }
            Message::PinsSaved(result) => match result {
                Ok(()) => {
                    self.status = Status::Saved;
                    Self::broadcast()
                }
                Err(err) => {
                    self.failed(err);
                    Task::none()
                }
            },

            // -------------------------------------------------------------
            // Display, mouse & keyboard
            // -------------------------------------------------------------
            Message::Outputs(result) => {
                if let Ok(outputs) = &result {
                    for o in outputs {
                        if let Some(mode) = o.current_mode() {
                            self.output_choice
                                .entry(o.name.clone())
                                .or_insert(OutputChoice {
                                    resolution: (mode.width, mode.height),
                                    hz: mode.hz(),
                                    scale: o.scale,
                                });
                        }
                    }
                }
                self.outputs = Some(result);
                Task::none()
            }
            Message::OutputResolution(name, resolution) => {
                let fastest = self.output(&name).and_then(|o| {
                    o.modes_for(resolution.0, resolution.1)
                        .first()
                        .map(|m| m.hz())
                });
                if let Some(c) = self.output_choice.get_mut(&name) {
                    c.resolution = resolution;
                    // Keep the refresh rate if the new resolution has it.
                    let keeps = self
                        .outputs
                        .as_ref()
                        .and_then(|r| r.as_ref().ok())
                        .is_some_and(|outs| {
                            outs.iter().any(|o| {
                                o.name == name
                                    && o.modes_for(resolution.0, resolution.1)
                                        .iter()
                                        .any(|m| m.hz() == c.hz)
                            })
                        });
                    if !keeps && let Some(hz) = fastest {
                        c.hz = hz;
                    }
                }
                Task::none()
            }
            Message::OutputRefresh(name, hz) => {
                if let Some(c) = self.output_choice.get_mut(&name) {
                    c.hz = hz;
                }
                Task::none()
            }
            Message::OutputScale(name, scale) => {
                if let Some(c) = self.output_choice.get_mut(&name) {
                    c.scale = scale;
                }
                Task::none()
            }
            Message::OutputApply(name) => {
                // One at a time: each apply rewrites the saved layout.
                if self.applying_output.is_some() {
                    return Task::none();
                }
                let Some(choice) = self.output_choice.get(&name).copied() else {
                    return Task::none();
                };
                let mode = self.output(&name).and_then(|o| {
                    o.modes_for(choice.resolution.0, choice.resolution.1)
                        .into_iter()
                        .find(|m| m.hz() == choice.hz)
                });
                let Some(mode) = mode else {
                    return Task::none();
                };
                self.applying_output = Some(name.clone());
                Task::perform(
                    async move { display::apply(&name, mode, choice.scale).await },
                    Message::OutputApplied,
                )
            }
            Message::OutputApplied(result) => {
                self.applying_output = None;
                match result {
                    Ok(()) => self.status = Status::Saved,
                    Err(err) => self.failed(err),
                }
                Task::perform(display::outputs(), Message::Outputs)
            }
            Message::Layout(layout) => {
                self.layout = Some(layout);
                let vars = vec![(setup::XKB_LAYOUT.to_string(), layout.xkb().to_string())];
                Task::perform(setup::write_environment(vars), Message::LayoutSaved)
            }
            Message::LayoutSaved(result) => {
                match result {
                    Ok(_) => self.status = Status::Saved,
                    Err(err) => self.failed(err),
                }
                Task::none()
            }
            Message::InputLoaded(input) => {
                self.libinput = input.pointer;
                let layout = input
                    .layout
                    .unwrap_or_else(|| koon_core::keyboard::layout_label().to_ascii_lowercase());
                self.layout = Layout::from_xkb(&layout);
                Task::none()
            }
            Message::PointerPreview(settings) => {
                self.libinput = settings;
                Task::none()
            }
            Message::Pointer(settings) => {
                self.libinput = settings;
                Task::done(Message::PointerSave)
            }
            Message::PointerSave => {
                Task::perform(setup::set_libinput(self.libinput), Message::Saved)
            }

            // -------------------------------------------------------------
            // Shortcuts
            // -------------------------------------------------------------
            Message::KeybindsLoaded(list) => {
                self.keybinds = list;
                Task::none()
            }
            Message::KeyEdit(i) => {
                self.key_edit = self.keybinds.get(i).map(|k| (i, k.key.clone()));
                Task::none()
            }
            Message::KeyInput(text) => {
                if let Some((_, typed)) = &mut self.key_edit {
                    *typed = text;
                }
                Task::none()
            }
            Message::KeyCancel => {
                self.key_edit = None;
                Task::none()
            }
            Message::KeySave => {
                let Some((i, key)) = &self.key_edit else {
                    return Task::none();
                };
                let key = key.trim().to_string();
                if self.keybinds.get(*i).is_some_and(|k| k.key == key) {
                    self.key_edit = None;
                    return Task::none();
                }
                Task::perform(keybinds::set_key(*i, key), Message::KeySaved)
            }
            // A refused key stays in the field, to be corrected.
            Message::KeySaved(result) => {
                let reload = if result.is_ok() {
                    self.key_edit = None;
                    Task::perform(keybinds::read(), Message::KeybindsLoaded)
                } else {
                    Task::none()
                };
                Task::batch([Task::done(Message::Saved(result)), reload])
            }

            // -------------------------------------------------------------
            // Network & Bluetooth
            // -------------------------------------------------------------
            Message::NetRefresh => Task::perform(fetch_net(), |n| Message::Net(Box::new(n))),
            Message::Net(snapshot) => {
                self.net = *snapshot;
                Task::none()
            }
            Message::WifiToggle(on) => {
                self.net.wifi_enabled = Some(on);
                Task::perform(network::set_wifi_enabled(on), Message::NetDone)
            }
            // The known networks at once, then the result of the scan.
            Message::WifiScan => Task::batch([
                Task::perform(network::access_points(), Message::AccessPoints),
                Task::perform(
                    async {
                        network::request_scan().await;
                        tokio::time::sleep(WIFI_SCAN).await;
                        network::access_points().await
                    },
                    Message::AccessPoints,
                ),
            ]),
            Message::WifiForget(ssid) => Task::perform(
                async move { network::forget(&ssid).await },
                Message::WifiForgotten,
            ),
            Message::WifiForgotten(result) => {
                if let Err(err) = result {
                    self.failed(err);
                }
                Task::batch([
                    Task::done(Message::NetRefresh),
                    Task::perform(network::access_points(), Message::AccessPoints),
                ])
            }
            Message::AccessPoints(aps) => {
                self.access_points = aps;
                Task::none()
            }
            Message::ApPick(ssid) => {
                let needs_password = self
                    .access_points
                    .iter()
                    .find(|a| a.ssid == ssid)
                    .is_some_and(|a| a.secured && !a.known);
                self.wifi_error = None;
                self.password.clear();
                if needs_password {
                    self.selected_ap = Some(ssid);
                    Task::none()
                } else {
                    self.selected_ap = Some(ssid);
                    Task::done(Message::WifiConnect)
                }
            }
            Message::Password(value) => {
                self.password = value;
                Task::none()
            }
            Message::WifiConnect => {
                let Some(ap) = self
                    .selected_ap
                    .as_ref()
                    .and_then(|s| self.access_points.iter().find(|a| &a.ssid == s))
                    .cloned()
                else {
                    return Task::none();
                };
                self.wifi_busy = true;
                let password = (!self.password.is_empty()).then(|| self.password.clone());
                Task::perform(
                    async move { network::connect(&ap, password.as_deref()).await },
                    Message::WifiResult,
                )
            }
            Message::WifiResult(result) => {
                self.wifi_busy = false;
                match result {
                    Ok(()) => {
                        self.selected_ap = None;
                        self.password.clear();
                        self.wifi_error = None;
                    }
                    Err(err) => self.wifi_error = Some(err),
                }
                Task::batch([
                    Task::done(Message::NetRefresh),
                    Task::done(Message::WifiScan),
                ])
            }
            Message::BtPower(on) => {
                let Some(adapter) = self.adapter() else {
                    return Task::none();
                };
                self.net.bluetooth.powered = on;
                let stop = if on {
                    Task::none()
                } else {
                    self.stop_scan(Message::Done)
                };
                let power = Task::perform(
                    async move { bluetooth::set_powered(&adapter, on).await },
                    Message::NetDone,
                );
                Task::batch([stop, power])
            }
            Message::BtScan => {
                let Some(adapter) = self.adapter() else {
                    return Task::none();
                };
                if self.bt_scanning {
                    return Task::none();
                }
                self.bt_scanning = true;
                self.bt_scan += 1;
                let generation = self.bt_scan;
                Task::batch([
                    Task::perform(
                        async move { bluetooth::start_discovery(&adapter).await },
                        Message::Done,
                    ),
                    Task::after(SCAN_WINDOW, Message::BtScanStop(generation)),
                ])
            }
            Message::BtScanStop(generation) => {
                if generation == self.bt_scan {
                    return self.stop_scan(Message::Done);
                }
                Task::none()
            }
            Message::BtDevice(path, action) => {
                if self.bt_busy.contains(&path) {
                    return Task::none();
                }
                self.bt_busy.push(path.clone());
                let adapter = self.adapter().unwrap_or_default();
                match action {
                    BtAction::Pair => Task::perform(
                        async move {
                            let result = bluetooth::pair(&path).await;
                            (path, result)
                        },
                        |(path, result)| Message::BtPaired(path, result),
                    ),
                    action => Task::perform(
                        async move {
                            let result = match action {
                                BtAction::Connect => bluetooth::connect(&path).await,
                                BtAction::Disconnect => bluetooth::disconnect(&path).await,
                                _ => bluetooth::remove_device(&adapter, &path).await,
                            };
                            (path, result)
                        },
                        |(path, result)| Message::BtResult(path, result),
                    ),
                }
            }
            Message::BtPaired(path, result) => match result {
                Ok(()) => Task::perform(
                    async move {
                        let result = bluetooth::trust_and_connect(&path).await;
                        (path, result)
                    },
                    |(path, result)| Message::BtResult(path, result),
                ),
                Err(err) => Task::done(Message::BtResult(path, Err(err))),
            },
            Message::BtResult(path, result) => {
                self.bt_busy.retain(|p| p != &path);
                if let Err(err) = result {
                    self.failed(format!("Bluetooth: {err}"));
                }
                Task::done(Message::NetRefresh)
            }

            // -------------------------------------------------------------
            // About
            // -------------------------------------------------------------
            Message::SysInfo(info) => {
                self.sys = Some(*info);
                Task::none()
            }
            Message::EnrollKey => {
                if let Err(err) = launch::run_command(SECURE_BOOT_COMMAND, true, &self.terminal) {
                    self.failed(err.to_string());
                }
                Task::none()
            }
            Message::OpenUrl(url) => {
                if let Err(err) =
                    launch::spawn_shell(&format!("xdg-open {}", launch::shell_quote(url)), None)
                {
                    self.failed(err.to_string());
                }
                Task::none()
            }
            _ => Task::none(),
        }
    }

    fn set_clock(&mut self, h24: bool, seconds: bool) -> Task<Message> {
        let format = clock_format(h24, seconds);
        self.config.panel.clock_format = format.into();
        self.save(vec![ConfigEdit::new("panel", "clock_format", format)])
    }

    fn output(&self, name: &str) -> Option<&Output> {
        self.outputs
            .as_ref()?
            .as_ref()
            .ok()?
            .iter()
            .find(|o| o.name == name)
    }

    /// The installed entry of a pinned id.
    pub fn entry(&self, id: &str) -> Option<&DesktopEntry> {
        self.entries.iter().find(|e| e.id == id)
    }

    /// Reads the icons of the pinned apps that are not there yet.
    fn load_pin_icons(&mut self) -> Task<Message> {
        let mut tasks = Vec::new();
        for id in &self.pins {
            let icon = self.entry(id).and_then(|e| e.icon.clone());
            let Some(icon) = icon.filter(|_| !self.pin_icons.contains_key(id)) else {
                continue;
            };
            let read = tokio_blocking(move || pictures::icon(&icon, PIN_ICON));
            let id = id.clone();
            tasks.push(Task::perform(read, move |icon| {
                Message::PinIcon(id, icon.flatten())
            }));
        }
        Task::batch(tasks)
    }

    fn save_pins(&mut self) -> Task<Message> {
        let pins = self.pins.clone();
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || dock_pins::save(&pins))
                    .await
                    .map_err(|e| e.to_string())?
                    .map_err(|e| e.to_string())
            },
            Message::PinsSaved,
        )
    }
}

impl koon_m3::App for App {
    type Message = Message;
    type Window = SettingsWindow;

    fn update(&mut self, message: Message) -> Task<Message> {
        self.handle(message)
    }

    fn sync(&self, window: &SettingsWindow) {
        apply_look(window, &self.look);
        self.scale.set(window.window().scale_factor());
        window.set_window_title(strings::WINDOW_TITLE.get().into());
        window.set_heading(strings::HEADING.get().into());
        let controls = window.global::<Controls>();
        controls.set_show_password(strings::SHOW_PASSWORD.get().into());
        controls.set_hide_password(strings::HIDE_PASSWORD.get().into());

        let tabs = Page::ALL.map(|page| Tab {
            text: page.label().into(),
            icon: icons::glyph(page.icon()),
            ..Tab::default()
        });
        sync_model(&self.tabs, tabs.into());
        let index = Page::ALL.iter().position(|p| *p == self.page).unwrap_or(0);
        window.set_page(index as i32);
        window.set_page_title(self.page.label().into());

        let (outcome, icon, text, detail) = match &self.status {
            Status::Idle => (Kind::Idle, symbolic::INFO, "", "".into()),
            Status::Stored => (
                Kind::Info,
                symbolic::INFO,
                strings::STORED_STATUS.get(),
                "".into(),
            ),
            Status::Saved => (Kind::Ok, symbolic::CHECK, strings::SAVED.get(), "".into()),
            Status::Failed(err) => {
                let text = strings::SAVE_FAILED.get();
                (Kind::Err, symbolic::ALERT, text, strings::error(err))
            }
        };
        window.set_outcome(outcome);
        window.set_outcome_icon(icons::glyph(icon));
        window.set_outcome_text(text.into());
        window.set_outcome_detail((&*detail).into());

        let dark = window.global::<Theme>().get_dark();
        let form = pages::form(self, dark, self.scale.get());
        self.shown.sync(self.page.id(), form);
    }

    fn close_requested(&mut self) -> Task<Message> {
        self.stop_scan(|_| Message::Exit)
    }
}

/// The colour in the field for one's own accent.
fn typed_accent(text: &str) -> Option<Accent> {
    text.parse::<Seed>().ok().map(Accent::Custom)
}

/// Runs `work` off the window's thread; `None` if it panicked.
async fn tokio_blocking<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    tokio::task::spawn_blocking(work).await.ok()
}

async fn load_entries() -> Arc<Vec<DesktopEntry>> {
    Arc::new(
        tokio::task::spawn_blocking(desktop::load_all)
            .await
            .unwrap_or_default(),
    )
}

/// Decode a small preview of `path` off the UI thread.
async fn decode_thumbnail(path: PathBuf, scale: f32) -> (PathBuf, Option<Pixels>) {
    let p = path.clone();
    let (width, height, radius) = THUMBNAIL;
    let size = move |length: f32| (length * scale).round() as u32;
    let made = tokio_blocking(move || {
        let picture = pictures::read(&p)?;
        let (width, height) = (size(width), size(height));
        Some(pictures::rounded(&picture, width, height, radius * scale))
    });
    let made = made.await.flatten();
    (path, made)
}

/// Ask `zenity` or `kdialog` for an image; `None` if cancelled.
async fn choose_file(tool: &'static str) -> Option<PathBuf> {
    let mut cmd = tokio::process::Command::new(tool);
    match tool {
        "zenity" => {
            cmd.args([
                "--file-selection",
                "--title",
                strings::WALLPAPER.get(),
                "--file-filter",
                "Images | *.png *.jpg *.jpeg *.webp *.PNG *.JPG *.JPEG *.WEBP",
            ]);
        }
        _ => {
            let home = std::env::var("HOME").unwrap_or_else(|_| "/".into());
            cmd.args(["--getopenfilename", &home, "image/png image/jpeg"]);
        }
    }
    let out = cmd.output().await.ok()?;
    if !out.status.success() {
        return None;
    }
    let path = PathBuf::from(String::from_utf8_lossy(&out.stdout).trim());
    path.is_file().then_some(path)
}

#[cfg(test)]
mod tests {
    use std::sync::{Mutex, MutexGuard, PoisonError};

    use i_slint_backend_testing::{AccessibleRole, ElementHandle};
    use koon_m3::testing::Ui;

    use super::*;

    #[test]
    fn clock_formats_roundtrip() {
        for h24 in [true, false] {
            for seconds in [true, false] {
                assert_eq!(clock_flags(clock_format(h24, seconds)), (h24, seconds));
            }
        }
        assert_eq!(clock_flags("%l:%M %p"), (false, false));
        assert_eq!(clock_flags("%T"), (true, true));
    }

    #[test]
    fn layout_from_xkb() {
        assert_eq!(Layout::from_xkb("tr,us"), Some(Layout::Turkish));
        assert_eq!(Layout::from_xkb("us"), Some(Layout::Us));
        assert_eq!(Layout::from_xkb("de"), None);
    }

    /// The page's window. The language is one for the whole process, so tests
    /// with a window wait for each other: until their thread ends.
    fn ui(page: Page) -> Ui<App> {
        static LANGUAGE: Mutex<()> = Mutex::new(());
        thread_local! {
            static HELD: RefCell<Option<MutexGuard<'static, ()>>> = const { RefCell::new(None) };
        }
        HELD.with_borrow_mut(|held| {
            held.get_or_insert_with(|| LANGUAGE.lock().unwrap_or_else(PoisonError::into_inner));
        });
        strings::set_turkish(false);
        Ui::new(App::new(page, Config::default()), new_window)
    }

    fn output(name: &str) -> Output {
        let json = format!(
            r#"[{{"name": "{name}", "description": "", "enabled": true, "scale": 1.0, "modes": [
                {{"width": 1920, "height": 1080, "refresh": 143.98, "preferred": true, "current": true}},
                {{"width": 1920, "height": 1080, "refresh": 60.0, "preferred": false, "current": false}},
                {{"width": 1280, "height": 720, "refresh": 60.0, "preferred": false, "current": false}}
            ]}}]"#
        );
        display::parse(&json).unwrap().remove(0)
    }

    fn access_point(ssid: &str, secured: bool, known: bool, active: bool) -> AccessPoint {
        AccessPoint {
            ssid: ssid.into(),
            strength: 72,
            secured,
            sae_only: false,
            active,
            known,
            saved: known,
            path: String::new(),
            device: String::new(),
        }
    }

    fn device(name: &str, connected: bool, paired: bool) -> bluetooth::BluetoothDevice {
        bluetooth::BluetoothDevice {
            path: format!("/{name}"),
            name: name.into(),
            icon: String::new(),
            paired,
            connected,
            battery: connected.then_some(80),
            rssi: (!paired).then_some(-61),
        }
    }

    fn net() -> NetSnapshot {
        NetSnapshot {
            wifi_enabled: Some(true),
            has_wifi: true,
            status: Some(NetworkStatus::Disconnected),
            bluetooth: BluetoothState {
                adapter: Some("/hci0".into()),
                powered: true,
                devices: vec![
                    device("Headphones", true, true),
                    device("Mouse", false, true),
                ],
                available: vec![device("Speaker", false, false)],
                ..BluetoothState::default()
            },
            links: vec![Link {
                interface: "eth0".into(),
                wifi: false,
                connected: true,
                addresses: vec!["192.0.2.7/24".into()],
                gateway: "192.0.2.1".into(),
                dns: vec!["192.0.2.1".into()],
                mac: "02:00:00:00:00:01".into(),
            }],
        }
    }

    #[test]
    fn the_rail_opens_pages() {
        let mut ui = ui(Page::Panel);
        ui.shot("settings-panel", 980.0, 680.0);
        for page in Page::ALL.into_iter().filter(|p| *p != Page::Panel) {
            let messages = ui.press(page.label());
            assert!(matches!(messages[..], [Message::Page(p)] if p == page));
            ui.app.page = page;
            ui.sync();
            assert_eq!(ui.window.get_page_title(), page.label());
        }
        let commands = ui.send(Message::Ipc("page:panel".into()));
        assert_eq!(commands, [WindowCommand::Attention]);
        ui.assert_shows(strings::CLOCK_24H.get());
    }

    #[test]
    fn switches_and_options_change_the_config() {
        let mut ui = ui(Page::Appearance);
        ui.app.dark = Some(true);
        ui.app.wallpapers_loaded = true;
        ui.sync();
        ui.shot("settings-appearance", 980.0, 1500.0);
        let muted = ui.app.look.palette;
        ui.click(strings::ACCENT_EMERALD.get());
        assert_eq!(ui.app.config.appearance.accent, Accent::Emerald);
        assert_ne!(ui.app.look.palette, muted, "shown before it is saved");

        // A colour of one's own is offered once it is one.
        assert!(!ui.can_click(strings::SET.get()));
        ui.send(Message::AccentInput("#12345".into()));
        assert!(!ui.can_click(strings::ACCENT_CUSTOM.get()));
        ui.send(Message::AccentInput("#123456".into()));
        ui.click(strings::ACCENT_CUSTOM.get());
        let custom = Accent::Custom(Seed::new(0x12_3456));
        assert_eq!(ui.app.config.appearance.accent, custom);

        ui.click(strings::MOTION_FAST.get());
        assert_eq!(ui.app.config.appearance.motion, Motion::Fast);
        // Opacity needs the blur.
        ui.assert_shows(strings::GLASS_LABEL.get());
        ui.click(strings::BLUR.get());
        assert!(!ui.app.config.appearance.blur && !ui.shows(strings::GLASS_LABEL.get()));

        // The whole window changes its language at once.
        ui.click(strings::LANG_TR);
        ui.assert_shows("Vurgu rengi");
        assert_eq!(ui.window.get_page_title(), "Görünüm");
    }

    #[test]
    fn a_slider_previews_and_then_saves() {
        let mut ui = ui(Page::Dock);
        let label = strings::ICON_SIZE.get();
        let slider = ElementHandle::find_by_accessible_label(&ui.window, label)
            .find(|e| e.accessible_role() == Some(AccessibleRole::Slider))
            .unwrap();
        slider.set_accessible_value("50");
        let sent = ui.sent();
        assert!(matches!(
            sent[..],
            [Message::IconSize(50.0), Message::IconSizeRelease]
        ));
        for message in sent {
            ui.send(message);
        }
        assert_eq!(ui.app.config.dock.icon_size, 50);
    }

    #[test]
    fn pins_move_and_go() {
        let mut ui = ui(Page::Dock);
        ui.app.pins = ["one", "two", "three"].map(String::from).to_vec();
        ui.sync();
        ui.shot("settings-dock", 980.0, 680.0);
        ui.click(strings::MOVE_DOWN.get());
        assert_eq!(ui.app.pins, ["two", "one", "three"]);
        ui.click(strings::REMOVE.get());
        assert_eq!(ui.app.pins, ["one", "three"]);
    }

    #[test]
    fn a_new_network_asks_for_its_password() {
        let mut ui = ui(Page::Network);
        ui.send(Message::Net(Box::new(net())));
        ui.send(Message::AccessPoints(vec![
            access_point("Home", true, true, true),
            access_point("Office", true, false, false),
            access_point("Café", false, false, false),
        ]));
        assert!(!ui.can_click("Home"), "connected already");
        let sent = ui.press("Office");
        assert!(matches!(&sent[..], [Message::ApPick(ssid)] if ssid == "Office"));
        ui.click("Office");
        ui.assert_shows(strings::SHOW_PASSWORD.get());
        ui.send(Message::Password("secret".into()));
        ui.send(Message::WifiResult(Err("a password is required".into())));
        ui.assert_shows("a password is required");
        ui.shot("settings-network", 980.0, 1400.0);
        assert_eq!(ui.app.password, "secret", "kept, to be corrected");
        ui.send(Message::WifiResult(Ok(())));
        assert!(ui.app.password.is_empty() && !ui.shows(strings::SHOW_PASSWORD.get()));

        // A known one asks only after its saved profile failed. A profile
        // that is of no use here can still be forgotten.
        let stale = AccessPoint {
            saved: true,
            ..access_point("Stale", true, false, false)
        };
        ui.send(Message::AccessPoints(vec![
            access_point("Cabin", true, true, false),
            access_point("Café", false, false, false),
        ]));
        ui.click("Cabin");
        ui.send(Message::WifiConnect);
        assert!(ui.app.wifi_busy && !ui.shows(strings::SHOW_PASSWORD.get()));
        ui.send(Message::WifiResult(Err("the connection timed out".into())));
        ui.assert_shows(strings::SHOW_PASSWORD.get());
        ui.send(Message::WifiResult(Ok(())));
        ui.send(Message::AccessPoints(vec![
            stale,
            access_point("Café", false, false, false),
        ]));
        assert!(ui.can_click(strings::FORGET.get()));

        // An open network is joined at once.
        ui.click("Café");
        assert!(!ui.shows(strings::SHOW_PASSWORD.get()));
        // A device is busy until BlueZ has answered.
        ui.click(strings::DISCONNECT.get());
        assert!(!ui.can_click(strings::DISCONNECT.get()));
        ui.send(Message::BtResult("/Headphones".into(), Err("no".into())));
        assert!(ui.can_click(strings::DISCONNECT.get()));
        assert_eq!(ui.window.get_outcome(), Kind::Err);
    }

    #[test]
    fn a_monitor_mode_is_applied_when_it_differs() {
        let mut ui = ui(Page::Display);
        ui.app.has_wlsunset = true;
        ui.app.night.enabled = true;
        ui.send(Message::Outputs(Ok(vec![output("DP-1")])));
        ui.shot("settings-display", 980.0, 900.0);
        assert!(!ui.can_click(strings::APPLY.get()));
        ui.click("1280×720");
        assert_eq!(ui.app.output_choice["DP-1"].hz, 60, "the rate it has");
        ui.click("1920×1080");
        ui.click("144 Hz");
        assert!(!ui.can_click(strings::APPLY.get()), "back to what it was");
        ui.click("150%");
        ui.click(strings::APPLY.get());
        assert_eq!(ui.app.applying_output.as_deref(), Some("DP-1"));
        assert!(!ui.can_click(strings::APPLYING.get()));
    }

    #[test]
    fn a_shortcut_is_checked_before_it_is_saved() {
        let mut ui = ui(Page::Shortcuts);
        let ini = include_str!("../../../assets/hyprland/settings.ini");
        ui.send(Message::KeybindsLoaded(keybinds::parse(ini)));
        ui.shot("settings-shortcuts", 980.0, 680.0);
        ui.click(strings::EDIT.get());
        assert!(ui.can_click(strings::SAVE.get()));
        ui.send(Message::KeyInput("<super> nonsense".into()));
        assert!(!ui.can_click(strings::SAVE.get()));
        ui.shot("settings-shortcut-edit", 820.0, 560.0);
        ui.click(strings::CANCEL.get());
        assert!(ui.app.key_edit.is_none() && !ui.shows(strings::CANCEL.get()));
    }

    #[test]
    fn startup_apps_are_added_from_the_search() {
        let mut ui = ui(Page::Startup);
        ui.assert_shows(strings::NO_STARTUP.get());
        ui.send(Message::System(SystemMessage::StartupQuery(
            "sleep 5".into(),
        )));
        ui.click(strings::ADD.get());
        assert_eq!(ui.app.startup[0].command, "sleep 5");
        ui.shot("settings-startup", 980.0, 680.0);
        ui.click("sleep 5");
        assert!(!ui.app.startup[0].enabled);
        ui.click(strings::REMOVE.get());
        assert!(ui.app.startup.is_empty());
    }

    #[test]
    fn sound_and_power_show_what_the_system_has() {
        use koon_core::audio::{Sink, Volume};
        use koon_core::dbus::power_profiles::{PowerProfile, PowerProfiles};
        let sink = |name: &str, default| Sink {
            key: name.into(),
            name: name.into(),
            default,
            plugged: name != "Headphones",
        };
        let mut ui = ui(Page::Sound);
        ui.assert_shows(strings::LOADING.get());
        let sound = Sound {
            output: Some(Volume {
                percent: 40,
                muted: false,
            }),
            sinks: vec![
                sink("Speakers", true),
                sink("Headphones", false),
                sink("HDMI", false),
            ],
            quantum: Some(None),
            ..Sound::default()
        };
        ui.send(Message::System(SystemMessage::Sound(0, Box::new(sound))));
        ui.shot("settings-sound", 980.0, 900.0);
        ui.assert_shows(strings::NO_INPUT.get());
        ui.assert_shows("Headphones");
        ui.click("512");
        assert_eq!(ui.app.sound.quantum, Some(Some(512)));
        let sent = ui.press("HDMI");
        let device = SystemMessage::Device(Level::Output, "HDMI".into());
        assert_eq!(
            format!("{sent:?}"),
            format!("{:?}", [Message::System(device)])
        );

        ui.app.page = Page::Power;
        let power = Power {
            profiles: Some(PowerProfiles {
                active: PowerProfile::Balanced,
                available: PowerProfile::ALL.to_vec(),
                tuned: Some("balanced".into()),
            }),
            brightness: Some(70),
            idle: Some(7),
        };
        let revision = ui.app.revision;
        ui.send(Message::System(SystemMessage::Power(
            revision,
            Box::new(power),
        )));
        ui.shot("settings-power", 980.0, 680.0);
        ui.assert_shows("7 min");
        ui.click(strings::NEVER.get());
        assert_eq!(ui.app.power.idle, None);
    }

    #[test]
    fn the_time_zone_and_clock_can_be_changed() {
        use koon_core::dbus::timedate::{NOT_ALLOWED, TimeDate};
        let clock = |ui: &mut Ui<App>, m| ui.send(Message::Clock(m));
        let mut ui = ui(Page::DateTime);
        ui.assert_shows(strings::LOADING.get());
        let before = TimeDate {
            timezone: "America/New_York".into(),
            local_rtc: true,
            can_ntp: true,
            ntp: true,
            synchronized: true,
        };
        let zones = ["America/New_York", "Europe/Istanbul"];
        let zones = zones.map(String::from).to_vec();
        clock(&mut ui, ClockMessage::Zones(Ok(zones)));
        clock(&mut ui, ClockMessage::Loaded(0, Ok(before.clone())));
        ui.assert_shows("America/New York");
        ui.assert_shows(strings::SYNCED.get());

        clock(&mut ui, ClockMessage::Query("istanbul".into()));
        ui.shot("settings-datetime", 980.0, 900.0);
        ui.click(strings::SET.get());
        assert!(ui.app.clock.busy, "asked for, one at a time");
        assert!(!ui.can_click(strings::SYNC_NOW.get()));
        // What the system had before the change does not undo it.
        clock(&mut ui, ClockMessage::Loaded(0, Ok(before.clone())));
        let state = ui.app.clock.state.clone().unwrap().unwrap();
        assert_eq!(state.timezone, "Europe/Istanbul");

        // Refused: the page says so, and shows what the system has.
        clock(&mut ui, ClockMessage::Changed(Err(NOT_ALLOWED.into())));
        ui.assert_shows(NOT_ALLOWED);
        assert_eq!(ui.window.get_outcome(), Kind::Err);
        let revision = ui.app.revision;
        clock(&mut ui, ClockMessage::Loaded(revision, Ok(before)));
        ui.shot("settings-datetime-refused", 980.0, 900.0);
        ui.assert_shows("America/New York");

        // The clock is set by hand only while network time is off.
        assert!(!ui.shows(strings::SET_TIME.get()));
        clock(&mut ui, ClockMessage::Query(String::new()));
        ui.click(strings::NTP.get());
        clock(&mut ui, ClockMessage::Changed(Ok(())));
        assert!(ui.app.clock.error.is_none() && ui.shows(strings::SET_TIME.get()));
        clock(&mut ui, ClockMessage::Typed("tomorrow".into()));
        assert!(!ui.can_click(strings::SET.get()));
        clock(&mut ui, ClockMessage::Typed("2026-12-26 12:00".into()));
        ui.shot("settings-datetime-manual", 980.0, 900.0);
        ui.click(strings::SET.get());
        assert!(ui.app.clock.busy);
    }

    #[test]
    fn closing_ends_a_bluetooth_scan_first() {
        let mut ui = ui(Page::Network);
        ui.send(Message::Net(Box::new(net())));
        ui.click(strings::SEARCH_DEVICES.get());
        assert!(!ui.can_click(strings::SEARCHING.get()));
        use koon_m3::App as _;
        assert!(ui.app.close_requested().window_commands().is_empty());
        assert!(!ui.app.bt_scanning);
        assert_eq!(ui.send(Message::Exit), [WindowCommand::Exit]);
    }

    #[test]
    fn the_about_page_names_the_system() {
        let mut ui = ui(Page::About);
        ui.app.has_ujust = false;
        let info = SystemInfo {
            os: "Fedora".into(),
            gpus: vec!["Some GPU".into()],
            ..SystemInfo::default()
        };
        ui.send(Message::SysInfo(Box::new(info)));
        ui.shot("settings-about", 980.0, 1000.0);
        ui.assert_shows("Some GPU");
        assert!(!ui.can_click(strings::ENROLL.get()));
        ui.app.has_ujust = true;
        ui.sync();
        assert!(ui.can_click(strings::ENROLL.get()));
    }

    #[test]
    fn pages_have_labels_and_ids() {
        for page in Page::ALL {
            assert!(!page.label().is_empty());
            assert_eq!(Page::from_id(page.id()), Some(page));
        }
        assert_eq!(Page::from_id("nope"), None);
    }
}
