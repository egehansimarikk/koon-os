//! koon-panel: the bar of each screen, and the surfaces it opens.
//!
//! The bar ([`bar`]) lies along any edge: at its start the left sidebar and the
//! focused window, in the middle what the computer is busy with, what plays, the
//! workspaces and the clock, at its end the tray ([`tray`]) and the state of the
//! computer, which opens the right sidebar. A turn of the wheel changes the
//! brightness on the one side and the volume on the other.
//!
//! The koon-apps services ([`koon_core::dbus::apps`]) add a recording dot
//! (replay buffer), the pending update count and a power profile / GPU mode
//! badge. Clicking a dot or badge opens its app.
//!
//! What can report its changes is not asked: the clock ticks when its text
//! changes ([`koon_core::clock`]), and volume, network, battery, tray,
//! notifications, workspaces and the window title arrive as events. Only the
//! load of the processor and the memory is read every few seconds.
//!
//! The panel owns many layer surfaces ([`koon_wayland`]): the bars, the views
//! over the windows ([`views`]), what lies on the wallpaper ([`desktop`]),
//! popovers with a shared transparent click-catcher behind them, and the
//! volume/brightness OSD. Each exists only while it is seen.
//!
//! `koon-panel --ctl <command>` forwards a command to the running panel
//! (media keys in `settings.ini` use it); see [`ctl`].

mod bar;
mod controls;
mod corners;
mod ctl;
mod deck;
mod desktop;
mod links;
mod osd;
mod osk;
mod overlay;
mod programs;
mod tools;
mod tray;
mod views;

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
use koon_m3::{Dispatch, Job, Program, Task};
use koon_wayland::{
    Anchor, InputRegion, KeyboardInteractivity, Layer, LayerOptions, LayerWindow, Length, Margin,
    OutputChoice, Shell,
};
use slint::{ComponentHandle, PlatformError, SharedString};

use controls::{Controls, Snapshot};
use ctl::Command;
use osd::{Osd, OsdKind};
use tray::Tray;
use views::{View, Views};

slint::include_modules!();
koon_core::ui_bindings!();
koon_core::note_bindings!();

const TITLE_MAX_CHARS: usize = 72;
/// Between a popover and the bar or the edge of the screen.
const POPOVER_MARGIN: i32 = 8;
/// Width of a sidebar with the gap beside it.
const SIDEBAR: u32 = 460;
pub(crate) const IPC_NAME: &str = "panel";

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
    bars: bar::Bars,
    deck: LayerWindow<DeckWindow>,
    current_view: String,
    shell: Shell,
    dispatch: Dispatch<Message>,
    desktops: desktop::Desktops,
    corners: corners::Corners,
    overview: LayerWindow<OverviewWindow>,
    task_view: LayerWindow<TaskViewWindow>,
    session: LayerWindow<SessionWindow>,
    waffle_session: LayerWindow<WaffleSessionWindow>,
    cheatsheet: LayerWindow<CheatsheetWindow>,
    sidebar_left: LayerWindow<SidebarLeftWindow>,
    sidebar_right: LayerWindow<SidebarRightWindow>,
    action_center: LayerWindow<ActionCenterWindow>,
    notification_center: LayerWindow<NotificationCenterWindow>,
    start: LayerWindow<StartWindow>,
    media: LayerWindow<MediaWindow>,
    wallpapers: LayerWindow<WallpaperWindow>,
    osk: LayerWindow<OskWindow>,
    overlay: LayerWindow<OverlayWindow>,
    /// Transparent, behind a popover: closes it on outside clicks. Exclusive
    /// zone 0 keeps it clear of the panel and dock, which stay usable.
    catcher: LayerWindow<CatcherWindow>,
    tray_menu: LayerWindow<TrayMenuWindow>,
    osd: LayerWindow<OsdWindow>,
}

impl Surfaces {
    fn open(
        shell: &Shell,
        dispatch: &Dispatch<Message>,
        output: OutputChoice,
    ) -> Result<(Self, Task<Message>), PlatformError> {
        let (panel, task) = Panel::new();
        let catcher = LayerOptions {
            anchor: Anchor::TOP | Anchor::LEFT | Anchor::RIGHT | Anchor::BOTTOM,
            width: Length::Fill,
            height: Length::Fill,
            ..LayerOptions::new("koon-panel-catcher")
        };
        // Its card has a gap of its own on the outer side, where it slides out.
        let sidebar = |side, namespace| LayerOptions {
            layer: Layer::Overlay,
            anchor: Anchor::TOP | Anchor::BOTTOM | side,
            width: Length::Px(SIDEBAR),
            height: Length::Fill,
            ..LayerOptions::new(namespace)
        };
        // Beside the bar, whose edge they come out of.
        let center = |namespace, width| LayerOptions {
            exclusive_zone: 0,
            width: Length::Px(width),
            ..sidebar(Anchor::RIGHT, namespace)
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
            current_view: String::new(),
            deck: shell.layer(LayerOptions::overlay("koon-overview"), || {
                deck::window(dispatch)
            })?,
            shell: shell.clone(),
            dispatch: dispatch.clone(),
            desktops: desktop::Desktops::new(),
            corners: corners::Corners::new(),
            overview: shell.layer(LayerOptions::overlay("koon-overview"), || {
                views::overview::window(dispatch)
            })?,
            task_view: shell.layer(LayerOptions::overlay("koon-task-view"), || {
                views::task_view::window(dispatch)
            })?,
            session: shell.layer(LayerOptions::overlay("koon-session"), || {
                views::session::window(dispatch)
            })?,
            waffle_session: shell.layer(LayerOptions::overlay("koon-session"), || {
                views::session::waffle_window(dispatch)
            })?,
            cheatsheet: shell.layer(LayerOptions::overlay("koon-cheatsheet"), || {
                views::cheatsheet::window(dispatch)
            })?,
            wallpapers: shell.layer(
                LayerOptions {
                    // Beside the bar and the dock.
                    exclusive_zone: 0,
                    ..LayerOptions::overlay("koon-wallpaper-selector")
                },
                || views::wallpapers::window(dispatch),
            )?,
            sidebar_left: shell.layer(sidebar(Anchor::LEFT, "koon-sidebar-left"), || {
                views::sidebar_left::window(dispatch)
            })?,
            sidebar_right: shell.layer(sidebar(Anchor::RIGHT, "koon-sidebar-right"), || {
                views::sidebar_right::window(dispatch)
            })?,
            action_center: shell.layer(center("koon-action-center", 384), || {
                views::action_center::window(dispatch)
            })?,
            notification_center: shell.layer(center("koon-notification-center", 360), || {
                views::notification_center::window(dispatch)
            })?,
            start: shell.layer(
                LayerOptions {
                    anchor: Anchor::TOP | Anchor::BOTTOM,
                    ..center("koon-start", 856)
                },
                || views::start::window(dispatch),
            )?,
            media: shell.layer(
                LayerOptions {
                    layer: Layer::Overlay,
                    keyboard: KeyboardInteractivity::OnDemand,
                    ..LayerOptions::new("koon-media")
                },
                || views::media::window(dispatch),
            )?,
            osk: shell.layer(
                LayerOptions {
                    layer: Layer::Overlay,
                    anchor: Anchor::BOTTOM,
                    ..LayerOptions::new("koon-osk")
                },
                || osk::window(dispatch),
            )?,
            overlay: shell.layer(
                LayerOptions {
                    layer: Layer::Overlay,
                    ..LayerOptions::overlay("koon-overlay")
                },
                || overlay::window(dispatch),
            )?,
            bars: bar::Bars::new(shell, dispatch, output)?,
            catcher: shell.layer(catcher, || catcher_window(dispatch))?,
            tray_menu: shell.layer(popover("koon-tray-menu"), || tray::menu_window(dispatch))?,
            osd: shell.layer(osd::options(), || osd::window(dispatch))?,
            panel,
        };
        // Only with their screen, so they go at once.
        let send = dispatch.clone();
        let lost = move || send.send(Message::PopoversLost);
        surfaces.tray_menu.on_closed(lost.clone());
        surfaces.sidebar_left.on_closed(lost.clone());
        surfaces.sidebar_right.on_closed(lost.clone());
        surfaces.action_center.on_closed(lost.clone());
        surfaces.notification_center.on_closed(lost.clone());
        surfaces.start.on_closed(lost.clone());
        surfaces.media.on_closed(lost.clone());
        surfaces.osd.on_closed(lost);
        let (send, screens) = (dispatch.clone(), shell.clone());
        let outputs = move || {
            send.send(Message::Desktop(desktop::Event::Screens(
                desktop::Screen::all(&screens),
            )));
        };
        outputs();
        shell.on_outputs_changed(outputs);
        surfaces.sync();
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
        let opts = &panel.config.impulse;
        let waffle = opts.waffle();
        self.bars.sync(&self.shell, &self.dispatch, panel);
        self.desktops.sync(&self.shell, &self.dispatch, panel);
        self.corners.sync(&self.shell, &self.dispatch, panel);
        let name = panel.deck.view.as_str();
        let switched = self.current_view != name;
        present(
            &self.deck,
            !name.is_empty(),
            |ui| {
                panel.sync_deck(ui);
                if switched {
                    ui.invoke_opening();
                }
            },
            |_| {},
        );
        if switched {
            name.clone_into(&mut self.current_view);
        }
        present(
            &self.overview,
            panel.views.is_open(View::Overview) && !waffle,
            |ui| panel.sync_overview(ui),
            |ui| ui.invoke_opening(),
        );
        present(
            &self.task_view,
            panel.views.is_open(View::Overview) && waffle,
            |ui| panel.sync_task_view(ui),
            |ui| ui.invoke_opening(),
        );
        present(
            &self.session,
            panel.views.is_open(View::Session) && !waffle,
            |ui| panel.sync_session(ui),
            |ui| ui.invoke_opening(),
        );
        present(
            &self.waffle_session,
            panel.views.is_open(View::Session) && waffle,
            |ui| panel.sync_waffle_session(ui),
            |ui| ui.invoke_opening(),
        );
        present(
            &self.cheatsheet,
            panel.views.is_open(View::Cheatsheet),
            |ui| panel.sync_cheatsheet(ui),
            |ui| ui.invoke_opening(),
        );
        let left = &panel.views.sidebar_left;
        self.sidebar_left.update(|options| {
            options.width = Length::Px(left.width());
            options.exclusive_zone = if left.pinned && left.is_open() {
                left.width() as i32
            } else {
                0
            };
        });
        present_popover(
            &self.sidebar_left,
            &left.popover,
            |ui| panel.sync_sidebar_left(ui),
            |ui| ui.invoke_opening(),
        );
        present_popover(
            &self.sidebar_right,
            &panel.views.sidebar_right.popover,
            |ui| panel.sync_sidebar_right(ui),
            |ui| ui.invoke_opening(),
        );
        present_popover(
            &self.action_center,
            &panel.views.action_center.popover,
            |ui| panel.sync_action_center(ui),
            |ui| ui.invoke_opening(),
        );
        present_popover(
            &self.notification_center,
            &panel.views.notification_center.popover,
            |ui| panel.sync_notification_center(ui),
            |ui| ui.invoke_opening(),
        );
        let aside = opts.enabled("waffles.bar.leftAlignApps");
        self.start.update(|options| {
            options.anchor.set(Anchor::LEFT, aside);
        });
        present_popover(
            &self.start,
            &panel.views.start.popover,
            |ui| panel.sync_start(ui),
            |ui| ui.invoke_opening(),
        );
        // Beside the middle of the bar, where what plays is shown.
        if let Some(place) = panel.media_place() {
            let along = if bar::Edge::of(opts).vertical {
                480
            } else {
                440
            };
            let (anchor, mut margin, _) = panel.beside_bar(&place, along);
            // It has a margin of its own.
            for side in [
                &mut margin.top,
                &mut margin.bottom,
                &mut margin.left,
                &mut margin.right,
            ] {
                *side = (*side - 5).max(0);
            }
            self.media.update(|options| {
                options.anchor = anchor;
                options.margin = margin;
                options.exclusive_zone = -1;
                options.output = OutputChoice::Named(place.screen.clone());
            });
        }
        present(
            &self.media,
            panel.views.is_open(View::Media),
            |ui| panel.sync_media(ui),
            |ui| ui.invoke_opening(),
        );
        present(
            &self.wallpapers,
            panel.views.is_open(View::Wallpapers),
            |ui| panel.sync_wallpapers(ui),
            |ui| ui.invoke_opening(),
        );
        self.osk.update(|options| {
            options.exclusive_zone = if panel.osk.pinned && panel.osk.is_open() {
                panel.osk.height() + 5
            } else {
                0
            };
        });
        present(
            &self.osk,
            panel.osk.is_open(),
            |ui| panel.sync_osk(ui),
            |ui| ui.invoke_opening(),
        );
        self.overlay.update(|options| {
            options.keyboard = panel.overlay.keyboard();
            options.input = panel.overlay_input();
        });
        present(
            &self.overlay,
            panel.overlay.is_shown(),
            |ui| panel.sync_overlay(ui),
            |ui| ui.invoke_opening(),
        );
        let any = panel.views.is_open(View::Media)
            || panel.tray.popover.is_open()
            || panel.bar.takes_clicks()
            || panel.views.is_open(View::SidebarLeft) && !left.pinned
            || panel.views.is_open(View::Start)
            || panel.views.shows_day();
        present(&self.catcher, any, |_| {}, |_| {});
        let menu = &panel.tray.popover;
        if let Some(place) = &panel.bar.menu {
            let (anchor, margin, _) = panel.beside_bar(place, tray::MENU);
            self.tray_menu.update(|options| {
                options.anchor = anchor;
                options.margin = margin;
                options.exclusive_zone = -1;
                options.output = OutputChoice::Named(place.screen.clone());
            });
        }
        let sync = |ui: &TrayMenuWindow| panel.sync_tray_menu(ui);
        present_popover(&self.tray_menu, menu, sync, |_| {});
        self.osd.update(|options| osd::place(opts, options));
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
    Deck(deck::Event),
    View(views::Event),
    Tool(tools::Tool),
    Osk(osk::Event),
    Overlay(overlay::Event),
    Recorder,
    Usage(koon_core::usage::Usage),
    Bar(bar::Event),
    Programs(programs::Event),
    DeckUtility(String),
    Clock(DateTime<Local>),
    /// A system call finished and there is nothing left to do.
    Finished,
    Look(Box<ShellLook>),
    Network(NetworkStatus),
    Battery(Option<Battery>),
    Toplevel(ToplevelEvent),
    /// Mouse wheel over the system capsule; `true` is up.
    VolumeScroll(bool),
    Desktop(desktop::Event),
    Corner(corners::Event),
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
    Replay(Option<bool>),
    /// Start a koon-apps program and close the popovers.
    Launch(&'static str),
    /// Kōon DSP, or what there is instead.
    OpenAudio,
    Ipc(String),
    /// Result of a key command: show the OSD with the new level.
    Osd(OsdKind, Option<u8>, bool),
    OsdTimeout(u64),
    /// The pointer came onto it.
    OsdLeave,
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

    // Quick Settings
    QsRefresh,
    QsSnapshot(Box<Snapshot>),
    QsArt(Art),
    QsBack,
    VolumeDrag(u8),
    VolumeRelease,
    ToggleMute,
    BrightnessDrag(u8),
    BrightnessRelease,
    WifiToggle,
    WifiOpen,
    WifiList(Vec<AccessPoint>),
    WifiPick(String),
    /// Leave the one it is connected to.
    WifiLeave,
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
    Session(SessionAction),

    /// Fire-and-forget system call finished; log failures and refresh.
    Done(Result<(), String>),
}

pub(crate) struct Panel {
    deck: deck::Deck,
    desktop: desktop::Desktop,
    osk: osk::Osk,
    /// `koon-capture --record` is at work.
    recording: bool,
    overlay: overlay::Overlay,
    /// How busy the computer was, while something shows it.
    usage: koon_core::usage::History,
    usage_job: Option<(Duration, Job)>,
    views: Views,
    bar: bar::Bar,
    programs: programs::Programs,
    /// The bar was put away with a key.
    hidden: bool,
    config: Config,
    look: ShellLook,
    locale: Locale,
    now: DateTime<Local>,
    windows: Arc<Vec<Toplevel>>,
    status: Status,
    /// Latch for the low-battery notification.
    battery_warned: bool,
    critical_warned: bool,
    suspended: bool,
    /// The notification centre, followed live over D-Bus.
    center: Option<CenterState>,
    /// Pending updates; kept when koon-hub quits, as it only serves while
    /// its window is open.
    updates: u32,
    /// The instant replay buffer is recording.
    replay: bool,
    qs: Controls,
    tray: Tray,
    osd: Osd,
    last_live_apply: Instant,
    /// Streams that depend on the config, and on what in it.
    clock: Option<(Precision, Job)>,
    /// The compositor's title bars were compared with the palette once.
    title_bars_checked: bool,
    volume_poll: Option<(Duration, Job)>,
    player_poll: Option<(Duration, Job)>,
}

fn services_sound(
    o: &koon_core::impulse::Options,
    key: &str,
    event: &'static str,
) -> Task<Message> {
    if !o.enabled(key) {
        return Task::none();
    }
    let theme = o.text("sounds.theme").to_owned();
    Task::perform(
        async move {
            if theme
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
            {
                for extension in ["oga", "ogg", "wav"] {
                    let path = std::path::PathBuf::from(format!(
                        "/usr/share/sounds/{theme}/stereo/{event}.{extension}"
                    ));
                    if tokio::fs::try_exists(&path).await.unwrap_or(false) {
                        let _ = tokio::process::Command::new("pw-play")
                            .arg(path)
                            .kill_on_drop(true)
                            .status()
                            .await;
                        break;
                    }
                }
            }
        },
        |_| Message::Finished,
    )
}

impl Panel {
    fn new() -> (Self, Task<Message>) {
        let mut panel = Panel::with(Config::load());
        koon_core::locale::set_language(panel.config.impulse.text("language.ui"));
        panel.views.sidebar_right.timers = views::timers::load();
        let startup = if panel.config.impulse.enabled("osk.pinnedOnStartup") {
            panel.osk.pinned = true;
            Task::done(Message::Osk(osk::Event::Toggle))
        } else {
            Task::none()
        };
        let tasks = [
            startup,
            panel.follow_config(),
            panel.follow_timers(),
            Task::run(look::stream(), |look| Message::Look(Box::new(look))),
            Task::run(network::stream(), Message::Network),
            Task::run(battery::stream(), Message::Battery),
            Panel::load_overlay(),
            Task::run(toplevel::stream(), Message::Toplevel),
            bar::streams(),
            Task::run(koon_core::hyprland::screens::stream(), |states| {
                Message::Desktop(desktop::Event::States(states))
            }),
            Task::run(koon_core::dbus::tray::stream(), Message::Tray),
            Task::run(notify_center::stream(), Message::Center),
            // The panel before this one may have gone with its list open.
            views::quietly(notify_center::hold_popups(false)),
            Task::run(apps::perf_stream(), Message::Perf),
            Task::run(apps::updates_stream(), Message::Updates),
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
            deck: Default::default(),
            desktop: desktop::Desktop::default(),
            osk: osk::Osk::default(),
            views: Views::default(),
            bar: bar::Bar::default(),
            programs: programs::Programs::default(),
            hidden: false,
            config,
            look: ShellLook::load(),
            locale: koon_core::locale::system_locale(),
            now: Local::now(),
            windows: Arc::default(),
            status: Status::default(),
            battery_warned: false,
            critical_warned: false,
            suspended: false,
            center: None,
            updates: 0,
            replay: false,
            qs: Controls::default(),
            tray: Tray::default(),
            osd: Osd::default(),
            last_live_apply: Instant::now(),
            clock: None,
            title_bars_checked: false,
            volume_poll: None,
            player_poll: None,
            usage: koon_core::usage::History::default(),
            usage_job: None,
            recording: koon_core::services::is_recording(),
            overlay: overlay::Overlay::default(),
        }
    }

    /// (Re)starts the streams that the config changes.
    fn follow_config(&mut self) -> Task<Message> {
        let mut tasks = Vec::new();
        let options = self.config.impulse.clone();
        tasks.push(self.follow_overlay());
        tasks.push(self.follow_weather());
        tasks.push(self.follow_programs());
        tasks.push(self.refresh_scenery());
        let panel = &self.config.panel;
        let seconds = !options.waffle()
            && options.enabled("background.widgets.clock.enable")
            && !options.enabled("background.widgets.clock.showOnlyWhenLocked")
            && koon_core::clock_face::needs_seconds(&options, false);
        let precision = if options.enabled("time.secondPrecision") || seconds {
            Precision::Second
        } else {
            Precision::of(&panel.clock_format)
        };
        if self.clock.as_ref().is_none_or(|(p, _)| *p != precision) {
            let (task, job) = Task::job(clock::stream(precision), Message::Clock);
            self.clock = Some((precision, job));
            tasks.push(task);
        }
        // Only without `pactl`; everything else reports its own changes.
        let poll = Duration::from_secs(panel.status_interval_secs.max(1));
        if self.volume_poll.as_ref().is_none_or(|(p, _)| *p != poll) {
            let (task, job) = Task::job(audio::stream(poll), |levels| {
                Message::Bar(bar::Event::Levels(levels))
            });
            self.volume_poll = Some((poll, job));
            tasks.push(task);
        }
        let refresh = self.config.impulse.number("resources.updateInterval");
        let refresh = Duration::from_millis(refresh.clamp(1000., 60_000.) as u64);
        if self.player_poll.as_ref().is_none_or(|(p, _)| *p != refresh) {
            let players = koon_core::dbus::mpris::first_stream(refresh);
            let (task, job) = Task::job(players, |p| Message::Bar(bar::Event::Player(p)));
            self.player_poll = Some((refresh, job));
            tasks.push(task);
        }
        Task::batch(tasks)
    }

    /// Reads how busy the processor and the memory are while something shows it.
    fn follow_usage(&mut self) -> Task<Message> {
        let options = &self.config.impulse;
        let bar = !options.waffle() && !self.hidden;
        if !bar && !self.overlay.shows(overlay::Kind::Resources) {
            self.usage_job = None;
            return Task::none();
        }
        let interval = options.number("resources.updateInterval");
        let interval = Duration::from_millis(interval.clamp(1000., 60_000.) as u64);
        if self.usage_job.as_ref().map(|(i, _)| *i) == Some(interval) {
            return Task::none();
        }
        let (task, job) = Task::job(koon_core::usage::stream(interval), Message::Usage);
        self.usage_job = Some((interval, job));
        task
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Usage(usage) => {
                let length = self.config.impulse.number("resources.historyLength");
                self.usage.push(usage, length.clamp(2., 1000.) as usize);
                Task::none()
            }
            Message::Overlay(event) => self.update_overlay(event),
            Message::Deck(event) => self.deck_event(event),
            Message::View(event) => self.update_view(event),
            Message::Tool(tool) => self.use_tool(tool),
            Message::Osk(event) => self.update_osk(event),
            Message::Desktop(event) => self.update_desktop(event),
            Message::Corner(event) => self.update_corner(event),
            Message::DeckUtility(cmd) => match cmd.as_str() {
                "color" => self.use_tool(tools::Tool::Color),
                "capture" => Task::done(Message::Launch("koon-capture --region")),
                "record" => Task::done(Message::Recorder),
                "osk" => self.update_osk(osk::Event::Toggle),
                _ => self.deck_event(deck::Event::Action(deck::Action::Toggle(cmd))),
            },
            Message::Bar(event) => self.update_bar(event),
            Message::Programs(event) => self.update_programs(event),
            Message::Clock(now) => {
                self.now = now;
                self.views.tick(now, self.locale);
                Task::none()
            }
            Message::Finished => Task::none(),
            Message::Look(look) => {
                let repaint = self.look.palette != look.palette || self.look.mode != look.mode;
                self.look = *look;
                // The palette comes with a new wallpaper.
                let scenery = self.refresh_scenery();
                // Hyprland uses the palette for borders; writes nothing if they fit.
                if repaint || !std::mem::replace(&mut self.title_bars_checked, true) {
                    let borders = Task::perform(koon_core::perf::sync_compositor(), Message::Done);
                    Task::batch([scenery, borders])
                } else {
                    scenery
                }
            }
            Message::Network(network) => {
                self.status.network = Some(network);
                Task::none()
            }
            Message::Battery(battery) => {
                let previous = self.status.battery;
                self.status.battery = battery;
                let o = &self.config.impulse;
                let Some(bat) = battery else {
                    return Task::none();
                };
                let low = o.number("battery.low").clamp(1., 95.) as u8;
                let critical = (o.number("battery.critical") as u8).min(low);
                let full = o.number("battery.full") as u8;
                let suspend = (o.number("battery.suspend") as u8).min(critical);
                if bat.charging || bat.percent > suspend {
                    self.suspended = false;
                }
                if o.enabled("battery.automaticSuspend")
                    && !bat.charging
                    && bat.percent <= suspend
                    && !self.suspended
                {
                    self.suspended = true;
                    return Task::done(Message::Session(SessionAction::Suspend));
                }
                let warning = battery::warn_at(battery, &mut self.battery_warned, low, low + 5);
                let critical = battery::warn_at(
                    battery,
                    &mut self.critical_warned,
                    critical + 1,
                    critical + 5,
                );
                let full = bat.charging
                    && bat.percent >= full
                    && previous.is_some_and(|p| p.percent < full);
                if warning || critical || full {
                    let title = if critical {
                        "Battery critical"
                    } else if full {
                        "Battery charged"
                    } else {
                        "Battery low"
                    };
                    let icon = if full {
                        "battery-full-charged-symbolic"
                    } else {
                        "battery-caution-symbolic"
                    };
                    let sound = services_sound(
                        o,
                        "sounds.battery",
                        if full { "battery-full" } else { "battery-low" },
                    );
                    return Task::batch([
                        sound,
                        Task::perform(
                            async move {
                                notify_center::alert(icon, title, &format!("{}%", bat.percent))
                                    .await
                            },
                            |_| Message::Finished,
                        ),
                    ]);
                }
                Task::none()
            }
            Message::Toplevel(ToplevelEvent::Changed(windows)) => {
                self.windows = windows;
                let icons = self.read_window_icons();
                Task::batch([icons, self.refresh_overview()])
            }
            Message::Toplevel(ToplevelEvent::Unavailable(reason)) => {
                log::warn!("active window title disabled: {reason}");
                Task::none()
            }
            Message::Toplevel(ToplevelEvent::Ready(c)) => {
                self.deck.control = Some(c);
                Task::none()
            }
            Message::VolumeScroll(up) => self.run_command(if up {
                Command::VolumeUp
            } else {
                Command::VolumeDown
            }),
            Message::Bell => self.update_view(views::Event::Toggle(View::SidebarRight)),
            Message::ReloadConfig => {
                log::info!("reloading config");
                self.config = Config::load();
                koon_core::locale::set_language(self.config.impulse.text("language.ui"));
                // Kōon Settings may have changed the time zone, which the clock
                // would otherwise show only at the next minute.
                self.clock = None;
                // `[appearance].blur` may have changed; writes nothing if not.
                let compositor = Task::perform(koon_core::perf::sync_compositor(), Message::Done);
                Task::batch([self.follow_config(), self.follow_timers(), compositor])
            }
            Message::Light(on) => {
                log::info!("light mode {}", if on { "on" } else { "off" });
                // The panel is the one long-running component that owns the
                // compositor side: blur and window animations off / back.
                Task::perform(koon_core::perf::sync_compositor(), Message::Done)
            }
            Message::Center(center) => {
                self.center = center;
                let count = center.map_or(0, |c| c.count);
                if self.views.shows_day() || count < self.bar.seen() {
                    self.bar.see(center);
                }
                self.qs.set_center(center);
                self.notes_changed()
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
            // It ends a recording; the replay buffer is the app's.
            Message::Recorder if self.recording => tools::record("screen"),
            Message::Recorder => self.update(Message::Launch("koon-capture")),
            Message::Replay(active) => {
                self.replay = active.unwrap_or(false);
                Task::none()
            }
            Message::OpenAudio => match self.qs.audio_app() {
                Some(program) => self.update(Message::Launch(program)),
                None => Task::none(),
            },
            Message::Launch(program) => {
                if let Err(err) = koon_core::launch::spawn_shell(program, None) {
                    log::error!("cannot start {program}: {err}");
                }
                self.close_popovers()
            }
            Message::Ipc(line) => match Command::parse(&line) {
                Some(cmd) => self.run_command(cmd),
                None if line.starts_with("search ") => {
                    let text = line["search ".len()..].to_owned();
                    self.update_view(views::Event::Search(text))
                }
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
            Message::OsdLeave => self.osd_leave(),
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
            Message::ClosePopovers => Task::batch([self.close_view(), self.close_popovers()]),
            Message::PopoversLost => {
                self.osd.popover = Popover::Closed;
                // Its message comes too late for these.
                let task = Task::batch([self.close_view(), self.close_popovers()]);
                self.views.sidebar_left.popover = Popover::Closed;
                self.views.sidebar_right.popover = Popover::Closed;
                self.views.action_center.popover = Popover::Closed;
                self.views.notification_center.popover = Popover::Closed;
                self.views.start.popover = Popover::Closed;
                self.tray.gone();
                self.bar.lost();
                task
            }
            message @ (Message::Tray(_)
            | Message::TrayActivate(_)
            | Message::TrayActivated(..)
            | Message::TraySecondary(_)
            | Message::TrayMenuOpen(_)
            | Message::TrayMenuLoaded(..)
            | Message::TrayMenuClick(_)
            | Message::TrayMenuGone) => self.update_tray(message),
            message => self.update_controls(message),
        }
    }

    fn close_popovers(&mut self) -> Task<Message> {
        Task::batch([self.close_tray_menu(), self.close_card()])
    }

    /// Execute a media-key style command and show the OSD for it.
    fn run_command(&mut self, cmd: Command) -> Task<Message> {
        let step = self.config.osd.step.clamp(1, 50) as i8;
        match cmd {
            Command::View(view) => self.update_view(views::Event::Toggle(view)),
            Command::SideTab(tab) => self.update_view(views::Event::SidebarRight(
                views::sidebar_right::Event::OpenTab(tab),
            )),
            Command::Tool(tool) => self.use_tool(tool),
            Command::Deck(i) => self.deck_event(deck::Event::Open(deck::VIEWS[i].into())),
            Command::Keyboard => self.update_osk(osk::Event::Toggle),
            Command::Recording => {
                self.recording = koon_core::services::is_recording();
                Task::none()
            }
            Command::Overlay => self.update_overlay(overlay::Event::Toggle),
            Command::Widget(kind) => self.update_overlay(overlay::Event::Show(kind)),
            Command::QuickSettings => self.update_view(views::Event::Toggle(View::ActionCenter)),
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

    // -----------------------------------------------------------------------
    // Bar
    // -----------------------------------------------------------------------

    /// Network, volume and battery at a glance.
    fn system_glyphs(&self) -> Vec<Glyph> {
        let panel = &self.config.panel;
        let status = &self.status;
        let mut items = Vec::new();
        if panel.show_network
            && let Some(network) = &status.network
        {
            items.push(network_glyph(network));
        }
        if panel.show_volume
            && let Some(volume) = status.volume
        {
            items.push(Glyph {
                icon: glyph(volume_icon(volume.muted)),
                faint: volume.muted,
                ..Glyph::default()
            });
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

fn network_glyph(network: &NetworkStatus) -> Glyph {
    let (icon, kind) = match network {
        NetworkStatus::Wifi { strength, .. } => (symbolic::wifi(*strength), Kind::Idle),
        NetworkStatus::Wired { .. } | NetworkStatus::Other { .. } => {
            (symbolic::ETHERNET, Kind::Idle)
        }
        NetworkStatus::Disconnected => (symbolic::OFFLINE, Kind::Warn),
        NetworkStatus::Unknown => (symbolic::OFFLINE, Kind::Idle),
    };
    Glyph {
        icon: glyph(icon),
        kind,
        faint: *network == NetworkStatus::Unknown,
        ..Glyph::default()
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

fn catcher_window(dispatch: &Dispatch<Message>) -> Result<CatcherWindow, PlatformError> {
    let ui = CatcherWindow::new()?;
    connect!(ui, dispatch, { on_leave() => Message::ClosePopovers });
    Ok(ui)
}

#[cfg(test)]
pub(crate) mod tests {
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
            self.0.sync_bar(ui, &screen());
        }
    }

    /// The only screen of a test.
    pub fn screen() -> desktop::Screen {
        desktop::Screen {
            name: "DP-1".into(),
            size: (1920, 1080),
            pixels: (1920, 1080),
        }
    }

    pub fn panel() -> Panel {
        panel_with(Config::default())
    }

    /// The panel of the other family.
    pub fn waffle() -> Panel {
        let mut config = Config::default();
        config.impulse = config.impulse.with("panelFamily", "waffle".into());
        let look = ShellLook::new(&config, &koon_theme::ThemeFile::default(), false);
        Panel {
            look,
            ..panel_with(config)
        }
    }

    fn panel_with(config: Config) -> Panel {
        koon_core::locale::set_language("en");
        Panel::with(config)
    }

    pub fn bar(panel: Panel) -> Ui<Bar> {
        Ui::new(Bar(panel), |_, dispatch| bar::window(&dispatch))
    }

    #[test]
    fn only_one_popover_is_open() {
        let mut panel = panel();
        let _ = panel.run_command(Command::QuickSettings);
        assert!(panel.views.shows_day());
        panel.tray.popover.open();
        let _ = panel.update(Message::ClosePopovers);
        assert!(!panel.views.any_is_open() && !panel.tray.popover.is_open());
        let _ = panel.run_command(Command::QuickSettings);
        let _ = panel.update(Message::PopoversLost);
        assert!(!panel.views.sidebar_right.popover.is_shown());
    }

    #[test]
    fn each_family_has_its_own_panels() {
        for (waffle, [quick, bell]) in [
            (false, [View::SidebarRight; 2]),
            (true, [View::ActionCenter, View::NotificationCenter]),
        ] {
            let mut panel = if waffle { self::waffle() } else { panel() };
            let _ = panel.run_command(Command::QuickSettings);
            assert!(panel.views.is_open(quick));
            let _ = panel.update(Message::ClosePopovers);
            let _ = panel.update(Message::Bell);
            assert!(panel.views.is_open(bell));
            let _ = panel.update(Message::Bell);
            assert!(!panel.views.any_is_open());
        }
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
