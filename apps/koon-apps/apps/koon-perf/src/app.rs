//! koon-perf: live telemetry, power profiles and GPU mode switching.

use std::rc::Rc;
use std::time::Duration;

use koon_ipc::{GpuMode, PerfHandle, PerfState, PowerProfile};
use koon_m3::appearance::{Shared, theme_updates};
use koon_m3::koon_theme::ThemeFile;
use koon_m3::{Dispatch, Kind, Task, sync_model};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use crate::backend::{self, BackendError, GpuInfo, PowerInfo, PowerSource, Tools};
use crate::telemetry::{GpuTelemetry, History, Sampler, Snapshot};
use crate::{Choice, Gauge, Meter, Perf, PerfWindow, Tab, bind_shared, sync_shared};

const SAMPLE_INTERVAL: Duration = Duration::from_millis(1500);
const CONTROLS_INTERVAL: Duration = Duration::from_secs(10);
/// More modes than this are a menu instead of tabs.
const MAX_TABS: usize = 3;
const GIB: f64 = 1024.0 * 1024.0 * 1024.0;

#[derive(Debug, Clone)]
enum Load<T> {
    Loading,
    Ready(T),
    Failed(String),
}

impl<T> Load<T> {
    fn ready(&self) -> Option<&T> {
        match self {
            Self::Ready(v) => Some(v),
            _ => None,
        }
    }
}

#[derive(Debug, Clone)]
pub enum Message {
    Theme(ThemeFile),
    NextAppearance,
    IpcReady(PerfHandle),
    Tick,
    Sampled(Box<Snapshot>),
    RefreshControls,
    PowerLoaded(Result<PowerInfo, BackendError>),
    /// The power profile at this place in the list.
    SetProfile(usize),
    ProfileSet(Result<PowerInfo, BackendError>),
    GpuLoaded(Result<GpuInfo, BackendError>),
    /// The graphics mode at this place in the list.
    SetGpuMode(usize),
    GpuModeSet(Result<GpuInfo, BackendError>),
    DismissGpuBanner,
    DismissError,
    Saved,
    Published,
}

/// What a card's lists show.
#[derive(Default)]
struct GaugeRows {
    meters: Rc<VecModel<Meter>>,
    history: Rc<VecModel<f32>>,
}

#[derive(Default)]
struct ChoiceRows {
    tabs: Rc<VecModel<Tab>>,
    menu: Rc<VecModel<SharedString>>,
}

pub struct App {
    shared: Shared,
    ipc: PerfHandle,
    tools: Tools,
    sampler: Sampler,
    sampling: bool,
    snapshot: Option<Snapshot>,
    cpu_history: History,
    mem_history: History,
    gpu_history: History,
    power: Load<PowerInfo>,
    power_switching: Option<PowerProfile>,
    gpu: Load<GpuInfo>,
    gpu_switching: Option<GpuMode>,
    gpu_banner_dismissed: bool,
    error: Option<String>,
    cpu_rows: GaugeRows,
    mem_rows: GaugeRows,
    gpu_rows: GaugeRows,
    power_rows: ChoiceRows,
    gpu_mode_rows: ChoiceRows,
}

impl App {
    pub fn new(shared: Shared, tools: Tools) -> (Self, Task<Message>) {
        let sampler = Sampler::new(tools.nvidia_smi);
        let app = Self {
            shared,
            ipc: PerfHandle::disabled(),
            tools,
            sampler: sampler.clone(),
            sampling: true,
            snapshot: None,
            cpu_history: History::default(),
            mem_history: History::default(),
            gpu_history: History::default(),
            power: Load::Loading,
            power_switching: None,
            gpu: if tools.supergfxctl {
                Load::Loading
            } else {
                Load::Failed("supergfxctl is not installed".into())
            },
            gpu_switching: None,
            gpu_banner_dismissed: false,
            error: None,
            cpu_rows: GaugeRows::default(),
            mem_rows: GaugeRows::default(),
            gpu_rows: GaugeRows::default(),
            power_rows: ChoiceRows::default(),
            gpu_mode_rows: ChoiceRows::default(),
        };

        let mut boot = vec![
            Task::perform(PerfHandle::serve(PerfState::default()), Message::IpcReady),
            Task::perform(sampler.sample(), |s| Message::Sampled(Box::new(s))),
            Task::perform(backend::power_state(), Message::PowerLoaded),
            Task::every(SAMPLE_INTERVAL, Message::Tick),
            Task::every(CONTROLS_INTERVAL, Message::RefreshControls),
            Task::run(theme_updates(), Message::Theme),
        ];
        if tools.supergfxctl {
            boot.push(Task::perform(backend::gpu_state(), Message::GpuLoaded));
        }
        (app, Task::batch(boot))
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Theme(theme) => {
                self.shared.adopt(&theme);
                Task::none()
            }
            Message::NextAppearance => Task::perform(self.shared.next_mode(), |_| Message::Saved),
            Message::IpcReady(handle) => {
                self.ipc = handle;
                Task::batch([self.publish_profile(), self.publish_gpu()])
            }
            Message::Tick => {
                if self.sampling {
                    return Task::none();
                }
                self.sampling = true;
                Task::perform(self.sampler.clone().sample(), |s| Message::Sampled(Box::new(s)))
            }
            Message::Sampled(snapshot) => {
                self.sampling = false;
                self.cpu_history.push(snapshot.cpu_usage);
                self.mem_history.push(snapshot.mem_percent());
                let gpu_util = match &snapshot.gpu {
                    GpuTelemetry::Ready(gpus) => gpus.first().and_then(|g| g.utilization),
                    _ => None,
                };
                self.gpu_history.push(gpu_util.unwrap_or(0.0));
                self.snapshot = Some(*snapshot);
                Task::none()
            }
            Message::RefreshControls => {
                let mut tasks = Vec::new();
                if self.power_switching.is_none() {
                    tasks.push(Task::perform(backend::power_state(), Message::PowerLoaded));
                }
                if self.tools.supergfxctl && self.gpu_switching.is_none() {
                    tasks.push(Task::perform(backend::gpu_state(), Message::GpuLoaded));
                }
                Task::batch(tasks)
            }
            Message::PowerLoaded(result) => {
                if self.power_switching.is_some() {
                    return Task::none();
                }
                self.power = match result {
                    Ok(info) => Load::Ready(info),
                    Err(err) => Load::Failed(err.to_string()),
                };
                self.publish_profile()
            }
            Message::SetProfile(index) => {
                let Load::Ready(info) = &mut self.power else { return Task::none() };
                let Some(profile) = info.available.get(index).copied() else { return Task::none() };
                // Optimistic update; confirmed or reverted by ProfileSet.
                info.active = profile;
                self.power_switching = Some(profile);
                Task::perform(backend::set_power_profile(profile), Message::ProfileSet)
            }
            Message::ProfileSet(result) => {
                self.power_switching = None;
                match result {
                    Ok(info) => {
                        self.power = Load::Ready(info);
                        self.publish_profile()
                    }
                    Err(err) => {
                        self.error = Some(format!("Couldn't change power profile: {err}"));
                        Task::perform(backend::power_state(), Message::PowerLoaded)
                    }
                }
            }
            Message::GpuLoaded(result) => {
                if self.gpu_switching.is_some() {
                    return Task::none();
                }
                self.set_gpu(result.map_err(|e| e.to_string()));
                self.publish_gpu()
            }
            Message::SetGpuMode(index) => {
                let mode = self.gpu.ready().and_then(|info| info.supported.get(index)).copied();
                let Some(mode) = mode else { return Task::none() };
                self.gpu_switching = Some(mode);
                Task::perform(backend::set_gpu_mode(mode), Message::GpuModeSet)
            }
            Message::GpuModeSet(result) => {
                self.gpu_switching = None;
                match result {
                    Ok(info) => {
                        self.gpu_banner_dismissed = false;
                        self.set_gpu(Ok(info));
                        self.publish_gpu()
                    }
                    Err(err) => {
                        self.error = Some(format!("Couldn't switch GPU mode: {err}"));
                        Task::perform(backend::gpu_state(), Message::GpuLoaded)
                    }
                }
            }
            Message::DismissGpuBanner => {
                self.gpu_banner_dismissed = true;
                Task::none()
            }
            Message::DismissError => {
                self.error = None;
                Task::none()
            }
            Message::Saved | Message::Published => Task::none(),
        }
    }

    fn set_gpu(&mut self, result: Result<GpuInfo, String>) {
        // Re-show the banner whenever the required action changes.
        if let (Some(old), Ok(new)) = (self.gpu.ready(), &result)
            && old.pending_action != new.pending_action
        {
            self.gpu_banner_dismissed = false;
        }
        self.gpu = match result {
            Ok(info) => Load::Ready(info),
            Err(err) => Load::Failed(err),
        };
    }

    fn publish_profile(&self) -> Task<Message> {
        let Some(info) = self.power.ready() else { return Task::none() };
        let (ipc, profile) = (self.ipc.clone(), info.active);
        Task::perform(async move { ipc.publish_profile(profile).await }, |()| Message::Published)
    }

    fn publish_gpu(&self) -> Task<Message> {
        let Some(info) = self.gpu.ready() else { return Task::none() };
        let (ipc, mode, required) = (self.ipc.clone(), info.target_mode(), info.pending_action.is_required());
        Task::perform(async move { ipc.publish_gpu_mode(mode, required).await }, |()| Message::Published)
    }

    fn cpu_gauge(&self) -> Gauge {
        let Some(s) = &self.snapshot else { return sampling(&self.cpu_rows) };
        let usage = s.cpu_usage;
        let name = if s.cpu_brand.is_empty() { "Processor" } else { &s.cpu_brand };
        let meter = Meter {
            name: name.into(),
            value: percent(usage),
            side: degrees(s.cpu_temp_c),
            share: usage / 100.0,
            kind: load_kind(usage).into(),
            left: format!("{:.2} GHz avg", s.cpu_freq_mhz as f64 / 1000.0).into(),
            right: format!("{} threads", s.per_core.len()).into(),
        };
        gauge(&self.cpu_rows, usage, vec![meter], &self.cpu_history)
    }

    fn memory_gauge(&self) -> Gauge {
        let Some(s) = &self.snapshot else { return sampling(&self.mem_rows) };
        let used = s.mem_percent();
        let swap = if s.swap_total > 0 {
            format!("Swap {:.1} / {:.1} GiB", s.swap_used as f64 / GIB, s.swap_total as f64 / GIB)
        } else {
            "No swap".to_owned()
        };
        let meter = Meter {
            name: "RAM in use".into(),
            value: format!("{:.1} GiB", s.mem_used as f64 / GIB).into(),
            side: format!("of {:.1}", s.mem_total as f64 / GIB).into(),
            share: used / 100.0,
            kind: load_kind(used).into(),
            left: swap.into(),
            right: percent(used),
        };
        gauge(&self.mem_rows, used, vec![meter], &self.mem_history)
    }

    fn gpu_gauge(&self) -> Gauge {
        let Some(s) = &self.snapshot else { return sampling(&self.gpu_rows) };
        let note = |badge: &str, kind: Kind, meters: Vec<Meter>, note: &str| {
            sync_model(&self.gpu_rows.meters, meters);
            Gauge {
                badge: badge.into(),
                kind: kind.into(),
                note: note.into(),
                meters: self.gpu_rows.meters.clone().into(),
                history: ModelRc::default(),
            }
        };
        match &s.gpu {
            GpuTelemetry::NotPresent => {
                note("N/A", Kind::Idle, Vec::new(), "No NVIDIA GPU detected (nvidia-smi not found).")
            }
            GpuTelemetry::Sleeping => {
                let meter = Meter {
                    name: "NVIDIA dGPU".into(),
                    value: "Idle".into(),
                    share: -1.0,
                    ..Meter::default()
                };
                let text = "The dGPU is runtime-suspended; polling paused to save power.";
                note("Sleeping", Kind::Ok, vec![meter], text)
            }
            GpuTelemetry::Error(err) => note("Unavailable", Kind::Warn, Vec::new(), err),
            GpuTelemetry::Ready(gpus) => {
                let mut meters = Vec::new();
                for gpu in gpus {
                    let used = gpu.utilization.unwrap_or(0.0);
                    meters.push(Meter {
                        name: gpu.name.as_str().into(),
                        value: percent(used),
                        side: degrees(gpu.temperature_c),
                        share: used / 100.0,
                        kind: load_kind(used).into(),
                        ..Meter::default()
                    });
                    let memory = gpu.memory_percent().unwrap_or(0.0);
                    let (value, total) = match (gpu.memory_used_mib, gpu.memory_total_mib) {
                        (Some(u), Some(t)) => {
                            (format!("{:.1} GiB", u / 1024.0), format!("of {:.1}", t / 1024.0))
                        }
                        _ => ("—".to_owned(), String::new()),
                    };
                    meters.push(Meter {
                        name: "Video memory".into(),
                        value: value.into(),
                        side: total.into(),
                        share: memory / 100.0,
                        kind: load_kind(memory).into(),
                        ..Meter::default()
                    });
                }
                let used = gpus.first().and_then(|g| g.utilization).unwrap_or(0.0);
                gauge(&self.gpu_rows, used, meters, &self.gpu_history)
            }
        }
    }

    fn power_choice(&self) -> Choice {
        let rows = &self.power_rows;
        match &self.power {
            Load::Loading => rows.unavailable("Loading", Kind::Idle, "Reading power profile…", ""),
            Load::Failed(err) => rows.unavailable(
                "Unavailable",
                Kind::Err,
                "Power profiles are not available.",
                &format!("{err}\nInstall power-profiles-daemon or tuned-ppd."),
            ),
            Load::Ready(info) => {
                let labels: Vec<_> = info.available.iter().map(|p| p.label()).collect();
                let current = info.available.iter().position(|p| *p == info.active);
                let source = match info.source {
                    PowerSource::DBus => "via D-Bus",
                    PowerSource::Cli => "via powerprofilesctl",
                };
                let text = match self.power_switching {
                    Some(p) => format!("Switching to {}…", p.label()),
                    None => profile_description(info.active).to_owned(),
                };
                let note = info.degraded.as_ref().map(|r| format!("Performance is degraded: {r}"));
                Choice {
                    badge: format!("{} · {source}", info.active.label()).into(),
                    kind: Kind::Info.into(),
                    busy: self.power_switching.is_some(),
                    text: text.into(),
                    note: note.unwrap_or_default().into(),
                    note_kind: Kind::Warn.into(),
                    ..rows.modes(&labels, current)
                }
            }
        }
    }

    fn graphics_choice(&self) -> Choice {
        let rows = &self.gpu_mode_rows;
        match &self.gpu {
            Load::Loading => rows.unavailable("Loading", Kind::Idle, "Reading graphics mode…", ""),
            // Kōon OS leaves it out on purpose: not an error.
            Load::Failed(_) if !self.tools.supergfxctl => rows.unavailable(
                "Automatic",
                Kind::Idle,
                "The system chooses the GPU: on laptops with two, apps wake the second one when they need it.",
                "Fixed modes need supergfxctl, which is not installed. Some laptops have the choice in their firmware setup.",
            ),
            Load::Failed(err) => {
                rows.unavailable("Unavailable", Kind::Idle, "GPU mode switching is not available.", err)
            }
            Load::Ready(info) => {
                let labels: Vec<_> = info.supported.iter().map(|m| m.label()).collect();
                let selected = self.gpu_switching.unwrap_or(info.target_mode());
                let current = info.supported.iter().position(|m| *m == selected);
                let pending = info.pending_action.is_required();
                let text = match self.gpu_switching {
                    Some(m) => format!("Switching to {} — this can take a few seconds…", m.label()),
                    None if pending => info.pending_action.message(info.target_mode()),
                    None => gpu_mode_description(info.mode).to_owned(),
                };
                let (badge, kind) = if pending {
                    (format!("{} · pending", info.target_mode().label()), Kind::Warn)
                } else {
                    (info.mode.label().to_owned(), Kind::Ok)
                };
                Choice {
                    badge: badge.into(),
                    kind: kind.into(),
                    busy: self.gpu_switching.is_some(),
                    text: text.into(),
                    ..rows.modes(&labels, current)
                }
            }
        }
    }

    /// What has to be done before the chosen graphics mode is used.
    fn gpu_notice(&self) -> String {
        match self.gpu.ready() {
            Some(info) if info.pending_action.is_required() && !self.gpu_banner_dismissed => {
                info.pending_action.message(info.target_mode())
            }
            _ => String::new(),
        }
    }
}

impl ChoiceRows {
    fn unavailable(&self, badge: &str, kind: Kind, text: &str, note: &str) -> Choice {
        Choice {
            badge: badge.into(),
            kind: kind.into(),
            text: text.into(),
            note: note.into(),
            note_kind: Kind::Idle.into(),
            ..self.modes(&[], None)
        }
    }

    fn modes(&self, labels: &[&str], current: Option<usize>) -> Choice {
        let (tabs, menu) = if labels.len() > MAX_TABS { (&[][..], labels) } else { (labels, &[][..]) };
        let tab = |label: &&str| Tab { text: (*label).into(), ..Tab::default() };
        sync_model(&self.tabs, tabs.iter().map(tab).collect());
        sync_model(&self.menu, menu.iter().map(|label| (*label).into()).collect());
        Choice {
            tabs: self.tabs.clone().into(),
            menu: self.menu.clone().into(),
            current: current.and_then(|i| i32::try_from(i).ok()).unwrap_or(-1),
            ..Choice::default()
        }
    }
}

fn gauge(rows: &GaugeRows, load: f32, meters: Vec<Meter>, history: &History) -> Gauge {
    sync_model(&rows.meters, meters);
    sync_model(&rows.history, history.values().map(|v| v / 100.0).collect());
    Gauge {
        badge: percent(load),
        // The bars are in the accent's colour until there is a reason to look.
        kind: load_kind(load).into(),
        note: SharedString::default(),
        meters: rows.meters.clone().into(),
        history: rows.history.clone().into(),
    }
}

/// Before the first sample.
fn sampling(rows: &GaugeRows) -> Gauge {
    Gauge {
        badge: "…".into(),
        kind: Kind::Idle.into(),
        note: "Sampling…".into(),
        meters: rows.meters.clone().into(),
        history: rows.history.clone().into(),
    }
}

fn percent(value: f32) -> SharedString {
    format!("{value:.0}%").into()
}

fn degrees(value: Option<f32>) -> SharedString {
    value.map_or("— °C".into(), |t| format!("{t:.0} °C").into())
}

fn load_kind(percent: f32) -> Kind {
    if percent >= 90.0 {
        Kind::Err
    } else if percent >= 70.0 {
        Kind::Warn
    } else {
        Kind::Info
    }
}

/// Makes the window and connects it to `dispatch`.
pub fn window(app: &App, dispatch: Dispatch<Message>) -> Result<PerfWindow, slint::PlatformError> {
    let ui = PerfWindow::new()?;
    let send = |message: Message| {
        let dispatch = dispatch.clone();
        move || dispatch.send(message.clone())
    };
    let choose = |message: fn(usize) -> Message| {
        let dispatch = dispatch.clone();
        move |index: i32| {
            if let Ok(index) = usize::try_from(index) {
                dispatch.send(message(index));
            }
        }
    };
    bind_shared(&ui, &app.shared, |_| {}, send(Message::NextAppearance));
    let perf = ui.global::<Perf>();
    perf.on_set_power(choose(Message::SetProfile));
    perf.on_set_graphics(choose(Message::SetGpuMode));
    perf.on_dismiss_error(send(Message::DismissError));
    perf.on_dismiss_gpu_notice(send(Message::DismissGpuBanner));
    Ok(ui)
}

impl koon_m3::App for App {
    type Message = Message;
    type Window = PerfWindow;

    fn update(&mut self, message: Message) -> Task<Message> {
        Self::update(self, message)
    }

    fn sync(&self, ui: &PerfWindow) {
        sync_shared(ui, &self.shared);
        let perf = ui.global::<Perf>();
        perf.set_linked(self.ipc.is_active());
        perf.set_error(self.error.clone().unwrap_or_default().into());
        perf.set_gpu_notice(self.gpu_notice().into());
        perf.set_cpu(self.cpu_gauge());
        perf.set_memory(self.memory_gauge());
        perf.set_gpu(self.gpu_gauge());
        perf.set_power(self.power_choice());
        perf.set_graphics(self.graphics_choice());
    }
}

fn profile_description(profile: PowerProfile) -> &'static str {
    match profile {
        PowerProfile::PowerSaver => "Lower clocks and brightness for maximum battery life.",
        PowerProfile::Balanced => "Balances performance and power use. Recommended.",
        PowerProfile::Performance => "Maximum performance; higher power draw and fan noise.",
    }
}

fn gpu_mode_description(mode: GpuMode) -> &'static str {
    match mode {
        GpuMode::Integrated => "dGPU is powered off. Best battery life.",
        GpuMode::Hybrid => "iGPU drives the desktop; dGPU wakes on demand (PRIME offload).",
        GpuMode::Dedicated => "dGPU drives the display through the MUX. Best performance.",
        GpuMode::Vfio => "dGPU is bound to vfio-pci for VM passthrough.",
        GpuMode::AsusEgpu => "External GPU is active.",
        GpuMode::NvidiaNoModeset => "NVIDIA driver loaded without modesetting.",
        GpuMode::Unknown => "Graphics mode could not be determined.",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parsers::PendingAction;
    use koon_i18n::Lang;
    use koon_m3::testing::Ui;
    use koon_sys::nvidia::NvidiaGpu;

    fn ui() -> Ui<App> {
        let tools = Tools { supergfxctl: true, ..Tools::default() };
        Ui::new(App::new(Shared::plain(Lang::En), tools).0, window)
    }

    fn power(active: PowerProfile) -> PowerInfo {
        PowerInfo { active, available: PowerProfile::ALL.to_vec(), degraded: None, source: PowerSource::DBus }
    }

    fn graphics(mode: GpuMode, pending_action: PendingAction, pending_mode: Option<GpuMode>) -> GpuInfo {
        let supported = vec![GpuMode::Integrated, GpuMode::Hybrid, GpuMode::Dedicated, GpuMode::Vfio];
        GpuInfo { mode, supported, pending_action, pending_mode }
    }

    #[test]
    fn a_sample_fills_the_gauges() {
        let mut ui = ui();
        ui.assert_shows("Sampling…");
        let gpu = NvidiaGpu {
            name: "RTX 4060".into(),
            utilization: Some(95.0),
            temperature_c: Some(71.0),
            memory_used_mib: Some(2048.0),
            memory_total_mib: Some(8192.0),
        };
        ui.send(Message::Sampled(Box::new(Snapshot {
            cpu_brand: "Ryzen 7".into(),
            cpu_usage: 37.4,
            cpu_temp_c: None,
            mem_used: 6 << 30,
            mem_total: 16 << 30,
            gpu: GpuTelemetry::Ready(vec![gpu]),
            ..Snapshot::default()
        })));
        for text in ["Ryzen 7", "37%", "— °C", "6.0 GiB", "of 16.0", "No swap", "RTX 4060", "95%", "71 °C"]
        {
            ui.assert_shows(text);
        }
        assert_eq!(ui.window.global::<Perf>().get_gpu().kind, Kind::Err.into());
        assert_eq!(ui.window.global::<Perf>().get_cpu().kind, Kind::Info.into());

        ui.send(Message::Sampled(Box::new(Snapshot { gpu: GpuTelemetry::Sleeping, ..Snapshot::default() })));
        ui.assert_shows("Sleeping");
        assert!(!ui.shows("RTX 4060"));
    }

    #[test]
    fn a_profile_shows_at_once_and_goes_back_if_it_fails() {
        let mut ui = ui();
        ui.send(Message::PowerLoaded(Ok(power(PowerProfile::Balanced))));
        ui.assert_shows("Balanced · via D-Bus");
        ui.click("Performance");
        assert_eq!(ui.app.power_switching, Some(PowerProfile::Performance));
        ui.assert_shows("Switching to Performance…");
        assert!(!ui.can_click("Power Saver"), "one change at a time");
        ui.send(Message::ProfileSet(Err(BackendError::DBus("denied".into()))));
        ui.assert_shows("Couldn't change power profile: D-Bus error: denied");
        ui.send(Message::PowerLoaded(Ok(power(PowerProfile::Balanced))));
        ui.assert_shows("Balanced · via D-Bus");
        ui.click("Close");
        assert!(ui.app.error.is_none());
    }

    #[test]
    fn many_graphics_modes_are_a_menu_and_a_pending_one_is_announced() {
        let mut ui = ui();
        ui.send(Message::GpuLoaded(Ok(graphics(GpuMode::Hybrid, PendingAction::default(), None))));
        ui.assert_shows(gpu_mode_description(GpuMode::Hybrid));
        let choice = ui.window.global::<Perf>().get_graphics();
        assert_eq!((slint::Model::row_count(&choice.menu), choice.current), (4, 1));
        ui.window.global::<Perf>().invoke_set_graphics(0);
        ui.apply_sent();
        assert_eq!(ui.app.gpu_switching, Some(GpuMode::Integrated));

        let pending = graphics(GpuMode::Hybrid, PendingAction::Logout, Some(GpuMode::Integrated));
        ui.send(Message::GpuModeSet(Ok(pending)));
        ui.assert_shows("Integrated · pending");
        assert!(!ui.app.gpu_notice().is_empty());
        ui.click("Close");
        assert!(ui.app.gpu_notice().is_empty());
    }

    #[test]
    fn missing_tools_are_explained() {
        let mut ui = Ui::new(App::new(Shared::plain(Lang::En), Tools::default()).0, window);
        ui.assert_shows("Automatic");
        ui.send(Message::PowerLoaded(Err(BackendError::DBus("no service".into()))));
        ui.assert_shows("Power profiles are not available.");
    }
}
