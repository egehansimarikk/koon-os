//! koon-panel: the thin status bar anchored to the top edge, plus the
//! surfaces it opens.
//!
//! Left: Kōon logo (opens the launcher), workspace pills (`ext-workspace-v1`;
//! a pill glides to the active one) and the focused window's title.
//! Centre: date and clock.
//! Right: system tray icons (StatusNotifierItem, see [`tray`]), the
//! notification bell and one system capsule with network, volume (scroll to
//! change it) and battery, which opens **Quick Settings**. Everything is a
//! 28 px target in the 34 px bar and fills in on hover; the item whose
//! popover is open is filled.
//!
//! The koon-apps services ([`koon_core::dbus::apps`]) add a recording dot
//! (replay buffer), the pending update count, a power profile / GPU mode
//! badge and an `EQ` tag next to the volume. Clicking a dot or badge opens
//! its app.
//!
//! Nothing here polls: the clock ticks when its text changes
//! ([`koon_core::clock`]), and volume, network, battery, tray, notifications
//! and the window title arrive as events. A bar at rest doesn't redraw.
//!
//! The panel owns several layer surfaces ([`koon_wayland`]): the bar itself,
//! the Quick Settings popover or a tray menu (with a shared transparent
//! click-catcher behind it) and the volume/brightness OSD. Each exists only
//! while it is seen.
//!
//! `koon-panel --ctl <command>` forwards a command to the running panel
//! (media keys in `wayfire.ini` use it); see [`ctl`].

mod ctl;
mod osd;
mod quick_settings;
mod tray;

use std::error::Error;
use std::sync::Arc;
use std::time::{Duration, Instant};

use chrono::{DateTime, Local, Locale};
use koon_core::audio::{self, Volume};
use koon_core::clock::{self, Precision};
use koon_core::config::Config;
use koon_core::connect;
use koon_core::dbus::apps;
use koon_core::dbus::battery::{self, Battery};
use koon_core::dbus::bluetooth::BluetoothState;
use koon_core::dbus::mpris::MediaCommand;
use koon_core::dbus::network::{self, AccessPoint, NetworkStatus};
use koon_core::dbus::notify_center::{self, CenterState};
use koon_core::dbus::power_profiles::PowerProfile;
use koon_core::dbus::session::SessionAction;
use koon_core::dbus::tray::{MenuEntry, TrayEvent};
use koon_core::icons::{glyph, symbolic};
use koon_core::ipc;
use koon_core::look::{self, Look as ShellLook};
use koon_core::media::Art;
use koon_core::pictures::Pixels;
use koon_core::session_screen::characters;
use koon_core::toplevel::{self, Toplevel, ToplevelEvent};
use koon_core::ui::{self, Popover, present, refreshed, truncate};
use koon_core::workspace::{self, WorkspaceControl, WorkspaceEvent};
use koon_m3::{Dispatch, Job, Program, Task};
use koon_wayland::{
    Anchor, InputRegion, KeyboardInteractivity, Layer, LayerOptions, LayerWindow, Length, Margin,
    OutputChoice, Shell,
};
use slint::{ComponentHandle, PlatformError, SharedString};

use ctl::Command;
use osd::{Osd, OsdKind};
use quick_settings::{QuickSettings, SliderKind, Snapshot};
use tray::Tray;

slint::include_modules!();
koon_core::ui_bindings!();
koon_core::media_bindings!();

const HEIGHT: u32 = 34;
pub(crate) const ICON_SIZE: f32 = 16.0;
const TITLE_MAX_CHARS: usize = 72;
/// Between a popover and the bar or the edge of the screen.
const POPOVER_MARGIN: i32 = 8;
pub(crate) const IPC_NAME: &str = "panel";

/// UI strings.
mod strings {
    pub const EQ: &str = "EQ";
    /// Title without a focused window.
    pub const DESKTOP: &str = "Desktop";
    // Names of what has only a picture.
    pub const LAUNCHER: &str = "Applications";
    pub const RECORDING: &str = "Instant replay is recording";
    pub const UPDATES: &str = "Updates available";
    pub const PERFORMANCE: &str = "Performance";
    pub const NOTIFICATIONS: &str = "Notifications";
    pub const QUICK_SETTINGS: &str = "Quick Settings";
}

fn main() -> Result<(), Box<dyn Error>> {
    koon_core::init_logging();

    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(pos) = args.iter().position(|a| a == "--ctl") {
        let code = ctl::run(args.get(pos + 1).map(String::as_str));
        std::process::exit(code);
    }

    ui::run(|shell, dispatch| Surfaces::open(shell, &dispatch, output(&args)))?;
    Err(koon_core::outputs::surface_lost())
}

/// `koon-panel --output DP-1` pins the panel to one monitor.
fn output(args: &[String]) -> OutputChoice {
    let named = args.iter().position(|a| a == "--output");
    match named.and_then(|i| args.get(i + 1)) {
        Some(name) => OutputChoice::Named(name.clone()),
        None => OutputChoice::Active,
    }
}

/// The panel on its layer surfaces.
struct Surfaces {
    panel: Panel,
    bar: LayerWindow<BarWindow>,
    /// Transparent, behind a popover: closes it on outside clicks. Exclusive
    /// zone 0 keeps it clear of the panel and dock, which stay usable.
    catcher: LayerWindow<CatcherWindow>,
    quick_settings: LayerWindow<QuickSettingsWindow>,
    tray_menu: LayerWindow<TrayMenuWindow>,
    osd: LayerWindow<OsdWindow>,
}

impl Surfaces {
    fn open(
        shell: &Shell,
        dispatch: &Dispatch<Message>,
        output: OutputChoice,
    ) -> Result<(Self, Task<Message>), PlatformError> {
        // Only the Wi-Fi password can be typed here.
        shell.refuse_clipboard();
        let (panel, task) = Panel::new();
        let bar = LayerOptions {
            anchor: Anchor::TOP | Anchor::LEFT | Anchor::RIGHT,
            width: Length::Fill,
            height: Length::Px(HEIGHT),
            exclusive_zone: HEIGHT as i32,
            output,
            ..LayerOptions::new("koon-panel")
        };
        let catcher = LayerOptions {
            anchor: Anchor::TOP | Anchor::LEFT | Anchor::RIGHT | Anchor::BOTTOM,
            width: Length::Fill,
            height: Length::Fill,
            ..LayerOptions::new("koon-panel-catcher")
        };
        let popover = |namespace| LayerOptions {
            layer: Layer::Overlay,
            anchor: Anchor::TOP | Anchor::RIGHT,
            margin: Margin {
                top: POPOVER_MARGIN,
                right: POPOVER_MARGIN,
                ..Margin::default()
            },
            ..LayerOptions::new(namespace)
        };
        let mut surfaces = Self {
            bar: shell.layer(bar, || bar_window(dispatch))?,
            catcher: shell.layer(catcher, || catcher_window(dispatch))?,
            quick_settings: shell.layer(popover("koon-quick-settings"), || {
                quick_settings::window(dispatch)
            })?,
            tray_menu: shell.layer(popover("koon-tray-menu"), || tray::menu_window(dispatch))?,
            osd: shell.layer(osd::options(), OsdWindow::new)?,
            panel,
        };
        let send = dispatch.clone();
        surfaces.bar.on_closed(move || send.send(Message::Lost));
        // Only with their screen, so they go at once.
        let send = dispatch.clone();
        let lost = move || send.send(Message::PopoversLost);
        surfaces.quick_settings.on_closed(lost.clone());
        surfaces.tray_menu.on_closed(lost.clone());
        surfaces.osd.on_closed(lost);
        surfaces.sync();
        surfaces.bar.show()?;
        Ok((surfaces, task))
    }
}

impl Program for Surfaces {
    type Message = Message;

    fn update(&mut self, message: Message) -> Task<Message> {
        self.panel.update(message)
    }

    fn sync(&mut self) {
        let panel = &self.panel;
        panel.sync_bar(&self.bar);
        let any = panel.qs_popover.is_open() || panel.tray.popover.is_open();
        present(&self.catcher, any, |_| {}, |_| {});
        present_popover(
            &self.quick_settings,
            &panel.qs_popover,
            |ui| panel.sync_quick_settings(ui),
            |ui| ui.invoke_opening(),
        );
        let menu = &panel.tray.popover;
        let sync = |ui: &TrayMenuWindow| panel.sync_tray_menu(ui);
        present_popover(&self.tray_menu, menu, sync, |_| {});
        let osd = panel.osd.popover.is_shown();
        present(&self.osd, osd, |ui| panel.sync_osd(ui), |_| {});
    }
}

/// While a popover closes, what is behind it can be used already.
fn present_popover<W: ComponentHandle>(
    window: &LayerWindow<W>,
    popover: &Popover,
    sync: impl FnOnce(&W),
    opening: impl FnOnce(&W),
) {
    window.update(|options| {
        (options.input, options.keyboard) = if popover.is_open() {
            (InputRegion::Everywhere, KeyboardInteractivity::OnDemand)
        } else {
            (InputRegion::Only(Vec::new()), KeyboardInteractivity::None)
        };
    });
    present(window, popover.is_shown(), sync, opening);
}

/// What the system capsule shows. Nothing until the first report.
#[derive(Debug, Clone, Default)]
struct Status {
    volume: Option<Volume>,
    network: Option<NetworkStatus>,
    battery: Option<Battery>,
}

#[derive(Debug, Clone)]
pub(crate) enum Message {
    Clock(DateTime<Local>),
    /// A system call finished and there is nothing left to do.
    Finished,
    Look(Box<ShellLook>),
    Workspace(WorkspaceEvent),
    WorkspaceActivate(u32),
    Volume(Option<Volume>),
    Network(NetworkStatus),
    Battery(Option<Battery>),
    Toplevel(ToplevelEvent),
    OpenLauncher,
    /// Mouse wheel over the system capsule; `true` is up.
    VolumeScroll(bool),
    Bell,
    /// `org.koon.Shell.ReloadConfig` or `--ctl reload-config`.
    ReloadConfig,
    /// Light mode turned on or off ([`koon_core::perf`]).
    Light(bool),
    /// koon-notify appeared, left or changed (`None`: not running).
    Center(Option<CenterState>),
    /// koon-apps services (`None`: not running).
    Perf(Option<apps::Perf>),
    Updates(Option<u32>),
    AppAudio(Option<apps::Audio>),
    Replay(Option<bool>),
    /// Start a koon-apps program and close the popovers.
    Launch(&'static str),
    Ipc(String),
    /// Result of a key command: show the OSD with the new level.
    Osd(OsdKind, Option<u8>, bool),
    OsdTimeout(u64),
    OsdGone,

    // System tray
    Tray(TrayEvent),
    /// Left click on a tray icon (by item key).
    TrayActivate(String),
    TrayActivated(String, Result<(), String>),
    /// Middle click.
    TraySecondary(String),
    /// Right click: fetch and show the item's menu.
    TrayMenuOpen(String),
    TrayMenuLoaded(String, Result<Vec<MenuEntry>, String>),
    TrayMenuClick(i32),
    TrayMenuGone,
    /// Click on the catcher or Escape: close Quick Settings and any tray menu.
    ClosePopovers,
    /// The compositor took the surface of a popover away.
    PopoversLost,
    /// The compositor took the bar away.
    Lost,

    // Quick Settings
    ToggleQuickSettings,
    QuickSettingsGone,
    QsRefresh,
    QsSnapshot(Box<Snapshot>),
    QsAvatar(Option<Pixels>),
    QsArt(Art),
    QsBack,
    /// Mouse wheel over a Quick Settings slider; `true` is up.
    QsScroll(SliderKind, bool),
    VolumeDrag(u8),
    VolumeRelease,
    ToggleMute,
    ToggleSinks,
    SelectSink(String),
    BrightnessDrag(u8),
    BrightnessRelease,
    WifiToggle,
    WifiOpen,
    WifiList(Vec<AccessPoint>),
    WifiPick(String),
    WifiPassword(String),
    WifiConnect,
    WifiResult(Result<(), String>),
    BluetoothToggle,
    BluetoothOpen,
    BluetoothState(BluetoothState),
    /// Click on a paired device: connect or disconnect it.
    BluetoothDevice(String, bool),
    /// Restart the 30 s device scan.
    BluetoothScan,
    BluetoothScanStarted(Result<(), String>),
    BluetoothScanOver,
    /// Click on a discovered device: pair, trust and connect it.
    BluetoothPair(String),
    BluetoothPaired(String, Result<(), String>),
    /// A connect / disconnect / pair / forget finished.
    BluetoothOpResult(String, Result<(), String>),
    /// Show (or hide, with `None`) the Forget action of a paired device.
    BluetoothMenu(Option<String>),
    BluetoothForget(String),
    DndToggle,
    /// Gear in the Quick Settings header.
    OpenSettings,
    ProfileCycle,
    Media(MediaCommand),
    TogglePowerMenu,
    Session(SessionAction),

    /// Fire-and-forget system call finished; log failures and refresh.
    Done(Result<(), String>),
}

pub(crate) struct Panel {
    config: Config,
    look: ShellLook,
    locale: Locale,
    now: DateTime<Local>,
    windows: Arc<Vec<Toplevel>>,
    status: Status,
    /// Latch for the low-battery notification.
    battery_warned: bool,
    /// The notification centre, followed live over D-Bus.
    center: Option<CenterState>,
    /// Pending updates; kept when koon-hub quits, as it only serves while
    /// its window is open.
    updates: u32,
    /// The instant replay buffer is recording.
    replay: bool,
    qs: QuickSettings,
    qs_popover: Popover,
    /// Refreshes Quick Settings while it is open.
    qs_refresh: Option<Job>,
    tray: Tray,
    osd: Osd,
    last_live_apply: Instant,
    workspaces: Arc<Vec<workspace::Workspace>>,
    workspace_control: Option<WorkspaceControl>,
    /// Index of the workspace that is or was last active.
    workspace: usize,
    /// Streams that depend on the config, and on what in it.
    clock: Option<(Precision, Job)>,
    /// The compositor's title bars were compared with the palette once.
    title_bars_checked: bool,
    volume_poll: Option<(Duration, Job)>,
}

impl Panel {
    fn new() -> (Self, Task<Message>) {
        let mut panel = Panel::with(Config::load());
        let tasks = [
            panel.follow_config(),
            Task::run(look::stream(), |look| Message::Look(Box::new(look))),
            Task::run(network::stream(), Message::Network),
            Task::run(battery::stream(), Message::Battery),
            Task::run(toplevel::active_stream(), Message::Toplevel),
            Task::run(workspace::stream(), Message::Workspace),
            Task::run(koon_core::dbus::tray::stream(), Message::Tray),
            Task::run(notify_center::stream(), Message::Center),
            Task::run(apps::perf_stream(), Message::Perf),
            Task::run(apps::updates_stream(), Message::Updates),
            Task::run(apps::audio_stream(), Message::AppAudio),
            Task::run(apps::replay_stream(), Message::Replay),
            Task::run(koon_core::dbus::shell::reload_stream(), |()| {
                Message::ReloadConfig
            }),
            Task::run(koon_core::perf::stream(), Message::Light),
            Task::run(ipc::listen(&IPC_NAME), Message::Ipc),
        ];
        (panel, Task::batch(tasks))
    }

    fn with(config: Config) -> Self {
        Panel {
            config,
            look: ShellLook::load(),
            locale: koon_core::locale::system_locale(),
            now: Local::now(),
            windows: Arc::default(),
            status: Status::default(),
            battery_warned: false,
            center: None,
            updates: 0,
            replay: false,
            qs: QuickSettings::default(),
            qs_popover: Popover::Closed,
            qs_refresh: None,
            tray: Tray::default(),
            osd: Osd::default(),
            last_live_apply: Instant::now(),
            workspaces: Arc::default(),
            workspace_control: None,
            workspace: 0,
            clock: None,
            title_bars_checked: false,
            volume_poll: None,
        }
    }

    /// (Re)starts the streams that the config changes.
    fn follow_config(&mut self) -> Task<Message> {
        let panel = &self.config.panel;
        let mut tasks = Vec::new();
        let precision = Precision::of(&panel.clock_format);
        if self.clock.as_ref().is_none_or(|(p, _)| *p != precision) {
            let (task, job) = Task::job(clock::stream(precision), Message::Clock);
            self.clock = Some((precision, job));
            tasks.push(task);
        }
        // Only without `pactl`; everything else reports its own changes.
        let poll = Duration::from_secs(panel.status_interval_secs.max(1));
        if self.volume_poll.as_ref().is_none_or(|(p, _)| *p != poll) {
            let (task, job) = Task::job(audio::stream(poll), Message::Volume);
            self.volume_poll = Some((poll, job));
            tasks.push(task);
        }
        Task::batch(tasks)
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Clock(now) => {
                self.now = now;
                Task::none()
            }
            Message::Finished => Task::none(),
            Message::Look(look) => {
                let repaint = self.look.palette != look.palette || self.look.mode != look.mode;
                self.look = *look;
                // Wayfire paints the title bars; writes nothing if they fit.
                if repaint || !std::mem::replace(&mut self.title_bars_checked, true) {
                    Task::perform(koon_core::perf::sync_compositor(), Message::Done)
                } else {
                    Task::none()
                }
            }
            Message::Workspace(WorkspaceEvent::Ready(control)) => {
                self.workspace_control = Some(control);
                Task::none()
            }
            Message::Workspace(WorkspaceEvent::Changed(list)) => {
                if let Some(active) = list.iter().position(|w| w.active) {
                    self.workspace = active;
                }
                self.workspaces = list;
                Task::none()
            }
            Message::Workspace(WorkspaceEvent::Unavailable(reason)) => {
                log::info!("workspace pills hidden: {reason}");
                Task::none()
            }
            Message::WorkspaceActivate(id) => {
                if let Some(control) = &self.workspace_control {
                    control.activate(id);
                }
                Task::none()
            }
            Message::Volume(volume) => {
                self.set_volume(volume);
                Task::none()
            }
            Message::Network(network) => {
                self.status.network = Some(network);
                Task::none()
            }
            Message::Battery(battery) => {
                self.status.battery = battery;
                if battery::should_warn(battery, &mut self.battery_warned) {
                    let percent = battery.map_or(0, |b| b.percent);
                    return Task::perform(battery::notify_low(percent), |()| Message::Finished);
                }
                Task::none()
            }
            Message::Toplevel(ToplevelEvent::Changed(windows)) => {
                self.windows = windows;
                Task::none()
            }
            Message::Toplevel(ToplevelEvent::Unavailable(reason)) => {
                log::warn!("active window title disabled: {reason}");
                Task::none()
            }
            Message::Toplevel(ToplevelEvent::Ready(_)) => Task::none(),
            Message::OpenLauncher => {
                if let Err(err) = koon_core::launch::spawn_shell("koon-launcher", None) {
                    log::error!("cannot start koon-launcher: {err}");
                }
                Task::none()
            }
            Message::VolumeScroll(up) => self.run_command(if up {
                Command::VolumeUp
            } else {
                Command::VolumeDown
            }),
            Message::Bell => Task::perform(notify_center::toggle_drawer(), Message::Done),
            Message::ReloadConfig => {
                log::info!("reloading config");
                self.config = Config::load();
                // Kōon Settings may have changed the time zone, which the clock
                // would otherwise show only at the next minute.
                self.clock = None;
                // `[appearance].blur` may have changed; writes nothing if not.
                let compositor = Task::perform(koon_core::perf::sync_compositor(), Message::Done);
                Task::batch([self.follow_config(), compositor])
            }
            Message::Light(on) => {
                log::info!("light mode {}", if on { "on" } else { "off" });
                // The panel is the one long-running component that owns the
                // compositor side: blur and window animations off / back.
                Task::perform(koon_core::perf::sync_compositor(), Message::Done)
            }
            Message::Center(center) => {
                self.center = center;
                self.qs.set_center(center);
                Task::none()
            }
            Message::Perf(perf) => {
                self.qs.set_perf(perf);
                Task::none()
            }
            Message::Updates(count) => {
                if let Some(count) = count {
                    self.updates = count;
                }
                Task::none()
            }
            Message::AppAudio(audio) => {
                self.apply_app_audio(audio);
                Task::none()
            }
            Message::Replay(active) => {
                self.replay = active.unwrap_or(false);
                Task::none()
            }
            Message::Launch(program) => {
                if let Err(err) = koon_core::launch::spawn_shell(program, None) {
                    log::error!("cannot start {program}: {err}");
                }
                self.close_popovers()
            }
            Message::Ipc(line) => match Command::parse(&line) {
                Some(cmd) => self.run_command(cmd),
                None => {
                    log::warn!("unknown panel command: {line}");
                    Task::none()
                }
            },
            Message::Osd(kind, level, muted) => {
                let Some(level) = level else {
                    return Task::none();
                };
                match kind {
                    OsdKind::Volume => self.set_volume(Some(Volume {
                        percent: level,
                        muted,
                    })),
                    OsdKind::Brightness => self.qs.set_brightness(level),
                }
                self.show_osd(kind, level, muted)
            }
            Message::OsdTimeout(generation) => self.osd_timeout(generation),
            Message::OsdGone => {
                self.osd.popover.gone();
                Task::none()
            }
            Message::Done(result) => {
                if let Err(err) = result {
                    log::warn!("{err}");
                }
                Task::done(Message::QsRefresh)
            }
            Message::ClosePopovers => self.close_popovers(),
            Message::PopoversLost => {
                self.osd.popover = Popover::Closed;
                // Its message comes too late for these.
                let task = self.close_popovers();
                self.tray.gone();
                self.quick_settings_gone();
                task
            }
            Message::Lost => Task::exit(),
            message @ (Message::Tray(_)
            | Message::TrayActivate(_)
            | Message::TrayActivated(..)
            | Message::TraySecondary(_)
            | Message::TrayMenuOpen(_)
            | Message::TrayMenuLoaded(..)
            | Message::TrayMenuClick(_)
            | Message::TrayMenuGone) => self.update_tray(message),
            message => self.update_quick_settings(message),
        }
    }

    fn close_popovers(&mut self) -> Task<Message> {
        Task::batch([self.close_quick_settings(), self.close_tray_menu()])
    }

    /// Execute a media-key style command and show the OSD for it.
    fn run_command(&mut self, cmd: Command) -> Task<Message> {
        let step = self.config.osd.step.clamp(1, 50) as i8;
        match cmd {
            Command::QuickSettings => self.toggle_quick_settings(),
            Command::Notifications => Task::done(Message::Bell),
            Command::ReloadConfig => Task::done(Message::ReloadConfig),
            cmd => Task::perform(ctl::execute(cmd, step), |(kind, level, muted)| {
                Message::Osd(kind, level, muted)
            }),
        }
    }

    /// A new output volume from whoever noticed first. The open Quick
    /// Settings slider glides there, except while the user drags it.
    fn set_volume(&mut self, volume: Option<Volume>) {
        // A query that fails once doesn't mean the output is gone.
        if volume.is_none() {
            return;
        }
        self.status.volume = volume;
        if self.qs.volume_drag_idle() {
            self.qs.set_volume(volume);
        }
    }

    /// Volume, mute and EQ state from koon-audio. A slider being dragged
    /// keeps its own value.
    fn apply_app_audio(&mut self, audio: Option<apps::Audio>) {
        self.qs.set_eq(audio.is_some_and(|a| a.eq_enabled));
        let Some(audio) = audio else {
            return;
        };
        if !self.qs.volume_drag_idle() {
            return;
        }
        self.set_volume(Some(Volume {
            percent: audio.volume.min(150) as u8,
            muted: audio.muted,
        }));
    }

    // -----------------------------------------------------------------------
    // Bar
    // -----------------------------------------------------------------------

    fn sync_bar(&self, ui: &BarWindow) {
        apply_look(ui, &self.look);
        let panel = &self.config.panel;
        let scale = ui.window().scale_factor();

        ui.set_show_workspaces(panel.show_workspaces && self.workspaces.len() > 1);
        let workspaces = self.workspaces.iter().map(|w| Workspace {
            id: w.id.cast_signed(),
            name: w.name.as_str().into(),
            urgent: w.urgent,
        });
        ui.set_workspaces(refreshed(ui.get_workspaces(), workspaces.collect()));
        ui.set_current_workspace(self.workspace as i32);
        ui.set_workspace_active(self.workspaces.iter().any(|w| w.active));
        let active = self.windows.iter().find(|w| w.activated);
        ui.set_window_title(match active {
            Some(w) if !w.title.is_empty() => truncate(&w.title, TITLE_MAX_CHARS).into(),
            Some(w) => w.app_id.as_str().into(),
            None => strings::DESKTOP.into(),
        });
        ui.set_title_faint(active.is_none());

        let date = self.now.format_localized(&panel.date_format, self.locale);
        ui.set_date(if panel.show_date {
            date.to_string().into()
        } else {
            SharedString::new()
        });
        let time = self.now.format(&panel.clock_format).to_string();
        ui.set_time(refreshed(ui.get_time(), characters(&time)));
        ui.set_time_text(time.into());

        ui.set_recording(self.replay);
        let tray = if panel.show_tray {
            self.tray.icons(scale)
        } else {
            Vec::new()
        };
        ui.set_tray(refreshed(ui.get_tray(), tray));
        ui.set_updates(match self.updates {
            0 => SharedString::new(),
            count => count.to_string().into(),
        });
        let perf = self.qs.perf();
        ui.set_show_perf(perf.is_some());
        ui.set_perf(perf.map(perf_badge).unwrap_or_default());
        ui.set_show_bell(self.center.is_some());
        ui.set_bell(self.center.map(bell).unwrap_or_default());
        ui.set_system(refreshed(ui.get_system(), self.system_glyphs()));
        ui.set_system_open(self.qs_popover.is_open());
    }

    /// Network, volume and battery at a glance.
    fn system_glyphs(&self) -> Vec<Glyph> {
        let panel = &self.config.panel;
        let status = &self.status;
        let mut items = Vec::new();
        if panel.show_network
            && let Some(network) = &status.network
        {
            let (icon, kind) = match network {
                NetworkStatus::Wifi { strength, .. } => (symbolic::wifi(*strength), Kind::Idle),
                NetworkStatus::Wired { .. } | NetworkStatus::Other { .. } => {
                    (symbolic::ETHERNET, Kind::Idle)
                }
                NetworkStatus::Disconnected => (symbolic::OFFLINE, Kind::Warn),
                NetworkStatus::Unknown => (symbolic::OFFLINE, Kind::Idle),
            };
            items.push(Glyph {
                icon: glyph(icon),
                kind,
                faint: *network == NetworkStatus::Unknown,
                ..Glyph::default()
            });
        }
        if panel.show_volume
            && let Some(volume) = status.volume
        {
            items.push(Glyph {
                icon: glyph(volume_icon(volume.muted)),
                faint: volume.muted,
                ..Glyph::default()
            });
            if self.qs.eq() {
                items.push(Glyph {
                    text: strings::EQ.into(),
                    kind: Kind::Info,
                    ..Glyph::default()
                });
            }
        }
        if let Some(battery) = status.battery {
            let (icon, kind) = battery_look(battery);
            items.push(Glyph {
                icon: glyph(icon),
                text: if panel.show_battery_percent {
                    format!("{}%", battery.percent).into()
                } else {
                    SharedString::new()
                },
                kind,
                ..Glyph::default()
            });
        }
        // Quick Settings must stay reachable with everything switched off.
        if items.is_empty() {
            items.push(Glyph {
                icon: glyph(symbolic::SETTINGS),
                ..Glyph::default()
            });
        }
        items
    }
}

/// Bell for the notification drawer; hidden unless koon-notify runs.
/// Struck through while Do Not Disturb is on.
fn bell(center: CenterState) -> Glyph {
    let (icon, kind) = match center {
        CenterState { dnd: true, .. } => (symbolic::BELL_OFF, Kind::Idle),
        CenterState { count: 0, .. } => (symbolic::BELL, Kind::Idle),
        _ => (symbolic::BELL, Kind::Info),
    };
    let count = match center.count {
        0 => SharedString::new(),
        count => count.to_string().into(),
    };
    Glyph {
        icon: glyph(icon),
        text: count,
        kind,
        faint: false,
    }
}

/// Power profile and GPU mode from koon-perf, in the warning colour while a
/// GPU switch waits for a logout or reboot.
fn perf_badge(perf: &apps::Perf) -> Glyph {
    let icon = if perf.profile == Some(PowerProfile::PowerSaver) {
        symbolic::LEAF
    } else {
        symbolic::GAUGE
    };
    let label = [perf.profile.map(PowerProfile::label), perf.gpu.as_deref()];
    let label: Vec<&str> = label.into_iter().flatten().collect();
    Glyph {
        icon: glyph(icon),
        text: label.join(" · ").into(),
        kind: if perf.action_required {
            Kind::Warn
        } else {
            Kind::Idle
        },
        faint: false,
    }
}

pub(crate) fn volume_icon(muted: bool) -> &'static [u8] {
    if muted {
        symbolic::VOLUME_MUTED
    } else {
        symbolic::VOLUME
    }
}

/// Icon and colour for a battery level.
pub(crate) fn battery_look(battery: Battery) -> (&'static [u8], Kind) {
    let kind = match battery.percent {
        _ if battery.charging => Kind::Ok,
        0..=15 => Kind::Err,
        16..=30 => Kind::Warn,
        _ => Kind::Idle,
    };
    (symbolic::battery(battery.percent, battery.charging), kind)
}

fn bar_window(dispatch: &Dispatch<Message>) -> Result<BarWindow, PlatformError> {
    let ui = BarWindow::new()?;
    ui.set_logo(glyph(symbolic::LOGO));
    ui.set_logo_label(strings::LAUNCHER.into());
    ui.set_recording_label(strings::RECORDING.into());
    ui.set_updates_label(strings::UPDATES.into());
    ui.set_perf_label(strings::PERFORMANCE.into());
    ui.set_bell_label(strings::NOTIFICATIONS.into());
    ui.set_system_label(strings::QUICK_SETTINGS.into());
    connect!(ui, dispatch, {
        on_open_launcher() => Message::OpenLauncher,
        on_activate_workspace(id) => Message::WorkspaceActivate(id.cast_unsigned()),
        on_open_recorder() => Message::Launch("koon-capture"),
        on_open_updates() => Message::Launch("koon-hub"),
        on_open_perf() => Message::Launch("koon-perf"),
        on_open_notifications() => Message::Bell,
        on_open_quick_settings() => Message::ToggleQuickSettings,
        on_scroll_volume(up) => Message::VolumeScroll(up),
        on_tray_clicked(key) => Message::TrayActivate(key.into()),
        on_tray_middle_clicked(key) => Message::TraySecondary(key.into()),
        on_tray_right_clicked(key) => Message::TrayMenuOpen(key.into()),
    });
    Ok(ui)
}

fn catcher_window(dispatch: &Dispatch<Message>) -> Result<CatcherWindow, PlatformError> {
    let ui = CatcherWindow::new()?;
    connect!(ui, dispatch, { on_leave() => Message::ClosePopovers });
    Ok(ui)
}

#[cfg(test)]
pub(crate) mod tests {
    use koon_core::workspace::Workspace;
    use koon_m3::App;
    use koon_m3::testing::Ui;

    use super::*;

    pub(crate) struct Bar(pub Panel);

    impl App for Bar {
        type Message = Message;
        type Window = BarWindow;

        fn update(&mut self, message: Message) -> Task<Message> {
            self.0.update(message)
        }

        fn sync(&self, ui: &BarWindow) {
            self.0.sync_bar(ui);
        }
    }

    pub fn panel() -> Panel {
        Panel::with(Config::default())
    }

    pub fn bar(panel: Panel) -> Ui<Bar> {
        Ui::new(Bar(panel), |_, dispatch| bar_window(&dispatch))
    }

    fn workspaces(active: Option<usize>, count: usize) -> Message {
        let list = (0..count).map(|i| Workspace {
            id: 10 + i as u32,
            name: format!("Workspace {}", i + 1),
            active: active == Some(i),
            urgent: i == 3,
            hidden: false,
            coordinates: Vec::new(),
        });
        Message::Workspace(WorkspaceEvent::Changed(Arc::new(list.collect())))
    }

    #[test]
    fn the_bar_shows_what_is_there() {
        let mut ui = bar(panel());
        for absent in [
            "Performance",
            "Notifications",
            "Updates available",
            "Workspace 1",
        ] {
            assert!(!ui.shows(absent), "{absent}");
        }
        assert_eq!(ui.window.get_window_title(), "Desktop");
        ui.send(workspaces(Some(1), 4));
        ui.send(Message::Center(Some(CenterState {
            dnd: false,
            count: 3,
        })));
        ui.send(Message::Updates(Some(12)));
        ui.send(Message::Updates(None));
        ui.send(Message::Replay(Some(true)));
        ui.send(Message::AppAudio(Some(apps::Audio {
            volume: 130,
            muted: false,
            eq_enabled: true,
        })));
        ui.send(Message::Network(NetworkStatus::Wifi {
            ssid: "Home".into(),
            strength: 80,
        }));
        ui.send(Message::Perf(Some(apps::Perf {
            profile: Some(PowerProfile::PowerSaver),
            gpu: Some("Hybrid".into()),
            action_required: false,
        })));
        ui.app.0.status.battery = Some(Battery {
            percent: 24,
            charging: false,
        });
        ui.sync();
        ui.shot("bar", 1280.0, HEIGHT as f32);
        assert!(matches!(
            ui.press("Workspace 3")[..],
            [Message::WorkspaceActivate(12)]
        ));
        assert!(matches!(
            ui.press("Updates available")[..],
            [Message::Launch("koon-hub")]
        ));
        assert!(matches!(
            ui.press("Performance")[..],
            [Message::Launch("koon-perf")]
        ));
        assert!(matches!(ui.press("Notifications")[..], [Message::Bell]));
        ui.click("Quick Settings");
        assert!(ui.window.get_system_open());
    }

    #[test]
    fn the_pill_stays_where_the_last_active_workspace_was() {
        let mut ui = bar(panel());
        ui.send(workspaces(Some(2), 3));
        ui.send(workspaces(None, 3));
        assert_eq!(ui.window.get_current_workspace(), 2);
        assert!(!ui.window.get_workspace_active());
        ui.send(workspaces(Some(0), 1));
        assert!(!ui.shows("Workspace 1"), "one alone says nothing");
    }

    #[test]
    fn quick_settings_stay_reachable() {
        let mut config = Config::default();
        config.panel.show_network = false;
        config.panel.show_volume = false;
        let mut ui = bar(Panel::with(config));
        let glyphs = |ui: &Ui<Bar>| ui.app.0.system_glyphs().len();
        ui.send(Message::Volume(Some(Volume {
            percent: 40,
            muted: false,
        })));
        assert_eq!(glyphs(&ui), 1, "a picture of settings");
        ui.click("Quick Settings");
        assert!(ui.app.0.qs_popover.is_open());
    }

    #[test]
    fn only_one_popover_is_open() {
        let mut panel = panel();
        let _ = panel.update(Message::ToggleQuickSettings);
        assert!(panel.qs_popover.is_open() && panel.qs_refresh.is_some());
        panel.tray.popover.open();
        let _ = panel.update(Message::ClosePopovers);
        assert!(!panel.qs_popover.is_open() && !panel.tray.popover.is_open());
        assert!(
            panel.qs_refresh.is_none(),
            "nothing is read while it is closed"
        );
        let _ = panel.update(Message::ToggleQuickSettings);
        let _ = panel.update(Message::PopoversLost);
        assert!(!panel.qs_popover.is_shown());
    }

    #[test]
    fn a_failed_volume_query_changes_nothing() {
        let mut panel = panel();
        let volume = Volume {
            percent: 40,
            muted: true,
        };
        panel.set_volume(Some(volume));
        panel.set_volume(None);
        assert_eq!(panel.status.volume, Some(volume));
    }

    #[test]
    fn an_output_can_be_named() {
        let args =
            |args: &[&str]| output(&args.iter().map(ToString::to_string).collect::<Vec<_>>());
        assert_eq!(
            args(&["--output", "DP-1"]),
            OutputChoice::Named("DP-1".into())
        );
        assert_eq!(args(&["--output"]), OutputChoice::Active);
        assert_eq!(args(&[]), OutputChoice::Active);
    }
}
