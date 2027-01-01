//! What the sidebar of the one family and the action center of the other
//! control: Wi-Fi, Bluetooth, power profile, volume and brightness, and what
//! plays. Both read and change this one state; `links.rs` and the views bring
//! it to their windows.
//!
//! Everything is read again every few seconds while one of them is open. Their
//! Bluetooth page scans for devices while it is open (BlueZ `StartDiscovery`),
//! for [`SCAN_WINDOW`] at most.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use koon_core::audio::{self, Sink, Volume};
use koon_core::brightness;
use koon_core::dbus::apps::Perf;
use koon_core::dbus::bluetooth::{self, BluetoothDevice, BluetoothState};
use koon_core::dbus::mpris::{self, MediaInfo};
use koon_core::dbus::network::{self, AccessPoint, NetworkStatus};
use koon_core::dbus::notify_center::{self, CenterState};
use koon_core::dbus::power_profiles::{self, PowerProfile, PowerProfiles};
use koon_core::dbus::session;
use koon_core::icons::{glyph, symbolic};
use koon_core::media::NowPlaying;
use koon_core::ui::truncate;
use koon_m3::{Job, Task};
use slint::{ComponentHandle, Global, SharedString};

use crate::{Access, Device, Message, Panel, Strings};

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

/// More of a name or an error is never seen.
const LONGEST: usize = 120;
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

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum View {
    #[default]
    Main,
    Wifi,
    Bluetooth,
}

/// Everything that is read, in one go.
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
    }
}

#[derive(Default)]
pub struct Controls {
    view: View,
    data: Snapshot,
    playing: NowPlaying,
    /// Fed by the panel's live koon-apps streams.
    perf: Option<Perf>,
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

impl Controls {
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

    pub(crate) fn playing(&self) -> &NowPlaying {
        &self.playing
    }

    /// Forget a half-typed password and connection errors.
    pub(crate) fn reset_transient(&mut self) {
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

impl Controls {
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

    pub(crate) fn update_controls(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::QsRefresh => {
                if !self.views.shows_day() {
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
            Message::QsBack => {
                self.qs.view = View::Main;
                self.qs.reset_transient();
                self.stop_bluetooth_scan()
            }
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
            Message::WifiLeave => {
                self.qs.selected = None;
                Task::perform(network::disconnect(), Message::Done)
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
                self.close_view()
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
            Message::Session(action) => {
                let lock = self.config.lock_command.clone();
                Task::perform(
                    async move { session::perform(action, &lock).await },
                    Message::Done,
                )
            }
            _ => Task::none(),
        }
    }
}

impl Controls {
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

impl Controls {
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

/// The texts of `connections.slint`.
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
pub(crate) mod tests {
    use super::*;
    use crate::tests::panel;
    use crate::views::{self, View as Shown};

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
            shape: audio::Shape::default(),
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

    /// With everything that there can be.
    pub fn full() -> Snapshot {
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
                    shape: audio::Shape::Headphones,
                    ..sink("44", "Headphones", false)
                },
                Sink {
                    shape: audio::Shape::Screen,
                    ..sink("43", "HDMI", false)
                },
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

    /// A panel with its sidebar open.
    fn open() -> Panel {
        let mut panel = panel();
        let _ = panel.update(Message::View(views::Event::Toggle(Shown::SidebarRight)));
        let _ = panel.update(Message::QsSnapshot(Box::new(full())));
        panel
    }

    fn network(ssid: &str, secured: bool, known: bool) -> AccessPoint {
        AccessPoint {
            ssid: ssid.into(),
            strength: 70,
            secured,
            sae_only: false,
            active: false,
            known,
            saved: known,
            path: String::new(),
            device: String::new(),
        }
    }

    #[test]
    fn wifi_asks_for_unknown_passwords_only() {
        let mut panel = open();
        let list = vec![network("Café", false, false), network("Home", true, false)];
        let _ = panel.update(Message::WifiList(list));
        let _ = panel.update(Message::WifiPick("Café".into()));
        assert!(panel.qs.connecting() && !panel.qs.asks_password());
        let _ = panel.update(Message::WifiResult(Ok(())));
        let _ = panel.update(Message::WifiPick("Home".into()));
        assert!(!panel.qs.connecting() && panel.qs.asks_password());
        // The password does not stay behind.
        let _ = panel.update(Message::WifiPassword("correct horse".into()));
        let _ = panel.update(Message::ClosePopovers);
        let gone = views::sidebar_right::Event::Gone;
        let _ = panel.update(Message::View(views::Event::SidebarRight(gone)));
        assert!(panel.qs.password().is_empty() && !panel.qs.asks_password());
    }

    /// A changed password can be typed without forgetting the network.
    #[test]
    fn a_known_network_that_fails_asks_for_its_password() {
        let mut panel = open();
        let _ = panel.update(Message::WifiList(vec![network("Home", true, true)]));
        let _ = panel.update(Message::WifiPick("Home".into()));
        assert!(panel.qs.connecting() && !panel.qs.asks_password());
        let _ = panel.update(Message::WifiResult(Err("wrong password?".into())));
        assert!(panel.qs.asks_password() && panel.qs.wifi_error() != "");
        let _ = panel.update(Message::WifiPassword("correct horse".into()));
        let _ = panel.update(Message::WifiConnect);
        let _ = panel.update(Message::WifiResult(Ok(())));
        assert!(!panel.qs.asks_password() && panel.qs.wifi_error() == "");
    }

    #[test]
    fn a_device_is_used_once_at_a_time() {
        let mut panel = open();
        let _ = panel.update(Message::BluetoothState(BluetoothState {
            adapter: Some("/org/bluez/hci0".into()),
            powered: true,
            available: vec![device("Phone")],
            ..BluetoothState::default()
        }));
        let path = device("Phone").path;
        let _ = panel.update(Message::BluetoothPair(path.clone()));
        let phone = &panel.qs.available()[0];
        assert!(phone.busy && !phone.enabled);
        let _ = panel.update(Message::BluetoothOpResult(path, Ok(())));
        assert!(panel.qs.available()[0].enabled);
    }

    #[test]
    fn a_scan_ends_when_its_page_is_left() {
        for end in [
            Message::QsBack,
            Message::BluetoothScanOver,
            Message::ClosePopovers,
        ] {
            let mut panel = open();
            let _ = panel.update(Message::BluetoothOpen);
            assert!(panel.qs.scanning());
            let _ = panel.update(end);
            assert!(!panel.qs.scanning());
        }
    }

    #[test]
    fn a_dragged_slider_keeps_its_value() {
        let mut panel = open();
        let heard = |percent| {
            Message::Bar(crate::bar::Event::Levels(audio::Levels {
                output: Some(Volume {
                    percent,
                    muted: false,
                }),
                input: None,
            }))
        };
        let _ = panel.update(Message::VolumeDrag(55));
        let _ = panel.update(heard(41));
        assert_eq!(panel.qs.volume_level(), Some(55));
        let _ = panel.update(Message::VolumeRelease);
        assert_eq!(panel.qs.volume_level(), Some(55));
        let _ = panel.update(heard(41));
        assert_eq!(panel.qs.volume_level(), Some(41));
    }

    #[test]
    fn failed_queries_keep_what_was_known() {
        let mut panel = open();
        let failed = Snapshot {
            volume: None,
            brightness: None,
            sinks: Vec::new(),
            ..full()
        };
        let _ = panel.update(Message::QsSnapshot(Box::new(failed)));
        let data = &panel.qs.data;
        assert_eq!(data.volume.map(|v| v.percent), Some(40));
        assert_eq!(data.brightness, Some(70));
        assert_eq!(data.sinks.len(), 3);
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
