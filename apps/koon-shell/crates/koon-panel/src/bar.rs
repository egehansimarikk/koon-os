//! The bar of each screen, and the card that tells more about a part of it.
//!
//! One bar is one [`LayerWindow`]. It is larger than what is seen of it (round
//! corners below it, room to slide away), so its input region is the strip that
//! can be used. The two families have a window each: [`BarWindow`], along any
//! edge, and [`WaffleBarWindow`].

use std::collections::HashMap;
use std::time::Duration;

use koon_core::audio::Levels;
use koon_core::dbus::battery::{self, Details};
use koon_core::dbus::bluetooth;
use koon_core::dbus::mpris::{self, PlaybackStatus, Player};
use koon_core::hyprland::{ipc, keys, screens};
use koon_core::impulse::{Options, format_clock};
use koon_core::locale::text;
use koon_core::pictures::{self, Tinted};
use koon_core::services::{self, Todo};
use slint::{Color, Image};

use crate::desktop::Screen;
use crate::views::{blocking, media::clean_title, quietly};
use crate::*;

/// Across the bar, upright or not.
const DEPTH: u32 = 40;
const DEPTH_UPRIGHT: u32 = 46;
const DEPTH_WAFFLE: u32 = 48;
/// The corners below a bar that has no gap.
const CORNER: u32 = 23;
/// Between the windows, and around a bar that floats.
const GAP: u32 = 5;
/// Of a picture on a workspace, and beside its number.
const APP_ICON: (f32, f32) = (18., 14.);
const TRAY_ICON: f32 = 20.;
/// Of a card; what it shows lies in it.
const CARD: u32 = 560;
/// Tasks that the card of the clock shows.
const TASKS: usize = 5;

mod words {
    koon_core::texts! {
        launcher = "Applications", "Uygulamalar";
        overview = "Overview", "Genel bakış";
        left = "Left sidebar", "Sol kenar çubuğu";
        right = "Right sidebar", "Sağ kenar çubuğu";
        center = "Action center", "Eylem merkezi";
        quick_settings = "Quick Settings", "Hızlı Ayarlar";
        notifications = "Notifications", "Bildirimler";
        resources = "Resources", "Kaynaklar";
        media = "Media", "Medya";
        workspaces = "Workspaces", "Çalışma alanları";
        clock = "Clock", "Saat";
        battery = "Battery", "Pil";
        weather = "Weather", "Hava durumu";
        more_icons = "Hidden icons", "Gizli simgeler";
        recording = "Recording", "Kaydediyor";
        updates = "Updates available", "Güncelleme var";
        performance = "Performance", "Performans";
        desktop = "Desktop", "Masaüstü";
        workspace = "Workspace", "Çalışma alanı";
        no_media = "No media", "Medya yok";
    }
}

/// What a card is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Card {
    Resources,
    Media,
    Clock,
    Battery,
    Weather,
    /// The icons that are kept off the bar.
    Tray,
}

impl Card {
    fn parse(name: &str) -> Option<Self> {
        Some(match name {
            "resources" => Self::Resources,
            "media" => Self::Media,
            "clock" => Self::Clock,
            "battery" => Self::Battery,
            "weather" => Self::Weather,
            _ => return None,
        })
    }
}

#[derive(Debug, Clone)]
pub enum Event {
    /// The pointer came to the bar of a screen, or left it.
    Hover(String, bool),
    /// So for a part of it, whose middle is given.
    Hint(String, String, f32, bool),
    Gone,
    Levels(Levels),
    Bluetooth(bluetooth::Brief),
    Layout(Option<String>),
    Player(Option<Player>),
    Icons(Vec<(String, Option<Pixels>)>),
    Details(Option<Details>),
    Agenda(Vec<Todo>, u64),
    /// The Super key went down, or up.
    Super(bool),
    /// It has been down for the time that something waits for.
    Held(u64, Held),
    Space(i64),
    Step(bool),
    Special,
    Media(String),
    Brightness(bool),
    RefreshWeather,
    Tray {
        screen: String,
        key: String,
        button: String,
        place: f32,
    },
    MoreTray(String, f32),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Held {
    Bar,
    Numbers,
}

/// Something beside the bar of a screen.
#[derive(Debug, Clone, PartialEq)]
pub struct Place {
    pub screen: String,
    pub at: f32,
}

#[derive(Default)]
pub struct Bar {
    hovered: Option<String>,
    card: Option<(Card, Place)>,
    popover: Popover,
    /// Where the menu of a tray icon goes.
    pub menu: Option<Place>,
    pub player: Option<Player>,
    microphone: Option<Volume>,
    bluetooth: bluetooth::Brief,
    layout: Option<String>,
    icons: HashMap<String, Option<Tinted>>,
    details: Option<Details>,
    tasks: Vec<Todo>,
    uptime: u64,
    /// Counts how often Super went down.
    pressed: u64,
    held: bool,
    held_bar: bool,
    numbers: bool,
    /// Notifications that were there when the right sidebar was last open.
    seen: u32,
    /// The assistant answered, or pictures came, while nobody looked.
    pub ping: bool,
}

fn event(event: Event) -> Message {
    Message::Bar(event)
}

pub fn streams() -> Task<Message> {
    Task::batch([
        Task::run(bluetooth::brief_stream(), |b| event(Event::Bluetooth(b))),
        Task::run(keys::layouts(), |layout| event(Event::Layout(layout))),
        Task::run(keys::super_key(), |down| event(Event::Super(down))),
    ])
}

/// Which edge the bar is at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Edge {
    pub vertical: bool,
    /// At the bottom, or at the right.
    pub far: bool,
}

impl Edge {
    pub fn of(o: &Options) -> Self {
        if o.waffle() {
            Self {
                vertical: false,
                far: o.enabled("waffles.bar.bottom"),
            }
        } else {
            Self {
                vertical: o.enabled("bar.vertical"),
                far: o.enabled("bar.bottom"),
            }
        }
    }

    fn anchor(self) -> Anchor {
        match (self.vertical, self.far) {
            (false, false) => Anchor::TOP,
            (false, true) => Anchor::BOTTOM,
            (true, false) => Anchor::LEFT,
            (true, true) => Anchor::RIGHT,
        }
    }

    /// Of a surface that lies beside the bar, `along` from its start.
    fn beside(self, along: i32, across: i32) -> (Anchor, Margin) {
        let mut margin = Margin::default();
        let start = if self.vertical {
            margin.top = along;
            Anchor::TOP
        } else {
            margin.left = along;
            Anchor::LEFT
        };
        match (self.vertical, self.far) {
            (false, false) => margin.top = across,
            (false, true) => margin.bottom = across,
            (true, false) => margin.left = across,
            (true, true) => margin.right = across,
        }
        (self.anchor() | start, margin)
    }
}

/// The room a bar takes. `strip` is where it takes clicks, across it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Room {
    surface: u32,
    exclusive: i32,
    strip: u32,
}

impl Room {
    fn of(o: &Options, revealed: bool) -> Self {
        if o.waffle() {
            return Self {
                surface: DEPTH_WAFFLE,
                exclusive: DEPTH_WAFFLE as i32,
                strip: DEPTH_WAFFLE,
            };
        }
        let depth = if o.enabled("bar.vertical") {
            DEPTH_UPRIGHT
        } else {
            DEPTH
        };
        let style = o.number("bar.cornerStyle") as i32;
        // A bar that floats has a gap of its own on both sides, and the
        // windows have theirs.
        let floats = style == 1;
        let taken = if floats { depth + GAP } else { depth };
        let surface = match style {
            0 if o.enabled("bar.showBackground") => depth + CORNER,
            1 => depth + 2 * GAP,
            _ => depth,
        };
        let hides = o.enabled("bar.autoHide.enable");
        let pushes = !hides || o.enabled("bar.autoHide.pushWindows") && revealed;
        let hover = o.number("bar.autoHide.hoverRegionWidth").clamp(1., 20.) as u32;
        Self {
            surface,
            exclusive: if pushes { taken as i32 } else { 0 },
            strip: if revealed { taken } else { hover },
        }
    }
}

/// How far from the edge of the screen something beside the bar is.
pub fn clearance(o: &Options) -> i32 {
    (Room::of(o, true).strip + GAP) as i32
}

/// Less is shown on a small screen: 0 is everything.
fn form(o: &Options, length: i32) -> i32 {
    let shorter = [1200, 1000].iter().filter(|limit| length <= **limit);
    if o.enabled("bar.vertical") {
        0
    } else {
        shorter.count() as i32
    }
}

fn percent(share: f32) -> String {
    format!("{}", (share * 100.).round())
}

/// `3.5 GB` of KiB.
fn gigabytes(kib: f32) -> String {
    format!("{:.1} GB", kib / 1024. / 1024.)
}

fn hours(seconds: u64) -> String {
    let (hours, minutes) = (seconds / 3600, seconds / 60 % 60);
    let minutes = format!("{minutes}{}", text("m", " dk"));
    if hours == 0 {
        return minutes;
    }
    format!("{hours}{} {minutes}", text("h", " sa"))
}

/// A share as a number that is `now` of 60 minutes, or a time without hours.
fn minutes(time: Duration) -> String {
    let seconds = time.as_secs();
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

/// `12:34 PM` one below the other.
fn stacked(time: &str) -> Vec<SharedString> {
    let parts = time.split([':', ' ', '.']);
    parts.filter(|p| !p.is_empty()).map(Into::into).collect()
}

/// The number of a workspace, as the user wants it written.
fn label(o: &Options, id: i64) -> String {
    let mut names = o.strings("bar.workspaces.numberMap");
    let name = usize::try_from(id - 1).ok().and_then(|i| names.nth(i));
    name.map_or_else(|| id.to_string(), ToOwned::to_owned)
}

/// The group of workspaces that `active` is in.
fn group(active: i64, shown: i64) -> std::ops::Range<i64> {
    let first = (active.max(1) - 1) / shown * shown + 1;
    first..first + shown
}

/// Does not redraw what a card says while it stays the same.
#[derive(Debug, Clone, Default, PartialEq)]
struct Group {
    icon: Option<&'static [u8]>,
    title: String,
    detail: String,
    lines: Vec<(Option<&'static [u8]>, String, String)>,
    note: String,
}

impl Group {
    fn new(icon: &'static [u8], title: impl Into<String>) -> Self {
        Self {
            icon: Some(icon),
            title: title.into(),
            ..Self::default()
        }
    }

    fn line(mut self, icon: &'static [u8], label: &str, value: impl Into<String>) -> Self {
        (self.lines).push((Some(icon), label.to_owned(), value.into()));
        self
    }

    fn show(&self) -> PopupGroup {
        let picture = |icon: Option<&'static [u8]>| icon.map(glyph).unwrap_or_default();
        let line = |(icon, label, value): &(Option<&'static [u8]>, String, String)| PopupLine {
            icon: picture(*icon),
            label: label.into(),
            value: value.into(),
        };
        let lines: Vec<_> = self.lines.iter().map(line).collect();
        PopupGroup {
            icon: picture(self.icon),
            title: self.title.as_str().into(),
            detail: self.detail.as_str().into(),
            lines: slint::ModelRc::new(slint::VecModel::from(lines)),
            note: self.note.as_str().into(),
        }
    }
}

impl Bar {
    /// Icons for windows that were not there before.
    pub fn load_icons(&mut self, states: &[screens::Screen]) -> Task<Message> {
        let spaces = states.iter().flat_map(|s| &s.spaces);
        let mut classes: Vec<String> = Vec::new();
        for space in spaces {
            if !self.icons.contains_key(&space.class) && !classes.contains(&space.class) {
                classes.push(space.class.clone());
            }
        }
        if classes.is_empty() {
            return Task::none();
        }
        // Asked for once, also if there is none.
        self.icons
            .extend(classes.iter().map(|class| (class.clone(), None)));
        let read = blocking(move || crate::views::overview::icons(classes));
        Task::perform(read, |icons| event(Event::Icons(icons.unwrap_or_default())))
    }

    fn has_card(&self, card: Card) -> bool {
        self.popover.is_open() && self.card.as_ref().is_some_and(|(c, _)| *c == card)
    }

    pub fn takes_clicks(&self) -> bool {
        self.has_card(Card::Tray)
    }

    /// The sidebar was opened: what is new has been seen.
    pub fn see(&mut self, center: Option<CenterState>) {
        self.seen = center.map_or(0, |c| c.count);
    }

    pub fn seen(&self) -> u32 {
        self.seen
    }

    pub fn lost(&mut self) {
        self.popover = Popover::Closed;
        self.card = None;
    }
}

impl Panel {
    pub fn close_card(&mut self) -> Task<Message> {
        self.bar.popover.close(self.look.pace, event(Event::Gone))
    }

    fn open_card(&mut self, card: Card, place: Place) -> Task<Message> {
        self.bar.card = Some((card, place));
        self.bar.popover.open();
        match card {
            Card::Battery => Task::perform(battery::details(), |d| event(Event::Details(d))),
            Card::Clock => Task::perform(
                blocking(|| {
                    let up = std::fs::read_to_string("/proc/uptime").unwrap_or_default();
                    let up = up.split('.').next().and_then(|s| s.parse().ok());
                    (services::todos().unwrap_or_default(), up.unwrap_or(0))
                }),
                |read| {
                    let (tasks, uptime) = read.unwrap_or_default();
                    event(Event::Agenda(tasks, uptime))
                },
            ),
            _ => Task::none(),
        }
    }

    pub fn update_bar(&mut self, message: Event) -> Task<Message> {
        let o = &self.config.impulse;
        match message {
            Event::Hover(screen, inside) => {
                if inside {
                    self.bar.hovered = Some(screen);
                } else if self.bar.hovered.as_ref() == Some(&screen) {
                    self.bar.hovered = None;
                }
            }
            Event::Hint(screen, name, at, there) => {
                let Some(card) = Card::parse(&name) else {
                    return Task::none();
                };
                let open = self.bar.has_card(card);
                let clicked = o.enabled("bar.tooltips.clickToShow");
                if !there || clicked && open {
                    return if open {
                        self.close_card()
                    } else {
                        Task::none()
                    };
                }
                // Something else that is open is more than a hint.
                let busy = self.bar.takes_clicks()
                    || self.tray.popover.is_open()
                    || self.qs_popover.is_open()
                    || self.views.any_is_open();
                if !busy {
                    return self.open_card(card, Place { screen, at });
                }
            }
            Event::Gone => {
                self.bar.popover.gone();
                if !self.bar.popover.is_shown() {
                    self.bar.card = None;
                }
            }
            Event::Levels(levels) => {
                // A query that fails once doesn't mean that it is gone.
                self.bar.microphone = levels.input.or(self.bar.microphone);
                let before = self.status.volume;
                self.set_volume(levels.output);
                if let (Some(before), Some(now)) = (before, levels.output) {
                    return self.volume_changed(before, now);
                }
            }
            Event::Bluetooth(state) => self.bar.bluetooth = state,
            Event::Layout(layout) => self.bar.layout = layout,
            Event::Player(player) => {
                let info = player.as_ref().map(|p| &p.info);
                self.deck.media = info
                    .map(|i| format!("{} · {}", i.artist, i.title))
                    .unwrap_or_default();
                self.bar.player = player;
            }
            Event::Icons(icons) => {
                let disc = |p: Pixels| {
                    let side = p.width();
                    let picture = pictures::from_rgba(side, p.height(), p.as_bytes().to_vec());
                    let round = |p| pictures::rounded(&p, side, side, side as f32 / 2.);
                    Tinted::new(&picture.map_or(p, round))
                };
                let icons = icons.into_iter().map(|(class, p)| (class, p.map(disc)));
                self.bar.icons.extend(icons);
            }
            Event::Details(details) => self.bar.details = details,
            Event::Agenda(tasks, uptime) => {
                self.bar.tasks = tasks.into_iter().filter(|t| !t.done).collect();
                self.bar.uptime = uptime;
            }
            Event::Super(down) => {
                self.bar.pressed += 1;
                self.bar.held = down;
                if !down {
                    (self.bar.held_bar, self.bar.numbers) = (false, false);
                    return Task::none();
                }
                let after = |key: &str, what| {
                    let delay = Duration::from_millis(o.number(key).clamp(0., 10_000.) as u64);
                    Task::after(delay, event(Event::Held(self.bar.pressed, what)))
                };
                let hides = o.enabled("bar.autoHide.enable")
                    && o.enabled("bar.autoHide.showWhenPressingSuper.enable");
                let bar = if hides {
                    after("bar.autoHide.showWhenPressingSuper.delay", Held::Bar)
                } else {
                    Task::none()
                };
                let numbers = after("bar.workspaces.showNumberDelay", Held::Numbers);
                return Task::batch([bar, numbers]);
            }
            Event::Held(pressed, what) => {
                if self.bar.held && pressed == self.bar.pressed {
                    match what {
                        Held::Bar => self.bar.held_bar = true,
                        Held::Numbers => self.bar.numbers = true,
                    }
                }
            }
            Event::Space(id) => return quietly(ipc::focus_workspace(id)),
            Event::Step(up) => return quietly(ipc::step_workspace(if up { -1 } else { 1 })),
            Event::Special => return quietly(ipc::toggle_special()),
            Event::Media(button) => {
                let command = match button.as_str() {
                    "middle" => MediaCommand::PlayPause,
                    "right" | "forward" => MediaCommand::Next,
                    "back" => MediaCommand::Previous,
                    _ => return self.update_view(views::Event::Toggle(View::Media)),
                };
                if let Some(player) = &self.bar.player {
                    let name = player.info.player.clone();
                    return quietly(async move { mpris::command(&name, command).await });
                }
            }
            Event::Brightness(up) => {
                return self.run_command(if up {
                    Command::BrightnessUp
                } else {
                    Command::BrightnessDown
                });
            }
            Event::RefreshWeather => return self.refresh_weather(),
            Event::Tray {
                screen,
                key,
                button,
                place,
            } => {
                let hidden = self.bar.takes_clicks();
                // The menu takes the place of the card.
                let at = match &self.bar.card {
                    Some((_, place)) if hidden => place.at,
                    _ => place,
                };
                self.bar.menu = Some(Place { screen, at });
                let message = match button.as_str() {
                    "middle" => Message::TraySecondary(key),
                    "right" => Message::TrayMenuOpen(key),
                    _ => Message::TrayActivate(key),
                };
                let closing = self.close_card();
                return Task::batch([closing, self.update_tray(message)]);
            }
            Event::MoreTray(screen, at) => {
                let open = self.bar.takes_clicks();
                let closing = Task::batch([self.close_view(), self.close_popovers()]);
                if open {
                    return closing;
                }
                let opening = self.open_card(Card::Tray, Place { screen, at });
                return Task::batch([closing, opening]);
            }
        }
        Task::none()
    }

    /// Whether this screen has a bar.
    fn has_bar(&self, screen: &Screen, only: &OutputChoice) -> bool {
        if let OutputChoice::Named(name) = only {
            return *name == screen.name;
        }
        let o = &self.config.impulse;
        let mut wanted = o.strings("bar.screenList").peekable();
        // A list that names no screen that is there would leave none.
        let known = |name: &str| self.desktop.screens.iter().any(|s| s.name == name);
        let listed = o.strings("bar.screenList").any(known);
        wanted.peek().is_none() || !listed || wanted.any(|name| name == screen.name)
    }

    /// A bar that hides itself has a reason to be seen.
    fn is_revealed(&self, screen: &str) -> bool {
        let o = &self.config.impulse;
        let here = |place: &Option<Place>| place.as_ref().is_none_or(|p| p.screen == screen);
        o.waffle()
            || !o.enabled("bar.autoHide.enable")
            || self.bar.held_bar
            || self.bar.hovered.as_deref() == Some(screen)
            || self.tray.popover.is_open() && here(&self.bar.menu)
            || self.bar.popover.is_open()
                && (self.bar.card.as_ref()).is_some_and(|(_, place)| place.screen == screen)
    }

    fn ink(&self, key: &str) -> Option<Color> {
        let palette = &self.look.palette;
        let scheme = if self.look.mode == koon_theme::Mode::Light {
            palette.light
        } else {
            palette.dark
        };
        (self.config.impulse.enabled(key)).then_some(scheme.primary)
    }

    fn meters(&self, form: i32) -> Vec<Meter> {
        let o = &self.config.impulse;
        let Some(usage) = self.usage.last() else {
            return Vec::new();
        };
        let meter = |icon, share: f32, name: &str| Meter {
            icon: glyph(icon),
            value: share,
            text: percent(share).into(),
            warns: f64::from(share * 100.) >= o.number(&format!("bar.resources.{name}Threshold")),
        };
        // Where there is nothing to play is room for all.
        let roomy = self.bar.player.is_none() || form == 2;
        let mut meters = vec![meter(symbolic::MEMORY, usage.memory, "memoryWarning")];
        if usage.swap_total > 0 && (o.enabled("bar.resources.alwaysShowSwap") || roomy) {
            meters.push(meter(symbolic::SWAP, usage.swap, "swapWarning"));
        }
        if o.enabled("bar.resources.alwaysShowCpu") || roomy {
            meters.push(meter(symbolic::CHIP, usage.cpu, "cpuWarning"));
        }
        meters
    }

    fn spaces(&self, screen: &str, scale: f32) -> (Vec<BarSpace>, i32) {
        let o = &self.config.impulse;
        let state = self.desktop.state(screen);
        let active = state.map_or(1, |s| s.workspace);
        let shown = o.number("bar.workspaces.shown").clamp(1., 30.) as i64;
        let used = state.map(|s| s.spaces.as_slice()).unwrap_or_default();
        let space = |id: i64| used.iter().find(|s| s.id == id);
        let group = group(active, shown);
        // The one that is active has a shape of its own.
        let joins = |id: i64| group.contains(&id) && space(id).is_some();
        let size = if self.bar.numbers {
            APP_ICON.1
        } else {
            APP_ICON.0
        };
        let ink = self.ink("bar.workspaces.monochromeIcons");
        let icons = o.enabled("bar.workspaces.showAppIcons");
        let list = group.clone().map(|id| {
            let app = space(id).filter(|_| icons);
            let app = app.and_then(|s| self.bar.icons.get(&s.class)?.as_ref());
            BarSpace {
                id: id as i32,
                label: label(o, id).into(),
                occupied: space(id).is_some(),
                joins_before: joins(id - 1),
                joins_after: joins(id + 1),
                app: app.map_or_else(Image::default, |icon| icon.at(size, scale, ink)),
            }
        });
        (list.collect(), (active - group.start) as i32)
    }

    /// The program and the title of the window that this screen is about.
    fn active_window(&self, screen: &str) -> (String, String) {
        let state = self.desktop.state(screen);
        let focused = state.is_none_or(|s| s.focused);
        let active = self.windows.iter().find(|w| w.activated && focused);
        if let Some(window) = active {
            return (window.app_id.clone(), window.title.clone());
        }
        let workspace = state.map_or(1, |s| s.workspace);
        let mut spaces = state.iter().flat_map(|s| &s.spaces);
        match spaces.find(|s| s.id == workspace) {
            Some(space) => (space.class.clone(), space.title.clone()),
            None => (
                words::desktop().into(),
                format!("{} {workspace}", words::workspace()),
            ),
        }
    }

    fn utilities(&self) -> Vec<Utility> {
        let o = &self.config.impulse;
        let dark = self.look.mode != koon_theme::Mode::Light;
        let muted = self.bar.microphone.is_some_and(|m| m.muted);
        let profile = match self.qs.profile() {
            Some(PowerProfile::PowerSaver) => symbolic::LEAF,
            Some(PowerProfile::Performance) => symbolic::BOLT,
            _ => symbolic::GAUGE,
        };
        let all = [
            (
                "ScreenSnip",
                "capture",
                text("Capture a region", "Bölge yakala"),
                symbolic::SNIP,
                false,
            ),
            (
                "ScreenRecord",
                "record",
                text("Record the screen", "Ekranı kaydet"),
                symbolic::RECORD,
                self.recording,
            ),
            (
                "ColorPicker",
                "color",
                text("Pick a colour", "Renk seç"),
                symbolic::COLORIZE,
                false,
            ),
            (
                "KeyboardToggle",
                "osk",
                text("On-screen keyboard", "Ekran klavyesi"),
                symbolic::KEYBOARD,
                self.osk.is_open(),
            ),
            (
                "MicToggle",
                "mic",
                text("Microphone", "Mikrofon"),
                if muted {
                    symbolic::MIC_OFF
                } else {
                    symbolic::MIC
                },
                false,
            ),
            (
                "DarkModeToggle",
                "darkMode",
                text("Dark or light", "Koyu ya da açık"),
                if dark { symbolic::SUN } else { symbolic::MOON },
                false,
            ),
            (
                "PerformanceProfileToggle",
                "powerProfile",
                text("Power profile", "Güç profili"),
                profile,
                false,
            ),
        ];
        let shown = all
            .into_iter()
            .filter(|(key, ..)| o.enabled(&format!("bar.utilButtons.show{key}")));
        let utility = |(_, name, label, icon, on): (&str, &str, &str, _, _)| Utility {
            name: name.into(),
            label: label.into(),
            icon: glyph(icon),
            on,
        };
        shown.map(utility).collect()
    }

    /// The states that the right sidebar is about.
    fn indicators(&self) -> Vec<Glyph> {
        let o = &self.config.impulse;
        let panel = &self.config.panel;
        let icon = |icon| Glyph {
            icon: glyph(icon),
            ..Glyph::default()
        };
        let mut items = Vec::new();
        if panel.show_volume && self.status.volume.is_some_and(|v| v.muted) {
            items.push(icon(symbolic::VOLUME_MUTED));
        }
        if self.bar.microphone.is_some_and(|m| m.muted) {
            items.push(icon(symbolic::MIC_OFF));
        }
        if let Some(layout) = &self.bar.layout {
            items.push(Glyph {
                text: layout.as_str().into(),
                ..Glyph::default()
            });
        }
        if let Some(center) = self.center {
            let new = center.count.saturating_sub(self.bar.seen);
            if center.dnd {
                items.push(icon(symbolic::BELL_OFF));
            } else if new > 0 {
                let count = o.enabled("bar.indicators.notifications.showUnreadCount");
                items.push(Glyph {
                    text: if count {
                        new.to_string().into()
                    } else {
                        SharedString::new()
                    },
                    ..icon(symbolic::BELL)
                });
            }
        }
        if panel.show_network
            && let Some(network) = &self.status.network
        {
            items.push(network_glyph(network));
        }
        let bluetooth = self.bar.bluetooth;
        if bluetooth.present {
            items.push(icon(match bluetooth {
                bluetooth::Brief {
                    connected: true, ..
                } => symbolic::BLUETOOTH_CONNECTED,
                bluetooth::Brief { powered: true, .. } => symbolic::BLUETOOTH,
                _ => symbolic::BLUETOOTH_OFF,
            }));
        }
        // The sidebar must stay reachable with everything switched off.
        if items.is_empty() {
            items.push(icon(symbolic::SETTINGS));
        }
        items
    }

    pub fn sync_bar(&self, ui: &BarWindow, screen: &Screen) {
        apply_look(ui, &self.look);
        let o = &self.config.impulse;
        let panel = &self.config.panel;
        let scale = ui.window().scale_factor();
        let edge = Edge::of(o);
        let form = form(o, screen.size.0);
        ui.set_screen(screen.name.as_str().into());
        ui.set_vertical(edge.vertical);
        ui.set_bottom(edge.far);
        ui.set_corner_style(o.number("bar.cornerStyle") as i32);
        ui.set_bar_background(o.enabled("bar.showBackground"));
        ui.set_borderless(o.enabled("bar.borderless"));
        ui.set_float_shadow(o.enabled("bar.floatStyleShadow"));
        ui.set_revealed(self.is_revealed(&screen.name));
        ui.set_form(form);
        ui.set_verbose(o.enabled("bar.verbose"));
        ui.set_click_hints(o.enabled("bar.tooltips.clickToShow"));

        ui.set_left_button(!views::sidebar_left::pages(o).is_empty());
        ui.set_left_icon(glyph(match o.text("bar.topLeftIcon") {
            "heart" => symbolic::HEART,
            "koon" | "distro" => symbolic::LOGO,
            _ => symbolic::SPARK,
        }));
        ui.set_left_open(self.views.sidebar_left.is_open());
        ui.set_ping(self.bar.ping);
        let (app, title) = self.active_window(&screen.name);
        ui.set_app_name(truncate(&app, TITLE_MAX_CHARS).into());
        ui.set_window_title(truncate(&title, TITLE_MAX_CHARS).into());

        ui.set_meters(refreshed(ui.get_meters(), self.meters(form)));
        let player = self.bar.player.as_ref();
        ui.set_track(player.map_or_else(
            || words::no_media().into(),
            |p| {
                let title = clean_title(&p.info.title);
                let artist = p.info.artist.as_str();
                let parts = [title, artist].into_iter().filter(|s| !s.is_empty());
                parts.collect::<Vec<_>>().join(" • ").into()
            },
        ));
        ui.set_track_progress(player.map_or(0., |p| {
            let length = p.length.as_secs_f32();
            if length > 0. {
                p.position.as_secs_f32() / length
            } else {
                0.
            }
        }));
        ui.set_playing(player.is_some_and(|p| p.info.status == PlaybackStatus::Playing));

        ui.set_show_spaces(panel.show_workspaces);
        let (spaces, active) = self.spaces(&screen.name, scale);
        ui.set_spaces(refreshed(ui.get_spaces(), spaces));
        ui.set_active_space(active);
        ui.set_super_held(self.bar.numbers);
        ui.set_numbered(o.enabled("bar.workspaces.alwaysShowNumbers"));
        ui.set_number_family(
            if o.enabled("bar.workspaces.useNerdFont") {
                o.text("appearance.fonts.iconNerd")
            } else {
                o.text("appearance.fonts.numbers")
            }
            .into(),
        );
        let special = self.desktop.state(&screen.name);
        let special = special.and_then(|s| s.special.as_deref());
        ui.set_special(special.unwrap_or_default().into());

        let time = self.now.format(&panel.clock_format).to_string();
        ui.set_time(refreshed(ui.get_time(), characters(&time)));
        ui.set_time_parts(refreshed(ui.get_time_parts(), stacked(&time)));
        ui.set_time_text(time.into());
        let date = |format: &str| {
            if panel.show_date {
                let date = self.now.format_localized(format, self.locale);
                // `%e` pads the day.
                date.to_string().replace("  ", " ").into()
            } else {
                SharedString::new()
            }
        };
        ui.set_date(date(&panel.date_format));
        ui.set_short_date(date(&format_clock(o.text("time.shortDateFormat"))));
        ui.set_utilities(refreshed(ui.get_utilities(), self.utilities()));
        let battery = self.status.battery;
        ui.set_battery(battery.map_or(-1, |b| b.percent.into()));
        ui.set_charging(battery.is_some_and(|b| b.charging));
        ui.set_battery_low(
            battery.is_some_and(|b| f64::from(b.percent) <= o.number("battery.low")),
        );

        ui.set_indicators(refreshed(ui.get_indicators(), self.indicators()));
        ui.set_right_open(self.views.is_open(View::SidebarRight));
        let (tray, hidden) = if panel.show_tray {
            self.tray_icons(form, scale)
        } else {
            Default::default()
        };
        ui.set_tray(refreshed(ui.get_tray(), tray));
        ui.set_tray_more(!hidden.is_empty());
        ui.set_tray_open(self.bar.takes_clicks());
        let weather = (self.desktop.weather.as_ref()).filter(|_| o.enabled("bar.weather.enable"));
        ui.set_weather(
            weather
                .map(|w| w.temperature.as_str())
                .unwrap_or_default()
                .into(),
        );
        ui.set_weather_icon(weather.map(|w| glyph(w.icon())).unwrap_or_default());
        ui.set_recording(self.replay || self.recording);
        ui.set_updates(match self.updates {
            0 => SharedString::new(),
            count => count.to_string().into(),
        });
        let perf = self.qs.perf();
        ui.set_show_perf(perf.is_some());
        ui.set_perf(perf.map(perf_badge).unwrap_or_default());
    }

    /// The icons on the bar, and those that are kept off it.
    fn tray_icons(&self, form: i32, scale: f32) -> (Vec<TrayIcon>, Vec<TrayIcon>) {
        let o = &self.config.impulse;
        let ink = self.ink("tray.monochromeIcons");
        let (mut shown, hidden) = self.tray.icons(TRAY_ICON, scale, ink, o);
        if form == 0 {
            return (shown, hidden);
        }
        // A small screen has no room for them.
        shown.extend(hidden);
        (Vec::new(), shown)
    }

    fn sync_waffle(&self, ui: &WaffleBarWindow, screen: &Screen) {
        apply_look(ui, &self.look);
        let o = &self.config.impulse;
        let panel = &self.config.panel;
        let scale = ui.window().scale_factor();
        ui.set_screen(screen.name.as_str().into());
        ui.set_left_align(o.enabled("waffles.bar.leftAlignApps"));
        let tasks = self.windows.iter().map(|w| Workspace {
            id: w.id.cast_signed(),
            name: w.app_id.as_str().into(),
            urgent: w.activated,
        });
        ui.set_tasks(refreshed(ui.get_tasks(), tasks.take(7).collect()));
        let date = self.now.format_localized(&panel.date_format, self.locale);
        ui.set_date(date.to_string().into());
        let time = self.now.format(&panel.clock_format).to_string();
        ui.set_time(refreshed(ui.get_time(), characters(&time)));
        ui.set_time_text(time.into());
        ui.set_recording(self.replay || self.recording);
        let (mut tray, hidden) = self.tray.icons(14., scale, None, o);
        tray.extend(hidden);
        ui.set_tray(refreshed(ui.get_tray(), tray));
        ui.set_updates(match self.updates {
            0 => SharedString::new(),
            count => count.to_string().into(),
        });
        ui.set_show_bell(self.center.is_some());
        ui.set_bell(self.center.map(bell).unwrap_or_default());
        ui.set_system(refreshed(ui.get_system(), self.system_glyphs()));
        ui.set_system_open(self.qs_popover.is_open());
    }

    fn groups(&self, card: Card) -> Vec<Group> {
        let o = &self.config.impulse;
        match card {
            Card::Tray => Vec::new(),
            Card::Resources => {
                let Some(usage) = self.usage.last() else {
                    return Vec::new();
                };
                let (used, free, total) = (
                    text("Used:", "Kullanılan:"),
                    text("Free:", "Boş:"),
                    text("Total:", "Toplam:"),
                );
                let room = |icon, title: &str, share: f32, all: u64| {
                    let all = all as f32;
                    Group::new(icon, title)
                        .line(symbolic::CLOCK, used, gigabytes(share * all))
                        .line(symbolic::CHECK, free, gigabytes((1. - share) * all))
                        .line(symbolic::MEMORY, total, gigabytes(all))
                };
                let mut groups = vec![room(
                    symbolic::MEMORY,
                    text("RAM", "Bellek"),
                    usage.memory,
                    usage.memory_total,
                )];
                if usage.swap_total > 0 {
                    let title = text("Swap", "Takas");
                    groups.push(room(symbolic::SWAP, title, usage.swap, usage.swap_total));
                }
                let load = format!("{}%", percent(usage.cpu));
                let cpu = Group::new(symbolic::CHIP, text("CPU", "İşlemci"));
                groups.push(cpu.line(symbolic::BOLT, text("Load:", "Yük:"), load));
                groups
            }
            Card::Media => {
                let Some(player) = &self.bar.player else {
                    return vec![Group::new(symbolic::MUSIC, words::no_media())];
                };
                let info = &player.info;
                let mut group = Group::new(symbolic::MUSIC, truncate(clean_title(&info.title), 48));
                group.detail = truncate(&info.artist, 48);
                if !player.length.is_zero() {
                    group.note =
                        format!("{} / {}", minutes(player.position), minutes(player.length));
                }
                vec![group]
            }
            Card::Battery => {
                let Some(battery) = self.status.battery else {
                    return Vec::new();
                };
                let percent = format!("{}%", battery.percent);
                let mut group = Group::new(
                    symbolic::battery(battery.percent, battery.charging),
                    format!("{} {percent}", words::battery()),
                );
                if let Some(d) = self.bar.details {
                    if d.full {
                        group =
                            group.line(symbolic::CHECK, text("Fully charged", "Tamamen dolu"), "");
                    } else if d.left > 0 {
                        let label = if d.charging {
                            text("Time to full:", "Dolmasına:")
                        } else {
                            text("Time to empty:", "Bitmesine:")
                        };
                        group = group.line(symbolic::CLOCK, label, hours(d.left));
                    }
                    if d.watts > 0.01 {
                        let label = if d.charging {
                            text("Charging:", "Şarj:")
                        } else {
                            text("Discharging:", "Tüketim:")
                        };
                        group = group.line(symbolic::BOLT, label, format!("{:.2} W", d.watts));
                    }
                    if d.health > 0. {
                        let health = format!("{:.1}%", d.health);
                        group = group.line(symbolic::HEART, text("Health:", "Sağlık:"), health);
                    }
                }
                vec![group]
            }
            Card::Clock => {
                let date = self.now.format_localized("%A, %-d %B %Y", self.locale);
                let up = hours(self.bar.uptime);
                let mut group = Group::new(symbolic::CALENDAR, date.to_string())
                    .line(
                        symbolic::CLOCK,
                        text("System uptime:", "Çalışma süresi:"),
                        up,
                    )
                    .line(symbolic::TODO, text("To Do:", "Yapılacaklar:"), "");
                let tasks = &self.bar.tasks;
                for (i, task) in tasks.iter().take(TASKS).enumerate() {
                    let task = format!("  {}. {}", i + 1, truncate(&task.content, 48));
                    group.lines.push((None, task, String::new()));
                }
                group.note = match tasks.len() {
                    0 => text("No pending tasks", "Bekleyen görev yok").into(),
                    n if n > TASKS && koon_core::locale::turkish() => {
                        format!("… ve {} tane daha", n - TASKS)
                    }
                    n if n > TASKS => format!("… and {} more", n - TASKS),
                    _ => String::new(),
                };
                vec![group]
            }
            Card::Weather => {
                let Some(weather) = &self.desktop.weather else {
                    return Vec::new();
                };
                let feels = text("Feels like", "Hissedilen");
                let mut group = Group::new(symbolic::LOCATION, truncate(&weather.place, 40))
                    .line(symbolic::SUN, text("UV index", "UV endeksi"), &weather.uv)
                    .line(symbolic::WIND, text("Wind", "Rüzgâr"), &weather.wind)
                    .line(symbolic::DROP, text("Rain", "Yağış"), &weather.rain)
                    .line(symbolic::RAIN, text("Humidity", "Nem"), &weather.humidity)
                    .line(
                        symbolic::EYE,
                        text("Visibility", "Görüş"),
                        &weather.visibility,
                    )
                    .line(
                        symbolic::GAUGE,
                        text("Pressure", "Basınç"),
                        &weather.pressure,
                    )
                    .line(
                        symbolic::SUN,
                        text("Sunrise", "Gün doğumu"),
                        &weather.sunrise,
                    )
                    .line(
                        symbolic::MOON,
                        text("Sunset", "Gün batımı"),
                        &weather.sunset,
                    );
                group.detail = format!("{} • {feels} {}", weather.temperature, weather.feels_like);
                if let Some(read) = self.desktop.weather_read {
                    let time = read.format(&self.config.panel.clock_format);
                    group.note = format!("{} {time}", text("Last refresh:", "Son yenileme:"));
                }
                let _ = o;
                vec![group]
            }
        }
    }

    /// The middle of the bar of the screen in use, where what plays is.
    pub fn media_place(&self) -> Option<Place> {
        let screen = self.desktop.focused()?;
        let vertical = Edge::of(&self.config.impulse).vertical;
        let (width, height) = screen.size;
        Some(Place {
            screen: screen.name.clone(),
            at: if vertical {
                height as f32 / 2.
            } else {
                width as f32 / 2. - 320.
            },
        })
    }

    /// Where a surface of `size` along the bar goes to have `place` in its
    /// middle.
    pub fn beside_bar(&self, place: &Place, size: u32) -> (Anchor, Margin, i32) {
        let o = &self.config.impulse;
        let edge = Edge::of(o);
        let screens = &self.desktop.screens;
        let screen = screens.iter().find(|s| s.name == place.screen);
        let length = screen.map_or(
            i32::MAX,
            |s| {
                if edge.vertical { s.size.1 } else { s.size.0 }
            },
        );
        let size = size as i32;
        let along = (place.at as i32 - size / 2).clamp(0, (length - size).max(0));
        let (anchor, margin) = edge.beside(along, clearance(o));
        (anchor, margin, along)
    }
}

pub fn window(dispatch: &Dispatch<Message>) -> Result<BarWindow, PlatformError> {
    let ui = BarWindow::new()?;
    ui.set_words(BarWords {
        left: words::left().into(),
        right: words::right().into(),
        resources: words::resources().into(),
        media: words::media().into(),
        workspaces: words::workspaces().into(),
        clock: words::clock().into(),
        battery: words::battery().into(),
        weather: words::weather().into(),
        more_icons: words::more_icons().into(),
        recording: words::recording().into(),
        updates: words::updates().into(),
        performance: words::performance().into(),
    });
    let toggle = |view| Message::View(views::Event::Toggle(view));
    connect!(ui, dispatch, {
        on_hover(screen, inside) => event(Event::Hover(screen.into(), inside)),
        on_hint(screen, kind, place, there) => event(Event::Hint(screen.into(), kind.into(), place, there)),
        on_toggle_left() => toggle(View::SidebarLeft),
        on_toggle_right() => toggle(View::SidebarRight),
        on_toggle_overview() => toggle(View::Overview),
        on_scroll_brightness(up) => event(Event::Brightness(up)),
        on_scroll_volume(up) => Message::VolumeScroll(up),
        on_media_pressed(button) => event(Event::Media(button.into())),
        on_activate_space(id) => event(Event::Space(id.into())),
        on_step_space(up) => event(Event::Step(up)),
        on_toggle_special() => event(Event::Special),
        on_utility(name) => Message::DeckUtility(name.into()),
        on_tray_pressed(screen, key, button, place) => event(Event::Tray {
            screen: screen.into(), key: key.into(), button: button.into(), place,
        }),
        on_tray_more_pressed(screen, place) => event(Event::MoreTray(screen.into(), place)),
        on_refresh_weather() => event(Event::RefreshWeather),
        on_open_recorder() => Message::Recorder,
        on_open_updates() => Message::Launch("koon-hub"),
        on_open_perf() => Message::Launch("koon-perf"),
    });
    Ok(ui)
}

fn waffle_window(dispatch: &Dispatch<Message>) -> Result<WaffleBarWindow, PlatformError> {
    let ui = WaffleBarWindow::new()?;
    ui.set_logo(glyph(symbolic::LOGO));
    ui.set_logo_label(words::launcher().into());
    ui.set_overview_label(words::overview().into());
    ui.set_center_label(words::center().into());
    ui.set_recording_label(words::recording().into());
    ui.set_updates_label(words::updates().into());
    ui.set_bell_label(words::notifications().into());
    ui.set_system_label(words::quick_settings().into());
    connect!(ui, dispatch, {
        on_deck(name) => Message::Deck(deck::Event::Open(name.into())),
        on_toggle_overview() => Message::View(views::Event::Toggle(View::Overview)),
        on_task(id) => Message::Deck(deck::Event::Action(deck::Action::Window(id.cast_unsigned()))),
        on_open_recorder() => Message::Recorder,
        on_open_updates() => Message::Launch("koon-hub"),
        on_open_notifications() => Message::Bell,
        on_open_quick_settings() => Message::ToggleQuickSettings,
        on_scroll_volume(up) => Message::VolumeScroll(up),
        on_tray_pressed(screen, key, button, place) => event(Event::Tray {
            screen: screen.into(), key: key.into(), button: button.into(), place,
        }),
    });
    Ok(ui)
}

fn card_window(dispatch: &Dispatch<Message>) -> Result<BarPopupWindow, PlatformError> {
    let ui = BarPopupWindow::new()?;
    connect!(ui, dispatch, {
        on_tray_pressed(screen, key, button, place) => event(Event::Tray {
            screen: screen.into(), key: key.into(), button: button.into(), place,
        }),
        on_leave() => Message::ClosePopovers,
    });
    Ok(ui)
}

/// The bars of all screens, of one of the families.
pub struct Bars {
    only: OutputChoice,
    bars: Vec<(Screen, LayerWindow<BarWindow>)>,
    waffles: Vec<(Screen, LayerWindow<WaffleBarWindow>)>,
    card: LayerWindow<BarPopupWindow>,
    /// What the card says.
    said: Vec<Group>,
}

impl Bars {
    pub fn new(
        shell: &Shell,
        dispatch: &Dispatch<Message>,
        only: OutputChoice,
    ) -> Result<Self, PlatformError> {
        let card = LayerOptions {
            layer: Layer::Overlay,
            exclusive_zone: -1,
            ..LayerOptions::new("koon-bar-popup")
        };
        Ok(Self {
            only,
            bars: Vec::new(),
            waffles: Vec::new(),
            card: shell.layer(card, || card_window(dispatch))?,
            said: Vec::new(),
        })
    }

    pub fn sync(&mut self, shell: &Shell, dispatch: &Dispatch<Message>, panel: &Panel) {
        let waffle = panel.config.impulse.waffle();
        let all = &panel.desktop.screens;
        let wanted: Vec<_> = all
            .iter()
            .filter(|s| panel.has_bar(s, &self.only))
            .collect();
        let none: Vec<&Screen> = Vec::new();
        let (plain, start) = if waffle {
            (&none, &wanted)
        } else {
            (&wanted, &none)
        };
        keep(&mut self.bars, plain, shell, || window(dispatch));
        keep(&mut self.waffles, start, shell, || waffle_window(dispatch));
        for (screen, bar) in &self.bars {
            place(bar, panel, screen);
            present(bar, !panel.hidden, |ui| panel.sync_bar(ui, screen), |_| {});
        }
        for (screen, bar) in &self.waffles {
            place(bar, panel, screen);
            let sync = |ui: &WaffleBarWindow| panel.sync_waffle(ui, screen);
            present(bar, !panel.hidden, sync, |_| {});
        }
        self.sync_card(panel);
    }

    fn sync_card(&mut self, panel: &Panel) {
        let Some((card, at)) = &panel.bar.card else {
            present(&self.card, false, |_| {}, |_| {});
            return;
        };
        let edge = Edge::of(&panel.config.impulse);
        let (anchor, margin, along) = panel.beside_bar(at, CARD);
        let takes = panel.bar.takes_clicks();
        self.card.update(|options| {
            options.anchor = anchor;
            options.margin = margin;
            options.output = OutputChoice::Named(at.screen.clone());
            options.width = Length::Px(CARD);
            options.height = Length::Px(CARD);
            if edge.vertical {
                options.width = Length::Px(CARD.min(480));
            }
        });
        let scale = self.card.window().scale_factor();
        let screens = &panel.desktop.screens;
        let length = screens.iter().find(|s| s.name == at.screen);
        let form = length.map_or(0, |s| form(&panel.config.impulse, s.size.0));
        let hidden = if *card == Card::Tray {
            panel.tray_icons(form, scale).1
        } else {
            Vec::new()
        };
        let columns = (hidden.len() as f32).sqrt().ceil().max(1.) as i32;
        let groups = panel.groups(*card);
        let said = std::mem::replace(&mut self.said, groups);
        let changed = said != self.said;
        let said = &self.said;
        let open = panel.bar.popover.is_open();
        let sync = |ui: &BarPopupWindow| {
            apply_look(ui, &panel.look);
            ui.set_open(open);
            ui.set_screen(at.screen.as_str().into());
            ui.set_vertical(edge.vertical);
            ui.set_bottom(edge.far);
            ui.set_place(at.at - along as f32);
            ui.set_tiled(*card == Card::Weather);
            ui.set_tray(refreshed(ui.get_tray(), hidden));
            ui.set_columns(columns);
            if changed {
                let groups: Vec<_> = said.iter().map(Group::show).collect();
                ui.set_groups(slint::ModelRc::new(slint::VecModel::from(groups)));
            }
        };
        // A hint is never in the way of the pointer.
        self.card.update(|options| {
            (options.input, options.keyboard) = if takes {
                (InputRegion::Everywhere, KeyboardInteractivity::OnDemand)
            } else {
                (InputRegion::Only(Vec::new()), KeyboardInteractivity::None)
            };
        });
        present(&self.card, panel.bar.popover.is_shown(), sync, |_| {});
    }
}

/// Bars go with their screens, and new ones come.
fn keep<W: ComponentHandle + 'static>(
    bars: &mut Vec<(Screen, LayerWindow<W>)>,
    wanted: &[&Screen],
    shell: &Shell,
    new: impl Fn() -> Result<W, PlatformError>,
) {
    bars.retain(|(screen, _)| wanted.contains(&screen));
    for screen in wanted {
        if bars.iter().any(|(known, _)| known == *screen) {
            continue;
        }
        let options = LayerOptions {
            output: OutputChoice::Named(screen.name.clone()),
            ..LayerOptions::new("koon-panel")
        };
        match shell.layer(options, &new) {
            Ok(window) => bars.push(((*screen).clone(), window)),
            Err(err) => log::error!("no bar on {}: {err}", screen.name),
        }
    }
}

fn place<W: ComponentHandle>(bar: &LayerWindow<W>, panel: &Panel, screen: &Screen) {
    let o = &panel.config.impulse;
    let edge = Edge::of(o);
    let room = Room::of(o, panel.is_revealed(&screen.name));
    bar.update(|options| {
        let along = if edge.vertical {
            Anchor::TOP | Anchor::BOTTOM
        } else {
            Anchor::LEFT | Anchor::RIGHT
        };
        options.anchor = edge.anchor() | along;
        let (surface, strip) = (room.surface as i32, room.strip as i32);
        let from = if edge.far { surface - strip } else { 0 };
        options.exclusive_zone = room.exclusive;
        // Longer than any screen.
        let long = 32_000;
        let area = if edge.vertical {
            options.width = Length::Px(room.surface);
            options.height = Length::Fill;
            [from, 0, strip, long]
        } else {
            options.width = Length::Fill;
            options.height = Length::Px(room.surface);
            [0, from, long, strip]
        };
        options.input = InputRegion::Only(vec![koon_wayland::Rect {
            x: area[0],
            y: area[1],
            width: area[2],
            height: area[3],
        }]);
    });
}

#[cfg(test)]
mod tests {
    use koon_core::hyprland::screens::{Screen as State, Space};
    use koon_core::usage::Usage;
    use koon_m3::App;
    use koon_m3::testing::Ui;
    use serde_json::json;

    use super::*;
    use crate::tests::{bar, panel, screen};

    fn state() -> State {
        let space = |id, class: &str| Space {
            id,
            class: class.into(),
            title: format!("A window of {class}"),
        };
        State {
            name: "DP-1".into(),
            workspace: 2,
            focused: true,
            spaces: vec![space(1, "kitty"), space(2, "prism"), space(5, "steam")],
            ..State::default()
        }
    }

    fn states(state: State) -> Message {
        Message::Desktop(desktop::Event::States(vec![state]))
    }

    fn icon(red: u8) -> Option<Pixels> {
        let pixels = [red, 110, 240, 255].repeat(96 * 96);
        Some(Pixels::clone_from_slice(&pixels, 96, 96))
    }

    fn player() -> Player {
        let info = koon_core::dbus::mpris::MediaInfo {
            player: "org.mpris.MediaPlayer2.neiro".into(),
            identity: "Neiro".into(),
            title: "[MV] Night Drive".into(),
            artist: "Kavinsky".into(),
            album: String::new(),
            art: None,
            status: PlaybackStatus::Playing,
            can_go_previous: true,
            can_go_next: true,
        };
        Player::new(info, Duration::from_secs(200), Duration::from_secs(70))
    }

    /// Everything that a bar can show.
    fn full(mut panel: Panel) -> Panel {
        let _ = panel.update(states(state()));
        let _ = panel.update(event(Event::Icons(vec![
            ("kitty".into(), icon(20)),
            ("prism".into(), icon(240)),
        ])));
        let _ = panel.update(Message::Usage(Usage {
            cpu: 0.12,
            memory: 0.46,
            swap: 0.04,
            memory_total: 32 << 20,
            swap_total: 8 << 20,
        }));
        let _ = panel.update(event(Event::Player(Some(player()))));
        let _ = panel.update(Message::Network(NetworkStatus::Wifi {
            ssid: "Home".into(),
            strength: 80,
        }));
        let _ = panel.update(event(Event::Bluetooth(bluetooth::Brief {
            present: true,
            powered: true,
            connected: true,
        })));
        let _ = panel.update(event(Event::Layout(Some("tr".into()))));
        let _ = panel.update(event(Event::Levels(Levels {
            output: Some(Volume {
                percent: 40,
                muted: true,
            }),
            input: Some(Volume {
                percent: 40,
                muted: false,
            }),
        })));
        let _ = panel.update(Message::Center(Some(CenterState {
            dnd: false,
            count: 3,
            revision: 0,
        })));
        panel.status.battery = Some(Battery {
            percent: 64,
            charging: true,
        });
        panel
    }

    fn with(options: &[(&str, serde_json::Value)]) -> Panel {
        let mut panel = panel();
        for (key, value) in options {
            panel.config.impulse = panel.config.impulse.with(key, value.clone());
        }
        panel.desktop.screens = vec![screen()];
        full(panel)
    }

    #[test]
    fn the_bar_tells_what_happens() {
        let mut ui = bar(with(&[
            ("bar.indicators.notifications.showUnreadCount", json!(true)),
            ("bar.weather.enable", json!(true)),
        ]));
        ui.shot("bar-ii", 1920., 63.);
        (ui.window.window()).set_size(slint::LogicalSize::new(1920., 63.));
        assert_eq!(ui.window.get_track(), "Night Drive • Kavinsky");
        assert!(matches!(ui.press("5")[..], [Message::Bar(Event::Space(5))]));
        assert!(matches!(
            ui.press("Media")[..],
            [Message::Bar(Event::Media(ref b))] if b == "left"
        ));
        assert_eq!(ui.window.get_active_space(), 1);
        ui.click("Right sidebar");
        assert!(ui.app.0.views.is_open(View::SidebarRight));
        ui.sync();
        assert!(ui.window.get_right_open());
        // Its notifications have been seen, so the bell goes.
        let bells = |ui: &Ui<_>| -> usize {
            let ui: &Ui<crate::tests::Bar> = ui;
            ui.app.0.indicators().len()
        };
        let before = bells(&ui);
        ui.send(Message::Center(Some(CenterState {
            dnd: true,
            count: 3,
            revision: 0,
        })));
        assert_eq!(bells(&ui), before + 1, "do not disturb");
    }

    #[test]
    fn a_held_key_shows_the_numbers() {
        let mut ui = bar(with(&[]));
        ui.send(event(Event::Super(true)));
        ui.send(event(Event::Super(false)));
        ui.send(event(Event::Super(true)));
        ui.send(event(Event::Held(1, Held::Numbers)));
        assert!(!ui.window.get_super_held(), "of the time before");
        ui.send(event(Event::Held(3, Held::Numbers)));
        assert!(ui.window.get_super_held());
        ui.shot("bar-ii-numbers", 1920., 63.);
        ui.send(event(Event::Super(false)));
        assert!(!ui.window.get_super_held());
    }

    #[test]
    fn a_small_screen_shows_less() {
        for (name, width) in [("bar-ii-1200", 1200), ("bar-ii-960", 960)] {
            let panel = with(&[]);
            let small = Screen {
                size: (width, 600),
                ..screen()
            };
            let ui = Ui::new(Small(panel, small), |_, dispatch| window(&dispatch));
            ui.shot(name, width as f32, 63.);
            assert!(!ui.shows("Capture a region"));
        }
        assert_eq!(form(&Options::default(), 1201), 0);
    }

    struct Small(Panel, Screen);

    impl App for Small {
        type Message = Message;
        type Window = BarWindow;

        fn update(&mut self, message: Message) -> Task<Message> {
            self.0.update(message)
        }

        fn sync(&self, ui: &BarWindow) {
            self.0.sync_bar(ui, &self.1);
        }
    }

    #[test]
    fn it_has_other_shapes() {
        let ui = bar(with(&[
            ("bar.cornerStyle", json!(1)),
            ("bar.borderless", json!(true)),
        ]));
        ui.shot("bar-ii-float", 1920., 50.);
        let ui = bar(with(&[
            ("bar.vertical", json!(true)),
            ("time.format", json!("hh:mm AP")),
        ]));
        ui.shot("bar-ii-vertical", 69., 1080.);
        let mut special = state();
        special.special = Some("music".into());
        let mut ui = bar(with(&[("bar.bottom", json!(true))]));
        ui.send(states(special));
        ui.shot("bar-ii-special", 1920., 63.);
        assert_eq!(ui.window.get_special(), "music");
    }

    #[test]
    fn a_bar_takes_the_room_it_needs() {
        let room = |options: &[(&str, serde_json::Value)], revealed| {
            let mut o = Options::default();
            for (key, value) in options {
                o = o.with(key, value.clone());
            }
            let room = Room::of(&o, revealed);
            (room.surface, room.exclusive, room.strip)
        };
        assert_eq!(room(&[], true), (63, 40, 40));
        assert_eq!(room(&[("bar.cornerStyle", json!(1))], true), (50, 45, 45));
        assert_eq!(room(&[("bar.cornerStyle", json!(2))], true), (40, 40, 40));
        assert_eq!(room(&[("bar.vertical", json!(true))], true), (69, 46, 46));
        let hides = ("bar.autoHide.enable", json!(true));
        assert_eq!(room(std::slice::from_ref(&hides), false), (63, 0, 2));
        assert_eq!(room(std::slice::from_ref(&hides), true), (63, 0, 40));
        let pushes = ("bar.autoHide.pushWindows", json!(true));
        assert_eq!(room(&[hides, pushes], true), (63, 40, 40));
    }

    #[test]
    fn it_hides_until_it_is_needed() {
        let mut panel = with(&[("bar.autoHide.enable", json!(true))]);
        let shown = |panel: &Panel| panel.is_revealed("DP-1");
        assert!(!shown(&panel));
        let _ = panel.update(event(Event::Hover("DP-1".into(), true)));
        assert!(shown(&panel) && !panel.is_revealed("DP-2"));
        // Another screen's bar says this only later.
        let _ = panel.update(event(Event::Hover("DP-2".into(), false)));
        assert!(shown(&panel));
        let _ = panel.update(event(Event::Hover("DP-1".into(), false)));
        let _ = panel.update(event(Event::Super(true)));
        assert!(!shown(&panel));
        let _ = panel.update(event(Event::Held(1, Held::Bar)));
        assert!(shown(&panel));
        let _ = panel.update(event(Event::Super(false)));
        assert!(!shown(&panel));
    }

    #[test]
    fn a_list_names_the_screens_with_a_bar() {
        let mut panel = with(&[("bar.screenList", json!(["DP-1"]))]);
        let other = Screen {
            name: "DP-2".into(),
            ..screen()
        };
        panel.desktop.screens.push(other.clone());
        let all = OutputChoice::Active;
        assert!(panel.has_bar(&screen(), &all) && !panel.has_bar(&other, &all));
        let named = OutputChoice::Named("DP-2".into());
        assert!(!panel.has_bar(&screen(), &named) && panel.has_bar(&other, &named));
        // Its screen is not there: better a bar than none.
        panel.desktop.screens = vec![other.clone()];
        assert!(panel.has_bar(&other, &all));
    }

    struct Beside(Panel);

    impl App for Beside {
        type Message = Message;
        type Window = BarPopupWindow;

        fn update(&mut self, message: Message) -> Task<Message> {
            self.0.update(message)
        }

        fn sync(&self, ui: &BarPopupWindow) {
            apply_look(ui, &self.0.look);
            let Some((card, _)) = &self.0.bar.card else {
                return;
            };
            ui.set_open(true);
            ui.set_place(280.);
            ui.set_tiled(*card == Card::Weather);
            let groups = self.0.groups(*card);
            let groups: Vec<_> = groups.iter().map(Group::show).collect();
            ui.set_groups(slint::ModelRc::new(slint::VecModel::from(groups)));
        }
    }

    #[test]
    fn a_card_tells_more() {
        let mut panel = with(&[]);
        panel.desktop.weather = Some(koon_core::weather::Weather {
            place: "Izmir".into(),
            code: 116,
            temperature: "12°C".into(),
            feels_like: "10°C".into(),
            humidity: "61%".into(),
            wind: "NW 14 km/h".into(),
            uv: "2".into(),
            rain: "0.1 mm".into(),
            pressure: "1016 hPa".into(),
            visibility: "10 km".into(),
            sunrise: "08:27".into(),
            sunset: "18:03".into(),
        });
        panel.desktop.weather_read = Some(Local::now());
        let mut ui = Ui::new(Beside(panel), |_, dispatch| card_window(&dispatch));
        let hint = |card: &str, there| event(Event::Hint("DP-1".into(), card.into(), 960., there));
        ui.send(hint("battery", true));
        ui.send(event(Event::Details(Some(Details {
            charging: true,
            full: false,
            left: 4000,
            watts: 41.5,
            health: 93.2,
        }))));
        ui.shot("bar-card-battery", 560., 200.);
        ui.send(hint("clock", true));
        let task = |content: &str| Todo {
            content: content.into(),
            done: false,
        };
        let tasks = ["Water the plants", "Call", "Three", "Four", "Five", "Six"];
        let tasks = tasks.map(task).to_vec();
        ui.send(event(Event::Agenda(tasks, 7500)));
        ui.shot("bar-card-clock", 560., 260.);
        let card = ui.app.0.groups(Card::Clock).remove(0);
        assert_eq!((card.lines.len(), card.note.as_str()), (7, "… and 1 more"));
        // The pointer left what was told about before.
        ui.send(hint("battery", false));
        assert!(ui.app.0.bar.has_card(Card::Clock));
        for name in ["resources", "media", "weather"] {
            ui.send(hint(name, true));
            ui.shot(&format!("bar-card-{name}"), 560., 330.);
        }
        // Not over what is open.
        ui.send(Message::View(views::Event::Toggle(View::SidebarRight)));
        ui.send(hint("weather", true));
        assert!(!ui.app.0.bar.popover.is_open());
        ui.send(event(Event::Gone));
        assert!(ui.app.0.bar.card.is_none());
    }

    #[test]
    fn a_card_stays_beside_the_bar() {
        let panel = with(&[]);
        let place = |at| Place {
            screen: "DP-1".into(),
            at,
        };
        let (anchor, margin, along) = panel.beside_bar(&place(10.), 260);
        assert_eq!(anchor, Anchor::TOP | Anchor::LEFT);
        assert_eq!((margin.left, margin.top, along), (0, 45, 0));
        assert_eq!(panel.beside_bar(&place(960.), 260).2, 830);
        assert_eq!(panel.beside_bar(&place(1919.), 260).2, 1660);
        let panel = with(&[("bar.vertical", json!(true)), ("bar.bottom", json!(true))]);
        let (anchor, margin, _) = panel.beside_bar(&place(500.), 260);
        assert_eq!(anchor, Anchor::RIGHT | Anchor::TOP);
        assert_eq!((margin.right, margin.top), (51, 370));
    }
}
