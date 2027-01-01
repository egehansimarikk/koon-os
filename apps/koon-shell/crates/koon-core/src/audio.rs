//! Volume and device selection of outputs and inputs, and PipeWire's buffer
//! size ([`set_quantum`]).
//!
//! PipeWire (and pipewire-pulse) expose no standard D-Bus volume API, so this
//! module talks to the sound server through its CLI: `wpctl` first, `pactl`
//! as a fallback for PulseAudio systems. Both are async so the UI thread
//! never blocks.

use std::io;
use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;

use futures::{FutureExt, SinkExt, Stream};
use tokio::io::{AsyncBufReadExt, BufReader, Lines};
use tokio::process::{Child, ChildStdout, Command};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Volume {
    /// 0–150 (PipeWire allows boosting above 100 %).
    pub percent: u8,
    pub muted: bool,
}

/// `program` with untranslated output (its text is parsed).
fn command(program: &str) -> Command {
    let mut command = Command::new(program);
    command.env("LC_ALL", "C.UTF-8");
    command
}

async fn output(program: &str, args: &[&str]) -> Option<String> {
    let out = command(program).args(args).output().await.ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Parse `wpctl get-volume` output, e.g. `Volume: 0.45 [MUTED]`.
pub fn parse_wpctl(s: &str) -> Option<Volume> {
    let rest = s.trim().strip_prefix("Volume:")?.trim();
    let level: f32 = rest.split_whitespace().next()?.parse().ok()?;
    Some(Volume {
        percent: (level * 100.0).round().clamp(0.0, 150.0) as u8,
        muted: rest.contains("[MUTED]"),
    })
}

/// Parse the first percentage in `pactl get-sink-volume` output.
fn parse_pactl_percent(s: &str) -> Option<u8> {
    s.split_whitespace()
        .find_map(|tok| tok.strip_suffix('%'))
        .and_then(|n| n.parse::<u16>().ok())
        .map(|n| n.min(150) as u8)
}

/// Current default-sink volume, or `None` if no sound server is reachable.
pub async fn get() -> Option<Volume> {
    if let Some(out) = output("wpctl", &["get-volume", "@DEFAULT_AUDIO_SINK@"]).await {
        return parse_wpctl(&out);
    }
    let vol = output("pactl", &["get-sink-volume", "@DEFAULT_SINK@"]).await?;
    let mute = output("pactl", &["get-sink-mute", "@DEFAULT_SINK@"])
        .await
        .unwrap_or_default();
    Some(Volume {
        percent: parse_pactl_percent(&vol)?,
        muted: mute.contains("yes"),
    })
}

/// `pactl subscribe`: a line per event of the sound server.
struct Events {
    lines: Lines<BufReader<ChildStdout>>,
    /// Killed when dropped.
    _child: Child,
}

impl Events {
    fn open() -> Option<Self> {
        let mut child = command("pactl")
            .arg("subscribe")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .ok()?;
        let lines = BufReader::new(child.stdout.take()?).lines();
        Some(Self {
            lines,
            _child: child,
        })
    }

    /// Wait for one that `concerns` the caller; `false` when the sound server
    /// went away.
    async fn event(&mut self, concerns: impl Fn(&str) -> bool) -> bool {
        while let Ok(Some(line)) = self.lines.next_line().await {
            if concerns(&line) {
                return true;
            }
        }
        false
    }
}

/// Is a `pactl subscribe` line about an output device or the choice of the
/// default one? (Not about a playing stream, a `sink-input`.)
fn concerns_volume(line: &str) -> bool {
    line.contains(" on sink #") || line.contains(" on source #") || line.contains(" on server")
}

/// The level of the default output and that of the default microphone.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Levels {
    pub output: Option<Volume>,
    pub input: Option<Volume>,
}

/// Both levels now and after every change, whoever made it. Without
/// `pactl` (or while the sound server is down) it is read every `poll`.
pub fn stream(poll: Duration) -> impl Stream<Item = Levels> {
    crate::stream::channel(4, async move |mut output| {
        let mut events = Events::open();
        if events.is_none() {
            log::warn!("pactl not found: reading the volume every {poll:?}");
        }
        let mut last = None;
        loop {
            let (output_level, input) = futures::join!(get(), get_input());
            let now = Levels {
                output: output_level,
                input,
            };
            if last != Some(now) {
                last = Some(now);
                if output.send(now).await.is_err() {
                    return;
                }
            }
            let alive = match &mut events {
                Some(events) => events.event(concerns_volume).await,
                None => false,
            };
            if alive {
                // One key press or slider step is several events.
                tokio::time::sleep(Duration::from_millis(40)).await;
                while let Some(events) = &mut events
                    && events.event(concerns_volume).now_or_never() == Some(true)
                {}
            } else {
                tokio::time::sleep(poll).await;
                events = Events::open();
            }
        }
    })
}

/// Change volume by `delta` percent (clamped to 0–100 %).
pub async fn change(delta: i8) {
    if delta > 0 && crate::impulse::Options::load().enabled("audio.protection.enable") {
        if let Some(vol) = get().await {
            set_volume(vol.percent.saturating_add(delta as u8)).await;
        }
        return;
    }
    let sign = if delta >= 0 { '+' } else { '-' };
    let step = delta.unsigned_abs();
    let wp = format!("{step}%{sign}");
    if output(
        "wpctl",
        &["set-volume", "-l", "1.0", "@DEFAULT_AUDIO_SINK@", &wp],
    )
    .await
    .is_none()
    {
        let pa = format!("{sign}{step}%");
        let _ = output("pactl", &["set-sink-volume", "@DEFAULT_SINK@", &pa]).await;
    }
}

/// What `audio.protection` does not let another program do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Breach {
    /// Much louder at once.
    Jump,
    /// Louder than is allowed at all.
    TooLoud,
}

/// Whether the output became louder than it may, and how loud it is to be
/// then.
pub fn breach(before: u8, now: u8, o: &crate::impulse::Options) -> Option<(Breach, u8)> {
    if !o.enabled("audio.protection.enable") || now <= before {
        return None;
    }
    let most = o.number("audio.protection.maxAllowed").clamp(0., 150.) as u8;
    let step = o
        .number("audio.protection.maxAllowedIncrease")
        .clamp(1., 150.) as u8;
    if now - before > step {
        Some((Breach::Jump, before))
    } else if now > most {
        Some((Breach::TooLoud, before.min(most)))
    } else {
        None
    }
}

/// Set the default-sink volume to `percent` (0–100).
pub async fn set_volume(percent: u8) {
    let mut percent = percent.min(100);
    let o = crate::impulse::Options::load();
    if o.enabled("audio.protection.enable") {
        let Some(vol) = get().await else { return };
        percent = percent
            .min(o.number("audio.protection.maxAllowed") as u8)
            .min(
                vol.percent
                    .saturating_add(o.number("audio.protection.maxAllowedIncrease") as u8),
            );
    }
    let level = format!("{:.2}", f32::from(percent) / 100.0);
    if output("wpctl", &["set-volume", "@DEFAULT_AUDIO_SINK@", &level])
        .await
        .is_none()
    {
        let pa = format!("{percent}%");
        let _ = output("pactl", &["set-sink-volume", "@DEFAULT_SINK@", &pa]).await;
    }
}

/// An audio output (DAC, headphones, HDMI, speakers…): a device, or one port of
/// a device that has several.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sink {
    /// `wpctl` node id or `pactl` sink name, and the port if it is one; pass to
    /// [`set_default_sink`].
    pub key: String,
    /// Human-readable description.
    pub name: String,
    pub default: bool,
    /// `false` for a port with nothing plugged in. It can be chosen all the same:
    /// not every jack reports its plug.
    pub plugged: bool,
    pub shape: Shape,
}

/// What a [`Sink`] looks like.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Shape {
    #[default]
    Speaker,
    Headphones,
    /// Headphones with a microphone.
    Headset,
    Screen,
}

impl Shape {
    /// From the first of `names` that tells: what a port is called and its type
    /// are the same in every language, descriptions are not.
    fn of<'a>(names: impl IntoIterator<Item = &'a str>) -> Self {
        let known = |name: &str| {
            let name = name.to_lowercase();
            let has = |words: &[&str]| words.iter().any(|word| name.contains(word));
            if has(&["headset", "mikrofonlu kulaklık"]) {
                Some(Self::Headset)
            } else if has(&["headphone", "earphone", "earbud", "kulaklık"]) {
                Some(Self::Headphones)
            } else if has(&["hdmi", "displayport"]) {
                Some(Self::Screen)
            } else {
                has(&["speaker", "hoparlör"]).then_some(Self::Speaker)
            }
        };
        names.into_iter().find_map(known).unwrap_or_default()
    }
}

/// Between the parts of the [`Sink::key`] of a port: the key of its device,
/// the device's name for `pactl`, and the port's.
const PORT: char = '\u{1f}';

/// The ports of an output device, from `pactl list sinks`.
#[derive(Debug, Default, PartialEq, Eq)]
struct Ports {
    /// `object.id`, which `wpctl` calls the device by.
    id: String,
    sink: String,
    active: String,
    list: Vec<Port>,
}

#[derive(Debug, PartialEq, Eq)]
struct Port {
    name: String,
    /// `Speaker`, `Headphones`, `HDMI`…
    kind: String,
    description: String,
    plugged: bool,
}

/// All outputs, default first.
pub async fn sinks() -> Vec<Sink> {
    let (status, ports) = futures::join!(
        output("wpctl", &["status"]),
        output("pactl", &["list", "sinks"]),
    );
    let list = match status {
        Some(status) => parse_wpctl_sinks(&status),
        None => pactl_sinks().await,
    };
    let mut list = with_ports(list, &parse_ports(&ports.unwrap_or_default()));
    list.sort_by_key(|s| !s.default);
    list
}

/// Parse the ports in `pactl list sinks`:
/// `<name>: <description> (type: …, priority: …, not available)`.
fn parse_ports(list: &str) -> Vec<Ports> {
    let mut sinks: Vec<Ports> = Vec::new();
    let mut in_ports = false;
    for line in list.lines() {
        if line.starts_with("Sink #") {
            sinks.push(Ports::default());
            in_ports = false;
            continue;
        }
        let Some(sink) = sinks.last_mut() else {
            continue;
        };
        if in_ports && let Some(port) = line.strip_prefix("\t\t") {
            if let Some((name, rest)) = port.split_once(": ")
                && let Some((description, details)) = rest.rsplit_once(" (type: ")
            {
                sink.list.push(Port {
                    name: name.into(),
                    kind: details.split(',').next().unwrap_or_default().into(),
                    description: description.into(),
                    plugged: !details.ends_with("not available)"),
                });
            }
            continue;
        }
        let line = line.trim();
        in_ports = line == "Ports:";
        if let Some(name) = line.strip_prefix("Name: ") {
            sink.sink = name.into();
        } else if let Some(port) = line.strip_prefix("Active Port: ") {
            sink.active = port.into();
        } else if let Some(id) = line.strip_prefix("object.id = ") {
            sink.id = id.trim_matches('"').into();
        }
    }
    sinks
}

/// `sinks` with each device that has several ports replaced by them. A laptop's
/// speakers and its headphone jack are often one device.
fn with_ports(sinks: Vec<Sink>, ports: &[Ports]) -> Vec<Sink> {
    let mut out: Vec<Sink> = Vec::new();
    let mut devices = Vec::new();
    for mut sink in sinks {
        let of = |p: &&Ports| p.id == sink.key || p.sink == sink.key;
        let ports = ports.iter().find(of);
        let Some(ports) = ports.filter(|p| p.list.len() > 1) else {
            let port = ports.and_then(|p| p.list.first());
            let port = port.into_iter().flat_map(|p| [&*p.name, &*p.kind]);
            let device = ports.map(|p| &*p.sink);
            sink.shape = Shape::of(port.chain([&*sink.name]).chain(device));
            devices.push(None);
            out.push(sink);
            continue;
        };
        for port in &ports.list {
            let active = port.name == ports.active;
            devices.push(Some(sink.name.clone()));
            out.push(Sink {
                key: [&*sink.key, &ports.sink, &port.name].join(&PORT.to_string()),
                name: port.description.clone(),
                default: sink.default && active,
                plugged: port.plugged,
                shape: Shape::of([&*port.name, &*port.kind, &*port.description]),
            });
        }
    }
    // Two sound cards can both have "Speakers".
    let names: Vec<String> = out.iter().map(|s| s.name.clone()).collect();
    for (sink, device) in out.iter_mut().zip(devices) {
        if let Some(device) = device
            && names.iter().filter(|n| **n == sink.name).count() > 1
        {
            sink.name = format!("{} · {device}", sink.name);
        }
    }
    out
}

/// Make `key` (from [`Sink::key`]) the default output.
pub async fn set_default_sink(key: &str) -> Result<(), String> {
    let mut parts = key.split(PORT);
    let key = parts.next().unwrap_or(key);
    if let (Some(sink), Some(port)) = (parts.next(), parts.next()) {
        output("pactl", &["set-sink-port", sink, port])
            .await
            .ok_or_else(|| format!("cannot switch {sink} to {port}"))?;
    }
    if key.parse::<u32>().is_ok() && output("wpctl", &["set-default", key]).await.is_some() {
        return Ok(());
    }
    output("pactl", &["set-default-sink", key])
        .await
        .map(|_| ())
        .ok_or_else(|| format!("cannot switch output to {key}"))
}

/// Parse the `Audio → Sinks` section of `wpctl status`.
pub fn parse_wpctl_sinks(status: &str) -> Vec<Sink> {
    parse_wpctl_devices(status, "Sinks:")
}

/// Parse one section (`Sinks:` or `Sources:`) of `wpctl status`'s `Audio`.
fn parse_wpctl_devices(status: &str, section: &str) -> Vec<Sink> {
    let tree = |c: char| matches!(c, '│' | '├' | '└' | '─' | ' ' | '\t');
    let mut in_audio = false;
    let mut in_sinks = false;
    let mut sinks = Vec::new();
    for line in status.lines() {
        if !line.starts_with([' ', '│', '├', '└']) {
            // Top-level section header: "Audio", "Video", "Settings"…
            in_audio = line.trim() == "Audio";
            in_sinks = false;
            continue;
        }
        if !in_audio {
            continue;
        }
        let body = line.trim_start_matches(tree);
        if body.is_empty() {
            continue;
        }
        if body.ends_with(':') {
            in_sinks = body == section;
            continue;
        }
        if !in_sinks {
            continue;
        }
        let (default, rest) = match body.strip_prefix('*') {
            Some(rest) => (true, rest.trim_start()),
            None => (false, body),
        };
        let Some((id, rest)) = rest.split_once('.') else {
            continue;
        };
        if id.trim().parse::<u32>().is_err() {
            continue;
        }
        let name = rest.split(" [vol:").next().unwrap_or(rest).trim();
        sinks.push(Sink {
            key: id.trim().to_string(),
            name: name.to_string(),
            default,
            plugged: true,
            shape: Shape::default(),
        });
    }
    sinks
}

async fn pactl_sinks() -> Vec<Sink> {
    let default = output("pactl", &["get-default-sink"])
        .await
        .map(|s| s.trim().to_string())
        .unwrap_or_default();
    let Some(list) = output("pactl", &["list", "sinks"]).await else {
        return Vec::new();
    };
    parse_pactl_sinks(&list, &default)
}

/// Parse `pactl list sinks` (`Name:` / `Description:` pairs).
fn parse_pactl_sinks(list: &str, default: &str) -> Vec<Sink> {
    let mut sinks = Vec::new();
    let mut name: Option<String> = None;
    for line in list.lines().map(str::trim) {
        if let Some(n) = line.strip_prefix("Name:") {
            name = Some(n.trim().to_string());
        } else if let Some(desc) = line.strip_prefix("Description:")
            && let Some(key) = name.take()
        {
            sinks.push(Sink {
                default: key == default,
                name: desc.trim().to_string(),
                key,
                plugged: true,
                shape: Shape::default(),
            });
        }
    }
    sinks
}

/// Sample rate (Hz) of the default output, from `pactl list sinks`
/// (`Sample Specification: s32le 2ch 192000Hz`); works on pipewire-pulse too.
pub async fn default_sample_rate() -> Option<u32> {
    let default = output("pactl", &["get-default-sink"]).await?;
    let list = output("pactl", &["list", "sinks"]).await?;
    parse_sample_rate(&list, default.trim())
}

/// Rate of the sink named `default` in `pactl list sinks` output.
pub fn parse_sample_rate(list: &str, default: &str) -> Option<u32> {
    let mut current = false;
    for line in list.lines().map(str::trim) {
        if let Some(name) = line.strip_prefix("Name:") {
            current = name.trim() == default;
        } else if current && let Some(spec) = line.strip_prefix("Sample Specification:") {
            return spec
                .split_whitespace()
                .find_map(|t| t.strip_suffix("Hz"))
                .and_then(|n| n.parse().ok());
        }
    }
    None
}

/// `48000` → `48 kHz`, `44100` → `44.1 kHz`, `192000` → `192 kHz`.
pub fn format_rate(hz: u32) -> String {
    // (`is_multiple_of` needs Rust 1.90; MSRV is 1.88.)
    if hz.rem_euclid(1000) == 0 {
        format!("{} kHz", hz / 1000)
    } else {
        format!("{:.1} kHz", f64::from(hz) / 1000.0)
    }
}

/// Toggle mute on the default sink.
pub async fn toggle_mute() {
    if output("wpctl", &["set-mute", "@DEFAULT_AUDIO_SINK@", "toggle"])
        .await
        .is_none()
    {
        let _ = output("pactl", &["set-sink-mute", "@DEFAULT_SINK@", "toggle"]).await;
    }
}

/// Default input (microphone) volume, or `None` without one.
pub async fn get_input() -> Option<Volume> {
    if let Some(out) = output("wpctl", &["get-volume", "@DEFAULT_AUDIO_SOURCE@"]).await {
        return parse_wpctl(&out);
    }
    let vol = output("pactl", &["get-source-volume", "@DEFAULT_SOURCE@"]).await?;
    let mute = output("pactl", &["get-source-mute", "@DEFAULT_SOURCE@"])
        .await
        .unwrap_or_default();
    Some(Volume {
        percent: parse_pactl_percent(&vol)?,
        muted: mute.contains("yes"),
    })
}

/// Set the default input's volume to `percent` (0–100).
pub async fn set_input_volume(percent: u8) {
    let percent = percent.min(100);
    let level = format!("{:.2}", f32::from(percent) / 100.0);
    if output("wpctl", &["set-volume", "@DEFAULT_AUDIO_SOURCE@", &level])
        .await
        .is_none()
    {
        let pa = format!("{percent}%");
        let _ = output("pactl", &["set-source-volume", "@DEFAULT_SOURCE@", &pa]).await;
    }
}

/// Toggle mute on the default input.
pub async fn toggle_input_mute() {
    if output("wpctl", &["set-mute", "@DEFAULT_AUDIO_SOURCE@", "toggle"])
        .await
        .is_none()
    {
        let _ = output("pactl", &["set-source-mute", "@DEFAULT_SOURCE@", "toggle"]).await;
    }
}

/// All input devices, default first (monitors of outputs are left out).
pub async fn sources() -> Vec<Sink> {
    let mut list = match output("wpctl", &["status"]).await {
        Some(status) => parse_wpctl_devices(&status, "Sources:"),
        None => {
            let default = output("pactl", &["get-default-source"])
                .await
                .unwrap_or_default();
            let list = output("pactl", &["list", "sources"])
                .await
                .unwrap_or_default();
            let mut sources = parse_pactl_sinks(&list, default.trim());
            sources.retain(|s| !s.key.ends_with(".monitor"));
            sources
        }
    };
    list.sort_by_key(|s| !s.default);
    list
}

/// Make `key` (from [`sources`]) the default input.
pub async fn set_default_source(key: &str) -> Result<(), String> {
    if key.parse::<u32>().is_ok() && output("wpctl", &["set-default", key]).await.is_some() {
        return Ok(());
    }
    output("pactl", &["set-default-source", key])
        .await
        .map(|_| ())
        .ok_or_else(|| format!("cannot switch input to {key}"))
}

/// A program that plays or records.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct App {
    /// `pactl`'s number of the stream; pass it to [`set_app_volume`].
    pub id: u32,
    pub name: String,
    /// What it plays, if it says so.
    pub media: String,
    /// Names that its icon may have, the likeliest first.
    pub icons: Vec<String>,
    pub percent: u8,
    pub muted: bool,
}

/// Which of the programs: those that play or those that record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Output,
    Input,
}

impl Direction {
    /// As `pactl` calls its streams.
    fn stream(self) -> &'static str {
        match self {
            Self::Output => "sink-input",
            Self::Input => "source-output",
        }
    }
}

/// Parse `pactl list sink-inputs` (or `source-outputs`). Its JSON lacks every
/// letter that is not ASCII.
fn parse_apps(list: &str) -> Vec<App> {
    #[derive(Default)]
    struct Stream<'a> {
        id: Option<u32>,
        percent: Option<u8>,
        muted: bool,
        properties: Vec<(&'a str, &'a str)>,
    }
    let mut streams: Vec<Stream> = Vec::new();
    for line in list.lines() {
        if !line.starts_with(char::is_whitespace) {
            // `Sink Input #46`
            let id = line.rsplit_once('#').and_then(|(_, id)| id.parse().ok());
            if id.is_some() {
                streams.push(Stream {
                    id,
                    ..Stream::default()
                });
            }
            continue;
        }
        let Some(stream) = streams.last_mut() else {
            continue;
        };
        let line = line.trim();
        if let Some((key, value)) = line.split_once(" = ") {
            let value = value.strip_prefix('"').unwrap_or(value);
            let value = value.strip_suffix('"').unwrap_or(value);
            stream.properties.push((key, value));
        } else if let Some(muted) = line.strip_prefix("Mute: ") {
            stream.muted = muted == "yes";
        } else if let Some(volume) = line.strip_prefix("Volume: ") {
            stream.percent = parse_pactl_percent(volume);
        }
    }
    let app = |stream: Stream| {
        let text = |key: &str| {
            let property = stream.properties.iter().find(|(k, _)| *k == key);
            property.map_or("", |(_, v)| if *v == "(null)" { "" } else { v })
        };
        // Filters, such as an equalizer, are no programs, and neither is what
        // only shows how loud it is.
        if !text("node.link-group").is_empty() || text("stream.monitor") == "true" {
            return None;
        }
        let names = [
            "application.name",
            "node.description",
            "node.name",
            "application.process.binary",
        ];
        let name = names.map(text).into_iter().find(|n| !n.is_empty())?;
        let icons = [
            "application.icon-name",
            "application.icon_name",
            "application.id",
            "pipewire.access.portal.app_id",
            "application.process.binary",
            "node.name",
        ];
        let icons = icons.map(text).into_iter().filter(|n| !n.is_empty());
        let mut icons: Vec<String> = icons.map(str::to_owned).collect();
        icons.push(name.to_lowercase().replace(' ', "-"));
        let media = text("media.name");
        Some(App {
            id: stream.id?,
            media: if media == name { "" } else { media }.to_owned(),
            name: name.to_owned(),
            icons,
            percent: stream.percent?,
            muted: stream.muted,
        })
    };
    streams.into_iter().filter_map(app).collect()
}

/// The programs now and after every change. Ends without `pactl`.
pub fn apps(direction: Direction) -> impl Stream<Item = Vec<App>> {
    crate::stream::channel(4, async move |mut output| {
        let list = format!("{}s", direction.stream());
        let about = format!(" on {} #", direction.stream());
        let Some(mut events) = Events::open() else {
            log::warn!("pactl not found: cannot list what plays");
            return;
        };
        let mut last = None;
        loop {
            let now = self::output("pactl", &["list", &list]).await;
            let now = parse_apps(&now.unwrap_or_default());
            if last.as_ref() != Some(&now) {
                last = Some(now.clone());
                if output.send(now).await.is_err() {
                    return;
                }
            }
            if !events.event(|line| line.contains(&about)).await {
                return;
            }
            // Several come at once.
            tokio::time::sleep(Duration::from_millis(40)).await;
            while events.event(|line| line.contains(&about)).now_or_never() == Some(true) {}
        }
    })
}

pub async fn set_app_volume(direction: Direction, id: u32, percent: u8) {
    let command = format!("set-{}-volume", direction.stream());
    let percent = format!("{}%", percent.min(100));
    let _ = output("pactl", &[&command, &id.to_string(), &percent]).await;
}

pub async fn toggle_app_mute(direction: Direction, id: u32) {
    let command = format!("set-{}-mute", direction.stream());
    let _ = output("pactl", &[&command, &id.to_string(), "toggle"]).await;
}

// ---------------------------------------------------------------------------
// Buffer size (PipeWire quantum)
// ---------------------------------------------------------------------------

/// Buffer sizes offered, in samples: low latency first, safest last. Slow
/// CPUs miss the deadline of small buffers while a browser plays audio, which
/// is heard as dropouts.
pub const QUANTA: [u32; 4] = [256, 512, 1024, 2048];

/// Written by [`set_quantum`]. Sorted last, so it wins over the user's own
/// snippets.
fn quantum_conf_path() -> PathBuf {
    crate::config::config_home().join("pipewire/pipewire.conf.d/99-koon-quantum.conf")
}

/// PipeWire reads the snippet when it starts. `clock.force-quantum` exists
/// only at run time; pinning default, minimum and maximum does the same.
fn quantum_conf(quantum: u32) -> String {
    format!(
        "# Written by Kōon Settings (Sound: audio buffer). \"Automatic\" there\n\
         # removes this file.\n\
         context.properties = {{\n    \
             default.clock.quantum     = {quantum}\n    \
             default.clock.min-quantum = {quantum}\n    \
             default.clock.max-quantum = {quantum}\n\
         }}\n"
    )
}

fn parse_quantum_conf(conf: &str) -> Option<u32> {
    conf.lines().find_map(|l| {
        let (key, value) = l.split_once('=')?;
        (key.trim() == "default.clock.quantum")
            .then(|| value.trim().parse().ok())
            .flatten()
    })
}

/// `key` in `pw-metadata -n settings` output
/// (`update: id:0 key:'clock.quantum' value:'1024' type:''`).
fn parse_metadata(out: &str, key: &str) -> Option<u32> {
    let key = format!("key:'{key}'");
    out.lines()
        .find(|l| l.contains(&key))?
        .split("value:'")
        .nth(1)?
        .split('\'')
        .next()?
        .parse()
        .ok()
}

/// The fixed buffer size: the one forced in the running PipeWire, else the
/// saved one. `Some(None)` = automatic, `None` = PipeWire is not reachable.
pub async fn quantum() -> Option<Option<u32>> {
    let out = output("pw-metadata", &["-n", "settings", "0"]).await?;
    let forced = parse_metadata(&out, "clock.force-quantum")?;
    if forced > 0 {
        return Some(Some(forced));
    }
    let saved = tokio::fs::read_to_string(quantum_conf_path()).await.ok();
    Some(saved.as_deref().and_then(parse_quantum_conf))
}

async fn set_metadata(key: &str, value: u32) -> Result<(), String> {
    let value = value.to_string();
    output("pw-metadata", &["-n", "settings", "0", key, &value])
        .await
        .map(|_| ())
        .ok_or_else(|| "pw-metadata failed (is PipeWire running?)".to_string())
}

/// Use a fixed buffer size (`None`: automatic), now and after every restart
/// of PipeWire.
pub async fn set_quantum(quantum: Option<u32>) -> Result<(), String> {
    set_metadata("clock.force-quantum", quantum.unwrap_or(0)).await?;
    let path = quantum_conf_path();
    let Some(quantum) = quantum else {
        let pinned = tokio::fs::read_to_string(&path)
            .await
            .ok()
            .as_deref()
            .and_then(parse_quantum_conf);
        match tokio::fs::remove_file(&path).await {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e.to_string()),
            _ => {}
        }
        // PipeWire started with the snippet: release its limits now as well
        // (these are PipeWire's own defaults).
        let now = output("pw-metadata", &["-n", "settings", "0"])
            .await
            .unwrap_or_default();
        let (min, max) = (
            parse_metadata(&now, "clock.min-quantum"),
            parse_metadata(&now, "clock.max-quantum"),
        );
        if pinned.is_some() && min == max {
            set_metadata("clock.min-quantum", 32).await?;
            set_metadata("clock.max-quantum", 2048).await?;
            set_metadata("clock.quantum", 1024).await?;
        }
        return Ok(());
    };
    let save = async {
        if let Some(dir) = path.parent() {
            tokio::fs::create_dir_all(dir).await?;
        }
        tokio::fs::write(&path, quantum_conf(quantum)).await
    };
    save.await.map_err(|e| format!("{}: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sudden_loud_sound_is_stopped() {
        let o = crate::impulse::Options::default();
        assert_eq!(breach(10, 100, &o), None, "not asked for");
        let o = o.with("audio.protection.enable", true.into());
        assert_eq!(breach(40, 50, &o), None);
        assert_eq!(breach(40, 51, &o), Some((Breach::Jump, 40)));
        assert_eq!(breach(95, 100, &o), Some((Breach::TooLoud, 95)));
        assert_eq!(breach(100, 30, &o), None, "quieter is fine");
    }

    #[test]
    fn programs_that_play() {
        let list = "Sink Input #46\n\tDriver: PipeWire\n\tMute: yes\n\
            \tVolume: front-left: 42598 /  65% / -11.23 dB,   front-right: 42598 /  65%\n\
            \t        balance 0.00\n\tProperties:\n\
            \t\tapplication.name = \"Firefox\"\n\t\tmedia.name = \"Şarkı = \"x\" - 1\"\n\
            \t\tapplication.process.binary = \"firefox\"\n\n\
            Sink Input #47\n\tMute: no\n\tVolume: mono: 65536 / 100% / 0.00 dB\n\tProperties:\n\
            \t\tnode.name = \"koondsp.playback\"\n\t\tnode.link-group = \"koondsp\"\n";
        let apps = parse_apps(list);
        assert_eq!(apps.len(), 1);
        assert_eq!((apps[0].id, apps[0].percent, apps[0].muted), (46, 65, true));
        assert_eq!(apps[0].name, "Firefox");
        assert_eq!(apps[0].media, "Şarkı = \"x\" - 1");
        assert_eq!(apps[0].icons, ["firefox", "firefox"]);
        assert!(parse_apps("").is_empty());
    }

    #[test]
    fn only_devices_refresh_the_levels() {
        assert!(concerns_volume("Event 'change' on sink #54"));
        assert!(concerns_volume("Event 'change' on server #4294967295"));
        assert!(!concerns_volume("Event 'change' on sink-input #181"));
        assert!(!concerns_volume("Event 'new' on client #181"));
        // The microphone is shown while it is muted.
        assert!(concerns_volume("Event 'change' on source #55"));
        assert!(!concerns_volume("Event 'new' on source-output #55"));
    }

    #[test]
    fn parses_sample_rate() {
        let list = "Sink #1\n\tName: a\n\tSample Specification: s16le 2ch 44100Hz\n\
                    Sink #2\n\tName: b\n\tSample Specification: s32le 2ch 192000Hz\n";
        assert_eq!(parse_sample_rate(list, "b"), Some(192_000));
        assert_eq!(parse_sample_rate(list, "a"), Some(44_100));
        assert_eq!(parse_sample_rate(list, "zz"), None);
        assert_eq!(format_rate(48_000), "48 kHz");
        assert_eq!(format_rate(44_100), "44.1 kHz");
        assert_eq!(format_rate(192_000), "192 kHz");
    }

    #[test]
    fn parses_wpctl() {
        assert_eq!(
            parse_wpctl("Volume: 0.45\n"),
            Some(Volume {
                percent: 45,
                muted: false
            })
        );
        assert_eq!(
            parse_wpctl("Volume: 1.00 [MUTED]"),
            Some(Volume {
                percent: 100,
                muted: true
            })
        );
        assert_eq!(parse_wpctl("garbage"), None);
    }

    const WPCTL_STATUS: &str = "PipeWire 'pipewire-0' [1.2.7, u@host, cookie:1]
 └─ Clients:
        33. WirePlumber                         [1.2.7, u@host, pid:1]

Audio
 ├─ Devices:
 │      45. Built-in Audio                      [alsa]
 │  
 ├─ Sinks:
 │  *   47. Built-in Audio Analog Stereo        [vol: 0.45]
 │      52. FiiO K3 DAC                         [vol: 1.00 MUTED]
 │  
 ├─ Sources:
 │  *   48. Built-in Audio Analog Stereo        [vol: 1.00]
 │  
 └─ Streams:

Video
 ├─ Devices:
 ├─ Sinks:
 │      60. Fake video sink
";

    #[test]
    fn parses_wpctl_sinks() {
        let sinks = parse_wpctl_sinks(WPCTL_STATUS);
        assert_eq!(
            sinks,
            vec![
                Sink {
                    key: "47".into(),
                    name: "Built-in Audio Analog Stereo".into(),
                    default: true,
                    plugged: true,
                    shape: Shape::Speaker,
                },
                Sink {
                    key: "52".into(),
                    name: "FiiO K3 DAC".into(),
                    default: false,
                    plugged: true,
                    shape: Shape::Speaker,
                },
            ]
        );
    }

    #[test]
    fn parses_wpctl_sources() {
        let sources = parse_wpctl_devices(WPCTL_STATUS, "Sources:");
        assert_eq!(sources.len(), 1);
        assert_eq!(sources[0].key, "48");
        assert!(sources[0].default);
    }

    /// Of a laptop whose speakers and headphone jack are one device.
    const PACTL_SINKS: &str = "Sink #35
\tState: SUSPENDED
\tName: koondsp
\tDescription: koondsp
\tProperties:
\t\tobject.id = \"35\"
\tFormats:
\t\tpcm
Sink #365
\tName: alsa_output.pci-0000_00_1f.3.analog-stereo
\tDescription: Built-in Audio Analog Stereo
\tProperties:
\t\tobject.id = \"47\"
\t\tspa.object.id = \"2\"
\tPorts:
\t\tanalog-output-speaker: Speakers (type: Speaker, priority: 10000, availability group: Legacy 3, availability unknown)
\t\tanalog-output-headphones: Headphones (type: Headphones, priority: 9900, availability group: Legacy 2, not available)
\tActive Port: analog-output-speaker
\tFormats:
\t\tpcm
Sink #52
\tName: alsa_output.usb-FiiO
\tDescription: FiiO K3 DAC
\tProperties:
\t\tobject.id = \"52\"
\tPorts:
\t\tanalog-output: Analog Output (type: Analog, priority: 9900, availability unknown)
\tActive Port: analog-output
";

    #[test]
    fn outputs_are_told_apart_in_every_language() {
        let turkish = PACTL_SINKS
            .replace(": Speakers", ": Hoparlörler")
            .replace(": Headphones", ": Kulaklık");
        let sinks = with_ports(parse_wpctl_sinks(WPCTL_STATUS), &parse_ports(&turkish));
        let show: Vec<_> = sinks.iter().map(|s| (&*s.name, s.shape)).collect();
        assert_eq!(
            show,
            [
                ("Hoparlörler", Shape::Speaker),
                ("Kulaklık", Shape::Headphones),
                ("FiiO K3 DAC", Shape::Speaker),
            ]
        );
        assert_eq!(Shape::of(["headset-output", "Headphones"]), Shape::Headset);
        assert_eq!(Shape::of(["hdmi-output-0", "HDMI"]), Shape::Screen);
        assert_eq!(Shape::of(["x", "USB Headphone Set"]), Shape::Headphones);
    }

    #[test]
    fn a_device_with_several_ports_is_listed_by_port() {
        let list = |pactl: &str| with_ports(parse_wpctl_sinks(WPCTL_STATUS), &parse_ports(pactl));
        let show = |sinks: &[Sink]| -> Vec<(String, bool, bool)> {
            (sinks.iter().map(|s| (s.name.clone(), s.default, s.plugged))).collect()
        };
        let sinks = list(PACTL_SINKS);
        assert_eq!(
            show(&sinks),
            [
                ("Speakers".into(), true, true),
                ("Headphones".into(), false, false),
                ("FiiO K3 DAC".into(), false, true),
            ]
        );
        assert_eq!(
            sinks[1].key.split(PORT).collect::<Vec<_>>(),
            [
                "47",
                "alsa_output.pci-0000_00_1f.3.analog-stereo",
                "analog-output-headphones"
            ]
        );
        assert_eq!(sinks[2].key, "52");

        // Headphones plugged in and in use.
        let plugged = PACTL_SINKS
            .replace("Legacy 2, not available", "Legacy 2, available")
            .replace(
                "Active Port: analog-output-speaker",
                "Active Port: analog-output-headphones",
            );
        assert_eq!(
            show(&list(&plugged))[..2],
            [
                ("Speakers".into(), false, true),
                ("Headphones".into(), true, true),
            ]
        );
        // Without `pactl` the devices are all there is.
        assert_eq!(list(""), parse_wpctl_sinks(WPCTL_STATUS));
    }

    #[test]
    fn ports_of_the_same_name_say_whose_they_are() {
        let second = PACTL_SINKS.replace(
            "\t\tanalog-output: Analog Output (type: Analog",
            "\t\tline: Line Out (type: Line)\n\t\tspk: Speakers (type: Speaker",
        );
        let sinks = with_ports(parse_wpctl_sinks(WPCTL_STATUS), &parse_ports(&second));
        let names: Vec<&str> = sinks.iter().map(|s| &*s.name).collect();
        assert_eq!(
            names,
            [
                "Speakers · Built-in Audio Analog Stereo",
                "Headphones",
                "Line Out",
                "Speakers · FiiO K3 DAC"
            ]
        );
    }

    #[test]
    fn quantum_metadata_and_conf() {
        let out = "Found \"settings\" metadata 32\n\
                   update: id:0 key:'clock.quantum' value:'1024' type:''\n\
                   update: id:0 key:'clock.force-quantum' value:'2048' type:''\n";
        assert_eq!(parse_metadata(out, "clock.force-quantum"), Some(2048));
        assert_eq!(parse_metadata(out, "clock.quantum"), Some(1024));
        assert_eq!(parse_metadata(out, "clock.min-quantum"), None);
        for q in QUANTA {
            assert_eq!(parse_quantum_conf(&quantum_conf(q)), Some(q));
        }
        assert!(quantum_conf(1024).contains("context.properties = {\n"));
    }

    #[test]
    fn parses_pactl_sinks() {
        let list = "Sink #1\n\tState: RUNNING\n\tName: alsa_output.a\n\tDescription: Speakers\n\nSink #2\n\tName: bluez.b\n\tDescription: Buds\n";
        let sinks = parse_pactl_sinks(list, "bluez.b");
        assert_eq!(sinks.len(), 2);
        assert_eq!(sinks[1].name, "Buds");
        assert!(sinks[1].default && !sinks[0].default);
    }

    #[test]
    fn parses_pactl() {
        let s =
            "Volume: front-left: 29491 /  45% / -20.81 dB,   front-right: 29491 /  45% / -20.81 dB";
        assert_eq!(parse_pactl_percent(s), Some(45));
    }
}
