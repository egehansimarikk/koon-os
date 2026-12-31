//! The sidebar on the right: quick toggles, the notifications, and the calendar
//! with what there is to do and the timers. What it says about networks,
//! Bluetooth and the levels comes from [`crate::quick_settings`].

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use chrono::{DateTime, Datelike, Days, Local, Locale, Months, NaiveDate};
use koon_core::audio::{self, Sink, Volume};
use koon_core::connect;
use koon_core::dbus::notify_center::{self, Note};
use koon_core::icons::{glyph, symbolic};
use koon_core::impulse::Options;
use koon_core::launch::find_in_path;
use koon_core::locale::text;
use koon_core::night_light::{self, NightLight};
use koon_core::pictures::{self, Pixels};
use koon_core::services::{self, Todo};
use koon_core::ui::{Popover, refreshed, truncate};
use koon_m3::{Dispatch, Job, Task};
use slint::{Image, ModelRc, PlatformError, SharedString};

use super::timers::{self, Plan, Timers, clock};
use super::{View, blocking, quietly};
use crate::quick_settings::fill_strings;
use crate::{
    AudioDevice, DayCell, Message, NoteGroup, NoteLine, Panel, QuickToggle, SideDialog, SideWords,
    SidebarRightWindow, TodoLine, apply_look, services_sound,
};

const REFRESH: Duration = Duration::from_secs(2);
/// The picture of an app beside its notifications, for screens up to 200 %.
const PICTURE: u32 = 64;
/// More of a text is never seen.
const LONGEST: usize = 600;

/// Every quick toggle there is, by its name in the options.
const TOGGLES: [&str; 17] = [
    "network",
    "bluetooth",
    "idleInhibitor",
    "easyEffects",
    "nightLight",
    "darkMode",
    "cloudflareWarp",
    "gameMode",
    "screenSnip",
    "colorPicker",
    "onScreenKeyboard",
    "mic",
    "audio",
    "notifications",
    "powerProfile",
    "musicRecognition",
    "antiFlashbang",
];
/// The round ones of the classic style.
const CLASSIC: [&str; 7] = [
    "network",
    "bluetooth",
    "nightLight",
    "gameMode",
    "idleInhibitor",
    "easyEffects",
    "cloudflareWarp",
];
const LAYOUT: &str = "sidebar.quickToggles.android.toggles";

#[derive(Debug, Clone)]
pub enum Event {
    /// Opens it on one of the three tabs, or closes it if it shows that.
    OpenTab(usize),
    Gone,
    Refresh,
    State(Box<State>),
    Notes(Result<Vec<Note>, String>),
    Picture(u32, Option<Pixels>),
    Edit,
    Main(usize),
    Other(usize),
    Add(usize),
    Resize(usize),
    Move(usize, i32),
    Level(i32, i32),
    LevelSet(i32, i32),
    Expand(String),
    DismissApp(String),
    DismissNote(u32),
    OpenNote(u32),
    ActNote(u32, u32),
    CopyNote(u32),
    ClearNotes,
    Tab(usize),
    Collapse(bool),
    /// 0 goes to this month.
    Month(i32),
    TaskTab(usize),
    Tasks(Result<Vec<Todo>, String>),
    AddTask(String),
    MarkTask(usize, bool),
    RemoveTask(usize),
    TimerTab(usize),
    FocusToggle,
    FocusReset,
    LapEnd,
    WatchToggle,
    /// The other button: a lap, or back to 0.
    WatchSecond,
    Tick,
    Dialog(SideDialog),
    Details,
    PickAudio(String),
    NightToggle,
    NightAutomatic,
    Warmth(i32),
    Reload,
    Song(Result<String, String>),
}

/// What only this asks for.
#[derive(Debug, Clone, Default)]
pub struct State {
    uptime: u64,
    microphone: Option<Volume>,
    sources: Vec<Sink>,
    night: NightLight,
    awake: bool,
    /// Whether these run. `None`: not installed.
    dsp: Option<bool>,
    warp: Option<bool>,
    songs: bool,
}

#[derive(Default)]
pub struct Sidebar {
    pub popover: Popover,
    refresh: Option<Job>,
    state: State,
    microphone_drag: Option<u8>,
    editing: bool,
    dialog: SideDialog,
    notes: Vec<Note>,
    /// The state of the notification centre that they are from.
    revision: Option<u32>,
    pictures: HashMap<u32, Image>,
    expanded: HashSet<String>,
    /// Made from the four above.
    groups: ModelRc<NoteGroup>,
    tab: usize,
    /// Months from this one.
    month: i32,
    tasks: Vec<Todo>,
    task_tab: usize,
    timer_tab: usize,
    pub timers: Timers,
    lap_end: Option<Job>,
    /// Looks at the timers while they are seen.
    ticker: Option<(Duration, Job)>,
    /// Listens to what plays.
    song: Option<Job>,
}

async fn state() -> State {
    let runs = async |program: &str, command: &[&str], says: &str| {
        find_in_path(program)?;
        let output = tokio::process::Command::new(command[0])
            .args(&command[1..])
            .kill_on_drop(true)
            .output()
            .await
            .ok()?;
        let output = String::from_utf8_lossy(&output.stdout).into_owned();
        Some(output.lines().any(|line| line.trim().ends_with(says)))
    };
    let (microphone, sources, night, dsp, warp) = futures::join!(
        audio::get_input(),
        audio::sources(),
        night_light::read(),
        runs(
            "koondsp-ui",
            &["systemctl", "--user", "is-active", services::DSP_UNIT],
            "active"
        ),
        runs("warp-cli", &["warp-cli", "status"], "Connected"),
    );
    let uptime = tokio::fs::read_to_string("/proc/uptime").await;
    let uptime = uptime.ok().and_then(|s| {
        let seconds = s.split_once(['.', ' '])?.0;
        seconds.parse().ok()
    });
    State {
        uptime: uptime.unwrap_or_default(),
        microphone,
        sources,
        night,
        awake: services::kept_awake(),
        dsp,
        warp,
        songs: find_in_path("songrec").is_some(),
    }
}

fn event(event: Event) -> Message {
    Message::View(super::Event::SidebarRight(event))
}

fn now() -> i64 {
    Local::now().timestamp_millis()
}

/// A quick toggle in the layout: its name, and 1 or 2 cells.
type Placed = (String, u8);

fn layout(options: &Options) -> Vec<Placed> {
    let list = options.value(LAYOUT).as_array();
    let toggles = list.into_iter().flatten().filter_map(|toggle| {
        let kind = toggle["type"].as_str()?;
        let size = toggle["size"].as_u64().unwrap_or(1).clamp(1, 2) as u8;
        TOGGLES.contains(&kind).then(|| (kind.to_owned(), size))
    });
    toggles.collect()
}

fn columns(options: &Options) -> i32 {
    let columns = options.number("sidebar.quickToggles.android.columns");
    columns.clamp(2., 10.) as i32
}

/// Column and row of each: a row takes what fits.
fn cells(sizes: impl Iterator<Item = u8>, columns: i32) -> Vec<(i32, i32)> {
    let (mut column, mut row) = (0, 0);
    let place = |size: u8| {
        if column + i32::from(size) > columns {
            (column, row) = (0, row + 1);
        }
        let place = (column, row);
        column += i32::from(size);
        place
    };
    sizes.map(place).collect()
}

/// How long ago, in as few letters as it takes.
fn ago(time: i64, now: DateTime<Local>, locale: Locale) -> String {
    let Some(then) = DateTime::from_timestamp(time, 0).map(|t| t.with_timezone(&Local)) else {
        return String::new();
    };
    let minutes = (now - then).num_minutes();
    let days = (now.date_naive() - then.date_naive()).num_days();
    match () {
        () if minutes < 1 => text("Now", "Şimdi").into(),
        () if minutes < 60 => format!("{minutes}{}", text("m", " dk")),
        () if days < 1 => format!("{}{}", minutes / 60, text("h", " sa")),
        () if days == 1 => text("Yesterday", "Dün").into(),
        () => then.format_localized("%e %b", locale).to_string(),
    }
}

/// `2h, 13m`.
fn duration(seconds: u64) -> String {
    let (days, hours, minutes) = (seconds / 86400, seconds / 3600 % 24, seconds / 60 % 60);
    let parts = [
        (days, text("d", " gün")),
        (hours, text("h", " sa")),
        (minutes, text("m", " dk")),
    ];
    let parts = parts
        .iter()
        .filter(|(n, unit)| *n > 0 || (days == 0 && hours == 0 && *unit == text("m", " dk")));
    let parts: Vec<_> = parts.map(|(n, unit)| format!("{n}{unit}")).collect();
    parts.join(", ")
}

/// Six weeks from the Monday on which or before which a month begins.
fn weeks(first: NaiveDate) -> impl Iterator<Item = NaiveDate> {
    let monday = first - Days::new(first.weekday().num_days_from_monday().into());
    (0..42).map(move |i| monday + Days::new(i))
}

impl Sidebar {
    pub(super) fn group_notes(&mut self, now: DateTime<Local>, locale: Locale) {
        let mut apps: Vec<&str> = Vec::new();
        for note in &self.notes {
            if !apps.contains(&note.app.as_str()) {
                apps.push(&note.app);
            }
        }
        let groups = apps.into_iter().map(|app| {
            let notes: Vec<_> = self.notes.iter().filter(|n| n.app == app).collect();
            let expanded = self.expanded.contains(app);
            let shown = if expanded { notes.len() } else { 2 };
            let lines = notes.iter().take(shown).map(|n| NoteLine {
                id: n.id.cast_signed(),
                summary: truncate(&n.summary, LONGEST).into(),
                body: truncate(&n.body, LONGEST).into(),
                actions: strings(n.actions.iter().map(String::as_str)),
            });
            let newest = notes[0];
            let picture = notes.iter().find_map(|n| self.pictures.get(&n.id));
            NoteGroup {
                app: app.into(),
                heading: if notes.len() > 1 {
                    app
                } else {
                    &newest.summary
                }
                .into(),
                time: ago(newest.time, now, locale).into(),
                count: notes.len() as i32,
                picture: picture.cloned().unwrap_or_default(),
                critical: notes.iter().any(|n| n.critical),
                expanded,
                lines: lines.collect::<Vec<_>>().as_slice().into(),
            }
        });
        self.groups = groups.collect::<Vec<_>>().as_slice().into();
    }

    fn microphone(&self) -> Option<(u8, bool)> {
        let volume = self.state.microphone?;
        Some((self.microphone_drag.unwrap_or(volume.percent), volume.muted))
    }
}

fn strings<'a>(texts: impl Iterator<Item = &'a str>) -> ModelRc<SharedString> {
    let texts: Vec<SharedString> = texts.map(Into::into).collect();
    texts.as_slice().into()
}

fn load_notes() -> Task<Message> {
    Task::perform(notify_center::list(), |notes| event(Event::Notes(notes)))
}

fn with_tasks(work: impl FnOnce() -> std::io::Result<Vec<Todo>> + Send + 'static) -> Task<Message> {
    let work = async {
        let done = blocking(work).await.ok_or("panicked")?;
        done.map_err(|err| err.to_string())
    };
    Task::perform(work, |tasks| event(Event::Tasks(tasks)))
}

pub fn window(dispatch: &Dispatch<Message>) -> Result<SidebarRightWindow, PlatformError> {
    let ui = SidebarRightWindow::new()?;
    let at = |i: i32| usize::try_from(i).unwrap_or(usize::MAX);
    connect!(ui, dispatch, {
        on_leave() => Message::View(super::Event::Close),
        on_edit() => event(Event::Edit),
        on_reload() => event(Event::Reload),
        on_settings() => Message::Launch("koon-settings"),
        on_session() => Message::View(super::Event::Toggle(View::Session)),
        on_main(i) => event(Event::Main(at(i))),
        on_other(i) => event(Event::Other(at(i))),
        on_add_toggle(i) => event(Event::Add(at(i))),
        on_resize_toggle(i) => event(Event::Resize(at(i))),
        on_move_toggle(i, by) => event(Event::Move(at(i), by)),
        on_level(which, value) => event(Event::Level(which, value)),
        on_level_set(which, value) => event(Event::LevelSet(which, value)),
        on_expand(app) => event(Event::Expand(app.into())),
        on_dismiss_app(app) => event(Event::DismissApp(app.into())),
        on_open_note(id) => event(Event::OpenNote(id.cast_unsigned())),
        on_act_note(id, i) => event(Event::ActNote(id.cast_unsigned(), i.cast_unsigned())),
        on_copy_note(id) => event(Event::CopyNote(id.cast_unsigned())),
        on_dismiss_note(id) => event(Event::DismissNote(id.cast_unsigned())),
        on_toggle_silent() => Message::DndToggle,
        on_clear_notes() => event(Event::ClearNotes),
        on_pick_tab(i) => event(Event::Tab(at(i))),
        on_collapse(collapsed) => event(Event::Collapse(collapsed)),
        on_month(by) => event(Event::Month(by)),
        on_pick_task_tab(i) => event(Event::TaskTab(at(i))),
        on_add_task(text) => event(Event::AddTask(text.into())),
        on_mark_task(i, done) => event(Event::MarkTask(at(i), done)),
        on_remove_task(i) => event(Event::RemoveTask(at(i))),
        on_pick_timer_tab(i) => event(Event::TimerTab(at(i))),
        on_focus_toggle() => event(Event::FocusToggle),
        on_focus_reset() => event(Event::FocusReset),
        on_watch_toggle() => event(Event::WatchToggle),
        on_watch_second() => event(Event::WatchSecond),
        on_show_dialog(which) => event(Event::Dialog(which)),
        on_details() => event(Event::Details),
        on_toggle_wifi() => Message::WifiToggle,
        on_pick_network(ssid) => Message::WifiPick(ssid.into()),
        on_password_edited(password) => Message::WifiPassword(password.into()),
        on_connect_network() => Message::WifiConnect,
        on_rescan() => Message::WifiOpen,
        on_toggle_bluetooth() => Message::BluetoothToggle,
        on_use_device(path, connected) => Message::BluetoothDevice(path.into(), connected),
        on_pair_device(path) => Message::BluetoothPair(path.into()),
        on_device_menu(path, open) => Message::BluetoothMenu(open.then(|| path.into())),
        on_forget_device(path) => Message::BluetoothForget(path.into()),
        on_pick_audio(key) => event(Event::PickAudio(key.into())),
        on_toggle_night() => event(Event::NightToggle),
        on_toggle_night_automatic() => event(Event::NightAutomatic),
        on_warmth(value) => event(Event::Warmth(value)),
    });
    Ok(ui)
}

impl Panel {
    pub(super) fn open_sidebar_right(&mut self) -> Task<Message> {
        let side = &mut self.views.sidebar_right;
        side.month = 0;
        side.editing = false;
        side.dialog = SideDialog::None;
        side.popover.open();
        let (refresh, job) = Task::job(koon_m3::ticks(REFRESH), |()| event(Event::Refresh));
        side.refresh = Some(job);
        self.qs.prepare(self.status.volume, self.center);
        self.bar.see(self.center);
        self.views.sidebar_right.group_notes(self.now, self.locale);
        Task::batch([
            refresh,
            Task::done(event(Event::Refresh)),
            with_tasks(services::todos),
            self.follow_timers(),
        ])
    }

    /// Starts to slide it out.
    pub(super) fn close_sidebar_right(&mut self) -> Task<Message> {
        let side = &mut self.views.sidebar_right;
        (side.refresh, side.ticker) = (None, None);
        let gone = side.popover.close(self.look.pace, event(Event::Gone));
        Task::batch([gone, self.stop_bluetooth_scan()])
    }

    /// Whatever changed in the notification centre.
    pub fn notes_changed(&mut self) -> Task<Message> {
        if self.views.is_open(View::SidebarRight)
            && self.center.map(|c| c.revision) != self.views.sidebar_right.revision
        {
            return load_notes();
        }
        Task::none()
    }

    /// Has the timers that run looked at only as often as is needed.
    pub fn follow_timers(&mut self) -> Task<Message> {
        let open = self.views.is_open(View::SidebarRight);
        let plan = Plan::of(&self.config.impulse);
        let side = &mut self.views.sidebar_right;
        let mut tasks = Vec::new();
        side.lap_end = side.timers.focus.end(plan, now()).map(|left| {
            let end = async move { tokio::time::sleep(left).await };
            let end = futures::stream::once(end);
            let (task, job) = Task::job(end, |()| event(Event::LapEnd));
            tasks.push(task);
            job
        });
        let seen = open && side.tab == 2 && !side.timers.collapsed;
        let period = match side.timer_tab {
            0 if seen && side.timers.focus.runs() => Some(Duration::from_secs(1)),
            1 if seen && side.timers.watch.runs() => Some(Duration::from_millis(100)),
            _ => None,
        };
        if side.ticker.as_ref().map(|(period, _)| *period) != period {
            side.ticker = period.map(|period| {
                let (task, job) = Task::job(koon_m3::ticks(period), |()| event(Event::Tick));
                tasks.push(task);
                (period, job)
            });
        }
        Task::batch(tasks)
    }

    fn timers_changed(&mut self) -> Task<Message> {
        let timers = self.views.sidebar_right.timers.clone();
        let save = quietly(async move {
            let saved = blocking(move || timers::save(&timers)).await;
            saved.ok_or("panicked")?.map_err(|err| err.to_string())
        });
        Task::batch([self.follow_timers(), save])
    }

    /// Shows a change of an option at once and saves it.
    pub fn save_option(&mut self, key: &'static str, value: serde_json::Value) -> Task<Message> {
        self.config.impulse = self.config.impulse.with(key, value.clone());
        quietly(async move {
            let saved = blocking(move || Options::save(key, value)).await;
            saved.ok_or("panicked")?.map_err(|err| err.to_string())?;
            koon_core::dbus::shell::emit_reload().await
        })
    }

    fn change_layout(&mut self, change: impl FnOnce(&mut Vec<Placed>)) -> Task<Message> {
        let mut toggles = layout(&self.config.impulse);
        change(&mut toggles);
        let toggles = toggles
            .iter()
            .map(|(kind, size)| serde_json::json!({"size": size, "type": kind}));
        self.save_option(LAYOUT, toggles.collect())
    }

    fn shown_toggles(&self) -> Vec<Placed> {
        if self.classic() {
            return CLASSIC.map(|kind| (kind.to_owned(), 1)).into();
        }
        layout(&self.config.impulse)
    }

    fn classic(&self) -> bool {
        self.config.impulse.text("sidebar.quickToggles.style") == "classic"
    }

    fn unused_toggles(&self) -> Vec<Placed> {
        let used = layout(&self.config.impulse);
        let unused = TOGGLES
            .iter()
            .filter(|kind| used.iter().all(|(u, _)| u != *kind));
        unused.map(|kind| (kind.to_string(), 1)).collect()
    }

    /// Switches it, or does what it is for.
    fn use_toggle(&mut self, kind: &str) -> Task<Message> {
        let side = &mut self.views.sidebar_right;
        let state = &mut side.state;
        match kind {
            "network" => return Task::done(Message::WifiToggle),
            "bluetooth" => return Task::done(Message::BluetoothToggle),
            "notifications" => return Task::done(Message::DndToggle),
            "powerProfile" => return Task::done(Message::ProfileCycle),
            "audio" => return Task::done(Message::ToggleMute),
            "antiFlashbang" => {
                let on = self.config.impulse.enabled("light.antiFlashbang.enable");
                return self.save_option("light.antiFlashbang.enable", (!on).into());
            }
            "onScreenKeyboard" => {
                let keyboard = Task::done(Message::DeckUtility("osk".into()));
                return Task::batch([self.close_view(), keyboard]);
            }
            "screenSnip" => {
                let tool = Task::done(Message::Tool(crate::tools::Tool::Screenshot));
                return Task::batch([self.close_view(), tool]);
            }
            "colorPicker" => {
                let tool = Task::done(Message::Tool(crate::tools::Tool::Color));
                return Task::batch([self.close_view(), tool]);
            }
            "musicRecognition" => {
                if side.song.take().is_some() {
                    return Task::none();
                }
                let song = services::recognise(self.config.impulse.clone());
                let (task, job) =
                    Task::job(futures::stream::once(song), |song| event(Event::Song(song)));
                side.song = Some(job);
                return task;
            }
            // What the next look at the system confirms.
            "idleInhibitor" => state.awake = !state.awake,
            "nightLight" => state.night.enabled = !state.night.enabled,
            "easyEffects" => state.dsp = state.dsp.map(|on| !on),
            "cloudflareWarp" => state.warp = state.warp.map(|on| !on),
            "mic" => {
                if let Some(volume) = &mut state.microphone {
                    volume.muted = !volume.muted;
                }
            }
            _ => {}
        }
        let (kind, options) = (kind.to_owned(), self.config.impulse.clone());
        let switch = async move { services::toggle(&kind, options).await };
        Task::perform(switch, |result| {
            if let Err(err) = result {
                log::warn!("{err}");
            }
            event(Event::Refresh)
        })
    }

    fn open_dialog(&mut self, dialog: SideDialog) -> Task<Message> {
        self.views.sidebar_right.dialog = dialog;
        match dialog {
            SideDialog::Wifi => Task::done(Message::WifiOpen),
            SideDialog::Bluetooth => Task::done(Message::BluetoothOpen),
            // Ends the scan and forgets a password.
            _ => Task::done(Message::QsBack),
        }
    }

    pub(super) fn update_sidebar_right(&mut self, message: Event) -> Task<Message> {
        let options = &self.config.impulse;
        let plan = Plan::of(options);
        let side = &mut self.views.sidebar_right;
        match message {
            Event::OpenTab(tab) => {
                let same =
                    self.views.is_open(View::SidebarRight) && self.views.sidebar_right.tab == tab;
                self.views.sidebar_right.tab = tab;
                if self.views.sidebar_right.timers.collapsed {
                    self.views.sidebar_right.timers.collapsed = false;
                }
                if same || !self.views.is_open(View::SidebarRight) {
                    return self.update_view(super::Event::Toggle(View::SidebarRight));
                }
                self.follow_timers()
            }
            Event::Gone => {
                side.popover.gone();
                if !side.popover.is_shown() {
                    side.dialog = SideDialog::None;
                    side.editing = false;
                }
                Task::none()
            }
            Event::Refresh => {
                if !side.popover.is_open() {
                    return Task::none();
                }
                Task::batch([
                    Task::done(Message::QsRefresh),
                    Task::perform(state(), |state| event(Event::State(Box::new(state)))),
                    self.notes_changed(),
                ])
            }
            Event::State(state) => {
                side.state = *state;
                Task::none()
            }
            Event::Notes(Err(err)) => {
                log::warn!("notifications: {err}");
                Task::none()
            }
            Event::Notes(Ok(notes)) => {
                side.notes = notes;
                side.revision = self.center.map(|c| c.revision);
                let ids: HashSet<u32> = side.notes.iter().map(|n| n.id).collect();
                side.pictures.retain(|id, _| ids.contains(id));
                let new = side.notes.iter().filter(|n| n.pictured);
                let new = new.filter(|n| !side.pictures.contains_key(&n.id));
                let load = new.map(|note| {
                    let id = note.id;
                    let load = async move {
                        let (width, height, bytes) = notify_center::picture(id).await?;
                        blocking(move || {
                            let picture = pictures::from_rgba(width, height, bytes)?;
                            Some(pictures::square(&picture, PICTURE))
                        })
                        .await?
                    };
                    Task::perform(load, move |picture| event(Event::Picture(id, picture)))
                });
                let load = Task::batch(load.collect::<Vec<_>>());
                side.group_notes(self.now, self.locale);
                load
            }
            Event::Picture(id, picture) => {
                if let Some(picture) = picture {
                    side.pictures.insert(id, pictures::image(picture));
                    side.group_notes(self.now, self.locale);
                }
                Task::none()
            }
            Event::Edit => {
                side.editing = !side.editing;
                Task::none()
            }
            Event::Main(i) if side.editing => self.change_layout(|toggles| {
                if i < toggles.len() {
                    toggles.remove(i);
                }
            }),
            Event::Main(i) => match self.shown_toggles().get(i) {
                Some((kind, _)) => self.use_toggle(kind),
                None => Task::none(),
            },
            Event::Other(i) => match self.shown_toggles().get(i).map(|(kind, _)| kind.as_str()) {
                Some("network") => self.open_dialog(SideDialog::Wifi),
                Some("bluetooth") => self.open_dialog(SideDialog::Bluetooth),
                Some("audio") => self.open_dialog(SideDialog::Output),
                Some("mic") => self.open_dialog(SideDialog::Input),
                Some("nightLight") => self.open_dialog(SideDialog::Night),
                Some("easyEffects") => {
                    Task::batch([self.close_view(), Task::done(Message::OpenAudio)])
                }
                Some(kind) => self.use_toggle(kind),
                None => Task::none(),
            },
            Event::Add(i) => {
                let unused = self.unused_toggles();
                self.change_layout(|toggles| toggles.extend(unused.into_iter().nth(i)))
            }
            Event::Resize(i) => self.change_layout(|toggles| {
                if let Some((_, size)) = toggles.get_mut(i) {
                    *size = 3 - *size;
                }
            }),
            Event::Move(i, by) => self.change_layout(|toggles| {
                let to = i.checked_add_signed(by as isize);
                if let Some(to) = to.filter(|to| *to < toggles.len() && i < toggles.len()) {
                    toggles.swap(i, to);
                }
            }),
            Event::Level(which, value) => {
                let value = value.clamp(0, 100) as u8;
                match which {
                    0 => Task::done(Message::BrightnessDrag(value.max(1))),
                    1 => Task::done(Message::VolumeDrag(value)),
                    _ => {
                        side.microphone_drag = Some(value);
                        Task::none()
                    }
                }
            }
            Event::LevelSet(which, value) => {
                let value = value.clamp(0, 100) as u8;
                match which {
                    0 => Task::batch([
                        Task::done(Message::BrightnessDrag(value.max(1))),
                        Task::done(Message::BrightnessRelease),
                    ]),
                    1 => Task::batch([
                        Task::done(Message::VolumeDrag(value)),
                        Task::done(Message::VolumeRelease),
                    ]),
                    _ => {
                        side.microphone_drag = None;
                        if let Some(volume) = &mut side.state.microphone {
                            volume.percent = value;
                        }
                        Task::perform(audio::set_input_volume(value), |()| Message::Finished)
                    }
                }
            }
            Event::Expand(app) => {
                if !side.expanded.remove(&app) {
                    side.expanded.insert(app);
                }
                side.group_notes(self.now, self.locale);
                Task::none()
            }
            Event::DismissApp(app) => {
                let (gone, rest) = std::mem::take(&mut side.notes)
                    .into_iter()
                    .partition::<Vec<_>, _>(|n| n.app == app);
                side.notes = rest;
                side.group_notes(self.now, self.locale);
                quietly(async move {
                    for note in gone {
                        notify_center::dismiss(note.id).await?;
                    }
                    Ok(())
                })
            }
            Event::DismissNote(id) => {
                side.notes.retain(|n| n.id != id);
                side.group_notes(self.now, self.locale);
                quietly(notify_center::dismiss(id))
            }
            Event::OpenNote(id) => {
                let Some(note) = side.notes.iter().find(|n| n.id == id) else {
                    return Task::none();
                };
                if !note.opens {
                    let app = note.app.clone();
                    return Task::done(event(Event::Expand(app)));
                }
                let open = quietly(notify_center::act(id, None));
                Task::batch([open, self.close_view()])
            }
            Event::ActNote(id, button) => {
                let act = quietly(notify_center::act(id, Some(button)));
                Task::batch([act, self.close_view()])
            }
            Event::CopyNote(id) => {
                let note = side.notes.iter().find(|n| n.id == id);
                let Some(note) = note else {
                    return Task::none();
                };
                let text = if note.body.is_empty() {
                    note.summary.clone()
                } else {
                    note.body.clone()
                };
                quietly(async move {
                    let copied = blocking(move || koon_core::launch::copy_to_clipboard(&text));
                    copied
                        .await
                        .ok_or("panicked")?
                        .map_err(|err| err.to_string())
                })
            }
            Event::ClearNotes => {
                side.notes.clear();
                side.group_notes(self.now, self.locale);
                quietly(notify_center::clear_all())
            }
            Event::Tab(tab) => {
                side.tab = tab.min(2);
                self.follow_timers()
            }
            Event::Collapse(collapsed) => {
                side.timers.collapsed = collapsed;
                self.timers_changed()
            }
            Event::Month(by) => {
                side.month = if by == 0 { 0 } else { side.month + by };
                Task::none()
            }
            Event::TaskTab(tab) => {
                side.task_tab = tab;
                Task::none()
            }
            Event::Tasks(Ok(tasks)) => {
                side.tasks = tasks;
                Task::none()
            }
            Event::Tasks(Err(err)) => {
                log::warn!("to-do list: {err}");
                Task::none()
            }
            Event::AddTask(content) => {
                side.dialog = SideDialog::None;
                let content = content.trim().to_owned();
                if content.is_empty() {
                    return Task::none();
                }
                side.task_tab = 0;
                with_tasks(|| {
                    let done = false;
                    services::edit_todos(|list| list.push(Todo { content, done }))
                })
            }
            Event::MarkTask(i, done) => {
                let Some(task) = side.tasks.get(i).cloned() else {
                    return Task::none();
                };
                with_tasks(move || {
                    services::edit_todos(|list| {
                        if let Some(at) = list.iter().position(|t| *t == task) {
                            list[at].done = done;
                        }
                    })
                })
            }
            Event::RemoveTask(i) => {
                let Some(task) = side.tasks.get(i).cloned() else {
                    return Task::none();
                };
                with_tasks(move || {
                    services::edit_todos(|list| {
                        if let Some(at) = list.iter().position(|t| *t == task) {
                            list.remove(at);
                        }
                    })
                })
            }
            Event::TimerTab(tab) => {
                side.timer_tab = tab;
                self.follow_timers()
            }
            Event::FocusToggle => {
                side.timers.focus.toggle(now());
                self.timers_changed()
            }
            Event::FocusReset => {
                side.timers.focus = Default::default();
                self.timers_changed()
            }
            Event::LapEnd => match side.timers.focus.advance(plan, now()) {
                Some(words) => {
                    let sound = services_sound(options, "sounds.pomodoro", "complete");
                    let tell = async move {
                        notify_center::alert("alarm-symbolic", "Pomodoro", &words).await;
                        Ok::<_, String>(())
                    };
                    Task::batch([sound, quietly(tell), self.timers_changed()])
                }
                // The computer slept meanwhile, or the clock was set back.
                None => self.follow_timers(),
            },
            Event::WatchToggle => {
                side.timers.watch.toggle(now());
                self.timers_changed()
            }
            Event::WatchSecond => {
                if side.timers.watch.runs() {
                    side.timers.watch.lap(now());
                } else {
                    side.timers.watch = Default::default();
                }
                self.timers_changed()
            }
            // `sync` reads the clock.
            Event::Tick => Task::none(),
            Event::Dialog(dialog) => self.open_dialog(dialog),
            Event::Details => {
                let program = match side.dialog {
                    SideDialog::Wifi => match options.text("apps.network") {
                        "koon-settings" => "koon-settings --page network",
                        program => program,
                    },
                    SideDialog::Bluetooth => match options.text("apps.bluetooth") {
                        "koon-settings" => "koon-settings --page network",
                        program => program,
                    },
                    SideDialog::Output | SideDialog::Input => options.text("apps.volumeMixer"),
                    _ => "koon-settings --page display",
                };
                self.start(program);
                self.close_view()
            }
            Event::PickAudio(key) => {
                let output = side.dialog == SideDialog::Output;
                Task::perform(
                    async move {
                        if output {
                            audio::set_default_sink(&key).await
                        } else {
                            audio::set_default_source(&key).await
                        }
                    },
                    |result| {
                        if let Err(err) = result {
                            log::warn!("{err}");
                        }
                        event(Event::Refresh)
                    },
                )
            }
            Event::NightToggle => self.use_toggle("nightLight"),
            Event::NightAutomatic => {
                let automatic = !options.enabled("light.night.automatic");
                let save = self.save_option("light.night.automatic", automatic.into());
                Task::batch([save, self.apply_night()])
            }
            Event::Warmth(value) => {
                let (warm, cold) = night_light::TEMPERATURE;
                let warmth = value.clamp(0, 100) as u32;
                let kelvin = u32::from(cold) - u32::from(cold - warm) * warmth / 100;
                let save = self.save_option("light.night.colorTemperature", kelvin.into());
                Task::batch([save, self.apply_night()])
            }
            Event::Reload => {
                self.start("hyprctl reload");
                Task::batch([
                    self.close_view(),
                    quietly(koon_core::dbus::shell::emit_reload()),
                ])
            }
            Event::Song(song) => {
                side.song = None;
                let (title, body) = match song {
                    Ok(song) => (text("Music recognised", "Müzik tanındı"), song),
                    Err(err) => (text("Music not recognised", "Müzik tanınamadı"), err),
                };
                quietly(async move {
                    notify_center::alert("audio-x-generic-symbolic", title, &body).await;
                    Ok::<_, String>(())
                })
            }
        }
    }

    /// Uses the options of the night light if it is on.
    fn apply_night(&mut self) -> Task<Message> {
        let night = &mut self.views.sidebar_right.state.night;
        if !night.enabled {
            return Task::none();
        }
        *night = NightLight::of(&self.config.impulse, true);
        quietly(night_light::apply(*night))
    }

    fn toggle(&self, kind: &str, size: u8, (column, row): (i32, i32)) -> QuickToggle {
        let state = &self.views.sidebar_right.state;
        let side = &self.views.sidebar_right;
        let options = &self.config.impulse;
        let on_off = |on| {
            if on {
                text("On", "Açık")
            } else {
                text("Off", "Kapalı")
            }
        };
        let mut enabled = true;
        let mut menu = false;
        let (icon, name, status, on) = match kind {
            "network" => {
                let (icon, status, on) = self.network_state();
                (enabled, menu) = (self.qs.has_wifi(), true);
                (icon, text("Internet", "İnternet"), status, on)
            }
            "bluetooth" => {
                let (status, on, there) = self.qs.bluetooth();
                (enabled, menu) = (there, true);
                (symbolic::BLUETOOTH, "Bluetooth", status, on)
            }
            "idleInhibitor" => {
                let name = text("Keep awake", "Uyanık tut");
                (
                    symbolic::COFFEE,
                    name,
                    on_off(state.awake).into(),
                    state.awake,
                )
            }
            "easyEffects" => {
                let on = state.dsp.unwrap_or(false);
                (enabled, menu) = (state.dsp.is_some(), true);
                (symbolic::EQUALIZER, "Kōon DSP", on_off(on).into(), on)
            }
            "nightLight" => {
                menu = true;
                let on = state.night.enabled;
                let status = match on {
                    true if !state.night.all_day => text("Automatic", "Otomatik"),
                    on => on_off(on),
                };
                (
                    symbolic::MOON,
                    text("Night light", "Gece ışığı"),
                    status.into(),
                    on,
                )
            }
            "darkMode" => {
                let on = self.look.mode != koon_theme::Mode::Light;
                (
                    symbolic::SUN,
                    text("Dark mode", "Koyu mod"),
                    on_off(on).into(),
                    on,
                )
            }
            "cloudflareWarp" => {
                let on = state.warp.unwrap_or(false);
                enabled = state.warp.is_some();
                (symbolic::CLOUD, "Cloudflare WARP", on_off(on).into(), on)
            }
            "gameMode" => {
                let on = self.config.appearance.performance_mode;
                (
                    symbolic::GAMEPAD,
                    text("Game mode", "Oyun modu"),
                    on_off(on).into(),
                    on,
                )
            }
            "screenSnip" => {
                let name = text("Screen snip", "Ekran alıntısı");
                (symbolic::SNIP, name, String::new(), false)
            }
            "colorPicker" => {
                let name = text("Colour picker", "Renk seçici");
                (symbolic::COLORIZE, name, String::new(), false)
            }
            "onScreenKeyboard" => {
                let name = text("Virtual keyboard", "Sanal klavye");
                (symbolic::KEYBOARD, name, String::new(), false)
            }
            "mic" => {
                menu = true;
                let on = state.microphone.is_some_and(|v| !v.muted);
                enabled = state.microphone.is_some();
                let icon = if on { symbolic::MIC } else { symbolic::MIC_OFF };
                let status = level(state.microphone);
                (icon, text("Microphone", "Mikrofon"), status, on)
            }
            "audio" => {
                menu = true;
                let volume = self.status.volume;
                let on = volume.is_some_and(|v| !v.muted);
                enabled = volume.is_some();
                let icon = if on {
                    symbolic::VOLUME
                } else {
                    symbolic::VOLUME_MUTED
                };
                (icon, text("Audio output", "Ses çıkışı"), level(volume), on)
            }
            "notifications" => {
                let on = self.center.is_some_and(|c| !c.dnd);
                enabled = self.center.is_some();
                let status = if on {
                    text("Show", "Göster")
                } else {
                    text("Silent", "Sessiz")
                };
                let icon = if on {
                    symbolic::BELL
                } else {
                    symbolic::BELL_OFF
                };
                (
                    icon,
                    text("Notifications", "Bildirimler"),
                    status.into(),
                    on,
                )
            }
            "powerProfile" => {
                let profile = self.qs.profile();
                enabled = profile.is_some();
                let status = profile.map_or("", |p| p.label()).to_owned();
                let on = profile
                    .is_some_and(|p| p != koon_core::dbus::power_profiles::PowerProfile::Balanced);
                let icon = match profile {
                    Some(koon_core::dbus::power_profiles::PowerProfile::PowerSaver) => {
                        symbolic::LEAF
                    }
                    Some(koon_core::dbus::power_profiles::PowerProfile::Performance) => {
                        symbolic::BOLT
                    }
                    _ => symbolic::GAUGE,
                };
                (icon, text("Power profile", "Güç profili"), status, on)
            }
            "musicRecognition" => {
                enabled = state.songs;
                let on = side.song.is_some();
                let status = if on {
                    text("Listening…", "Dinleniyor…")
                } else {
                    ""
                };
                (
                    symbolic::MUSIC,
                    text("Identify music", "Müziği tanı"),
                    status.into(),
                    on,
                )
            }
            _ => {
                let on = options.enabled("light.antiFlashbang.enable");
                (symbolic::FLASK, "Anti-flashbang", on_off(on).into(), on)
            }
        };
        QuickToggle {
            icon: glyph(icon),
            name: name.into(),
            status: truncate(&status, 80).into(),
            on,
            enabled,
            menu,
            column,
            row,
            span: size.into(),
        }
    }

    fn toggle_rows(&self, toggles: &[Placed], columns: i32) -> Vec<QuickToggle> {
        let places = cells(toggles.iter().map(|(_, size)| *size), columns);
        let toggles = toggles.iter().zip(places);
        toggles
            .map(|((kind, size), place)| self.toggle(kind, *size, place))
            .collect()
    }

    pub fn sync_sidebar_right(&self, ui: &SidebarRightWindow) {
        apply_look(ui, &self.look);
        fill_strings(ui);
        let side = &self.views.sidebar_right;
        let options = &self.config.impulse;
        ui.set_open(side.popover.is_open());
        let classic = self.classic();
        ui.set_classic(classic);
        ui.set_editing(side.editing);
        let columns = columns(options);
        ui.set_columns(columns);
        let shown = self.shown_toggles();
        let shown = self.toggle_rows(&shown, if classic { i32::MAX } else { columns });
        ui.set_toggles(refreshed(ui.get_toggles(), shown));
        let unused = if side.editing {
            self.unused_toggles()
        } else {
            Vec::new()
        };
        let unused = self.toggle_rows(&unused, columns);
        ui.set_unused(refreshed(ui.get_unused(), unused));

        let sliders = options.enabled("sidebar.quickSliders.enable");
        let slider = |key: &str, level: Option<u8>| {
            let shown = sliders && options.enabled(&format!("sidebar.quickSliders.show{key}"));
            level.filter(|_| shown).map_or(-1, i32::from)
        };
        ui.set_brightness(slider("Brightness", self.qs.brightness_level()));
        ui.set_volume(slider("Volume", self.qs.volume_level()));
        ui.set_muted(self.status.volume.is_some_and(|v| v.muted));
        let microphone = side.microphone();
        ui.set_microphone(slider("Mic", microphone.map(|(level, _)| level)));
        ui.set_microphone_muted(microphone.is_some_and(|(_, muted)| muted));

        ui.set_notes(side.groups.clone());
        ui.set_silent(self.center.is_some_and(|c| c.dnd));

        ui.set_tab(side.tab as i32);
        ui.set_collapsed(side.timers.collapsed);
        let today = self.now.date_naive();
        let first = today.with_day(1).unwrap_or(today);
        let shift = Months::new(side.month.unsigned_abs());
        let month = if side.month < 0 {
            first.checked_sub_months(shift)
        } else {
            first.checked_add_months(shift)
        };
        let month = month.unwrap_or(first);
        let names = weeks(first).take(7).map(|day| DayCell {
            text: weekday(day).into(),
            today: side.month == 0 && day.weekday() == today.weekday(),
            other: false,
        });
        ui.set_weekdays(refreshed(ui.get_weekdays(), names.collect()));
        let days = weeks(month).map(|day| DayCell {
            text: day.day().to_string().into(),
            today: day == today,
            other: day.month() != month.month(),
        });
        ui.set_days(refreshed(ui.get_days(), days.collect()));
        ui.set_task_tab(side.task_tab as i32);
        let tasks = side.tasks.iter().enumerate();
        let tasks = tasks.filter(|(_, task)| task.done == (side.task_tab == 1));
        let tasks = tasks.map(|(i, task)| TodoLine {
            index: i as i32,
            text: task.content.as_str().into(),
        });
        ui.set_tasks(refreshed(ui.get_tasks(), tasks.collect()));
        self.sync_timers(ui);
        self.sync_dialogs(ui);
        self.sync_words(ui, month);
    }

    fn sync_timers(&self, ui: &SidebarRightWindow) {
        let side = &self.views.sidebar_right;
        ui.set_timer_tab(side.timer_tab as i32);
        let (now, plan) = (now(), Plan::of(&self.config.impulse));
        let focus = &side.timers.focus;
        let left = focus.left(plan, now);
        // A second that has begun counts.
        ui.set_focus_time(clock(left + 999).into());
        ui.set_focus_share(left as f32 / focus.length(plan).max(1) as f32);
        ui.set_focus_name(focus.name(plan).into());
        ui.set_focus_cycle(focus.cycle as i32 + 1);
        ui.set_focus_runs(focus.runs());
        ui.set_focus_used(focus.used());
        let watch = &side.timers.watch;
        let time = watch.time(now);
        ui.set_watch_time(clock(time).into());
        ui.set_watch_rest(format!(".{}", time / 100 % 10).into());
        ui.set_watch_runs(watch.runs());
        ui.set_watch_used(watch.runs() || time > 0);
        let laps = watch.laps.iter().rev();
        let laps = laps.map(|lap| format!("{}.{:02}", clock(*lap), lap / 10 % 100).into());
        ui.set_laps(refreshed(ui.get_laps(), laps.collect()));
    }

    fn sync_dialogs(&self, ui: &SidebarRightWindow) {
        let side = &self.views.sidebar_right;
        ui.set_dialog(side.dialog);
        let qs = &self.qs;
        ui.set_wifi(qs.wifi_on());
        ui.set_networks(refreshed(ui.get_networks(), qs.networks()));
        ui.set_asks_password(qs.asks_password());
        ui.set_password(qs.password().into());
        ui.set_connecting(qs.connecting());
        ui.set_wifi_error(qs.wifi_error());
        ui.set_bluetooth(qs.bluetooth_on());
        ui.set_scanning(qs.scanning());
        ui.set_devices(refreshed(ui.get_devices(), qs.paired()));
        ui.set_available(refreshed(ui.get_available(), qs.available()));
        ui.set_nothing_available(qs.nothing_available().into());
        ui.set_bluetooth_error(qs.bluetooth_error());
        let devices = match side.dialog {
            SideDialog::Output => qs.sinks(),
            SideDialog::Input => &side.state.sources,
            _ => &[],
        };
        let devices = devices.iter().map(|device| AudioDevice {
            key: device.key.as_str().into(),
            name: truncate(&device.name, 120).into(),
            chosen: device.default,
        });
        ui.set_audio_devices(refreshed(ui.get_audio_devices(), devices.collect()));
        ui.set_night(side.state.night.enabled);
        let options = &self.config.impulse;
        let automatic = options.enabled("light.night.automatic");
        ui.set_night_automatic(automatic);
        let (warm, cold) = night_light::TEMPERATURE;
        let kelvin = options.number("light.night.colorTemperature");
        let warmth = (f64::from(cold) - kelvin) / f64::from(cold - warm) * 100.;
        ui.set_night_warmth(warmth.round().clamp(0., 100.) as i32);
        let hours = NightLight::of(options, true).hours;
        let time = |minute: u16| format!("{:02}:{:02}", minute / 60, minute % 60);
        ui.set_night_hours(match hours {
            Some((from, to)) => format!("{} – {}", time(from), time(to)).into(),
            None if automatic => text("Sunset to sunrise", "Gün batımından doğumuna").into(),
            None => text("All day", "Bütün gün").into(),
        });
    }

    fn sync_words(&self, ui: &SidebarRightWindow, month: NaiveDate) {
        let side = &self.views.sidebar_right;
        let open = side.tasks.iter().filter(|t| !t.done).count();
        let runs = if side.timer_tab == 0 {
            side.timers.focus.runs()
        } else {
            side.timers.watch.runs()
        };
        let paused = if side.timer_tab == 0 {
            side.timers.focus.used()
        } else {
            side.timers.watch.time(0) > 0
        };
        let up = duration(side.state.uptime);
        let count = side.notes.len();
        let date = self.now.format_localized("%A, %e %B", self.locale);
        let uptime = if koon_core::locale::turkish() {
            format!("{up} açık")
        } else {
            format!("Up {up}")
        };
        let tabs = [
            text("Calendar", "Takvim"),
            text("To Do", "Yapılacak"),
            text("Timer", "Süre"),
        ];
        let tabs = tabs.map(SharedString::from).into();
        ui.set_tab_names(refreshed(ui.get_tab_names(), tabs));
        let words = SideWords {
            uptime: uptime.into(),
            edit: text("Edit quick toggles", "Hızlı düğmeleri düzenle").into(),
            edit_hint: text(
                "Click: add or remove · Right click: resize · Wheel: move",
                "Tık: ekle ya da kaldır · Sağ tık: boyut · Tekerlek: taşı",
            )
            .into(),
            reload: text(
                "Reload Hyprland and the shell",
                "Hyprland'ı ve kabuğu yenile",
            )
            .into(),
            settings: text("Settings", "Ayarlar").into(),
            session: text("Session", "Oturum").into(),
            brightness: text("Brightness", "Parlaklık").into(),
            volume: text("Volume", "Ses düzeyi").into(),
            microphone: text("Microphone", "Mikrofon").into(),
            nothing: text("Nothing", "Bir şey yok").into(),
            silent: text("Silent", "Sessiz").into(),
            notes: match (koon_core::locale::turkish(), count) {
                (true, n) => format!("{n} bildirim"),
                (false, 1) => "1 notification".into(),
                (false, n) => format!("{n} notifications"),
            }
            .into(),
            clear: text("Clear all", "Tümünü temizle").into(),
            expand: text("Expand", "Genişlet").into(),
            dismiss: text("Close", "Kapat").into(),
            copy: text("Copy", "Kopyala").into(),
            collapse: text("Fold", "Katla").into(),
            summary: match koon_core::locale::turkish() {
                true => format!("{date} • {open} iş"),
                false => format!(
                    "{date} • {open} {}",
                    if open == 1 { "task" } else { "tasks" }
                ),
            }
            .into(),
            month: month
                .format_localized("%B %Y", self.locale)
                .to_string()
                .into(),
            this_month: text("Go to this month", "Bu aya dön").into(),
            previous: text("Previous month", "Önceki ay").into(),
            next: text("Next month", "Sonraki ay").into(),
            unfinished: text("Unfinished", "Bitmeyen").into(),
            done: text("Done", "Biten").into(),
            no_tasks: text("Nothing here!", "Burada bir şey yok!").into(),
            no_done: text("Finished tasks will go here", "Biten işler burada durur").into(),
            add: text("Add task", "İş ekle").into(),
            task: text("Task description", "Ne yapılacak").into(),
            cancel: text("Cancel", "Vazgeç").into(),
            mark_done: text("Mark as done", "Bitti say").into(),
            mark_open: text("Mark as unfinished", "Bitmedi say").into(),
            remove: text("Delete", "Sil").into(),
            pomodoro: "Pomodoro".into(),
            stopwatch: text("Stopwatch", "Kronometre").into(),
            start: match () {
                () if runs => text("Pause", "Duraklat"),
                () if paused => text("Resume", "Sürdür"),
                () => text("Start", "Başlat"),
            }
            .into(),
            reset: text("Reset", "Sıfırla").into(),
            lap: text("Lap", "Tur").into(),
            close: text("Done", "Tamam").into(),
            details: text("Details", "Ayrıntılar").into(),
            night: text("Night light", "Gece ışığı").into(),
            night_auto: text("Automatic", "Otomatik").into(),
            night_now: text("On now", "Şimdi açık").into(),
            temperature: text("Intensity", "Yoğunluk").into(),
            output: text("Audio output", "Ses çıkışı").into(),
            input: text("Audio input", "Ses girişi").into(),
        };
        ui.set_words(words);
    }
}

fn level(volume: Option<Volume>) -> String {
    match volume {
        Some(volume) if volume.muted => text("Muted", "Sessiz").into(),
        Some(volume) => format!("{}%", volume.percent),
        None => text("Unavailable", "Yok").into(),
    }
}

fn weekday(day: NaiveDate) -> &'static str {
    let names = [
        ("Mo", "Pt"),
        ("Tu", "Sa"),
        ("We", "Ça"),
        ("Th", "Pe"),
        ("Fr", "Cu"),
        ("Sa", "Ct"),
        ("Su", "Pz"),
    ];
    let (en, tr) = names[day.weekday().num_days_from_monday() as usize];
    text(en, tr)
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone;
    use koon_core::dbus::notify_center::CenterState;
    use koon_m3::App;
    use koon_m3::testing::Ui;
    use koon_theme::testing::settle;

    use super::*;

    struct Shown(Panel);

    impl App for Shown {
        type Message = Message;
        type Window = SidebarRightWindow;
        fn update(&mut self, message: Message) -> Task<Message> {
            self.0.update(message)
        }
        fn sync(&self, ui: &SidebarRightWindow) {
            self.0.sync_sidebar_right(ui);
        }
    }

    fn note(id: u32, app: &str, summary: &str) -> Note {
        Note {
            id,
            app: app.into(),
            summary: summary.into(),
            body: "The second line has some more to say about it.".into(),
            time: 1_790_000_000,
            actions: vec!["Reply".into()],
            ..Note::default()
        }
    }

    fn open(options: &[(&str, serde_json::Value)]) -> Ui<Shown> {
        koon_core::locale::set_language("en");
        let mut panel = crate::tests::panel();
        for (key, value) in options {
            panel.config.impulse = panel.config.impulse.with(key, value.clone());
        }
        panel.locale = Locale::en_US;
        panel.now = Local.with_ymd_and_hms(2026, 12, 31, 14, 30, 0).unwrap();
        panel.center = Some(CenterState {
            dnd: false,
            count: 3,
            revision: 1,
        });
        let _ = panel.update_view(super::super::Event::Toggle(View::SidebarRight));
        let mut ui = Ui::new(Shown(panel), |_, dispatch| window(&dispatch));
        ui.send(event(Event::State(Box::new(State {
            uptime: 8000,
            microphone: koon_core::audio::parse_wpctl("Volume: 0.40"),
            dsp: Some(true),
            ..State::default()
        }))));
        let notes = vec![
            note(1, "Mail", "First"),
            note(2, "Mail", "Second"),
            note(3, "Calendar", "Meeting"),
        ];
        ui.send(event(Event::Notes(Ok(notes))));
        let task = |content: &str, done| Todo {
            content: content.into(),
            done,
        };
        let tasks = vec![task("Water the plants", false), task("Buy bread", true)];
        ui.send(event(Event::Tasks(Ok(tasks))));
        ui.window.invoke_opening();
        settle();
        ui
    }

    #[test]
    fn everything_of_the_day_is_there() {
        let sliders = [
            ("sidebar.quickSliders.enable", true.into()),
            ("sidebar.quickSliders.showMic", true.into()),
        ];
        let mut ui = open(&sliders);
        ui.shot("sidebar-right", 460., 1040.);
        for label in [
            "Internet",
            "Bluetooth",
            "Keep awake",
            "Night light",
            "Mail: Mail",
            "Calendar: Meeting",
            "Session",
            "Clear all",
        ] {
            assert!(ui.shows(label), "{label}");
        }
        ui.send(event(Event::Expand("Mail".into())));
        assert!(ui.shows("Reply"));
        ui.shot("sidebar-right-expanded", 460., 1040.);
        ui.click("To Do");
        assert!(ui.shows("Mark as done: Water the plants"));
        assert!(!ui.shows("Mark as done: Buy bread"));
        ui.shot("sidebar-right-todo", 460., 1040.);
        ui.click("Timer");
        ui.shot("sidebar-right-timer", 460., 1040.);
        ui.send(event(Event::TimerTab(1)));
        ui.shot("sidebar-right-stopwatch", 460., 1040.);
        ui.send(event(Event::Collapse(true)));
        ui.shot("sidebar-right-collapsed", 460., 700.);
        ui.send(event(Event::Dialog(SideDialog::Night)));
        settle();
        ui.shot("sidebar-right-night", 460., 1040.);
        ui.send(event(Event::Dialog(SideDialog::Wifi)));
        ui.shot("sidebar-right-wifi", 460., 1040.);
        ui.send(event(Event::Dialog(SideDialog::Task)));
        ui.shot("sidebar-right-task", 460., 1040.);
    }

    #[test]
    fn toggles_are_arranged_in_the_edit_mode() {
        let mut ui = open(&[]);
        let kinds = |ui: &Ui<Shown>| -> Vec<Placed> { layout(&ui.app.0.config.impulse) };
        let before = kinds(&ui);
        ui.click("Edit quick toggles");
        ui.shot("sidebar-right-edit", 460., 1040.);
        ui.send(event(Event::Move(0, 1)));
        assert_eq!(kinds(&ui)[1], before[0]);
        ui.send(event(Event::Resize(1)));
        assert_eq!(kinds(&ui)[1].1, 1);
        ui.click("Game mode");
        assert_eq!(kinds(&ui).last().unwrap().0, "gameMode");
        // In this mode a click takes one away.
        ui.click("Internet");
        assert!(kinds(&ui).iter().all(|(kind, _)| kind != "network"));
    }

    #[test]
    fn the_classic_style_has_small_round_ones() {
        let style = [("sidebar.quickToggles.style", "classic".into())];
        let ui = open(&style);
        ui.shot("sidebar-right-classic", 460., 1040.);
        assert!(ui.shows("Game mode") && !ui.shows("Edit quick toggles"));
    }

    #[test]
    fn rows_take_what_fits() {
        let places = cells([2, 2, 2, 1].into_iter(), 5);
        assert_eq!(places, [(0, 0), (2, 0), (0, 1), (2, 1)]);
    }

    #[test]
    fn a_month_begins_with_the_monday_before_it() {
        let first = NaiveDate::from_ymd_opt(2026, 11, 1).unwrap();
        let days: Vec<_> = weeks(first).collect();
        assert_eq!(days[0], NaiveDate::from_ymd_opt(2026, 10, 26).unwrap());
        assert_eq!(days[6], first);
        assert_eq!(days.len(), 42);
    }
}
