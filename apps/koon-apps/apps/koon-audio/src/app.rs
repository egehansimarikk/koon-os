//! koon-audio: device/format telemetry, per-app volume and the system-wide EQ.

use std::rc::Rc;
use std::time::{Duration, Instant};

use koon_ipc::{AudioHandle, AudioRequest, AudioState, ServiceEvent};
use koon_m3::appearance::{Shared, theme_updates};
use koon_m3::koon_theme::ThemeFile;
use koon_m3::{Dispatch, Kind, LogBuffer, LogModel, LogStream, LogTexts, Task, sync_model};
use koon_sys::{CmdEvent, stream_command};
use slint::{ComponentHandle, SharedString, VecModel};

use crate::backend::{self, Source, Tools};
use crate::eq::{self, BANDS, EqConfig, GAIN_RANGE, PREAMP_RANGE, Preset};
use crate::parsers::{AudioNode, Graph, format_label};
use crate::{Audio, AudioWindow, Badge, Band, LogRow, LogView, Tab, Volume, bind_shared, sync_shared};

const REFRESH_INTERVAL: Duration = Duration::from_secs(2);
const LIVE_DEBOUNCE: Duration = Duration::from_millis(150);
/// Grace period for PipeWire to come back after a restart.
const RESTART_SETTLE: Duration = Duration::from_millis(1500);

#[derive(Debug, Clone)]
pub enum Message {
    Theme(ThemeFile),
    NextAppearance,
    Ipc(ServiceEvent<AudioHandle, AudioRequest>),
    Tick,
    Snapshot(Result<(Graph, Source), String>),
    SettingsLoaded(EqConfig),
    /// The output at this place in the list.
    SelectDefault(usize),
    /// A slider moves the volume of a device or an app.
    Volume(u32, u32),
    VolumeRelease,
    Mute(u32, bool),
    ActionDone(Result<(), String>),
    // EQ
    Preset(usize),
    Preamp(f32),
    Gain(usize, f32),
    FreqInput(usize, String),
    QInput(usize, String),
    CycleKind(usize),
    SetOutput(usize),
    SetEnabled(bool),
    SetBypass(bool),
    Apply,
    LiveFlush,
    Written(EqConfig, bool, Result<(), String>),
    LiveApplied(EqConfig, Result<(), String>),
    Job(u64, CmdEvent),
    ToggleLog,
    ClearLog,
    DismissNotice,
    Saved,
    Published,
}

/// A restart of PipeWire.
struct Job {
    id: u64,
    /// The configuration it loads.
    cfg: EqConfig,
}

/// What the window's lists show.
#[derive(Default)]
struct Rows {
    badges: Rc<VecModel<Badge>>,
    outputs: Rc<VecModel<SharedString>>,
    apps: Rc<VecModel<Volume>>,
    eq_outputs: Rc<VecModel<SharedString>>,
    bands: Rc<VecModel<Band>>,
    log: LogModel<LogRow>,
}

pub struct App {
    shared: Shared,
    tools: Tools,
    ipc: AudioHandle,
    graph: Option<Graph>,
    source: Option<Source>,
    graph_error: Option<String>,
    refreshing: bool,
    /// The node whose slider is being dragged, and its value (committed on release).
    drag: Option<(u32, u32)>,
    eq: EqConfig,
    /// Configuration currently loaded in PipeWire, if known.
    applied: Option<EqConfig>,
    settings_loaded: bool,
    freq_inputs: [String; BANDS],
    q_inputs: [String; BANDS],
    live_dirty: Option<Instant>,
    job: Option<Job>,
    next_job: u64,
    /// After a restart: point the default sink at the EQ once it appears.
    route_to_eq: bool,
    log: LogBuffer,
    log_open: bool,
    notice: Option<(Kind, String)>,
    rows: Rows,
}

impl App {
    pub fn new(shared: Shared, tools: Tools) -> (Self, Task<Message>) {
        let eq = EqConfig::default();
        let app = Self {
            shared,
            tools,
            ipc: AudioHandle::disabled(),
            graph: None,
            source: None,
            graph_error: None,
            refreshing: true,
            drag: None,
            freq_inputs: eq.bands.map(|b| fmt_freq(b.freq)),
            q_inputs: eq.bands.map(|b| format!("{:.2}", b.q)),
            eq,
            applied: None,
            settings_loaded: false,
            live_dirty: None,
            job: None,
            next_job: 0,
            route_to_eq: false,
            log: LogBuffer::default(),
            log_open: false,
            notice: None,
            rows: Rows::default(),
        };
        let boot = Task::batch([
            Task::run(AudioHandle::serve_stream(AudioState::default()), Message::Ipc),
            Task::perform(backend::load_settings(), Message::SettingsLoaded),
            Task::perform(backend::snapshot(tools), Message::Snapshot),
            Task::every(REFRESH_INTERVAL, Message::Tick),
            Task::run(theme_updates(), Message::Theme),
        ]);
        (app, boot)
    }

    fn eq_node(&self) -> Option<&AudioNode> {
        self.graph.as_ref()?.eq_sink()
    }

    /// The devices the equalizer can play to.
    fn eq_outputs(&self) -> impl Iterator<Item = &AudioNode> {
        self.graph.iter().flat_map(Graph::hardware_sinks).filter(|n| !n.name.starts_with('#'))
    }

    fn refresh(&mut self) -> Task<Message> {
        if self.refreshing {
            return Task::none();
        }
        self.refreshing = true;
        Task::perform(backend::snapshot(self.tools), Message::Snapshot)
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Theme(theme) => {
                self.shared.palette = theme.palette();
                Task::none()
            }
            Message::NextAppearance => {
                self.shared.mode = self.shared.mode.next();
                Task::perform(self.shared.mode.save(), |_| Message::Saved)
            }
            Message::Ipc(ServiceEvent::Ready(handle)) => {
                self.ipc = handle;
                self.publish()
            }
            Message::Ipc(ServiceEvent::Request(req)) => match req {
                AudioRequest::SetVolume(pct) => {
                    Task::perform(backend::set_default_sink_volume(pct), Message::ActionDone)
                }
                AudioRequest::SetMuted(muted) => {
                    Task::perform(backend::set_default_sink_mute(muted), Message::ActionDone)
                }
                AudioRequest::SetEqEnabled(on) if on && !self.eq.enabled => {
                    self.update(Message::SetEnabled(true))
                }
                AudioRequest::SetEqEnabled(on) => self.update(Message::SetBypass(!on)),
            },
            Message::Tick => self.refresh(),
            Message::Snapshot(result) => {
                self.refreshing = false;
                match result {
                    Ok((graph, source)) => {
                        self.graph = Some(graph);
                        self.source = Some(source);
                        self.graph_error = None;
                    }
                    Err(err) => self.graph_error = Some(err),
                }
                let mut tasks = vec![self.publish()];
                if self.route_to_eq
                    && let Some(graph) = &self.graph
                    && let Some(eq) = graph.eq_sink()
                {
                    if graph.default_sink.as_deref() != Some(eq.name.as_str()) {
                        tasks.push(Task::perform(backend::set_default(eq.id), Message::ActionDone));
                    }
                    self.route_to_eq = false;
                }
                Task::batch(tasks)
            }
            Message::SettingsLoaded(cfg) => {
                self.settings_loaded = true;
                // Assume an existing drop-in matches the saved settings.
                self.applied = cfg.enabled.then(|| cfg.clone());
                self.set_eq(cfg);
                self.publish()
            }
            Message::SelectDefault(index) => {
                let sink = self.graph.as_ref().and_then(|g| g.sinks.get(index));
                let Some(id) = sink.map(|n| n.id) else { return Task::none() };
                Task::perform(backend::set_default(id), Message::ActionDone)
            }
            Message::Volume(id, pct) => {
                self.drag = Some((id, pct));
                Task::none()
            }
            Message::VolumeRelease => {
                let Some((id, pct)) = self.drag else { return Task::none() };
                Task::perform(backend::set_volume(id, pct), Message::ActionDone)
            }
            Message::Mute(id, muted) => Task::perform(backend::set_mute(id, muted), Message::ActionDone),
            Message::ActionDone(result) => {
                if let Err(err) = result {
                    self.notice = Some((Kind::Err, err));
                }
                self.drag = None;
                self.refreshing = false;
                self.refresh()
            }

            // ----------------------------------------------------------- EQ
            Message::Preset(index) => {
                let Some(preset) = Preset::ALL.get(index) else { return Task::none() };
                self.eq.apply_preset(*preset);
                self.sync_inputs();
                self.mark_dirty()
            }
            Message::Preamp(db) => {
                self.eq.preamp_db = db;
                self.mark_dirty()
            }
            Message::Gain(i, db) => {
                self.eq.bands[i].gain_db = db;
                self.mark_dirty()
            }
            Message::FreqInput(i, raw) => {
                let mut task = Task::none();
                if let Ok(v) = raw.trim().trim_end_matches(['k', 'K']).parse::<f32>() {
                    let hz = if raw.trim().ends_with(['k', 'K']) { v * 1000.0 } else { v };
                    if (eq::FREQ_RANGE.0..=eq::FREQ_RANGE.1).contains(&hz) {
                        self.eq.bands[i].freq = hz;
                        task = self.mark_dirty();
                    }
                }
                self.freq_inputs[i] = raw;
                task
            }
            Message::QInput(i, raw) => {
                let mut task = Task::none();
                if let Ok(q) = raw.trim().parse::<f32>()
                    && (eq::Q_RANGE.0..=eq::Q_RANGE.1).contains(&q)
                {
                    self.eq.bands[i].q = q;
                    task = self.mark_dirty();
                }
                self.q_inputs[i] = raw;
                task
            }
            Message::CycleKind(i) => {
                self.eq.bands[i].kind = self.eq.bands[i].kind.next();
                Task::none()
            }
            Message::SetOutput(index) => {
                let name = self.eq_outputs().nth(index).map(|n| n.name.clone());
                self.eq.output = name.or(self.eq.output.take());
                Task::none()
            }
            Message::SetEnabled(on) => {
                self.eq.enabled = on;
                if on && self.eq.output.is_none() {
                    // Play into whatever the user is listening on right now.
                    self.eq.output = self
                        .graph
                        .as_ref()
                        .and_then(Graph::default_sink_node)
                        .filter(|n| !n.is_eq() && !n.name.starts_with('#'))
                        .map(|n| n.name.clone());
                }
                self.update(Message::Apply)
            }
            Message::SetBypass(bypass) => {
                if !self.eq.enabled {
                    return Task::none();
                }
                self.eq.bypass = bypass;
                self.update(Message::Apply)
            }
            Message::LiveFlush => {
                let Some(since) = self.live_dirty else { return Task::none() };
                // Changed again since; that change has a flush of its own.
                if since.elapsed() < LIVE_DEBOUNCE {
                    return Task::none();
                }
                self.live_dirty = None;
                // Only auto-apply edits that do not need a restart.
                if self.eq.enabled && self.job.is_none() && !self.restart_needed() {
                    self.update(Message::Apply)
                } else {
                    Task::none()
                }
            }
            Message::Apply => {
                if self.job.is_some() {
                    return Task::none();
                }
                self.live_dirty = None;
                let cfg = self.eq.clamped();
                let restart = self.restart_needed();
                if restart && !self.tools.systemctl {
                    self.notice = Some((Kind::Err, "systemctl is required to reload PipeWire".into()));
                    return Task::none();
                }
                Task::perform(backend::write_eq(cfg.clone()), move |r| {
                    Message::Written(cfg.clone(), restart, r)
                })
            }
            Message::Written(cfg, restart, result) => {
                if let Err(err) = result {
                    self.notice = Some((Kind::Err, format!("Couldn't write EQ config: {err}")));
                    return Task::none();
                }
                if restart {
                    let spec = backend::restart_command();
                    self.log.info(format!(
                        "$ {}  # {} {}",
                        spec.display(),
                        if cfg.enabled { "load" } else { "unload" },
                        backend::eq_conf_path().display()
                    ));
                    self.log_open = true;
                    self.next_job += 1;
                    let id = self.next_job;
                    self.job = Some(Job { id, cfg });
                    return Task::run(stream_command(spec), move |event| Message::Job(id, event));
                }
                match self.eq_node().map(|n| n.id) {
                    Some(id) if cfg.enabled && self.tools.pw_cli => {
                        Task::perform(backend::apply_live(id, cfg.clone()), move |r| {
                            Message::LiveApplied(cfg.clone(), r)
                        })
                    }
                    _ => {
                        self.applied = cfg.enabled.then_some(cfg);
                        self.publish()
                    }
                }
            }
            Message::LiveApplied(cfg, result) => {
                match result {
                    Ok(()) => self.applied = Some(cfg),
                    Err(err) => {
                        self.log.push(LogStream::Stderr, &err);
                        self.notice = Some((Kind::Err, err));
                    }
                }
                self.publish()
            }
            Message::Job(id, event) => {
                let Some(job) = self.job.as_ref().filter(|j| j.id == id) else { return Task::none() };
                let code = match event {
                    CmdEvent::Line(stream, line) => {
                        self.log.push(stream.into(), line);
                        return Task::none();
                    }
                    CmdEvent::Exited(code) => code,
                    CmdEvent::SpawnFailed(err) => {
                        self.log.push(LogStream::Stderr, err);
                        -1
                    }
                };
                let cfg = job.cfg.clone();
                self.job = None;
                if code == 0 {
                    self.log.info("PipeWire restarted");
                    self.applied = cfg.enabled.then(|| cfg.clone());
                    self.route_to_eq = cfg.enabled;
                    self.notice = Some((
                        Kind::Ok,
                        if cfg.enabled { "Equalizer loaded".into() } else { "Equalizer removed".into() },
                    ));
                } else {
                    self.log.info(format!("Finished with exit code {code}"));
                    self.notice = Some((Kind::Err, "Restarting PipeWire failed — see the log".into()));
                }
                Task::after(RESTART_SETTLE, Message::Tick)
            }
            Message::ToggleLog => {
                self.log_open = !self.log_open;
                Task::none()
            }
            Message::ClearLog => {
                self.log.clear();
                Task::none()
            }
            Message::DismissNotice => {
                self.notice = None;
                Task::none()
            }
            Message::Saved | Message::Published => Task::none(),
        }
    }

    /// Applies the edits once they pause.
    fn mark_dirty(&mut self) -> Task<Message> {
        self.live_dirty = Some(Instant::now());
        Task::after(LIVE_DEBOUNCE, Message::LiveFlush)
    }

    fn set_eq(&mut self, cfg: EqConfig) {
        self.eq = cfg;
        self.sync_inputs();
    }

    fn sync_inputs(&mut self) {
        self.freq_inputs = self.eq.bands.map(|b| fmt_freq(b.freq));
        self.q_inputs = self.eq.bands.map(|b| format!("{:.2}", b.q));
    }

    /// Whether applying the edited config needs a PipeWire restart.
    fn restart_needed(&self) -> bool {
        let present = self.eq_node().is_some();
        if !self.eq.enabled {
            return present || self.applied.is_some();
        }
        eq::needs_restart(self.applied.as_ref(), &self.eq.clamped(), present)
    }

    fn audio_state(&self) -> AudioState {
        let Some(graph) = &self.graph else { return AudioState::default() };
        let Some(sink) = graph.default_sink_node() else { return AudioState::default() };
        // When routed through the EQ, report the real device's name.
        let name = if sink.is_eq() {
            self.eq
                .output
                .as_deref()
                .and_then(|o| graph.sinks.iter().find(|n| n.name == o))
                .map_or_else(|| sink.description.clone(), |n| n.description.clone())
        } else {
            sink.description.clone()
        };
        AudioState {
            sink_name: name,
            volume_percent: sink.volume_percent.unwrap_or(0),
            muted: sink.muted,
            eq_enabled: self.eq.is_active() && graph.eq_sink().is_some(),
        }
    }

    fn publish(&self) -> Task<Message> {
        let (ipc, state) = (self.ipc.clone(), self.audio_state());
        Task::perform(async move { ipc.publish_state(state).await }, |()| Message::Published)
    }

    // -----------------------------------------------------------------------
    // Window
    // -----------------------------------------------------------------------

    fn volume(&self, node: &AudioNode) -> Volume {
        let percent = match self.drag {
            Some((id, percent)) if id == node.id => percent,
            _ => node.volume_percent.unwrap_or(0),
        };
        Volume {
            id: to_i32(node.id),
            name: node.description.as_str().into(),
            percent: to_i32(percent),
            muted: node.muted,
        }
    }

    fn sync_badges(&self) {
        let mut badges = Vec::new();
        for (present, name) in
            [(self.tools.pw_dump, "pw-dump"), (self.tools.wpctl, "wpctl"), (self.tools.pactl, "pactl")]
        {
            if !present {
                badges.push(badge(Kind::Warn, format!("{name} missing")));
            }
        }
        if self.source == Some(Source::Wpctl) {
            badges.push(badge(Kind::Warn, "wpctl fallback"));
        }
        badges.push(if self.ipc.is_active() {
            badge(Kind::Ok, "Panel link")
        } else {
            badge(Kind::Idle, "No panel link")
        });
        sync_model(&self.rows.badges, badges);
    }

    fn sync_devices(&self, audio: &Audio<'_>) {
        let sink = self.graph.as_ref().and_then(Graph::default_sink_node);
        let (status, note) = match (&self.graph, sink) {
            (None, _) => (badge(Kind::Idle, "Loading…"), "Reading PipeWire graph…"),
            (_, None) => (badge(Kind::Warn, "No sink"), "No default audio output."),
            (_, Some(sink)) => {
                let status = match sink.format {
                    Some(f) => badge(if f.active { Kind::Ok } else { Kind::Idle }, format_label(&f)),
                    None => badge(Kind::Idle, "Format unknown"),
                };
                (status, "")
            }
        };
        audio.set_output_badge(status);
        audio.set_output_note(note.into());

        let sinks = self.graph.as_ref().map(|g| g.sinks.as_slice()).unwrap_or_default();
        sync_model(&self.rows.outputs, sinks.iter().map(|n| n.description.as_str().into()).collect());
        audio.set_output(position(sinks.iter(), |n| Some(n.id) == sink.map(|s| s.id)));
        audio.set_volume(sink.map(|n| self.volume(n)).unwrap_or_default());

        let eq_target = self.eq.output.as_deref().and_then(|o| sinks.iter().find(|n| n.name == o));
        let route = match eq_target {
            Some(out) if sink.is_some_and(AudioNode::is_eq) => {
                format!("Through Kōon EQ → {} · {}", out.description, node_format(out))
            }
            _ => String::new(),
        };
        audio.set_route(route.into());

        let source = sink.and(self.graph.as_ref()).and_then(Graph::default_source_node);
        audio.set_input(source.map(|n| n.description.as_str()).unwrap_or_default().into());
        audio.set_input_format(source.map(node_format).unwrap_or_default().into());
    }

    fn sync_apps(&self, audio: &Audio<'_>) {
        let streams = self.graph.as_ref().map(|g| g.streams.as_slice()).unwrap_or_default();
        audio.set_apps_badge(format!("{} active", streams.len()).into());
        sync_model(&self.rows.apps, streams.iter().map(|s| self.volume(s)).collect());
    }

    fn sync_eq(&self, audio: &Audio<'_>) {
        let busy = self.job.is_some();
        let present = self.eq_node().is_some();
        let restart = self.restart_needed();
        audio.set_eq_badge(if busy {
            Badge { busy: true, ..badge(Kind::Info, "Reloading") }
        } else if !self.eq.enabled {
            badge(Kind::Idle, "Off")
        } else if !present {
            badge(Kind::Warn, "Not loaded")
        } else if self.eq.bypass {
            badge(Kind::Warn, "Bypassed")
        } else {
            badge(Kind::Ok, "Active")
        });
        audio.set_eq_busy(busy);
        audio.set_eq_editable(self.settings_loaded && !busy);
        audio.set_eq_enabled(self.eq.enabled);
        audio.set_eq_bypass(self.eq.bypass);
        let preset = self.eq.matching_preset();
        audio.set_preset(position(Preset::ALL.iter(), |p| Some(*p) == preset));

        sync_model(&self.rows.eq_outputs, self.eq_outputs().map(|n| n.description.as_str().into()).collect());
        audio.set_eq_output(position(self.eq_outputs(), |n| {
            Some(n.name.as_str()) == self.eq.output.as_deref()
        }));

        audio.set_preamp(self.eq.preamp_db);
        let bands = self.eq.bands.iter().zip(&self.freq_inputs).zip(&self.q_inputs);
        let band = |((band, freq), q): ((&eq::Band, &String), &String)| Band {
            gain: band.gain_db,
            freq: freq.as_str().into(),
            q: q.as_str().into(),
            filter: band.kind.short_label().into(),
        };
        sync_model(&self.rows.bands, bands.map(band).collect());

        audio.set_hint(
            if self.eq.enabled && restart && present {
                "Filter types or output changed — applying will briefly restart audio."
            } else if self.eq.enabled {
                "Gain, frequency and Q changes apply live."
            } else {
                "Enable the equalizer to load it into PipeWire."
            }
            .into(),
        );
        audio.set_apply_label(
            if busy {
                "Reloading"
            } else if !self.eq.enabled {
                "Save"
            } else if restart {
                "Apply · restarts PipeWire"
            } else {
                "Apply"
            }
            .into(),
        );
    }
}

fn badge(kind: Kind, text: impl Into<SharedString>) -> Badge {
    Badge { text: text.into(), kind: kind.into(), busy: false }
}

fn node_format(node: &AudioNode) -> String {
    node.format.map_or_else(|| "format unknown".into(), |f| format_label(&f))
}

fn to_i32(value: u32) -> i32 {
    i32::try_from(value).unwrap_or(-1)
}

/// The place of the first match; -1 if there is none.
fn position<T>(mut items: impl Iterator<Item = T>, matches: impl Fn(T) -> bool) -> i32 {
    items.position(matches).and_then(|i| i32::try_from(i).ok()).unwrap_or(-1)
}

/// Makes the window and connects it to `dispatch`.
pub fn window(app: &App, dispatch: Dispatch<Message>) -> Result<AudioWindow, slint::PlatformError> {
    let ui = AudioWindow::new()?;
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
    let switch = |message: fn(bool) -> Message| {
        let dispatch = dispatch.clone();
        move |on| dispatch.send(message(on))
    };
    // An edit of one of the bands.
    fn edit<T>(dispatch: &Dispatch<Message>, message: fn(usize, T) -> Message) -> impl Fn(i32, T) + use<T> {
        let dispatch = dispatch.clone();
        move |band, value| {
            if let Some(band) = usize::try_from(band).ok().filter(|b| *b < BANDS) {
                dispatch.send(message(band, value));
            }
        }
    }
    bind_shared(&ui, &app.shared, |_| {}, send(Message::NextAppearance));

    let audio = ui.global::<Audio>();
    audio.set_badges(app.rows.badges.clone().into());
    audio.set_outputs(app.rows.outputs.clone().into());
    audio.set_apps(app.rows.apps.clone().into());
    audio.set_eq_outputs(app.rows.eq_outputs.clone().into());
    audio.set_bands(app.rows.bands.clone().into());
    audio.set_log_lines(app.rows.log.model());
    let presets: Vec<_> = Preset::ALL.map(|p| Tab { text: p.label().into(), ..Tab::default() }).into();
    audio.set_presets(Rc::new(VecModel::from(presets)).into());
    audio.set_eq_file(backend::eq_conf_path().display().to_string().into());
    audio.set_gain_minimum(GAIN_RANGE.0);
    audio.set_gain_maximum(GAIN_RANGE.1);
    audio.set_preamp_minimum(PREAMP_RANGE.0);
    audio.set_preamp_maximum(PREAMP_RANGE.1);

    audio.on_dismiss_notice(send(Message::DismissNotice));
    audio.on_choose_output(choose(Message::SelectDefault));
    audio.on_move_volume({
        let dispatch = dispatch.clone();
        move |id, percent| {
            if let (Ok(id), Ok(percent)) = (u32::try_from(id), u32::try_from(percent)) {
                dispatch.send(Message::Volume(id, percent));
            }
        }
    });
    audio.on_set_volume(send(Message::VolumeRelease));
    audio.on_set_muted({
        let dispatch = dispatch.clone();
        move |id, muted| {
            if let Ok(id) = u32::try_from(id) {
                dispatch.send(Message::Mute(id, muted));
            }
        }
    });
    audio.on_enable_eq(switch(Message::SetEnabled));
    audio.on_bypass_eq(switch(Message::SetBypass));
    audio.on_choose_preset(choose(Message::Preset));
    audio.on_choose_eq_output(choose(Message::SetOutput));
    audio.on_set_preamp({
        let dispatch = dispatch.clone();
        move |db| dispatch.send(Message::Preamp(db))
    });
    audio.on_set_gain(edit(&dispatch, Message::Gain));
    let (freq, q) = (edit(&dispatch, Message::FreqInput), edit(&dispatch, Message::QInput));
    audio.on_edit_freq(move |band, text| freq(band, text.into()));
    audio.on_edit_q(move |band, text| q(band, text.into()));
    audio.on_next_filter(choose(Message::CycleKind));
    audio.on_apply(send(Message::Apply));
    audio.on_toggle_log(send(Message::ToggleLog));
    audio.on_clear_log(send(Message::ClearLog));
    Ok(ui)
}

impl koon_m3::App for App {
    type Message = Message;
    type Window = AudioWindow;

    fn update(&mut self, message: Message) -> Task<Message> {
        Self::update(self, message)
    }

    fn sync(&self, ui: &AudioWindow) {
        sync_shared(ui, &self.shared);
        let audio = ui.global::<Audio>();
        self.sync_badges();
        let (kind, notice) = self.notice.as_ref().map_or((Kind::Idle, ""), |(kind, text)| (*kind, text));
        audio.set_notice(notice.into());
        audio.set_notice_kind(kind.into());
        let error = self.graph_error.as_ref().map(|e| format!("Couldn't read PipeWire graph: {e}"));
        audio.set_graph_error(error.unwrap_or_default().into());
        self.sync_devices(&audio);
        self.sync_apps(&audio);
        self.sync_eq(&audio);

        let texts = LogTexts::new(&self.log, self.log_open, self.shared.lang());
        audio.set_log(LogView {
            summary: texts.summary.into(),
            hidden_note: texts.hidden.into(),
            last_line: texts.last.into(),
            open: self.log_open,
            ..LogView::default()
        });
        let row = |text: &str, kind: Kind| LogRow { text: text.into(), kind: kind.into() };
        self.rows.log.sync(&self.log, self.log_open, row);
    }
}

/// `1000` → `"1k"`, `62` → `"62"`, `12500` → `"12.5k"`.
fn fmt_freq(hz: f32) -> String {
    if hz >= 1000.0 {
        let k = hz / 1000.0;
        if (k - k.round()).abs() < 0.05 { format!("{:.0}k", k) } else { format!("{k:.1}k") }
    } else {
        format!("{hz:.0}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parsers::{AudioFormat, EQ_SINK_NAME, NodeKind};
    use koon_i18n::Lang;
    use koon_m3::testing::Ui;
    use slint::Model;

    fn node(id: u32, name: &str, kind: NodeKind) -> AudioNode {
        AudioNode {
            id,
            name: name.into(),
            description: format!("{name} (test)"),
            kind,
            app_name: None,
            volume_percent: Some(40),
            muted: false,
            format: Some(AudioFormat { sample: None, rate: Some(48_000), channels: Some(2), active: true }),
            state: None,
        }
    }

    fn graph(with_eq: bool) -> Graph {
        let mut sinks = vec![node(50, "speakers", NodeKind::Sink), node(51, "headphones", NodeKind::Sink)];
        if with_eq {
            sinks.push(node(60, EQ_SINK_NAME, NodeKind::Sink));
        }
        Graph {
            sinks,
            sources: vec![node(70, "microphone", NodeKind::Source)],
            streams: vec![node(80, "music", NodeKind::Stream), node(81, "game", NodeKind::Stream)],
            default_sink: Some(if with_eq { EQ_SINK_NAME } else { "speakers" }.into()),
            default_source: Some("microphone".into()),
        }
    }

    /// A window with a graph and loaded settings.
    fn ui(with_eq: bool) -> Ui<App> {
        let tools = Tools { pw_dump: true, wpctl: true, pactl: true, pw_cli: true, systemctl: true };
        let mut ui = Ui::new(App::new(Shared::plain(Lang::En), tools).0, window);
        ui.assert_shows("Reading PipeWire graph…");
        let config = EqConfig { enabled: with_eq, output: Some("speakers".into()), ..EqConfig::default() };
        ui.send(Message::SettingsLoaded(config));
        ui.send(Message::Snapshot(Ok((graph(with_eq), Source::PwDump))));
        ui
    }

    #[test]
    fn the_graph_fills_the_cards() {
        let ui = ui(false);
        for text in ["48 kHz", "2 active", "music (test)", "microphone (test)", "Off", "Save"] {
            ui.assert_shows(text);
        }
        let audio = ui.window.global::<Audio>();
        assert_eq!((audio.get_output(), audio.get_outputs().row_count()), (0, 2));
        assert_eq!((audio.get_eq_output(), audio.get_eq_outputs().row_count()), (0, 2));
        assert_eq!(audio.get_volume().percent, 40);
        assert!(!ui.shows("Through Kōon EQ"));
    }

    #[test]
    fn a_dragged_volume_stays_until_it_is_read_again() {
        let mut ui = ui(false);
        let shown = |ui: &Ui<App>| ui.window.global::<Audio>().get_apps().row_data(1).unwrap().percent;
        let audio = ui.window.global::<Audio>();
        audio.invoke_move_volume(81, 90);
        ui.apply_sent();
        ui.send(Message::Snapshot(Ok((graph(false), Source::PwDump))));
        assert_eq!(shown(&ui), 90, "a snapshot from before the change does not move the slider back");
        ui.send(Message::ActionDone(Ok(())));
        assert_eq!(shown(&ui), 40);
        ui.send(Message::ActionDone(Err("no such node".into())));
        ui.assert_shows("no such node");
        // Unknown nodes and bands are ignored.
        ui.window.global::<Audio>().invoke_move_volume(-1, 90);
        ui.window.global::<Audio>().invoke_set_gain(10, 3.0);
        ui.apply_sent();
        assert!(ui.app.drag.is_none());
    }

    #[test]
    fn bands_and_presets() {
        let mut ui = ui(true);
        ui.assert_shows("Active");
        ui.assert_shows("Through Kōon EQ → speakers (test) · 48 kHz");
        assert_eq!(ui.window.global::<Audio>().get_preset(), 0);
        ui.click("Bass Boost");
        let band = |ui: &Ui<App>, index| ui.window.global::<Audio>().get_bands().row_data(index).unwrap();
        assert_eq!((ui.window.global::<Audio>().get_preset(), band(&ui, 0).gain), (1, 6.0));
        ui.window.global::<Audio>().invoke_set_gain(0, 2.5);
        ui.window.global::<Audio>().invoke_edit_freq(3, "1.2k".into());
        ui.window.global::<Audio>().invoke_edit_freq(4, "loud".into());
        ui.apply_sent();
        assert_eq!((ui.window.global::<Audio>().get_preset(), band(&ui, 0).gain), (-1, 2.5));
        assert_eq!((ui.app.eq.bands[3].freq, band(&ui, 3).freq.as_str()), (1200.0, "1.2k"));
        assert_eq!((ui.app.eq.bands[4].freq, band(&ui, 4).freq.as_str()), (500.0, "loud"));
        assert!(ui.app.live_dirty.is_some());
        ui.assert_shows("Gain, frequency and Q changes apply live.");
        // Another filter type needs a restart.
        ui.window.global::<Audio>().invoke_next_filter(2);
        ui.apply_sent();
        ui.assert_shows("Apply · restarts PipeWire");
    }

    #[test]
    fn a_restart_shows_its_output() {
        let mut ui = ui(false);
        let config = EqConfig { enabled: true, ..ui.app.eq.clone() };
        ui.send(Message::Written(config, true, Ok(())));
        ui.assert_shows("Reloading");
        let command = ui.app.log.last().unwrap().text.clone();
        assert!(command.starts_with("$ systemctl --user restart"), "{command}");
        ui.assert_shows(&command);
        assert!(!ui.can_click("Reloading"));
        ui.send(Message::Job(7, CmdEvent::Exited(1)));
        assert!(ui.app.job.is_some(), "the end of another job");
        ui.send(Message::Job(1, CmdEvent::Exited(0)));
        ui.assert_shows("Equalizer loaded");
        assert!(ui.app.job.is_none() && ui.app.route_to_eq);
        ui.send(Message::Written(EqConfig::default(), true, Err("disk full".into())));
        ui.assert_shows("Couldn't write EQ config: disk full");
    }

    #[test]
    fn freq_formatting() {
        assert_eq!(fmt_freq(31.0), "31");
        assert_eq!(fmt_freq(1000.0), "1k");
        assert_eq!(fmt_freq(16000.0), "16k");
        assert_eq!(fmt_freq(12500.0), "12.5k");
    }
}
