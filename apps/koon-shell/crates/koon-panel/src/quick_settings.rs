//! Quick Settings: the control centre that drops down from the panel's
//! system area (top-right, `Overlay` layer).
//!
//! Main view: user header, a 2×2 grid of toggles (Wi-Fi, Bluetooth, Do Not
//! Disturb, power profile), volume with output-device picker, brightness
//! (hidden without a backlight), the now-playing card (hidden without a
//! player), and a footer with battery and the power menu. Wi-Fi and
//! Bluetooth have detail views for picking networks and devices.
//!
//! The Bluetooth view scans for devices while it is open (BlueZ
//! `StartDiscovery`, stopped after [`SCAN_WINDOW`], on Back and when the
//! card closes; the header's Scan button starts a new round). It lists
//! "My Devices" (paired: click to connect / disconnect, battery level,
//! a ⋮ button to forget) above "Available Devices" (discovered ones with a
//! real name: click to pair, trust and connect; the device then moves up).
//!
//! Layout and motion are in `ui/quick-settings.slint`: the surface is as high
//! as the page and what is unfolded on it. It grows at once and shrinks only
//! after the card has settled, so it is never resized per frame; the output
//! list and the power menu unfold, a page slides in from its side, and sliders
//! glide to new levels. The card slides out from below the panel and back
//! before its surface goes ([`koon_core::ui::Popover`]); meanwhile what is
//! behind it can be used already.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use koon_core::audio::{self, Sink, Volume};
use koon_core::brightness;
use koon_core::connect;
use koon_core::dbus::apps::Perf;
use koon_core::dbus::battery::Battery;
use koon_core::dbus::bluetooth::{self, BluetoothDevice, BluetoothState};
use koon_core::dbus::mpris::{self, MediaCommand, MediaInfo};
use koon_core::dbus::network::{self, AccessPoint, NetworkStatus};
use koon_core::dbus::notify_center::{self, CenterState};
use koon_core::dbus::power_profiles::{self, PowerProfile, PowerProfiles};
use koon_core::dbus::session::{self, SessionAction};
use koon_core::icons::{glyph, symbolic};
use koon_core::media::NowPlaying;
use koon_core::pictures::{self, Scalable};
use koon_core::ui::{refreshed, truncate};
use koon_core::users::{self, UserAccount};
use koon_m3::{Dispatch, Job, Task};
use slint::{ComponentHandle, Global, Image, PlatformError, SharedString};

use crate::{
    Access, Action, Device, Message, Output, Page, Panel, QuickSettingsWindow, Strings, Tile,
    apply_look, battery_look, media, volume_icon,
};

/// UI strings.
mod strings {
    koon_core::texts! {
        wifi = "Wi-Fi", "Wi-Fi";
        bluetooth = "Bluetooth", "Bluetooth";
        dnd = "Do Not Disturb", "Rahatsız Etme";
        power_mode = "Power Mode", "Güç Modu";
        on = "On", "Açık";
        off = "Off", "Kapalı";
        unavailable = "Unavailable", "Kullanılamıyor";
        not_connected = "Not connected", "Bağlı değil";
        /// An output with nothing in its jack.
        unplugged = "not plugged in", "takılı değil";
        no_networks = "No networks found", "Ağ bulunamadı";
        no_devices = "No paired devices", "Eşleşmiş cihaz yok";
        my_devices = "My Devices", "Cihazlarım";
        available_devices = "Available Devices", "Kullanılabilir Cihazlar";
        searching = "Searching…", "Aranıyor…";
        no_new_devices = "No new devices found", "Yeni cihaz bulunamadı";
        bluetooth_off = "Bluetooth is off", "Bluetooth kapalı";
        connected = "Connected", "Bağlı";
        paired = "Paired", "Eşleşmiş";
        pairing = "Pairing…", "Eşleştiriliyor…";
        disconnecting = "Disconnecting…", "Bağlantı kesiliyor…";
        forgetting = "Forgetting…", "Unutuluyor…";
        forget = "Forget", "Unut";
        tap_to_pair = "Click to pair", "Eşleştirmek için tıkla";
        password = "Password", "Parola";
        connect = "Connect", "Bağlan";
        connecting = "Connecting…", "Bağlanıyor…";
        rescan = "Scan again", "Yeniden tara";
        output = "Output", "Çıkış";
        advanced_audio = "Advanced audio settings", "Gelişmiş ses ayarları";
        gpu = "Graphics", "Ekran kartı";
        gpu_unknown = "Unknown", "Bilinmiyor";
        restart_needed = "Log out or reboot to apply", "Uygulamak için oturumu kapat ya da yeniden başlat";
        charging = "Charging", "Şarj oluyor";
        failed = "Connection failed", "Bağlanılamadı";
        // Names of what has only a picture, or no words of its own.
        settings = "Settings", "Ayarlar";
        details = "Details", "Ayrıntılar";
        volume = "Volume", "Ses düzeyi";
        mute = "Mute", "Sesi kapat";
        brightness = "Brightness", "Parlaklık";
        lock = "Lock Screen", "Ekranı Kilitle";
        power = "Power Menu", "Güç Menüsü";
        back = "Back", "Geri";
        show_password = "Show password", "Parolayı göster";
        hide_password = "Hide password", "Parolayı gizle";
        scan = "Scan for devices", "Cihaz ara";
        options = "Options", "Seçenekler";
        close = "Close", "Kapat";
    }
}

/// Size of the picture in the header (`Avatar`).
const AVATAR: u32 = 36;
/// More of a name or an error is never seen.
const LONGEST: usize = 120;
/// How often everything is read again while the card is open.
const REFRESH: Duration = Duration::from_secs(2);
/// Minimum delay between live slider applications (spawning `wpctl`).
const LIVE_APPLY_INTERVAL: Duration = Duration::from_millis(60);
/// How long one Bluetooth scan runs (discovery drains the battery).
const SCAN_WINDOW: Duration = Duration::from_secs(30);
/// A Bluetooth operation running on a device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BtOp {
    Pairing,
    Connecting,
    Disconnecting,
    Forgetting,
}

impl BtOp {
    fn label(self) -> &'static str {
        match self {
            BtOp::Pairing => strings::pairing(),
            BtOp::Connecting => strings::connecting(),
            BtOp::Disconnecting => strings::disconnecting(),
            BtOp::Forgetting => strings::forgetting(),
        }
    }
}

/// The four quick toggles.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Quick {
    Wifi,
    Bluetooth,
    Dnd,
    Profile,
}

impl Quick {
    /// In the order of the grid.
    const ALL: [Quick; 4] = [Quick::Wifi, Quick::Bluetooth, Quick::Dnd, Quick::Profile];

    fn at(index: i32) -> Option<Self> {
        Self::ALL.get(usize::try_from(index).ok()?).copied()
    }

    fn toggle(self) -> Message {
        match self {
            Quick::Wifi => Message::WifiToggle,
            Quick::Bluetooth => Message::BluetoothToggle,
            Quick::Dnd => Message::DndToggle,
            Quick::Profile => Message::ProfileCycle,
        }
    }

    fn open(self) -> Message {
        match self {
            Quick::Wifi => Message::WifiOpen,
            Quick::Bluetooth => Message::BluetoothOpen,
            Quick::Dnd | Quick::Profile => Message::Finished,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SliderKind {
    Volume,
    Brightness,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum View {
    #[default]
    Main,
    Wifi,
    Bluetooth,
}

/// Everything Quick Settings shows, fetched in one go.
#[derive(Debug, Clone, Default)]
pub struct Snapshot {
    wifi_enabled: Option<bool>,
    has_wifi: bool,
    bluetooth: BluetoothState,
    profiles: Option<PowerProfiles>,
    sinks: Vec<Sink>,
    /// Sample rate of the default output, in Hz.
    sample_rate: Option<u32>,
    volume: Option<Volume>,
    brightness: Option<u8>,
    media: Option<MediaInfo>,
    center: Option<CenterState>,
    /// What opens the advanced audio settings, see [`audio_app`].
    audio_app: Option<&'static str>,
    /// Whether `koon-perf` is installed.
    perf_app: bool,
}

/// The equalizer, Kōon DSP; without it the sound page of Kōon Settings.
fn audio_app(installed: impl Fn(&str) -> bool) -> Option<&'static str> {
    [
        ("koondsp", "koondsp"),
        ("koondsp-ui", "koondsp-ui"),
        ("koon-settings", "koon-settings --page sound"),
    ]
    .into_iter()
    .find_map(|(program, command)| installed(program).then_some(command))
}

pub async fn fetch() -> Snapshot {
    let (
        wifi_enabled,
        has_wifi,
        bluetooth,
        profiles,
        sinks,
        sample_rate,
        volume,
        brightness,
        media,
    ) = futures::join!(
        network::wifi_enabled(),
        network::has_wifi_device(),
        bluetooth::state(),
        power_profiles::state(),
        audio::sinks(),
        audio::default_sample_rate(),
        audio::get(),
        brightness::get(),
        mpris::current(),
    );
    Snapshot {
        wifi_enabled,
        has_wifi,
        bluetooth,
        profiles,
        sinks,
        sample_rate,
        volume,
        brightness,
        media,
        // Fed by the panel's live notification-centre stream.
        center: None,
        audio_app: audio_app(|p| koon_core::launch::find_in_path(p).is_some()),
        perf_app: koon_core::launch::find_in_path("koon-perf").is_some(),
    }
}

#[derive(Default)]
pub struct QuickSettings {
    view: View,
    data: Snapshot,
    playing: NowPlaying,
    /// Fed by the panel's live koon-apps streams.
    perf: Option<Perf>,
    user: Option<UserAccount>,
    avatar: Option<Scalable>,
    sinks_open: bool,
    power_open: bool,
    /// Slider positions while dragging (applied live, throttled).
    volume_drag: Option<u8>,
    brightness_drag: Option<u8>,
    access_points: Vec<AccessPoint>,
    /// SSID waiting for a password.
    selected: Option<String>,
    password: String,
    connecting: bool,
    wifi_error: Option<String>,
    /// Operations in flight, by device path.
    bt_ops: HashMap<String, BtOp>,
    /// Paired device whose Forget action is shown.
    bt_menu: Option<String>,
    bt_error: Option<String>,
    /// While we keep BlueZ discovery running: what ends it.
    scan: Option<Job>,
}

impl QuickSettings {
    /// Take a periodic snapshot. A volume, brightness or output-device
    /// query that fails once (`wpctl` busy, a sysfs read racing a change)
    /// keeps the last known value: otherwise its section would vanish and
    /// come back on the next refresh, and the card would collapse and
    /// re-grow under the pointer.
    fn apply_snapshot(&mut self, mut snapshot: Snapshot) -> Task<Message> {
        let art = self.playing.set(snapshot.media.take());
        let old = &self.data;
        if snapshot.volume.is_none() {
            snapshot.volume = old.volume;
        }
        if snapshot.brightness.is_none() {
            snapshot.brightness = old.brightness;
        }
        if snapshot.sinks.is_empty() && snapshot.volume.is_some() {
            snapshot.sinks = old.sinks.clone();
        }
        if snapshot.sample_rate.is_none() {
            snapshot.sample_rate = old.sample_rate;
        }
        self.data = snapshot;
        art.map_or_else(Task::none, |art| Task::perform(art, Message::QsArt))
    }

    /// Forget a half-typed password and connection errors.
    fn reset_transient(&mut self) {
        self.selected = None;
        self.password.clear();
        self.wifi_error = None;
        self.bt_menu = None;
        self.bt_error = None;
    }

    /// A Bluetooth scan we started is running.
    pub(crate) fn scanning(&self) -> bool {
        self.scan.is_some()
    }

    pub(crate) fn perf(&self) -> Option<&Perf> {
        self.perf.as_ref()
    }

    pub(crate) fn set_perf(&mut self, perf: Option<Perf>) {
        self.perf = perf;
    }

    pub(crate) fn audio_app(&self) -> Option<&'static str> {
        self.data.audio_app
    }

    /// The graphics row shows while koon-perf runs and can be opened.
    fn gpu_row_shown(&self) -> bool {
        self.perf.is_some() && self.data.perf_app
    }

    pub(crate) fn volume_drag_idle(&self) -> bool {
        self.volume_drag.is_none()
    }

    pub(crate) fn set_volume(&mut self, volume: Option<Volume>) {
        if volume.is_some() {
            self.data.volume = volume;
        }
    }

    /// Follow a brightness key.
    pub(crate) fn set_brightness(&mut self, level: u8) {
        if self.data.brightness.is_some() && self.brightness_drag.is_none() {
            self.data.brightness = Some(level);
        }
    }

    pub(crate) fn volume_level(&self) -> Option<u8> {
        let vol = self.data.volume?;
        Some(self.volume_drag.unwrap_or(vol.percent).min(100))
    }

    pub(crate) fn brightness_level(&self) -> Option<u8> {
        let level = self.data.brightness?;
        Some(self.brightness_drag.unwrap_or(level).min(100))
    }
}

/// Symbolic icon for BlueZ's `Icon` hint.
fn device_icon(icon: &str) -> &'static [u8] {
    match icon {
        "audio-headset" => symbolic::HEADSET,
        i if i.starts_with("audio") => symbolic::HEADPHONES,
        i if i.starts_with("input-mouse") || i.starts_with("input-tablet") => symbolic::MOUSE,
        i if i.starts_with("input-keyboard") => symbolic::KEYBOARD,
        i if i.starts_with("input-gaming") => symbolic::GAMEPAD,
        i if i.starts_with("phone") => symbolic::PHONE,
        _ => symbolic::BLUETOOTH,
    }
}

impl QuickSettings {
    /// Live notification-centre state (Do Not Disturb tile).
    pub(crate) fn set_center(&mut self, center: Option<CenterState>) {
        self.data.center = center;
    }
}

impl Panel {
    /// Picture, status and whether it is on, for the network's toggle.
    pub(crate) fn network_state(&self) -> (&'static [u8], String, bool) {
        let on = self.qs.has_wifi() && self.qs.wifi_on();
        match &self.status.network {
            Some(NetworkStatus::Wired { name }) => (symbolic::ETHERNET, name.clone(), true),
            _ if !self.qs.has_wifi() => (symbolic::OFFLINE, strings::unavailable().into(), false),
            _ if !on => (symbolic::OFFLINE, strings::off().into(), false),
            Some(NetworkStatus::Wifi { ssid, strength }) => {
                (symbolic::wifi(*strength), ssid.clone(), true)
            }
            _ => (symbolic::WIFI, strings::not_connected().into(), true),
        }
    }

    pub(crate) fn toggle_quick_settings(&mut self) -> Task<Message> {
        if self.qs_popover.is_open() {
            self.close_quick_settings()
        } else {
            self.open_quick_settings()
        }
    }

    fn open_quick_settings(&mut self) -> Task<Message> {
        self.qs.view = View::Main;
        self.qs.sinks_open = false;
        self.qs.power_open = false;
        self.qs.reset_transient();
        let mut tasks = vec![self.close_tray_menu(), Task::done(Message::QsRefresh)];
        if self.qs.user.is_none() {
            self.qs.user = users::current_user();
            let avatar = self.qs.user.as_ref().and_then(|u| u.avatar.clone());
            if let Some(path) = avatar {
                let picture = pictures::avatar(path, AVATAR);
                tasks.push(Task::perform(picture, Message::QsAvatar));
            }
        }
        self.qs.data.volume = self.status.volume;
        self.qs.data.center = self.center;
        self.qs_popover.open();
        let (refresh, job) = Task::job(koon_m3::ticks(REFRESH), |()| Message::QsRefresh);
        self.qs_refresh = Some(job);
        tasks.push(refresh);
        Task::batch(tasks)
    }

    pub(crate) fn close_quick_settings(&mut self) -> Task<Message> {
        if !self.qs_popover.is_open() {
            return Task::none();
        }
        self.qs_refresh = None;
        let scan = self.stop_bluetooth_scan();
        let pace = self.look.pace;
        Task::batch([
            scan,
            self.qs_popover.close(pace, Message::QuickSettingsGone),
        ])
    }

    /// The card has closed. What was typed is not kept.
    pub(crate) fn quick_settings_gone(&mut self) {
        self.qs_popover.gone();
        if !self.qs_popover.is_shown() {
            self.qs.reset_transient();
        }
    }

    /// Start (or restart) a [`SCAN_WINDOW`] of Bluetooth discovery.
    fn start_bluetooth_scan(&mut self) -> Task<Message> {
        let bt = &self.qs.data.bluetooth;
        let Some(adapter) = bt.adapter.clone().filter(|_| bt.powered) else {
            return Task::none();
        };
        let start = Task::perform(
            async move { bluetooth::start_discovery(&adapter).await },
            Message::BluetoothScanStarted,
        );
        Task::batch([self.end_scan_later(), start])
    }

    /// The scan that runs from now on ends after [`SCAN_WINDOW`].
    fn end_scan_later(&mut self) -> Task<Message> {
        let end = async { tokio::time::sleep(SCAN_WINDOW).await };
        let (task, job) = Task::job(futures::stream::once(end), |()| Message::BluetoothScanOver);
        self.qs.scan = Some(job);
        task
    }

    /// Stop the discovery we started, if any.
    pub(crate) fn stop_bluetooth_scan(&mut self) -> Task<Message> {
        if self.qs.scan.take().is_none() {
            return Task::none();
        }
        match self.qs.data.bluetooth.adapter.clone() {
            Some(adapter) => Task::perform(
                async move { bluetooth::stop_discovery(&adapter).await },
                Message::Done,
            ),
            None => Task::none(),
        }
    }

    fn live_apply_due(&mut self) -> bool {
        if self.last_live_apply.elapsed() >= LIVE_APPLY_INTERVAL {
            self.last_live_apply = Instant::now();
            true
        } else {
            false
        }
    }

    pub(crate) fn update_quick_settings(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::ToggleQuickSettings => self.toggle_quick_settings(),
            Message::QuickSettingsGone => {
                self.quick_settings_gone();
                Task::none()
            }
            Message::QsRefresh => {
                if !self.qs_popover.is_open()
                    && !self.views.is_open(crate::views::View::SidebarRight)
                {
                    return Task::none();
                }
                let mut tasks = vec![Task::perform(fetch(), |s| Message::QsSnapshot(Box::new(s)))];
                match self.qs.view {
                    View::Wifi if !self.qs.connecting => {
                        tasks.push(Task::perform(network::access_points(), Message::WifiList));
                    }
                    _ => {}
                }
                Task::batch(tasks)
            }
            Message::QsSnapshot(snapshot) => {
                let art = self.qs.apply_snapshot(*snapshot);
                self.qs.data.center = self.center;
                self.status.volume = self.qs.data.volume;
                art
            }
            Message::QsArt(art) => {
                self.qs.playing.show(art);
                Task::none()
            }
            Message::QsAvatar(picture) => {
                self.qs.avatar = picture.as_ref().map(Scalable::new);
                Task::none()
            }
            Message::QsBack => {
                self.qs.view = View::Main;
                self.qs.reset_transient();
                self.stop_bluetooth_scan()
            }
            Message::QsScroll(kind, up) => self.scroll_slider(kind, up),
            Message::VolumeDrag(v) => {
                self.qs.volume_drag = Some(v);
                if self.live_apply_due() {
                    Task::perform(audio::set_volume(v), |()| Message::Finished)
                } else {
                    Task::none()
                }
            }
            Message::VolumeRelease => match self.qs.volume_drag.take() {
                Some(v) => {
                    if let Some(vol) = &mut self.qs.data.volume {
                        vol.percent = v;
                    }
                    Task::perform(audio::set_volume(v), |()| Message::Finished)
                }
                None => Task::none(),
            },
            Message::ToggleMute => Task::perform(audio::toggle_mute(), |_| Message::Done(Ok(()))),
            Message::ToggleSinks => {
                self.qs.sinks_open = !self.qs.sinks_open;
                Task::none()
            }
            Message::SelectSink(key) => {
                self.qs.sinks_open = false;
                Task::perform(
                    async move { audio::set_default_sink(&key).await },
                    Message::Done,
                )
            }
            Message::BrightnessDrag(v) => {
                self.qs.brightness_drag = Some(v);
                if self.live_apply_due() {
                    Task::perform(brightness::set(v), |r| {
                        if let Err(e) = r {
                            log::warn!("brightness: {e}");
                        }
                        Message::Finished
                    })
                } else {
                    Task::none()
                }
            }
            Message::BrightnessRelease => match self.qs.brightness_drag.take() {
                Some(v) => {
                    self.qs.data.brightness = Some(v.max(1));
                    Task::perform(brightness::set(v), Message::Done)
                }
                None => Task::none(),
            },
            Message::WifiToggle => {
                let enabled = !self.qs.data.wifi_enabled.unwrap_or(false);
                self.qs.data.wifi_enabled = Some(enabled);
                Task::perform(network::set_wifi_enabled(enabled), Message::Done)
            }
            Message::WifiOpen => {
                self.qs.view = View::Wifi;
                self.qs.wifi_error = None;
                Task::batch([
                    Task::perform(network::request_scan(), |_| Message::QsRefresh),
                    Task::perform(network::access_points(), Message::WifiList),
                ])
            }
            Message::WifiList(list) => {
                self.qs.access_points = list;
                Task::none()
            }
            Message::WifiPick(ssid) => {
                let Some(ap) = self
                    .qs
                    .access_points
                    .iter()
                    .find(|a| a.ssid == ssid)
                    .cloned()
                else {
                    return Task::none();
                };
                if ap.active {
                    return Task::none();
                }
                self.qs.wifi_error = None;
                self.qs.password.clear();
                self.qs.selected = Some(ssid);
                if ap.secured && !ap.known {
                    Task::none()
                } else {
                    self.qs.connecting = true;
                    Task::perform(
                        async move { network::connect(&ap, None).await },
                        Message::WifiResult,
                    )
                }
            }
            Message::WifiPassword(p) => {
                self.qs.password = p;
                Task::none()
            }
            Message::WifiConnect => {
                let Some(ap) = self
                    .qs
                    .selected
                    .as_ref()
                    .and_then(|s| self.qs.access_points.iter().find(|a| &a.ssid == s))
                    .cloned()
                else {
                    return Task::none();
                };
                let password = std::mem::take(&mut self.qs.password);
                self.qs.connecting = true;
                Task::perform(
                    async move { network::connect(&ap, Some(&password)).await },
                    Message::WifiResult,
                )
            }
            Message::WifiResult(result) => {
                self.qs.connecting = false;
                match result {
                    Ok(()) => {
                        self.qs.selected = None;
                        self.qs.wifi_error = None;
                    }
                    Err(err) => {
                        log::warn!("Wi-Fi connection failed: {err}");
                        self.qs.wifi_error = Some(err);
                    }
                }
                Task::done(Message::QsRefresh)
            }
            Message::BluetoothToggle => match self.qs.data.bluetooth.adapter.clone() {
                Some(adapter) => {
                    let powered = !self.qs.data.bluetooth.powered;
                    self.qs.data.bluetooth.powered = powered;
                    self.qs.bt_error = None;
                    // Powering off ends discovery in BlueZ by itself.
                    self.qs.scan = None;
                    let scan = powered && self.qs.view == View::Bluetooth;
                    let end = if scan {
                        self.end_scan_later()
                    } else {
                        Task::none()
                    };
                    let power = Task::perform(
                        async move {
                            bluetooth::set_powered(&adapter, powered).await?;
                            if scan {
                                bluetooth::start_discovery(&adapter).await?;
                            }
                            Ok(())
                        },
                        Message::Done,
                    );
                    Task::batch([power, end])
                }
                None => Task::none(),
            },
            Message::BluetoothOpen => {
                self.qs.view = View::Bluetooth;
                self.qs.bt_error = None;
                self.qs.bt_menu = None;
                Task::batch([
                    self.start_bluetooth_scan(),
                    Task::perform(bluetooth::state(), Message::BluetoothState),
                ])
            }
            Message::BluetoothState(state) => {
                self.qs.data.bluetooth = state;
                Task::none()
            }
            Message::BluetoothScan => {
                self.qs.bt_error = None;
                self.start_bluetooth_scan()
            }
            Message::BluetoothScanStarted(result) => {
                if let Err(err) = result {
                    log::warn!("Bluetooth discovery: {err}");
                    self.qs.scan = None;
                    self.qs.bt_error = Some(short_error(&err));
                }
                Task::done(Message::QsRefresh)
            }
            Message::BluetoothScanOver => self.stop_bluetooth_scan(),
            Message::BluetoothDevice(path, connected) => {
                if self.qs.bt_ops.contains_key(&path) {
                    return Task::none();
                }
                self.qs.bt_error = None;
                self.qs.bt_menu = None;
                let op = if connected {
                    BtOp::Disconnecting
                } else {
                    BtOp::Connecting
                };
                self.qs.bt_ops.insert(path.clone(), op);
                Task::perform(
                    async move {
                        let result = if connected {
                            bluetooth::disconnect(&path).await
                        } else {
                            bluetooth::connect(&path).await
                        };
                        (path, result)
                    },
                    |(path, result)| Message::BluetoothOpResult(path, result),
                )
            }
            Message::BluetoothPair(path) => {
                if self.qs.bt_ops.contains_key(&path) {
                    return Task::none();
                }
                self.qs.bt_error = None;
                self.qs.bt_ops.insert(path.clone(), BtOp::Pairing);
                Task::perform(
                    async move {
                        let result = bluetooth::pair(&path).await;
                        (path, result)
                    },
                    |(path, result)| Message::BluetoothPaired(path, result),
                )
            }
            Message::BluetoothPaired(path, result) => match result {
                Ok(()) => {
                    // Move it up to My Devices right away; the next
                    // snapshot confirms it.
                    let bt = &mut self.qs.data.bluetooth;
                    if let Some(i) = bt.available.iter().position(|d| d.path == path) {
                        let mut dev = bt.available.remove(i);
                        dev.paired = true;
                        bt.devices.push(dev);
                    }
                    self.qs.bt_ops.insert(path.clone(), BtOp::Connecting);
                    Task::perform(
                        async move {
                            let result = bluetooth::trust_and_connect(&path).await;
                            (path, result)
                        },
                        |(path, result)| Message::BluetoothOpResult(path, result),
                    )
                }
                Err(err) => Task::done(Message::BluetoothOpResult(path, Err(err))),
            },
            Message::BluetoothOpResult(path, result) => {
                self.qs.bt_ops.remove(&path);
                if let Err(err) = result {
                    log::warn!("Bluetooth {path}: {err}");
                    self.qs.bt_error = Some(short_error(&err));
                }
                Task::done(Message::QsRefresh)
            }
            Message::BluetoothMenu(path) => {
                self.qs.bt_menu = path;
                Task::none()
            }
            Message::BluetoothForget(path) => {
                let Some(adapter) = self.qs.data.bluetooth.adapter.clone() else {
                    return Task::none();
                };
                self.qs.bt_menu = None;
                self.qs.bt_error = None;
                self.qs.bt_ops.insert(path.clone(), BtOp::Forgetting);
                Task::perform(
                    async move {
                        let result = bluetooth::remove_device(&adapter, &path).await;
                        (path, result)
                    },
                    |(path, result)| Message::BluetoothOpResult(path, result),
                )
            }
            Message::OpenSettings => {
                // koon-settings is single-instance: a second start raises
                // the open window instead.
                if let Err(err) = koon_core::launch::spawn_shell("koon-settings", None) {
                    log::error!("cannot start koon-settings: {err}");
                }
                Task::batch([self.close_view(), self.close_quick_settings()])
            }
            Message::DndToggle => match self.qs.data.center {
                Some(mut center) => {
                    // Optimistic; `DoNotDisturbChanged` confirms it.
                    center.dnd = !center.dnd;
                    self.qs.data.center = Some(center);
                    self.center = Some(center);
                    Task::perform(notify_center::set_dnd(center.dnd), Message::Done)
                }
                None => Task::none(),
            },
            Message::ProfileCycle => match &self.qs.data.profiles {
                Some(p) => {
                    let next = p.active.next(&p.available);
                    if let Some(p) = &mut self.qs.data.profiles {
                        p.active = next;
                    }
                    Task::perform(power_profiles::set(next), Message::Done)
                }
                None => Task::none(),
            },
            Message::Media(cmd) => match self.qs.playing.info() {
                Some(info) => {
                    let player = info.player.clone();
                    Task::perform(
                        async move { mpris::command(&player, cmd).await },
                        Message::Done,
                    )
                }
                None => Task::none(),
            },
            Message::TogglePowerMenu => {
                self.qs.power_open = !self.qs.power_open;
                Task::none()
            }
            Message::Session(action) => {
                let lock = self.config.lock_command.clone();
                Task::batch([
                    self.close_quick_settings(),
                    Task::perform(
                        async move { session::perform(action, &lock).await },
                        Message::Done,
                    ),
                ])
            }
            _ => Task::none(),
        }
    }

    /// Mouse wheel over a Quick Settings slider: one OSD step per notch.
    fn scroll_slider(&mut self, kind: SliderKind, up: bool) -> Task<Message> {
        let step = i16::from(self.config.osd.step.clamp(1, 50));
        let step = if up { step } else { -step };
        let nudge = |level: u8, min: i16| (i16::from(level) + step).clamp(min, 100) as u8;
        match kind {
            SliderKind::Volume => {
                let Some(level) = self.qs.volume_level() else {
                    return Task::none();
                };
                let v = nudge(level, 0);
                if let Some(vol) = &mut self.qs.data.volume {
                    vol.percent = v;
                }
                if let Some(vol) = &mut self.status.volume {
                    vol.percent = v;
                }
                Task::perform(audio::set_volume(v), |()| Message::Finished)
            }
            SliderKind::Brightness => {
                let Some(level) = self.qs.brightness_level() else {
                    return Task::none();
                };
                let v = nudge(level, 1);
                self.qs.data.brightness = Some(v);
                Task::perform(brightness::set(v), Message::Done)
            }
        }
    }

    // -----------------------------------------------------------------------
    // View
    // -----------------------------------------------------------------------

    pub(crate) fn sync_quick_settings(&self, ui: &QuickSettingsWindow) {
        apply_look(ui, &self.look);
        ui.set_open(self.qs_popover.is_open());
        ui.set_page(match self.qs.view {
            View::Main => Page::Main,
            View::Wifi => Page::Wifi,
            View::Bluetooth => Page::Bluetooth,
        });
        let scale = ui.window().scale_factor();
        let user = self.qs.user.as_ref();
        ui.set_user(text(user.map_or("", |u| &u.real_name)));
        ui.set_initial(user.map_or('?', UserAccount::initial).into());
        let avatar = self.qs.avatar.as_ref();
        ui.set_picture(avatar.map_or_else(Image::default, |a| a.at(AVATAR as f32, scale)));
        let date = self.now.format_localized("%A, %e %B", self.locale);
        ui.set_date(date.to_string().into());
        ui.set_tiles(refreshed(ui.get_tiles(), self.tiles()));
        self.sync_levels(ui);

        let shown = self.qs.perf.as_ref().filter(|_| self.qs.gpu_row_shown());
        ui.set_show_graphics(shown.is_some());
        if let Some(perf) = shown {
            ui.set_graphics(text(perf.gpu.as_deref().unwrap_or(strings::gpu_unknown())));
            ui.set_graphics_note(match perf.action_required {
                true => strings::restart_needed().into(),
                false => SharedString::new(),
            });
        }
        ui.set_show_media(self.qs.playing.info().is_some());
        ui.set_media(media(&self.qs.playing, scale));
        let battery = self.status.battery;
        ui.set_battery(match battery {
            Some(Battery {
                percent,
                charging: true,
            }) => format!("{percent}% · {}", strings::charging()).into(),
            Some(Battery { percent, .. }) => format!("{percent}%").into(),
            None => SharedString::new(),
        });
        if let Some((icon, kind)) = battery.map(battery_look) {
            ui.set_battery_icon(glyph(icon));
            ui.set_battery_kind(kind);
        }
        ui.set_actions_open(self.qs.power_open);
        self.sync_wifi(ui);
        self.sync_bluetooth(ui);
    }

    fn tiles(&self) -> Vec<Tile> {
        let d = &self.qs.data;
        let tile = |quick| match quick {
            Quick::Wifi => {
                let on = d.has_wifi && d.wifi_enabled.unwrap_or(false);
                let status = match &self.status.network {
                    _ if !d.has_wifi => strings::unavailable(),
                    _ if !on => strings::off(),
                    Some(NetworkStatus::Wifi { ssid, .. }) => ssid,
                    _ => strings::not_connected(),
                };
                Tile {
                    icon: glyph(symbolic::WIFI),
                    title: strings::wifi().into(),
                    status: text(status),
                    on,
                    enabled: d.has_wifi,
                    more: on,
                }
            }
            Quick::Bluetooth => {
                let bt = &d.bluetooth;
                let status = match bt.devices.iter().find(|d| d.connected) {
                    _ if bt.adapter.is_none() => strings::unavailable(),
                    _ if !bt.powered => strings::off(),
                    Some(device) => &device.name,
                    None => strings::on(),
                };
                Tile {
                    icon: glyph(symbolic::BLUETOOTH),
                    title: strings::bluetooth().into(),
                    status: text(status),
                    on: bt.powered,
                    enabled: bt.adapter.is_some(),
                    more: bt.powered,
                }
            }
            Quick::Dnd => {
                let status = match d.center {
                    Some(c) if c.dnd => strings::on(),
                    Some(_) => strings::off(),
                    None => strings::unavailable(),
                };
                Tile {
                    icon: glyph(symbolic::MOON),
                    title: strings::dnd().into(),
                    status: status.into(),
                    on: d.center.is_some_and(|c| c.dnd),
                    enabled: d.center.is_some(),
                    more: false,
                }
            }
            Quick::Profile => {
                let active = d.profiles.as_ref().map(|p| p.active);
                Tile {
                    icon: glyph(match active {
                        Some(PowerProfile::PowerSaver) => symbolic::LEAF,
                        _ => symbolic::GAUGE,
                    }),
                    title: strings::power_mode().into(),
                    status: active
                        .map_or(strings::unavailable(), PowerProfile::label)
                        .into(),
                    on: active.is_some_and(|p| p != PowerProfile::Balanced),
                    enabled: active.is_some(),
                    more: false,
                }
            }
        };
        Quick::ALL.map(tile).into()
    }

    /// Volume with its output device, and brightness.
    fn sync_levels(&self, ui: &QuickSettingsWindow) {
        let d = &self.qs.data;
        let volume = d.volume.zip(self.qs.volume_level());
        ui.set_show_volume(volume.is_some());
        if let Some((volume, level)) = volume {
            ui.set_volume_icon(glyph(volume_icon(volume.muted)));
            ui.set_muted(volume.muted);
            ui.set_volume(level.into());
        }
        let current = d.sinks.iter().find(|s| s.default).or(d.sinks.first());
        ui.set_output(text(current.map_or("", |s| &s.name)));
        let rate = d.sample_rate.map(audio::format_rate);
        ui.set_output_rate(rate.unwrap_or_default().into());
        let outputs = d.sinks.iter().map(|s| Output {
            key: s.key.as_str().into(),
            name: if s.plugged {
                text(&s.name)
            } else {
                text(&format!("{} ({})", s.name, strings::unplugged()))
            },
            chosen: s.default,
        });
        ui.set_outputs(refreshed(ui.get_outputs(), outputs.collect()));
        ui.set_outputs_open(self.qs.sinks_open);
        ui.set_show_audio_app(d.audio_app.is_some());
        let brightness = self.qs.brightness_level();
        ui.set_show_brightness(brightness.is_some());
        if let Some(level) = brightness {
            ui.set_brightness(level.into());
        }
    }

    fn sync_wifi(&self, ui: &QuickSettingsWindow) {
        let qs = &self.qs;
        ui.set_wifi(qs.wifi_on());
        ui.set_networks(refreshed(ui.get_networks(), qs.networks()));
        ui.set_asks_password(qs.asks_password());
        ui.set_password(qs.password().into());
        ui.set_connecting(qs.connecting());
        ui.set_wifi_error(qs.wifi_error());
    }

    fn sync_bluetooth(&self, ui: &QuickSettingsWindow) {
        let qs = &self.qs;
        ui.set_bluetooth(qs.bluetooth_on());
        ui.set_scanning(qs.scanning());
        ui.set_nothing_available(qs.nothing_available().into());
        ui.set_devices(refreshed(ui.get_devices(), qs.paired()));
        ui.set_available(refreshed(ui.get_available(), qs.available()));
        ui.set_bluetooth_error(qs.bluetooth_error());
    }
}

/// What the sidebar shows too.
impl QuickSettings {
    /// What is known already, for whoever opens.
    pub(crate) fn prepare(&mut self, volume: Option<Volume>, center: Option<CenterState>) {
        self.reset_transient();
        self.view = View::Main;
        self.data.volume = volume;
        self.data.center = center;
    }

    pub(crate) fn wifi_on(&self) -> bool {
        self.data.wifi_enabled.unwrap_or(false)
    }

    pub(crate) fn has_wifi(&self) -> bool {
        self.data.has_wifi
    }

    pub(crate) fn networks(&self) -> Vec<Access> {
        let networks = self.access_points.iter().map(|ap| Access {
            ssid: ap.ssid.as_str().into(),
            icon: glyph(symbolic::wifi(ap.strength)),
            strength: format!("{}%", ap.strength).into(),
            secured: ap.secured,
            active: ap.active,
            picked: self.selected.as_deref() == Some(ap.ssid.as_str()),
        });
        networks.collect()
    }

    pub(crate) fn password(&self) -> &str {
        &self.password
    }

    pub(crate) fn connecting(&self) -> bool {
        self.connecting
    }

    pub(crate) fn wifi_error(&self) -> SharedString {
        reason(self.wifi_error.as_deref())
    }

    pub(crate) fn bluetooth_on(&self) -> bool {
        self.data.bluetooth.powered
    }

    /// Its status, whether it is on, and whether there is any.
    pub(crate) fn bluetooth(&self) -> (String, bool, bool) {
        let bt = &self.data.bluetooth;
        let status = match bt.devices.iter().find(|d| d.connected) {
            _ if bt.adapter.is_none() => strings::unavailable(),
            _ if !bt.powered => strings::off(),
            Some(device) => &device.name,
            None => strings::on(),
        };
        (status.to_owned(), bt.powered, bt.adapter.is_some())
    }

    pub(crate) fn nothing_available(&self) -> &'static str {
        match () {
            () if !self.data.bluetooth.powered => strings::bluetooth_off(),
            () if self.scanning() || self.data.bluetooth.discovering => strings::searching(),
            () => strings::no_new_devices(),
        }
    }

    pub(crate) fn paired(&self) -> Vec<Device> {
        let devices = self.data.bluetooth.devices.iter();
        devices.map(|d| self.device(d, true)).collect()
    }

    pub(crate) fn available(&self) -> Vec<Device> {
        let devices = self.data.bluetooth.available.iter();
        devices.map(|d| self.device(d, false)).collect()
    }

    pub(crate) fn bluetooth_error(&self) -> SharedString {
        reason(self.bt_error.as_deref())
    }

    pub(crate) fn sinks(&self) -> &[Sink] {
        &self.data.sinks
    }

    pub(crate) fn profile(&self) -> Option<PowerProfile> {
        self.data.profiles.as_ref().map(|p| p.active)
    }
}

impl QuickSettings {
    /// The password of the picked network is needed: it is new here, or its
    /// saved profile didn't connect.
    pub(crate) fn asks_password(&self) -> bool {
        self.access_points.iter().any(|ap| {
            self.selected.as_ref() == Some(&ap.ssid)
                && ap.secured
                && (!ap.known || self.wifi_error.is_some())
        })
    }

    /// A paired device: click to connect / disconnect; its menu has Forget.
    /// A discovered one: click to pair, trust and connect it.
    fn device(&self, dev: &BluetoothDevice, paired: bool) -> Device {
        let op = self.bt_ops.get(&dev.path).copied();
        let status = match op {
            Some(op) => op.label(),
            None if !paired => strings::tap_to_pair(),
            None if dev.connected => strings::connected(),
            None => strings::paired(),
        };
        let battery = dev.battery.filter(|_| paired && dev.connected);
        Device {
            path: dev.path.as_str().into(),
            icon: glyph(device_icon(&dev.icon)),
            name: text(&dev.name),
            status: status.into(),
            highlighted: if paired { dev.connected } else { op.is_some() },
            enabled: self.data.bluetooth.powered && op.is_none(),
            connected: dev.connected,
            battery: battery.map_or_else(SharedString::new, |b| format!("{b}%").into()),
            battery_low: battery.is_some_and(|b| b <= 15),
            menu: self.bt_menu.as_ref() == Some(&dev.path),
            busy: op.is_some(),
        }
    }
}

fn text(text: &str) -> SharedString {
    truncate(text, LONGEST).into()
}

/// Why something failed, on as many lines as it takes.
fn reason(error: Option<&str>) -> SharedString {
    truncate(error.unwrap_or_default(), 240).into()
}

fn action(action: SessionAction) -> Action {
    let icon = match action {
        SessionAction::Lock => symbolic::LOCK,
        SessionAction::Suspend => symbolic::SUSPEND,
        SessionAction::Logout => symbolic::LOGOUT,
        SessionAction::Reboot | SessionAction::Firmware => symbolic::RESTART,
        SessionAction::Hibernate => symbolic::MOON,
        SessionAction::PowerOff => symbolic::POWER,
    };
    Action {
        icon: glyph(icon),
        label: action.label().into(),
        danger: matches!(action, SessionAction::Reboot | SessionAction::PowerOff),
    }
}

/// The texts of `connections.slint` and of the card.
pub fn fill_strings<'a, W: ComponentHandle>(ui: &'a W)
where
    Strings<'a>: Global<'a, W>,
{
    let names = ui.global::<Strings>();
    names.set_settings(strings::settings().into());
    names.set_details(strings::details().into());
    names.set_graphics(strings::gpu().into());
    names.set_volume(strings::volume().into());
    names.set_mute(strings::mute().into());
    names.set_brightness(strings::brightness().into());
    names.set_output(strings::output().into());
    names.set_advanced_audio(strings::advanced_audio().into());
    names.set_lock(strings::lock().into());
    names.set_power(strings::power().into());
    names.set_back(strings::back().into());
    names.set_wifi(strings::wifi().into());
    names.set_no_networks(strings::no_networks().into());
    names.set_password(strings::password().into());
    names.set_show_password(strings::show_password().into());
    names.set_hide_password(strings::hide_password().into());
    names.set_connect(strings::connect().into());
    names.set_connecting(strings::connecting().into());
    names.set_rescan(strings::rescan().into());
    names.set_bluetooth(strings::bluetooth().into());
    names.set_my_devices(strings::my_devices().into());
    names.set_no_devices(strings::no_devices().into());
    names.set_available_devices(strings::available_devices().into());
    names.set_options(strings::options().into());
    names.set_forget(strings::forget().into());
    names.set_close(strings::close().into());
}

pub fn window(dispatch: &Dispatch<Message>) -> Result<QuickSettingsWindow, PlatformError> {
    let ui = QuickSettingsWindow::new()?;
    fill_strings(&ui);
    ui.set_scan_label(strings::scan().into());
    let actions = SessionAction::ALL.map(action);
    ui.set_actions(refreshed(ui.get_actions(), actions.into()));

    let percent = |value: i32| value.clamp(0, 100) as u8;
    let tile =
        |index, message: fn(Quick) -> Message| Quick::at(index).map_or(Message::Finished, message);
    let session = |index: i32| {
        let action = usize::try_from(index).ok();
        let action = action.and_then(|i| SessionAction::ALL.get(i));
        action.map_or(Message::Finished, |a| Message::Session(*a))
    };
    connect!(ui, dispatch, {
        on_leave() => Message::ClosePopovers,
        on_back() => Message::QsBack,
        on_open_settings() => Message::OpenSettings,
        on_toggle_tile(index) => tile(index, Quick::toggle),
        on_open_tile(index) => tile(index, Quick::open),
        on_open_perf() => Message::Launch("koon-perf"),
        on_open_audio() => Message::OpenAudio,
        on_toggle_mute() => Message::ToggleMute,
        on_volume_moved(value) => Message::VolumeDrag(percent(value)),
        on_volume_released() => Message::VolumeRelease,
        on_volume_scrolled(up) => Message::QsScroll(SliderKind::Volume, up),
        on_toggle_outputs() => Message::ToggleSinks,
        on_choose_output(key) => Message::SelectSink(key.into()),
        on_brightness_moved(value) => Message::BrightnessDrag(percent(value)),
        on_brightness_released() => Message::BrightnessRelease,
        on_brightness_scrolled(up) => Message::QsScroll(SliderKind::Brightness, up),
        on_previous() => Message::Media(MediaCommand::Previous),
        on_toggle_playing() => Message::Media(MediaCommand::PlayPause),
        on_next() => Message::Media(MediaCommand::Next),
        on_lock() => Message::Session(SessionAction::Lock),
        on_toggle_actions() => Message::TogglePowerMenu,
        on_act(index) => session(index),
        on_toggle_wifi() => Message::WifiToggle,
        on_pick_network(ssid) => Message::WifiPick(ssid.into()),
        on_password_edited(password) => Message::WifiPassword(password.into()),
        on_connect_network() => Message::WifiConnect,
        on_rescan() => Message::WifiOpen,
        on_toggle_bluetooth() => Message::BluetoothToggle,
        on_scan() => Message::BluetoothScan,
        on_use_device(path, connected) => Message::BluetoothDevice(path.into(), connected),
        on_pair_device(path) => Message::BluetoothPair(path.into()),
        on_device_menu(path, open) => Message::BluetoothMenu(open.then(|| path.into())),
        on_forget_device(path) => Message::BluetoothForget(path.into()),
    });
    Ok(ui)
}

/// D-Bus errors are long; keep the human part.
fn short_error(err: &str) -> String {
    let msg = err.rsplit(": ").next().unwrap_or(err).trim();
    if msg.is_empty() {
        strings::failed().to_string()
    } else {
        msg.to_string()
    }
}

#[cfg(test)]
mod tests {
    use koon_m3::App;
    use koon_m3::testing::Ui;
    use koon_theme::testing::settle;

    use super::*;
    use crate::tests::panel;
    use koon_core::dbus::mpris::ArtUrl;

    const PAD: f32 = 32.0;
    const GAP: f32 = 12.0;
    const LONG_ERROR: &str = "Connection 'HomeNetwork_ABC' is not available on device wlp0s20f3 \
         because profile is not compatible with device (mismatching interface name)";

    struct Card(Panel);

    impl App for Card {
        type Message = Message;
        type Window = QuickSettingsWindow;

        fn update(&mut self, message: Message) -> Task<Message> {
            self.0.update(message)
        }

        fn sync(&self, ui: &QuickSettingsWindow) {
            self.0.sync_quick_settings(ui);
        }
    }

    fn card() -> Ui<Card> {
        let mut panel = panel();
        // Not the account that runs the tests.
        panel.qs.user = Some(UserAccount {
            name: "deniz".into(),
            real_name: "Deniz Kaya".into(),
            uid: 1000,
            home: "/home/deniz".into(),
            avatar: None,
        });
        let mut ui = Ui::new(Card(panel), |_, dispatch| window(&dispatch));
        ui.send(Message::ToggleQuickSettings);
        ui.window.invoke_opening();
        ui
    }

    /// The height that the window asks for once it has settled.
    fn height(ui: &Ui<Card>) -> f32 {
        settle();
        ui.window.get_wanted_height()
    }

    fn device(name: &str) -> BluetoothDevice {
        BluetoothDevice {
            path: format!("/org/bluez/hci0/{name}"),
            name: name.into(),
            icon: String::new(),
            paired: false,
            connected: false,
            battery: None,
            rssi: None,
        }
    }

    fn sink(key: &str, name: &str, default: bool) -> Sink {
        Sink {
            key: key.into(),
            name: name.into(),
            default,
            plugged: true,
        }
    }

    fn song() -> MediaInfo {
        MediaInfo {
            player: "p".into(),
            identity: "Player".into(),
            title: "A Song With a Rather Long Title That Does Not Fit".into(),
            artist: "Some Band".into(),
            album: String::new(),
            art: None,
            status: mpris::PlaybackStatus::Playing,
            can_go_previous: true,
            can_go_next: false,
        }
    }

    /// Everything that the first page can show.
    fn full() -> Snapshot {
        Snapshot {
            wifi_enabled: Some(true),
            has_wifi: true,
            bluetooth: BluetoothState {
                adapter: Some("/org/bluez/hci0".into()),
                powered: true,
                ..BluetoothState::default()
            },
            profiles: Some(PowerProfiles {
                active: PowerProfile::Balanced,
                available: PowerProfile::ALL.into(),
                tuned: None,
            }),
            sinks: vec![
                sink("42", "Speakers", true),
                Sink {
                    plugged: false,
                    ..sink("44", "Headphones", false)
                },
                sink("43", "HDMI", false),
            ],
            sample_rate: Some(48_000),
            volume: Some(Volume {
                percent: 40,
                muted: false,
            }),
            brightness: Some(70),
            media: Some(song()),
            center: None,
            audio_app: Some("koondsp"),
            perf_app: true,
        }
    }

    #[test]
    fn advanced_audio_is_koon_dsp_or_what_there_is() {
        let having = |programs: &[&str]| audio_app(|p| programs.contains(&p));
        assert_eq!(having(&["koon-settings", "koondsp"]), Some("koondsp"));
        assert_eq!(having(&["koondsp-ui"]), Some("koondsp-ui"));
        assert_eq!(
            having(&["koon-settings"]),
            Some("koon-settings --page sound")
        );
        assert_eq!(having(&["koon-audio"]), None);
    }

    fn snapshot(snapshot: Snapshot) -> Message {
        Message::QsSnapshot(Box::new(snapshot))
    }

    #[test]
    fn height_grows_with_optional_sections() {
        let mut ui = card();
        let base = height(&ui);
        assert_eq!(base, PAD + 40.0 + GAP + 120.0 + GAP + 36.0);
        ui.send(snapshot(Snapshot {
            media: Some(song()),
            ..Snapshot::default()
        }));
        assert_eq!(height(&ui), base + 76.0 + GAP);
        ui.send(Message::TogglePowerMenu);
        // The surface has the room at once.
        assert_eq!(
            ui.window.get_wanted_height(),
            base + 76.0 + GAP + GAP + 8.0 + 160.0
        );
        let open = height(&ui);
        assert_eq!(open, base + 76.0 + GAP + GAP + 8.0 + 160.0);
        ui.send(Message::TogglePowerMenu);
        assert_eq!(height(&ui), base + 76.0 + GAP);
    }

    #[test]
    fn the_first_page_shows_everything_that_is_there() {
        let mut ui = card();
        let center = CenterState {
            dnd: true,
            count: 2,
            revision: 0,
        };
        ui.send(Message::Center(Some(center)));
        ui.send(Message::Battery(Some(Battery {
            percent: 82,
            charging: true,
        })));
        ui.send(Message::Perf(Some(Perf {
            profile: Some(PowerProfile::Balanced),
            gpu: Some("Hybrid".into()),
            action_required: true,
        })));
        ui.send(snapshot(full()));
        let folded = height(&ui);
        ui.shot("quick-settings", 380.0, folded);
        ui.click("Output");
        assert_eq!(height(&ui), folded + 96.0, "a row for each output");
        ui.click("Power Menu");
        let open = height(&ui);
        ui.shot("quick-settings-open", 380.0, open);
        assert!(matches!(&ui.press("HDMI")[..], [Message::SelectSink(key)] if key == "43"));
        let pressed = ui.press("Restart");
        assert!(matches!(
            pressed[..],
            [Message::Session(SessionAction::Reboot)]
        ));
        assert!(!ui.can_click("Next") && ui.can_click("Previous"));
        assert!(matches!(
            ui.press("Do Not Disturb")[..],
            [Message::DndToggle]
        ));
        assert!(matches!(
            ui.press("Wi-Fi · Details")[..],
            [Message::WifiOpen]
        ));
    }

    /// The size of the cover in the card, for a track with this art.
    fn art_size(ui: &mut Ui<Card>, title: &str, art: Option<ArtUrl>) -> f32 {
        let mut song = song();
        song.title = title.into();
        song.art = art;
        let mut playing = NowPlaying::default();
        let loading = playing.set(Some(song.clone()));
        ui.send(snapshot(Snapshot {
            media: Some(song),
            ..full()
        }));
        if let Some(loading) = loading {
            let runtime = tokio::runtime::Runtime::new().unwrap();
            let art = runtime.block_on(loading);
            ui.send(Message::QsArt(art));
        }
        ui.window.get_media().art_size
    }

    #[test]
    fn the_cover_is_in_the_card_or_a_note() {
        let mut ui = card();
        let folder = std::env::temp_dir().join(format!("koon-cover-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let file = |name: &str| Some(ArtUrl::File(folder.join(name)));
        // 16:9, in a file whose name needs no decoding any more.
        let wide = koon_core::pictures::DynamicImage::new_rgb8(320, 180);
        wide.save(folder.join("Müzik ♪.png")).unwrap();
        assert_eq!(art_size(&mut ui, "a", file("Müzik ♪.png")), 52.0);
        let shown = ui.window.get_media().art.size();
        assert_eq!(shown.width, shown.height);
        assert_eq!(art_size(&mut ui, "b", file("missing.png")), 0.0);
        assert_eq!(art_size(&mut ui, "c", file("Müzik ♪.png")), 52.0);
        assert_eq!(art_size(&mut ui, "d", None), 0.0);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn tiles_without_their_service_cannot_be_used() {
        let mut ui = card();
        ui.send(snapshot(Snapshot::default()));
        for tile in ["Wi-Fi", "Bluetooth", "Do Not Disturb", "Power Mode"] {
            assert!(ui.press(tile).is_empty(), "{tile}");
        }
    }

    #[test]
    fn wifi_asks_for_unknown_passwords_only() {
        let mut ui = card();
        let network = |ssid: &str, secured, known, active| AccessPoint {
            ssid: ssid.into(),
            strength: 70,
            secured,
            sae_only: false,
            active,
            known,
            saved: known,
            path: String::new(),
            device: String::new(),
        };
        ui.send(snapshot(full()));
        ui.app.0.qs.view = View::Wifi;
        ui.send(Message::WifiList(Vec::new()));
        let empty = height(&ui);
        assert_eq!(empty, PAD + 36.0 + GAP + 44.0 + GAP + 32.0);
        let list = vec![
            network("Home", true, true, true),
            network("Café", false, false, false),
            network("Neighbour", true, false, false),
        ];
        ui.send(Message::WifiList(list.clone()));
        assert_eq!(height(&ui), empty + 2.0 * 46.0);
        ui.click("Neighbour");
        assert_eq!(height(&ui), empty + 2.0 * 46.0 + 44.0 + GAP);
        assert!(!ui.can_click("Connect"), "without a password");
        ui.send(Message::WifiPassword("correct horse".into()));
        assert!(ui.can_click("Connect"));
        ui.app.0.qs.wifi_error = Some("Secrets were required".into());
        ui.sync();
        let height_with_error = height(&ui);
        ui.shot("quick-settings-wifi", 380.0, height_with_error);
        // A sentence from NetworkManager can be read to its end.
        ui.send(Message::WifiResult(Err(LONG_ERROR.into())));
        assert!(height(&ui) >= height_with_error + 14.0, "one line only");
        ui.assert_shows(LONG_ERROR);
        let height_with_error = height(&ui);
        ui.shot("quick-settings-wifi-error", 380.0, height_with_error);
        // The password does not stay behind.
        ui.send(Message::ClosePopovers);
        ui.send(Message::QuickSettingsGone);
        assert!(ui.app.0.qs.password.is_empty() && ui.window.get_password().is_empty());
        // Six rows, then it scrolls.
        let many = (0..20).map(|i| network(&i.to_string(), true, true, false));
        ui.send(Message::WifiList(many.collect()));
        assert_eq!(height(&ui), empty + 5.0 * 46.0);
    }

    /// A changed password can be typed without forgetting the network.
    #[test]
    fn a_known_network_that_fails_asks_for_its_password() {
        let mut ui = card();
        ui.send(snapshot(full()));
        ui.app.0.qs.view = View::Wifi;
        ui.send(Message::WifiList(vec![AccessPoint {
            ssid: "Home".into(),
            strength: 70,
            secured: true,
            sae_only: false,
            active: false,
            known: true,
            saved: true,
            path: String::new(),
            device: String::new(),
        }]));
        ui.click("Home");
        assert!(ui.app.0.qs.connecting && !ui.window.get_asks_password());
        ui.send(Message::WifiResult(Err(
            "could not connect (wrong password?)".into(),
        )));
        assert!(ui.window.get_asks_password());
        ui.send(Message::WifiPassword("correct horse".into()));
        ui.click("Connect");
        ui.send(Message::WifiResult(Ok(())));
        assert!(!ui.window.get_asks_password());
        assert_eq!(ui.app.0.qs.wifi_error, None);
    }

    #[test]
    fn bluetooth_height_follows_both_device_groups() {
        let mut ui = card();
        ui.app.0.qs.view = View::Bluetooth;
        ui.sync();
        let empty = height(&ui);
        let show = |ui: &mut Ui<Card>, devices: &[&str], available: usize| {
            let bt = BluetoothState {
                adapter: Some("/org/bluez/hci0".into()),
                powered: true,
                devices: devices.iter().map(|n| device(n)).collect(),
                available: (0..available).map(|i| device(&i.to_string())).collect(),
                ..BluetoothState::default()
            };
            ui.send(Message::BluetoothState(bt));
            height(ui)
        };
        // One device per group still takes the empty-state row's place.
        assert_eq!(show(&mut ui, &[], 1), empty);
        assert_eq!(show(&mut ui, &["a", "b"], 1), empty + 46.0);
        // The list stops growing and scrolls.
        let full = show(&mut ui, &[], 20);
        assert_eq!(full, PAD + 36.0 + GAP + 340.0);
        ui.app.0.qs.bt_error = Some("Failed".into());
        ui.sync();
        assert_eq!(height(&ui), full + GAP + 16.0);
    }

    #[test]
    fn devices_can_be_used_paired_and_forgotten() {
        let mut ui = card();
        let headset = BluetoothDevice {
            icon: "audio-headset".into(),
            paired: true,
            connected: true,
            battery: Some(12),
            ..device("Headset")
        };
        ui.app.0.qs.view = View::Bluetooth;
        ui.send(Message::BluetoothState(BluetoothState {
            adapter: Some("/org/bluez/hci0".into()),
            powered: true,
            devices: vec![headset, device("Mouse")],
            available: vec![device("Phone")],
            ..BluetoothState::default()
        }));
        ui.assert_shows("12%");
        assert!(matches!(
            &ui.press("Headset")[..],
            [Message::BluetoothDevice(_, true)]
        ));
        assert!(matches!(
            &ui.press("Phone")[..],
            [Message::BluetoothPair(_)]
        ));
        assert!(!ui.shows("Forget"));
        ui.click("Mouse · Options");
        assert!(
            matches!(&ui.press("Forget")[..], [Message::BluetoothForget(path)] if path.ends_with("Mouse"))
        );
        let settled = height(&ui);
        ui.shot("quick-settings-bluetooth", 380.0, settled);
        // Nothing twice.
        ui.click("Phone");
        assert!(ui.press("Phone").is_empty());
        ui.assert_shows("Phone");
        ui.send(Message::BluetoothOpResult(device("Phone").path, Ok(())));
        assert!(ui.can_click("Phone"));
    }

    #[test]
    fn a_scan_ends_when_its_page_is_left() {
        let mut ui = card();
        ui.send(snapshot(full()));
        ui.send(Message::BluetoothOpen);
        assert!(ui.app.0.qs.scanning() && ui.window.get_scanning());
        ui.send(Message::QsBack);
        assert!(!ui.app.0.qs.scanning());
        for end in [Message::BluetoothScanOver, Message::ClosePopovers] {
            ui.send(Message::BluetoothOpen);
            assert!(ui.app.0.qs.scanning());
            ui.send(end);
            assert!(!ui.app.0.qs.scanning());
        }
    }

    fn volume(output: Volume) -> Message {
        Message::Bar(crate::bar::Event::Levels(audio::Levels {
            output: Some(output),
            input: None,
        }))
    }

    #[test]
    fn a_dragged_slider_keeps_its_value() {
        let mut ui = card();
        ui.send(snapshot(full()));
        ui.send(Message::VolumeDrag(55));
        ui.send(volume(Volume {
            percent: 41,
            muted: false,
        }));
        assert_eq!(ui.window.get_volume(), 55);
        ui.send(Message::VolumeRelease);
        assert_eq!(ui.window.get_volume(), 55);
        ui.send(volume(Volume {
            percent: 41,
            muted: true,
        }));
        assert!(ui.window.get_volume() == 41 && ui.window.get_muted());
        // The wheel takes the step of the keys.
        ui.send(Message::QsScroll(SliderKind::Volume, true));
        assert_eq!(ui.window.get_volume(), 46);
        ui.send(Message::QsScroll(SliderKind::Brightness, false));
        assert_eq!(ui.window.get_brightness(), 65);
    }

    #[test]
    fn failed_queries_keep_the_last_known_sections() {
        let mut ui = card();
        ui.send(snapshot(Snapshot {
            media: None,
            ..full()
        }));
        let before = height(&ui);
        // One refresh where wpctl and the backlight read fail.
        ui.send(snapshot(Snapshot {
            volume: None,
            brightness: None,
            sinks: Vec::new(),
            media: None,
            ..full()
        }));
        let data = &ui.app.0.qs.data;
        assert_eq!(data.volume.map(|v| v.percent), Some(40));
        assert_eq!(data.brightness, Some(70));
        assert_eq!(data.sinks.len(), 3);
        assert_eq!(height(&ui), before);
    }

    #[test]
    fn maps_bluez_icons() {
        assert_eq!(device_icon("audio-headset"), symbolic::HEADSET);
        assert_eq!(device_icon("audio-headphones"), symbolic::HEADPHONES);
        assert_eq!(device_icon("input-mouse"), symbolic::MOUSE);
        assert_eq!(device_icon("input-gaming"), symbolic::GAMEPAD);
        assert_eq!(device_icon("phone"), symbolic::PHONE);
        assert_eq!(device_icon(""), symbolic::BLUETOOTH);
    }

    #[test]
    fn shortens_dbus_errors() {
        assert_eq!(
            short_error("org.freedesktop.NetworkManager.Device: Secrets were required"),
            "Secrets were required"
        );
    }
}
