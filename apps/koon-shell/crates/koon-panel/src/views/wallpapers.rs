//! Chooses a wallpaper from any folder.

use std::collections::HashMap;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use futures::StreamExt as _;
use koon_core::icons::{glyph, symbolic};
use koon_core::locale::text;
use koon_core::pictures::{self, Pixels};
use koon_core::ui::refreshed;
use koon_core::{connect, folders, launch, setup};
use koon_m3::{Dispatch, Job, Task};
use slint::{Image, ModelRc, PlatformError, SharedString, VecModel};

use super::{blocking, quietly};
use crate::{
    Message, Panel, QuickFolder, WallpaperCrumb, WallpaperItem, WallpaperWindow, WallpaperWords,
    apply_look,
};

/// Of a picture in the grid, in logical pixels.
const PICTURE: (f32, f32) = (216., 136.);
const RADIUS: f32 = 12.;
/// Pictures that stay in memory while the grid is scrolled.
const KEPT: usize = 160;
const SYSTEM: &str = "/usr/share/wallpapers";

#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    path: PathBuf,
    name: String,
    folder: bool,
}

/// How a folder was reached.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    New,
    Back,
    Forward,
}

#[derive(Debug, Clone)]
pub enum Event {
    /// Into a folder; what was typed may be a file in it.
    Go(PathBuf),
    Up,
    Back,
    Forward,
    Loaded(PathBuf, Step, Result<Vec<Entry>, String>),
    /// The first and the last row that can be seen.
    Seen(usize, usize, f32),
    Picture(PathBuf, Option<Pixels>),
    Filter(String),
    Select(i32),
    /// The selected one, a certain one or any.
    Activate,
    Use(usize),
    Random,
    Paste,
    Mode,
    /// Another program chooses; from now on always.
    System(bool),
}

#[derive(Default)]
pub struct Picker {
    folder: PathBuf,
    back: Vec<PathBuf>,
    forward: Vec<PathBuf>,
    entries: Vec<Entry>,
    filter: String,
    /// Indexes of the entries that fit the filter.
    shown: Vec<usize>,
    selected: usize,
    /// The colours to go with the wallpaper.
    dark: bool,
    current: Option<PathBuf>,
    pictures: HashMap<PathBuf, Option<Image>>,
    seen: (usize, usize),
    scale: f32,
    loading: Option<Job>,
    error: Option<String>,
    items: ModelRc<WallpaperItem>,
    crumbs: ModelRc<WallpaperCrumb>,
    quick: ModelRc<QuickFolder>,
}

/// Wallpapers for Plasma are folders with one picture in several sizes.
fn package(folder: &Path) -> Option<PathBuf> {
    let files = std::fs::read_dir(folder.join("contents/images")).ok()?;
    let pictures = files.flatten().map(|file| file.path());
    let pictures = pictures.filter(|path| setup::is_image(path));
    let width = |path: &PathBuf| {
        let name = path.file_stem()?.to_str()?;
        name.split_once('x')?.0.parse::<u32>().ok()
    };
    pictures.max_by_key(width)
}

/// Folders by their names, then pictures, the newest first.
fn read(folder: &Path) -> Result<Vec<Entry>, String> {
    let files = std::fs::read_dir(folder).map_err(|err| err.to_string())?;
    let mut found: Vec<(SystemTime, Entry)> = Vec::new();
    for path in files.flatten().map(|file| file.path()) {
        let Some(name) = path.file_name().map(OsStr::to_string_lossy) else {
            continue;
        };
        // Follows links.
        let Ok(about) = std::fs::metadata(&path) else {
            continue;
        };
        if name.starts_with('.') || !(about.is_dir() || setup::is_image(&path)) {
            continue;
        }
        let name = name.into_owned();
        let picture = about.is_dir().then(|| package(&path)).flatten();
        let entry = Entry {
            folder: about.is_dir() && picture.is_none(),
            path: picture.unwrap_or(path),
            name,
        };
        found.push((about.modified().unwrap_or(SystemTime::UNIX_EPOCH), entry));
    }
    found.sort_by(|(a_time, a), (b_time, b)| {
        let kind = b.folder.cmp(&a.folder);
        let name = || a.name.to_lowercase().cmp(&b.name.to_lowercase());
        let time = || b_time.cmp(a_time).then_with(name);
        kind.then_with(|| if a.folder { name() } else { time() })
    });
    Ok(found.into_iter().map(|(_, entry)| entry).collect())
}

fn fits(name: &str, filter: &str) -> bool {
    let name = name.to_lowercase();
    filter
        .split_whitespace()
        .all(|word| name.contains(&word.to_lowercase()))
}

fn quick_folders() -> Vec<QuickFolder> {
    let folder = |label: &'static str, icon, path: PathBuf| QuickFolder {
        label: label.into(),
        icon: glyph(icon),
        path: path.to_string_lossy().as_ref().into(),
    };
    let of =
        |label, icon, name, fallback| folder(label, icon, folders::user_folder(name, fallback));
    let mut all = vec![
        folder(text("Home", "Ev"), symbolic::HOME, folders::home()),
        of(
            text("Documents", "Belgeler"),
            symbolic::NOTE,
            "DOCUMENTS",
            "Documents",
        ),
        of(
            text("Downloads", "İndirilenler"),
            symbolic::DOWNLOAD,
            "DOWNLOAD",
            "Downloads",
        ),
        of(
            text("Pictures", "Resimler"),
            symbolic::IMAGE,
            "PICTURES",
            "Pictures",
        ),
        of(
            text("Videos", "Videolar"),
            symbolic::MOVIE,
            "VIDEOS",
            "Videos",
        ),
        // A line.
        QuickFolder::default(),
    ];
    all.push(folder(
        text("Wallpapers", "Duvar kâğıtları"),
        symbolic::WALLPAPER,
        folders::wallpapers(),
    ));
    all.push(folder("Kōon OS", symbolic::SPARK, SYSTEM.into()));
    all
}

/// The folder and those around it.
fn crumbs(folder: &Path) -> Vec<WallpaperCrumb> {
    let mut all: Vec<WallpaperCrumb> = folder
        .ancestors()
        .map(|path| WallpaperCrumb {
            label: path
                .file_name()
                .map_or("/".into(), |name| name.to_string_lossy().as_ref().into()),
            path: path.to_string_lossy().as_ref().into(),
        })
        .collect();
    all.truncate(6);
    all.reverse();
    all
}

/// Sets it with Kōon Wall if it is there, as that also remembers it.
pub async fn apply(path: PathBuf) -> Result<(), String> {
    if launch::find_in_path("koon-wall").is_none() {
        return setup::set_wallpaper(path).await;
    }
    let path = launch::shell_quote(&path.to_string_lossy());
    launch::spawn_shell(&format!("koon-wall --set {path}"), None).map_err(|err| err.to_string())
}

/// The file that was copied, if there is one.
async fn copied_file() -> Option<PathBuf> {
    let paste = tokio::process::Command::new("wl-paste")
        .args(["--no-newline"])
        .kill_on_drop(true)
        .output();
    let paste = tokio::time::timeout(Duration::from_secs(1), paste).await;
    let paste = paste.ok()?.ok()?.stdout;
    let first = String::from_utf8(paste).ok()?;
    let first = first.lines().next()?.trim();
    let path = match first.strip_prefix("file://") {
        Some(rest) => koon_core::services::decode(rest),
        None => first.to_owned(),
    };
    path.starts_with('/').then(|| path.into())
}

pub fn window(dispatch: &Dispatch<Message>) -> Result<WallpaperWindow, PlatformError> {
    let ui = WallpaperWindow::new()?;
    let event = |event| Message::View(super::Event::Wallpapers(event));
    connect!(ui, dispatch, {
        on_leave() => Message::View(super::Event::Close),
        on_go(path) => event(Event::Go(path.as_str().into())),
        on_up() => event(Event::Up),
        on_back() => event(Event::Back),
        on_forward() => event(Event::Forward),
        on_seen(first, last, scale) => event(Event::Seen(first.max(0) as usize, last.max(0) as usize, scale)),
        on_filtered(text) => event(Event::Filter(text.into())),
        on_select(by) => event(Event::Select(by)),
        on_activate() => event(Event::Activate),
        on_use(index) => event(Event::Use(index as usize)),
        on_random() => event(Event::Random),
        on_paste() => event(Event::Paste),
        on_mode() => event(Event::Mode),
        on_system(always) => event(Event::System(always)),
    });
    ui.set_words(WallpaperWords {
        title: text("Pick a wallpaper", "Duvar kâğıdı seç").into(),
        search: text("Search wallpapers", "Duvar kâğıdı ara").into(),
        search_hint: text("Hit “/” to search", "Aramak için “/”").into(),
        address: text("Folder", "Klasör").into(),
        edit: text("Type a folder", "Klasör yaz").into(),
        up: text("Up", "Yukarı").into(),
        system: text(
            "Use Kōon Wall instead (right-click: always)",
            "Yerine Kōon Wall'u kullan (sağ tık: her zaman)",
        )
        .into(),
        random: text("Pick any from this folder", "Bu klasörden rastgele seç").into(),
        dark: text(
            "Dark colours, once a wallpaper is chosen",
            "Seçince koyu renkler",
        )
        .into(),
        light: text(
            "Light colours, once a wallpaper is chosen",
            "Seçince açık renkler",
        )
        .into(),
        close: text("Close", "Kapat").into(),
        empty: text("No pictures here", "Burada resim yok").into(),
    });
    Ok(ui)
}

impl Picker {
    pub fn close(&mut self) {
        // The next time it opens in the same folder.
        *self = Self {
            folder: std::mem::take(&mut self.folder),
            ..Self::default()
        };
    }

    fn filter(&mut self) {
        let fitting = self.entries.iter().enumerate();
        let fitting = fitting.filter(|(_, entry)| fits(&entry.name, &self.filter));
        self.shown = fitting.map(|(i, _)| i).collect();
        self.selected = self.selected.min(self.shown.len().saturating_sub(1));
    }

    fn entry(&self, index: usize) -> Option<&Entry> {
        self.entries.get(*self.shown.get(index)?)
    }

    fn visible(&self) -> impl Iterator<Item = (usize, &Entry)> {
        let (first, last) = self.seen;
        (first..=last).filter_map(|i| Some((i, self.entry(i)?)))
    }

    /// Reads the pictures that can be seen and are not there yet.
    fn load_pictures(&mut self) -> Task<Message> {
        if self.scale <= 0. {
            return Task::none();
        }
        let missing: Vec<PathBuf> = self
            .visible()
            .filter(|(_, e)| !e.folder && !self.pictures.contains_key(&e.path))
            .map(|(_, e)| e.path.clone())
            .collect();
        if self.pictures.len() > KEPT {
            let wanted: Vec<PathBuf> = self.visible().map(|(_, e)| e.path.clone()).collect();
            self.pictures.retain(|path, _| wanted.contains(path));
        }
        if missing.is_empty() {
            self.loading = None;
            return Task::none();
        }
        let side = |length: f32| (length * self.scale).round() as u32;
        let (size, radius) = ((side(PICTURE.0), side(PICTURE.1)), RADIUS * self.scale);
        let pictures = futures::stream::iter(missing)
            .map(move |path| async move {
                let file = path.clone();
                let picture = blocking(move || folders::thumbnail(&file, size, radius)).await;
                (path, picture.flatten())
            })
            // Large ones need much memory while they are read.
            .buffer_unordered(2);
        let (task, job) = Task::job(pictures, |(path, picture)| {
            Message::View(super::Event::Wallpapers(Event::Picture(path, picture)))
        });
        self.loading = Some(job);
        task
    }

    fn show(&mut self) {
        let item = |(index, entry): (usize, &Entry)| {
            let picture = self.pictures.get(&entry.path);
            WallpaperItem {
                index: index as i32,
                name: entry.name.as_str().into(),
                folder: entry.folder,
                broken: picture.is_some_and(Option::is_none),
                picture: picture.cloned().flatten().unwrap_or_default(),
                used: self.current.as_ref() == Some(&entry.path),
            }
        };
        let items: Vec<WallpaperItem> = self.visible().map(item).collect();
        self.items = refreshed(std::mem::take(&mut self.items), items);
    }
}

impl Panel {
    pub fn open_wallpapers(&mut self) -> Task<Message> {
        if self
            .config
            .impulse
            .enabled("wallpaperSelector.useSystemFileDialog")
        {
            let closing = self.close_view();
            return Task::batch([closing, Task::done(Message::Launch("koon-wall"))]);
        }
        let dark = self.look.mode != koon_theme::Mode::Light;
        let picker = &mut self.views.wallpapers;
        picker.dark = dark;
        picker.quick = ModelRc::new(VecModel::from(quick_folders()));
        picker.current = koon_theme::file::ThemeFile::load().wallpaper;
        let mut folder = std::mem::take(&mut picker.folder);
        if folder.as_os_str().is_empty() {
            folder = folders::wallpapers();
            if !folder.is_dir() {
                folder = SYSTEM.into();
            }
        }
        self.go(folder)
    }

    fn go(&mut self, path: PathBuf) -> Task<Message> {
        self.step(path, Step::New)
    }

    fn step(&mut self, path: PathBuf, step: Step) -> Task<Message> {
        let read = blocking(move || {
            // Of a file, the folder it is in.
            let folder = if path.is_file() {
                path.parent().map_or_else(|| "/".into(), Path::to_path_buf)
            } else {
                path
            };
            let entries = read(&folder);
            (folder, entries)
        });
        Task::perform(read, move |read| match read {
            Some((folder, entries)) => Message::View(super::Event::Wallpapers(Event::Loaded(
                folder, step, entries,
            ))),
            None => Message::Finished,
        })
    }

    fn use_wallpaper(&mut self, path: PathBuf) -> Task<Message> {
        let dark = self.views.wallpapers.dark;
        let change = dark != (self.look.mode != koon_theme::Mode::Light);
        let closing = self.close_view();
        let applying = quietly(async move {
            if change {
                koon_core::services::set_dark(dark).await?;
            }
            apply(path).await
        });
        Task::batch([closing, applying])
    }

    pub fn update_wallpapers(&mut self, event: Event) -> Task<Message> {
        let picker = &mut self.views.wallpapers;
        match event {
            Event::Go(path) => {
                if path == picker.folder {
                    return Task::none();
                }
                return self.go(path);
            }
            Event::Up => {
                if let Some(parent) = picker.folder.parent() {
                    let parent = parent.to_owned();
                    return self.go(parent);
                }
            }
            Event::Back => {
                if let Some(folder) = picker.back.last().cloned() {
                    return self.step(folder, Step::Back);
                }
            }
            Event::Forward => {
                if let Some(folder) = picker.forward.last().cloned() {
                    return self.step(folder, Step::Forward);
                }
            }
            Event::Loaded(folder, step, entries) => {
                if !self.views.is_open(super::View::Wallpapers) {
                    return Task::none();
                }
                let picker = &mut self.views.wallpapers;
                let before = std::mem::replace(&mut picker.folder, folder);
                match step {
                    Step::New if before.as_os_str().is_empty() || before == picker.folder => {}
                    Step::New => {
                        picker.back.push(before);
                        picker.forward.clear();
                    }
                    Step::Back => {
                        picker.back.pop();
                        picker.forward.push(before);
                    }
                    Step::Forward => {
                        picker.forward.pop();
                        picker.back.push(before);
                    }
                }
                (picker.entries, picker.error) = match entries {
                    Ok(entries) => (entries, None),
                    Err(err) => {
                        log::warn!("cannot read {}: {err}", picker.folder.display());
                        let cannot = text("This folder cannot be opened", "Bu klasör açılamıyor");
                        (Vec::new(), Some(cannot.to_owned()))
                    }
                };
                picker.filter.clear();
                picker.selected = 0;
                picker.crumbs = ModelRc::new(VecModel::from(crumbs(&picker.folder)));
                picker.filter();
                let loading = picker.load_pictures();
                picker.show();
                return loading;
            }
            Event::Seen(first, last, scale) => {
                picker.seen = (first, last);
                if picker.scale != scale {
                    picker.scale = scale;
                    picker.pictures.clear();
                }
                let loading = picker.load_pictures();
                picker.show();
                return loading;
            }
            Event::Picture(path, picture) => {
                let picture = picture.map(pictures::image);
                picker.pictures.insert(path, picture);
                picker.show();
            }
            Event::Filter(filter) => {
                picker.filter = filter;
                picker.selected = 0;
                picker.filter();
                let loading = picker.load_pictures();
                picker.show();
                return loading;
            }
            Event::Select(by) => {
                let last = picker.shown.len().saturating_sub(1);
                picker.selected = picker.selected.saturating_add_signed(by as isize).min(last);
            }
            Event::Activate => {
                let selected = picker.selected;
                return self.update_wallpapers(Event::Use(selected));
            }
            Event::Use(index) => {
                let Some(entry) = picker.entry(index).cloned() else {
                    return Task::none();
                };
                return if entry.folder {
                    self.go(entry.path)
                } else {
                    self.use_wallpaper(entry.path)
                };
            }
            Event::Random => {
                let others: Vec<PathBuf> = picker
                    .entries
                    .iter()
                    .filter(|e| !e.folder && Some(&e.path) != picker.current.as_ref())
                    .map(|e| e.path.clone())
                    .collect();
                let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH);
                let any = now.map_or(0, |now| now.subsec_micros() as usize);
                if let Some(path) = others.get(any % others.len().max(1)) {
                    return self.use_wallpaper(path.clone());
                }
            }
            Event::Paste => {
                return Task::perform(copied_file(), |path| match path {
                    Some(path) => Message::View(super::Event::Wallpapers(Event::Go(path))),
                    None => Message::Finished,
                });
            }
            Event::Mode => picker.dark = !picker.dark,
            Event::System(always) => {
                let mut tasks = vec![self.close_view(), Task::done(Message::Launch("koon-wall"))];
                if always {
                    let key = "wallpaperSelector.useSystemFileDialog";
                    tasks.push(self.save_option(key, true.into()));
                }
                return Task::batch(tasks);
            }
        }
        Task::none()
    }

    pub fn sync_wallpapers(&self, ui: &WallpaperWindow) {
        apply_look(ui, &self.look);
        let picker = &self.views.wallpapers;
        ui.set_quick(picker.quick.clone());
        ui.set_crumbs(picker.crumbs.clone());
        let folder: SharedString = picker.folder.to_string_lossy().as_ref().into();
        ui.set_folder(folder);
        ui.set_items(picker.items.clone());
        ui.set_count(picker.shown.len() as i32);
        ui.set_selected(picker.selected as i32);
        ui.set_filter(picker.filter.as_str().into());
        ui.set_dark(picker.dark);
        ui.set_error(picker.error.as_deref().unwrap_or_default().into());
        let pictures = || picker.visible().filter(|(_, entry)| !entry.folder);
        let loaded = pictures().filter(|(_, e)| picker.pictures.contains_key(&e.path));
        ui.set_loaded(loaded.count() as f32 / pictures().count().max(1) as f32);
        if pictures().next().is_none() {
            ui.set_loaded(1.);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use koon_m3::testing::Ui;

    struct Selector(Panel);

    impl koon_m3::App for Selector {
        type Message = Message;
        type Window = WallpaperWindow;
        fn update(&mut self, message: Message) -> Task<Message> {
            self.0.update(message)
        }
        fn sync(&self, ui: &WallpaperWindow) {
            self.0.sync_wallpapers(ui);
        }
    }

    fn event(event: Event) -> Message {
        Message::View(crate::views::Event::Wallpapers(event))
    }

    #[test]
    fn a_folder_is_read() {
        let root = std::env::temp_dir().join(format!("koon-walls-{}", std::process::id()));
        let images = root.join("Pack/contents/images");
        std::fs::create_dir_all(&images).unwrap();
        std::fs::create_dir_all(root.join("more")).unwrap();
        for file in ["1920x1080.png", "3840x2160.png"] {
            std::fs::write(images.join(file), "").unwrap();
        }
        for file in ["a.png", "notes.txt", ".hidden.png"] {
            std::fs::write(root.join(file), "").unwrap();
        }
        let entries = read(&root).unwrap();
        let mut names: Vec<&str> = entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names.remove(0), "more");
        names.sort_unstable();
        assert_eq!(names, ["Pack", "a.png"]);
        let pack = entries.iter().find(|e| e.name == "Pack").unwrap();
        assert!(pack.path.ends_with("3840x2160.png") && !pack.folder);
        assert!(read(&root.join("missing")).is_err());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn every_word_has_to_be_in_the_name() {
        assert!(fits("Blue Mountain.png", "mount blue"));
        assert!(!fits("Blue Mountain.png", "red mount"));
        assert!(fits("anything", ""));
    }

    #[test]
    fn the_selector() {
        let mut panel = crate::tests::panel();
        panel.views.open = Some(crate::views::View::Wallpapers);
        panel.views.wallpapers.quick = ModelRc::new(VecModel::from(quick_folders()));
        panel.views.wallpapers.scale = 1.;
        let mut ui = Ui::new(Selector(panel), |_, dispatch| window(&dispatch));
        ui.shot("wallpapers-empty", 1280., 760.);
        let entries: Vec<Entry> = (0..14)
            .map(|i| Entry {
                path: format!("/w/{i}.png").into(),
                name: if i < 2 {
                    format!("Folder {i}")
                } else {
                    format!("Picture {i}.png")
                },
                folder: i < 2,
            })
            .collect();
        ui.send(event(Event::Loaded(
            "/w/walls".into(),
            Step::New,
            Ok(entries),
        )));
        ui.send(event(Event::Seen(0, 15, 1.)));
        for i in 2..12_u8 {
            let bytes = (0..320 * 200_u32).flat_map(|at| {
                let (x, y) = (at % 320, at / 320);
                [(x / 2) as u8, 20 * i, y as u8, 255]
            });
            let picture = pictures::from_rgba(320, 200, bytes.collect()).unwrap();
            let picture = pictures::rounded(&picture, 216, 136, 12.);
            ui.send(event(Event::Picture(
                format!("/w/{i}.png").into(),
                Some(picture),
            )));
        }
        ui.send(event(Event::Select(6)));
        ui.shot("wallpapers", 1280., 760.);
        assert!(ui.shows("Picture 9.png") && ui.shows("walls"));
        ui.send(event(Event::Filter("picture 1".into())));
        assert_eq!(ui.app.0.views.wallpapers.shown.len(), 4);
        ui.send(event(Event::Loaded(
            "/".into(),
            Step::New,
            Err("no".into()),
        )));
        assert_eq!(ui.app.0.views.wallpapers.back, [PathBuf::from("/w/walls")]);
    }
}
