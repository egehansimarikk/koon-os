//! Widgets over the windows: a crosshair, notes, the volume of each program
//! and so on. They can be moved about while the overlay is open; those that
//! are pinned stay when it is closed.

use std::collections::HashMap;
use std::time::Duration;

use koon_core::audio::{self, App, Direction, Sink};
use koon_core::crosshair::Crosshair;
use koon_core::icons::{glyph, symbolic};
use koon_core::locale::text;
use koon_core::pictures::{self, Pixels};
use koon_core::ui::refreshed;
use koon_core::{connect, folders, launch, services};
use koon_m3::{Dispatch, Job, Task};
use koon_wayland::{InputRegion, KeyboardInteractivity, Rect};
use serde::{Deserialize, Serialize};
use slint::{Image, ModelRc, PlatformError, SharedString};

use crate::views::{View, blocking, quietly};
use crate::{
    CrosshairPart, Message, MixerApp, MixerDevice, NoteRow, OverlayPlace, OverlayWindow,
    OverlayWords, Panel, SideDialog, apply_look,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Crosshair,
    FpsLimit,
    Picture,
    Recorder,
    Resources,
    Notes,
    Mixer,
}

impl Kind {
    pub const ALL: [Kind; 7] = [
        Self::Crosshair,
        Self::FpsLimit,
        Self::Picture,
        Self::Recorder,
        Self::Resources,
        Self::Notes,
        Self::Mixer,
    ];

    fn at(index: i32) -> Option<Self> {
        Self::ALL.get(usize::try_from(index).ok()?).copied()
    }

    /// The smallest size of what is in it.
    fn smallest(self) -> (f32, f32) {
        match self {
            Self::Crosshair | Self::Picture => (0., 0.),
            Self::FpsLimit => (275., 68.),
            Self::Recorder => (310., 130.),
            Self::Resources => (300., 200.),
            Self::Notes => (300., 200.),
            Self::Mixer => (300., 380.),
        }
    }

    fn resizable(self) -> bool {
        !matches!(self, Self::Crosshair | Self::Picture)
    }
}

/// Around a widget; its edges are held there to resize it.
const MARGIN: f32 = 8.;
/// Between its frame and what is in it.
const PADDING: f32 = 6.;
/// The title, as high as its buttons and the space around them.
const TITLE: f32 = 41.;

/// Where a widget is, and how large what is in it is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Place {
    open: bool,
    /// Without one it is in the middle.
    at: Option<(f32, f32)>,
    size: (f32, f32),
    pinned: bool,
    /// Pinned, it lets the pointer through.
    through: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Saved {
    places: Vec<Place>,
    resources_tab: usize,
    mixer_tab: usize,
}

impl Default for Saved {
    fn default() -> Self {
        let place = |open, at, size, through| Place {
            open,
            at,
            size,
            pinned: false,
            through,
        };
        Self {
            places: vec![
                place(true, None, (250., 100.), true),
                place(false, Some((1570., 615.)), (280., 68.), false),
                place(false, Some((1600., 440.)), (0., 0.), true),
                place(true, Some((80., 80.)), (350., 130.), false),
                place(true, Some((1500., 770.)), (350., 200.), true),
                place(false, Some((1400., 42.)), (460., 330.), true),
                place(true, Some((80., 280.)), (350., 600.), false),
            ],
            resources_tab: 0,
            mixer_tab: 0,
        }
    }
}

fn state_path() -> std::path::PathBuf {
    koon_core::history::state_home().join("koon-shell/overlay.json")
}

fn notes_path() -> std::path::PathBuf {
    koon_core::history::state_home().join("koon-shell/notes.txt")
}

fn load() -> Saved {
    let file = std::fs::read_to_string(state_path()).ok();
    let saved: Option<Saved> = file.and_then(|file| serde_json::from_str(&file).ok());
    saved
        .filter(|saved| saved.places.len() == Kind::ALL.len())
        .unwrap_or_default()
}

/// A frame limit was typed; for a moment the button says what became of it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Limit {
    #[default]
    Ready,
    Set,
    Wrong,
}

#[derive(Debug, Clone)]
pub enum Event {
    Toggle,
    Close,
    /// Puts a widget on the screen to stay, or takes it away.
    Show(Kind),
    /// Of the screen it is on, and its pixels in one of ours.
    Room(f32, f32, f32),
    Open(i32),
    Center(i32),
    Moved(i32, (f32, f32), (f32, f32)),
    Pin(i32),
    Through(i32),
    Tab(i32, usize),
    /// What was saved and the notes, at the start.
    Loaded(Box<(Saved, String, String)>),
    LimitFps(String),
    LimitDone(bool),
    LimitReady,
    Zoom(f32),
    PictureLoaded(u32, Option<(Pixels, (f32, f32))>),
    Notes(String),
    SaveNotes(u32),
    Copy(String),
    Recorder(i32),
    Apps(Direction, Vec<App>),
    Icons(Vec<(String, Option<Pixels>)>),
    Devices(Direction, Vec<Sink>),
    AppVolume(u32, f32),
    AppMute(u32),
    Device(usize),
}

#[derive(Default)]
struct Mixer {
    apps: Vec<App>,
    icons: HashMap<String, Option<Image>>,
    devices: Vec<Sink>,
    /// Follows what plays or records while it can be seen.
    follow: Option<(Direction, Job)>,
}

pub struct Overlay {
    pub open: bool,
    saved: Saved,
    room: (f32, f32),
    scale: f32,
    limit: Limit,
    picture: Option<Image>,
    picture_size: (f32, f32),
    /// The source and the size of the picture that is there or on its way.
    picture_of: (String, f64, f32),
    turn: u32,
    /// The highest of the processor.
    speed: String,
    notes: String,
    notes_turn: u32,
    notes_saved: bool,
    mixer: Mixer,
    /// The page of the action center about these is open.
    page: Option<Direction>,
    lines: ModelRc<NoteRow>,
}

impl Default for Overlay {
    fn default() -> Self {
        Self {
            open: false,
            saved: Saved::default(),
            room: (1920., 1080.),
            scale: 1.,
            limit: Limit::Ready,
            picture: None,
            picture_size: (0., 0.),
            picture_of: Default::default(),
            turn: 0,
            speed: String::new(),
            notes: String::new(),
            notes_turn: 0,
            notes_saved: true,
            mixer: Mixer::default(),
            page: None,
            lines: ModelRc::default(),
        }
    }
}

fn event(event: Event) -> Message {
    Message::Overlay(event)
}

/// Its frame is only the title of it, without space around what is in it.
fn bare(kind: Kind) -> bool {
    kind == Kind::Crosshair
}

/// With its frame.
fn outer(kind: Kind, (width, height): (f32, f32)) -> (f32, f32) {
    let padding = if bare(kind) { 0. } else { PADDING };
    (
        width + 2. * (MARGIN + padding),
        height + 2. * MARGIN + TITLE + padding,
    )
}

/// The lines of the notes, and what the button of each copies.
fn note_lines(notes: &str) -> Vec<NoteRow> {
    let line = |line: &str| {
        let item = line.trim_start().strip_prefix('-');
        let item = item.filter(|item| item.starts_with(char::is_whitespace));
        NoteRow {
            text: line.into(),
            copy: item.map(str::trim).unwrap_or_default().into(),
        }
    };
    notes.split('\n').map(line).collect()
}

fn icons(apps: &[App]) -> Vec<(String, Option<Pixels>)> {
    let entries = koon_core::desktop::load_all();
    let icon = |app: &App| {
        app.icons.iter().find_map(|name| {
            let entry = entries.iter().find(|e| e.matches_app_id(name));
            let named = entry.and_then(|e| e.icon.as_deref());
            pictures::icon(named.unwrap_or(name), 72)
        })
    };
    apps.iter()
        .map(|app| (app.name.clone(), icon(app)))
        .collect()
}

impl Overlay {
    fn place(&self, kind: Kind) -> &Place {
        &self.saved.places[kind as usize]
    }

    /// Something of it is on the screen.
    pub fn is_shown(&self) -> bool {
        self.open || self.saved.places.iter().any(|p| p.open && p.pinned)
    }

    pub fn shows(&self, kind: Kind) -> bool {
        let place = self.place(kind);
        place.open && (self.open || place.pinned)
    }

    /// Of what is in it.
    fn size(&self, kind: Kind, crosshair: &Crosshair) -> (f32, f32) {
        let (width, height) = self.place(kind).size;
        let (least_width, least_height) = match kind {
            Kind::Crosshair => (crosshair.size(), crosshair.size()),
            Kind::Picture if self.picture.is_some() => return self.picture_size,
            Kind::Picture => return (260., 120.),
            _ => kind.smallest(),
        };
        // It was made on a larger screen, perhaps.
        let frame = outer(kind, (0., 0.));
        let (most_width, most_height) = (self.room.0 - frame.0, self.room.1 - frame.1);
        (
            width.min(most_width).max(least_width),
            height.min(most_height).max(least_height),
        )
    }

    /// With its frame, as it is on this screen: nothing is beyond the edges.
    fn position(&self, kind: Kind, size: (f32, f32)) -> (f32, f32) {
        let (width, height) = outer(kind, size);
        let (right, bottom) = (self.room.0 - width, self.room.1 - height);
        match self.place(kind).at {
            Some((x, y)) => (x.min(right).max(0.), y.min(bottom).max(0.)),
            // What is in it is in the middle, not its frame.
            None => (
                (right / 2.).round(),
                ((self.room.1 - size.1) / 2. - TITLE - MARGIN).round(),
            ),
        }
    }

    /// The parts of the screen that take the pointer.
    pub fn input(&self, crosshair: &Crosshair) -> InputRegion {
        if self.open {
            return InputRegion::Everywhere;
        }
        let parts = Kind::ALL
            .into_iter()
            .filter(|kind| self.is_clickable(*kind));
        let parts = parts.map(|kind| {
            let size = self.size(kind, crosshair);
            let (x, y) = self.position(kind, size);
            Rect {
                x: (x + MARGIN + PADDING) as i32,
                y: (y + MARGIN + TITLE) as i32,
                width: size.0 as i32,
                height: size.1 as i32,
            }
        });
        InputRegion::Only(parts.collect())
    }

    fn is_clickable(&self, kind: Kind) -> bool {
        let place = self.place(kind);
        place.open && place.pinned && !place.through
    }

    pub fn keyboard(&self) -> KeyboardInteractivity {
        if self.open {
            KeyboardInteractivity::Exclusive
        } else if Kind::ALL.into_iter().any(|kind| self.is_clickable(kind)) {
            KeyboardInteractivity::OnDemand
        } else {
            KeyboardInteractivity::None
        }
    }

    fn direction(&self) -> Direction {
        if let Some(page) = self.page {
            page
        } else if self.saved.mixer_tab == 0 {
            Direction::Output
        } else {
            Direction::Input
        }
    }

    fn save(&self) -> Task<Message> {
        let json = serde_json::to_string(&self.saved);
        quietly(async move {
            let json = json.map_err(|err| err.to_string())?;
            let save = || koon_core::atomic::edit(&state_path(), |_| Ok(json), || Ok(()));
            let saved = blocking(save).await.ok_or("panicked")?;
            saved.map_err(|err| err.to_string())
        })
    }
}

pub fn window(dispatch: &Dispatch<Message>) -> Result<OverlayWindow, PlatformError> {
    let ui = OverlayWindow::new()?;
    connect!(ui, dispatch, {
        on_leave() => event(Event::Close),
        on_room(width, height, scale) => event(Event::Room(width, height, scale)),
        on_open(kind) => event(Event::Open(kind)),
        on_recenter(kind) => event(Event::Center(kind)),
        on_moved(kind, x, y, width, height) => event(Event::Moved(kind, (x, y), (width, height))),
        on_pin(kind) => event(Event::Pin(kind)),
        on_through(kind) => event(Event::Through(kind)),
        on_pick_tab(kind, tab) => event(Event::Tab(kind, tab.max(0) as usize)),
        on_limit_fps(text) => event(Event::LimitFps(text.into())),
        on_zoom(by) => event(Event::Zoom(by)),
        on_wrote(text) => event(Event::Notes(text.into())),
        on_copy(text) => event(Event::Copy(text.into())),
        on_record(what) => event(Event::Recorder(what)),
        on_app_volume(id, value) => event(Event::AppVolume(id.cast_unsigned(), value)),
        on_app_mute(id) => event(Event::AppMute(id.cast_unsigned())),
        on_device(index) => event(Event::Device(index.max(0) as usize)),
    });
    ui.set_words(OverlayWords {
        crosshair: text("Crosshair", "Nişangâh").into(),
        fps_limit: text("MangoHud FPS", "MangoHud FPS").into(),
        picture: text("Floating picture", "Yüzen resim").into(),
        recorder: text("Recorder", "Kaydedici").into(),
        resources: text("Resources", "Kaynaklar").into(),
        notes: text("Notes", "Notlar").into(),
        mixer: text("Volume mixer", "Ses karıştırıcı").into(),
        center: text("Centre", "Ortala").into(),
        through: text("Clickable when pinned", "Sabitken tıklanabilir").into(),
        pin: text("Pin", "Sabitle").into(),
        close: text("Close", "Kapat").into(),
        limit_hint: text("Set FPS limit", "FPS sınırı koy").into(),
        limit_wrong: text("Enter a valid number", "Geçerli bir sayı yaz").into(),
        save: text("Save", "Kaydet").into(),
        no_picture: text(
            "Choose a picture in Settings › Interface",
            "Ayarlar › Arayüz'den bir resim seç",
        )
        .into(),
        shot_region: text("Screenshot of a region", "Bölgenin ekran görüntüsü").into(),
        shot: text("Screenshot", "Ekran görüntüsü").into(),
        record_region: text("Record a region", "Bölgeyi kaydet").into(),
        record_screen: text("Record the screen", "Ekranı kaydet").into(),
        stop: text("Stop recording", "Kaydı durdur").into(),
        recordings: text("Open recordings folder", "Kayıt klasörünü aç").into(),
        write: text(
            "Write something here…\nA line that begins with “- ” gets a button to copy it:\n\nShopping\n- 2 apples\n- Bread",
            "Buraya bir şey yaz…\n“- ” ile başlayan satır kopyalama düğmesi alır:\n\nAlışveriş\n- 2 elma\n- Ekmek",
        )
        .into(),
        saved: text("Saved", "Kaydedildi").into(),
        saving: text("Saving…", "Kaydediliyor…").into(),
        copy: text("Copy", "Kopyala").into(),
        cpu: text("CPU", "İşlemci").into(),
        memory: "RAM".into(),
        swap: text("Swap", "Takas").into(),
        output: text("Output", "Çıkış").into(),
        input: text("Input", "Giriş").into(),
        no_apps: text("No applications", "Uygulama yok").into(),
        mute: text("Mute", "Sesi kapat").into(),
        unmute: text("Unmute", "Sesi aç").into(),
        device: text("Device", "Aygıt").into(),
    });
    Ok(ui)
}

impl Panel {
    /// What was saved, once at the start.
    pub fn load_overlay() -> Task<Message> {
        let read = blocking(|| {
            let notes = std::fs::read_to_string(notes_path()).unwrap_or_default();
            Box::new((load(), notes, koon_core::usage::top_speed()))
        });
        Task::perform(read, |read| match read {
            Some(read) => event(Event::Loaded(read)),
            None => Message::Finished,
        })
    }

    fn crosshair(&self) -> Crosshair {
        Crosshair::parse(self.config.impulse.text("crosshair.code"))
    }

    /// Starts and stops what the widgets on the screen need.
    pub fn follow_overlay(&mut self) -> Task<Message> {
        let mut tasks = vec![self.follow_usage()];
        let overlay = &mut self.overlay;
        overlay.page = match self.views.sidebar_right.dialog {
            _ if !self.views.is_open(View::ActionCenter) => None,
            SideDialog::Output => Some(Direction::Output),
            SideDialog::Input => Some(Direction::Input),
            _ => None,
        };
        let direction = overlay.direction();
        if !overlay.shows(Kind::Mixer) && overlay.page.is_none() {
            overlay.mixer.follow = None;
        } else if overlay.mixer.follow.as_ref().map(|(d, _)| *d) != Some(direction) {
            overlay.mixer.apps.clear();
            overlay.mixer.devices.clear();
            let (task, job) = Task::job(audio::apps(direction), move |apps| {
                event(Event::Apps(direction, apps))
            });
            overlay.mixer.follow = Some((direction, job));
            tasks.extend([task, devices(direction)]);
        }
        if overlay.shows(Kind::Picture) {
            tasks.push(self.load_picture());
        }
        Task::batch(tasks)
    }

    fn load_picture(&mut self) -> Task<Message> {
        let options = self.config.impulse.clone();
        let source = options.text("overlay.floatingImage.imageSource").trim();
        let zoom = options.number("overlay.floatingImage.scale").clamp(0.1, 5.);
        let overlay = &mut self.overlay;
        let wanted = (source.to_owned(), zoom, overlay.scale);
        if overlay.picture_of == wanted {
            return Task::none();
        }
        overlay.picture_of = wanted;
        overlay.turn += 1;
        if source.is_empty() {
            overlay.picture = None;
            return Task::none();
        }
        let (turn, scale) = (overlay.turn, overlay.scale);
        let load = blocking(move || {
            let source = options.text("overlay.floatingImage.imageSource");
            let picture = services::picture(&options, source.trim())?;
            // No larger than any screen.
            let most = 4096. / picture.width().max(picture.height()).max(1) as f32;
            let zoom = (zoom as f32 * scale).min(most);
            let side = |side: u32| ((side as f32 * zoom).round() as u32).max(1);
            let (width, height) = (side(picture.width()), side(picture.height()));
            let small = pictures::rounded(&picture, width, height, 12. * scale);
            Some((small, (width as f32 / scale, height as f32 / scale)))
        });
        Task::perform(load, move |picture| {
            event(Event::PictureLoaded(turn, picture.flatten()))
        })
    }

    pub fn close_overlay(&mut self) -> Task<Message> {
        if !self.overlay.open {
            return Task::none();
        }
        self.overlay.open = false;
        self.follow_overlay()
    }

    pub fn update_overlay(&mut self, message: Event) -> Task<Message> {
        let overlay = &mut self.overlay;
        let at = |kind: i32| Kind::at(kind).map(|kind| kind as usize);
        match message {
            Event::Toggle if overlay.open => return self.close_overlay(),
            Event::Close => return self.close_overlay(),
            Event::Toggle => {
                overlay.open = true;
                let others = [self.close_view(), self.close_popovers()];
                return Task::batch(others.into_iter().chain([self.follow_overlay()]));
            }
            Event::Room(width, height, scale) => {
                overlay.room = (width, height);
                overlay.scale = scale;
                return self.follow_overlay();
            }
            Event::Loaded(read) => {
                (overlay.saved, overlay.notes, overlay.speed) = *read;
                overlay.lines = refreshed(overlay.lines.clone(), note_lines(&overlay.notes));
                return self.follow_overlay();
            }
            Event::Open(kind) => {
                let Some(kind) = at(kind) else {
                    return Task::none();
                };
                let place = &mut overlay.saved.places[kind];
                place.open = !place.open;
            }
            Event::Show(kind) => {
                let place = &mut overlay.saved.places[kind as usize];
                let shown = place.open && place.pinned;
                (place.open, place.pinned) = (!shown, !shown);
            }
            Event::Center(kind) => {
                let Some(kind) = Kind::at(kind) else {
                    return Task::none();
                };
                overlay.saved.places[kind as usize].at = None;
            }
            Event::Moved(kind, position, size) => {
                let Some(kind) = Kind::at(kind) else {
                    return Task::none();
                };
                let place = &mut overlay.saved.places[kind as usize];
                place.at = Some(position);
                if kind.resizable() {
                    place.size = size;
                }
            }
            Event::Pin(kind) => {
                let Some(kind) = at(kind) else {
                    return Task::none();
                };
                let place = &mut overlay.saved.places[kind];
                place.pinned = !place.pinned;
            }
            Event::Through(kind) => {
                let Some(kind) = at(kind) else {
                    return Task::none();
                };
                let place = &mut overlay.saved.places[kind];
                place.through = !place.through;
            }
            Event::Tab(kind, tab) => match Kind::at(kind) {
                Some(Kind::Resources) => overlay.saved.resources_tab = tab.min(2),
                Some(Kind::Mixer) => overlay.saved.mixer_tab = tab.min(1),
                _ => return Task::none(),
            },
            Event::LimitFps(limit) => {
                let Ok(limit) = limit.trim().parse::<u32>() else {
                    return Task::done(event(Event::LimitDone(false)));
                };
                let set = blocking(move || koon_core::mangohud::set_fps_limit(limit));
                return Task::perform(set, |set| {
                    let set = set.unwrap_or_else(|| Err(std::io::Error::other("panicked")));
                    if let Err(err) = &set {
                        log::warn!("the frame limit was not saved: {err}");
                    }
                    event(Event::LimitDone(set.is_ok()))
                });
            }
            Event::LimitDone(set) => {
                overlay.limit = if set { Limit::Set } else { Limit::Wrong };
                return Task::after(Duration::from_secs(1), event(Event::LimitReady));
            }
            Event::LimitReady => {
                overlay.limit = Limit::Ready;
                return Task::none();
            }
            Event::Zoom(by) => {
                let key = "overlay.floatingImage.scale";
                let zoom = self.config.impulse.number(key) + 0.1 * f64::from(by.signum());
                let zoom = (zoom.clamp(0.1, 5.) * 10.).round() / 10.;
                let saving = self.save_option(key, zoom.into());
                return Task::batch([saving, self.load_picture()]);
            }
            Event::PictureLoaded(turn, picture) => {
                if turn == overlay.turn {
                    (overlay.picture, overlay.picture_size) = match picture {
                        Some((pixels, size)) => (Some(pictures::image(pixels)), size),
                        None => (None, (0., 0.)),
                    };
                }
                return Task::none();
            }
            Event::Notes(notes) => {
                overlay.lines = refreshed(overlay.lines.clone(), note_lines(&notes));
                overlay.notes = notes;
                overlay.notes_saved = false;
                overlay.notes_turn += 1;
                let turn = overlay.notes_turn;
                return Task::after(Duration::from_millis(500), event(Event::SaveNotes(turn)));
            }
            Event::SaveNotes(turn) => {
                if turn != overlay.notes_turn {
                    return Task::none();
                }
                overlay.notes_saved = true;
                let notes = overlay.notes.clone();
                return quietly(async move {
                    let save = || koon_core::atomic::edit(&notes_path(), |_| Ok(notes), || Ok(()));
                    let saved = blocking(save).await.ok_or("panicked")?;
                    saved.map_err(|err| format!("the notes were not saved: {err}"))
                });
            }
            Event::Copy(text) => {
                return quietly(async move {
                    let copy = blocking(move || launch::copy_to_clipboard(&text));
                    let copied = copy.await.ok_or("panicked")?;
                    copied.map_err(|err| err.to_string())
                });
            }
            Event::Recorder(what) => return self.use_recorder(what),
            Event::Apps(direction, apps) => {
                if direction != overlay.direction() {
                    return Task::none();
                }
                let known = &overlay.mixer.icons;
                let new = apps.iter().filter(|app| !known.contains_key(&app.name));
                let new: Vec<App> = new.cloned().collect();
                overlay.mixer.apps = apps;
                if new.is_empty() {
                    return Task::none();
                }
                return Task::perform(blocking(move || icons(&new)), |icons| {
                    event(Event::Icons(icons.unwrap_or_default()))
                });
            }
            Event::Icons(icons) => {
                let icons = icons.into_iter();
                let icons = icons.map(|(name, icon)| (name, icon.map(pictures::image)));
                overlay.mixer.icons.extend(icons);
                return Task::none();
            }
            Event::Devices(direction, devices) => {
                if direction == overlay.direction() {
                    overlay.mixer.devices = devices;
                }
                return Task::none();
            }
            Event::AppVolume(id, value) => {
                let percent = value.round().clamp(0., 100.) as u8;
                let direction = overlay.direction();
                if let Some(app) = overlay.mixer.apps.iter_mut().find(|app| app.id == id) {
                    app.percent = percent;
                }
                return quietly(async move {
                    audio::set_app_volume(direction, id, percent).await;
                    Ok(())
                });
            }
            Event::AppMute(id) => {
                let direction = overlay.direction();
                return quietly(async move {
                    audio::toggle_app_mute(direction, id).await;
                    Ok(())
                });
            }
            Event::Device(index) => {
                let direction = overlay.direction();
                let Some(device) = overlay.mixer.devices.get(index) else {
                    return Task::none();
                };
                let key = device.key.clone();
                let choose = async move {
                    let chosen = match direction {
                        Direction::Output => audio::set_default_sink(&key).await,
                        Direction::Input => audio::set_default_source(&key).await,
                    };
                    if let Err(err) = chosen {
                        log::warn!("{err}");
                    }
                    list_devices(direction).await
                };
                return Task::perform(choose, move |devices| {
                    event(Event::Devices(direction, devices))
                });
            }
        }
        // What is saved changed.
        let saving = self.overlay.save();
        Task::batch([saving, self.follow_overlay()])
    }

    fn use_recorder(&mut self, what: i32) -> Task<Message> {
        let closing = self.close_overlay();
        let folder = self.config.impulse.text("screenRecord.savePath").to_owned();
        let command = match what {
            0 => return Task::batch([closing, self.use_tool(crate::tools::Tool::Screenshot)]),
            1 => "koon-capture --fullscreen --copy",
            2 => return Task::batch([closing, crate::tools::record("region --sound")]),
            3 => return Task::batch([closing, crate::tools::record("screen --sound")]),
            _ => {
                let folder = if folder.is_empty() {
                    folders::user_folder("VIDEOS", "Videos")
                } else {
                    folder.into()
                };
                self.start(&format!(
                    "xdg-open {}",
                    launch::shell_quote(&folder.to_string_lossy())
                ));
                return closing;
            }
        };
        // Not before the overlay is gone from the screen.
        let start = quietly(async move {
            tokio::time::sleep(crate::tools::CLEARED).await;
            launch::spawn_shell(command, None).map_err(|err| err.to_string())
        });
        Task::batch([closing, start])
    }

    pub fn overlay_input(&self) -> InputRegion {
        self.overlay.input(&self.crosshair())
    }

    pub fn sync_overlay(&self, ui: &OverlayWindow) {
        apply_look(ui, &self.look);
        let options = &self.config.impulse;
        let overlay = &self.overlay;
        let crosshair = self.crosshair();
        ui.set_showing(overlay.open);
        ui.set_darken(options.enabled("overlay.darkenScreen"));
        ui.set_moves(options.enabled("overlay.openingZoomAnimation"));
        let faint = options.number("overlay.clickthroughOpacity");
        ui.set_faint(faint.clamp(0.05, 1.) as f32);
        ui.set_time(
            self.now
                .format(&self.config.impulse.clock_format())
                .to_string()
                .into(),
        );
        let battery = self.status.battery;
        ui.set_has_battery(battery.is_some());
        if let Some(battery) = battery {
            ui.set_battery(format!("{}%", battery.percent).into());
            ui.set_battery_low(
                !battery.charging && f64::from(battery.percent) <= options.number("battery.low"),
            );
            ui.set_battery_icon(glyph(symbolic::battery(battery.percent, battery.charging)));
        }
        let places = Kind::ALL.into_iter().map(|kind| {
            let place = overlay.place(kind);
            let size = overlay.size(kind, &crosshair);
            let (x, y) = overlay.position(kind, size);
            OverlayPlace {
                open: place.open,
                shown: overlay.shows(kind),
                pinned: place.pinned,
                through: place.through,
                x,
                y,
                width: size.0,
                height: size.1,
                least_width: kind.smallest().0,
                least_height: kind.smallest().1,
            }
        });
        ui.set_places(refreshed(ui.get_places(), places.collect()));
        let parts = crosshair.parts().into_iter().map(|part| CrosshairPart {
            x: part.x,
            y: part.y,
            width: part.width,
            height: part.height,
            color: part.color,
        });
        ui.set_crosshair(refreshed(ui.get_crosshair(), parts.collect()));
        ui.set_limit_state(overlay.limit as i32);
        ui.set_picture(overlay.picture.clone().unwrap_or_default());
        ui.set_recording(self.recording);
        ui.set_notes(overlay.notes.as_str().into());
        ui.set_note_lines(overlay.lines.clone());
        ui.set_notes_saved(overlay.notes_saved);
        self.sync_overlay_resources(ui, &crosshair);
        self.sync_mixer(ui);
    }

    fn sync_overlay_resources(&self, ui: &OverlayWindow, crosshair: &Crosshair) {
        let overlay = &self.overlay;
        let tab = overlay.saved.resources_tab;
        ui.set_resources_tab(tab as i32);
        if !overlay.shows(Kind::Resources) {
            return;
        }
        let value: fn(&koon_core::usage::Usage) -> f32 = match tab {
            0 => |usage| usage.cpu,
            1 => |usage| usage.memory,
            _ => |usage| usage.swap,
        };
        let last = self.usage.last();
        let now = last.map_or_else(|| "–".into(), |u| format!("{:.1}%", value(&u) * 100.));
        ui.set_resource_value(now.into());
        let gib = |kib: u64| format!("{:.1} GB", kib as f64 / 1024. / 1024.);
        let all = match tab {
            0 => overlay.speed.clone(),
            1 => gib(last.map_or(0, |u| u.memory_total)),
            _ => gib(last.map_or(0, |u| u.swap_total)),
        };
        let all: SharedString = if all.is_empty() {
            all.into()
        } else {
            match text("of", "/") {
                "/" => format!("/ {all}").into(),
                of => format!("{of} {all}").into(),
            }
        };
        ui.set_resource_all(all);
        let (width, height) = overlay.size(Kind::Resources, crosshair);
        let size = (width - GRAPH.0, height - GRAPH.1);
        let length = self.config.impulse.number("resources.historyLength") as usize;
        let (line, area) = self.usage.graph(value, length, size);
        ui.set_graph_line(line.into());
        ui.set_graph_area(area.into());
        ui.set_graph_width(size.0);
        ui.set_graph_height(size.1);
    }

    fn sync_mixer(&self, ui: &OverlayWindow) {
        let overlay = &self.overlay;
        let mixer = &overlay.mixer;
        ui.set_mixer_tab(overlay.saved.mixer_tab as i32);
        ui.set_mixer_apps(refreshed(ui.get_mixer_apps(), self.mixer_apps()));
        let devices = mixer.devices.iter().map(|device| MixerDevice {
            name: device.name.as_str().into(),
            used: device.default,
        });
        ui.set_mixer_devices(refreshed(ui.get_mixer_devices(), devices.collect()));
    }

    /// What plays or records, for whoever shows it.
    pub fn mixer_apps(&self) -> Vec<MixerApp> {
        let mixer = &self.overlay.mixer;
        let apps = mixer.apps.iter().map(|app| {
            let icon = mixer.icons.get(&app.name).cloned().flatten();
            MixerApp {
                id: app.id.cast_signed(),
                name: if app.media.is_empty() {
                    app.name.as_str().into()
                } else {
                    format!("{} • {}", app.name, app.media).into()
                },
                icon: icon.unwrap_or_default(),
                volume: f32::from(app.percent.min(100)),
                muted: app.muted,
            }
        });
        apps.collect()
    }
}

/// What the graph leaves free of the widget: the tabs above it, the numbers
/// beside it and the space around it.
const GRAPH: (f32, f32) = (128., 64.);

async fn list_devices(direction: Direction) -> Vec<Sink> {
    match direction {
        Direction::Output => audio::sinks().await,
        Direction::Input => audio::sources().await,
    }
}

fn devices(direction: Direction) -> Task<Message> {
    Task::perform(list_devices(direction), move |devices| {
        event(Event::Devices(direction, devices))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use koon_m3::testing::Ui;

    #[test]
    fn a_dash_makes_a_line_worth_copying() {
        let lines = note_lines("Shopping\n- 2 apples \n-5 °C\n  -\tBread\n- ");
        let copies: Vec<&str> = lines.iter().map(|line| line.copy.as_str()).collect();
        assert_eq!(copies, ["", "2 apples", "", "Bread", ""]);
    }

    #[test]
    fn widgets_stay_on_the_screen() {
        let mut overlay = Overlay {
            room: (1280., 720.),
            open: true,
            ..Overlay::default()
        };
        let crosshair = Crosshair::parse("0;P;d;1;0l;10;0o;2;1b;0");
        for kind in Kind::ALL {
            let size = overlay.size(kind, &crosshair);
            let (x, y) = overlay.position(kind, size);
            let (width, height) = outer(kind, size);
            assert!(x >= 0. && x + width <= 1280., "{kind:?}: {x}");
            assert!(y >= 0. && (y + height <= 720. || y == 0.), "{kind:?}: {y}");
        }
        // The cross is where one aims.
        let size = overlay.size(Kind::Crosshair, &crosshair);
        let (x, y) = overlay.position(Kind::Crosshair, size);
        assert_eq!(x + MARGIN + size.0 / 2., 640.);
        assert_eq!(y + MARGIN + TITLE + size.1 / 2., 360.);

        overlay.open = false;
        assert!(!overlay.is_shown());
        overlay.saved.places[Kind::Crosshair as usize].pinned = true;
        assert!(overlay.is_shown());
        assert_eq!(overlay.keyboard(), KeyboardInteractivity::None);
        assert!(matches!(overlay.input(&crosshair), InputRegion::Only(parts) if parts.is_empty()));
        overlay.saved.places[Kind::Mixer as usize].pinned = true;
        assert_eq!(overlay.keyboard(), KeyboardInteractivity::OnDemand);
        assert!(matches!(overlay.input(&crosshair), InputRegion::Only(parts) if parts.len() == 1));
    }

    struct App(Panel);

    impl koon_m3::App for App {
        type Message = Message;
        type Window = OverlayWindow;
        fn update(&mut self, message: Message) -> Task<Message> {
            let Message::Overlay(event) = message else {
                return Task::none();
            };
            let _ = self.0.update_overlay(event);
            Task::none()
        }
        fn sync(&self, ui: &OverlayWindow) {
            self.0.sync_overlay(ui);
        }
    }

    #[test]
    fn overlay_shots() {
        koon_core::locale::set_language("en");
        let mut panel = crate::tests::panel();
        panel.overlay.open = true;
        for place in &mut panel.overlay.saved.places {
            place.open = true;
        }
        for i in 0..60_u16 {
            let share = f32::from(i % 13) / 20. + 0.2;
            panel.usage.push(
                koon_core::usage::Usage {
                    cpu: share,
                    memory: 0.43,
                    swap: 0.05,
                    memory_total: 32 << 20,
                    swap_total: 8 << 20,
                },
                60,
            );
        }
        panel.overlay.speed = "4.9 GHz".into();
        let app = |id, name: &str, media: &str, percent, muted| App2 {
            id,
            name: name.into(),
            media: media.into(),
            icons: vec![],
            percent,
            muted,
        };
        panel.overlay.mixer.apps = vec![
            app(
                1,
                "Firefox",
                "A song with a rather long name - Someone",
                65,
                false,
            ),
            app(2, "mpv", "", 100, true),
        ];
        panel.overlay.mixer.devices = vec![Sink {
            key: "a".into(),
            name: "Headphones".into(),
            default: true,
            plugged: true,
            shape: audio::Shape::Headphones,
        }];
        let mut ui = Ui::new(App(panel), |_, dispatch| window(&dispatch));
        ui.shot("overlay", 1920., 1080.);
        assert!(ui.can_click("Volume mixer"));
        ui.send(event(Event::Notes("Shopping\n- 2 apples\n- Bread".into())));
        ui.send(event(Event::Pin(Kind::Resources as i32)));
        ui.send(event(Event::Pin(Kind::Notes as i32)));
        ui.shot("overlay-notes", 1920., 1080.);
        assert!(ui.can_click("Copy: 2 apples"));
        ui.click("RAM");
        assert_eq!(ui.app.0.overlay.saved.resources_tab, 1);
        ui.click("Floating picture");
        assert!(!ui.app.0.overlay.place(Kind::Picture).open);
        ui.send(event(Event::Close));
        ui.shot("overlay-pinned", 1920., 1080.);
        assert!(!ui.can_click("Pin"));
    }

    use koon_core::audio::App as App2;
}
