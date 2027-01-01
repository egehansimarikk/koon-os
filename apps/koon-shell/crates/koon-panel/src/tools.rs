//! What a key does without opening anything of the panel: `koon-panel --ctl`.

use std::path::{Path, PathBuf};
use std::time::Duration;

use koon_core::boards;
use koon_core::dbus::notify_center;
use koon_core::launch;
use koon_core::locale::text;
use koon_core::services;
use koon_m3::Task;

use crate::views::{blocking, quietly};
use crate::{Message, Panel};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    Bar,
    RandomWallpaper,
    WebWallpaper,
    DarkMode,
    PanelFamily,
    Screenshot,
    Text,
    Translate,
    Color,
    Search,
    Record,
    RecordScreen,
    RecordSound,
    TaskManager,
    VolumeMixer,
}

impl Tool {
    pub const ALL: [(&'static str, Tool); 15] = [
        ("bar", Tool::Bar),
        ("wallpaper-random", Tool::RandomWallpaper),
        ("wallpaper-web", Tool::WebWallpaper),
        ("dark-mode", Tool::DarkMode),
        ("panel-family", Tool::PanelFamily),
        ("region-screenshot", Tool::Screenshot),
        ("region-text", Tool::Text),
        ("region-translate", Tool::Translate),
        ("pick-color", Tool::Color),
        ("region-search", Tool::Search),
        ("region-record", Tool::Record),
        ("screen-record", Tool::RecordScreen),
        ("screen-record-sound", Tool::RecordSound),
        ("task-manager", Tool::TaskManager),
        ("volume-mixer", Tool::VolumeMixer),
    ];
}

/// What was open has left the screen by then.
pub const CLEARED: Duration = Duration::from_millis(240);

/// Puts what is read from the screen on the clipboard.
async fn read_screen() -> Result<(), String> {
    tokio::time::sleep(CLEARED).await;
    let Some(found) = services::screen_text().await? else {
        return Ok(());
    };
    if found.is_empty() {
        let nothing = text("No text found", "Yazı bulunamadı");
        notify_center::alert("edit-find-symbolic", nothing, "").await;
        return Ok(());
    }
    let copied = found.clone();
    blocking(move || launch::copy_to_clipboard(&copied))
        .await
        .ok_or("panicked")?
        .map_err(|err| err.to_string())?;
    let title = text("Copied to the clipboard", "Panoya kopyalandı");
    notify_center::alert("edit-copy-symbolic", title, &found).await;
    Ok(())
}

async fn pick_color() -> Result<(), String> {
    tokio::time::sleep(CLEARED).await;
    if let Some(color) = services::pick_color().await? {
        let title = text("Copied to the clipboard", "Panoya kopyalandı");
        notify_center::alert("edit-copy-symbolic", title, &color).await;
    }
    Ok(())
}

/// Starts or ends a recording.
pub fn record(what: &'static str) -> Task<Message> {
    quietly(async move {
        tokio::time::sleep(CLEARED).await;
        let command = format!("koon-capture --record {what}");
        launch::spawn_shell(&command, None).map_err(|err| err.to_string())
    })
}

/// The folders with wallpapers: the user's, then the system's.
pub fn wallpaper_folders() -> Vec<PathBuf> {
    vec![
        koon_core::folders::wallpapers(),
        "/usr/share/wallpapers".into(),
    ]
}

pub fn is_picture(path: &Path) -> bool {
    let kind = path.extension().and_then(|e| e.to_str());
    kind.is_some_and(|kind| {
        ["png", "jpg", "jpeg", "webp"]
            .iter()
            .any(|k| kind.eq_ignore_ascii_case(k))
    })
}

/// Any of them but the one there is; the user's own if there are some.
fn random_wallpaper(current: Option<&Path>) -> Option<PathBuf> {
    fn collect(folder: &Path, depth: u8, found: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            let path = entry.path();
            match entry.file_type() {
                Ok(kind) if kind.is_dir() && depth > 0 => collect(&path, depth - 1, found),
                Ok(kind) if kind.is_file() && is_picture(&path) => found.push(path),
                _ => {}
            }
        }
    }
    wallpaper_folders().iter().find_map(|folder| {
        let mut found = Vec::new();
        collect(folder, 4, &mut found);
        found.retain(|path| Some(path.as_path()) != current);
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
        let pick = now.map_or(0, |now| now.subsec_nanos() as usize / 1000);
        let count = found.len();
        (count > 0).then(|| found.swap_remove(pick % count))
    })
}

/// Downloads any picture for a wide screen.
fn web_wallpaper(o: &koon_core::impulse::Options) -> Result<PathBuf, String> {
    let board = boards::board("konachan").ok_or("the board is not known")?;
    let posts = boards::search(o, board, &["order:random".to_owned()], 1)?;
    let wide = posts.iter().find(|post| post.width > post.height);
    boards::download(o, wide.ok_or("no picture found")?)
}

impl Panel {
    pub fn use_tool(&mut self, tool: Tool) -> Task<Message> {
        let options = &self.config.impulse;
        match tool {
            Tool::Bar => self.hidden = !self.hidden,
            Tool::RandomWallpaper => {
                return quietly(async {
                    let current = koon_theme::file::ThemeFile::load().wallpaper;
                    let path = blocking(move || random_wallpaper(current.as_deref()))
                        .await
                        .flatten();
                    let path = path.ok_or("no other wallpaper found")?;
                    crate::views::wallpapers::apply(path).await
                });
            }
            Tool::WebWallpaper => {
                let options = options.clone();
                return quietly(async {
                    let path = blocking(move || web_wallpaper(&options)).await;
                    let path = path.ok_or("panicked")?;
                    if let Err(err) = &path {
                        let failed = text(
                            "No wallpaper from the web",
                            "Web'den duvar kağıdı alınamadı",
                        );
                        notify_center::alert("dialog-warning-symbolic", failed, err).await;
                    }
                    crate::views::wallpapers::apply(path?).await
                });
            }
            Tool::DarkMode => return quietly(services::toggle("darkMode", options.clone())),
            Tool::PanelFamily => {
                let family = if options.waffle() { "ii" } else { "waffle" };
                let change = self.save_option("panelFamily", family.into());
                return Task::batch([self.close_view(), self.close_popovers(), change]);
            }
            Tool::Screenshot => {
                return quietly(async {
                    tokio::time::sleep(CLEARED).await;
                    launch::spawn_shell("koon-capture --region", None).map_err(|e| e.to_string())
                });
            }
            Tool::Text => return quietly(read_screen()),
            Tool::Translate => {
                let read = async {
                    tokio::time::sleep(CLEARED).await;
                    services::screen_text().await
                };
                return Task::perform(read, |read| match read {
                    Ok(None) => Message::Finished,
                    Ok(Some(read)) => Message::View(crate::views::Event::SidebarLeft(
                        crate::views::sidebar_left::Event::Take(read),
                    )),
                    Err(err) => {
                        log::warn!("{err}");
                        Message::Finished
                    }
                });
            }
            Tool::Color => return quietly(pick_color()),
            Tool::Search => {
                let options = options.clone();
                return quietly(async move {
                    tokio::time::sleep(CLEARED).await;
                    services::search_picture(&options).await
                });
            }
            Tool::Record => return record("region"),
            Tool::RecordScreen => return record("screen"),
            Tool::RecordSound => return record("screen --sound"),
            Tool::TaskManager => self.start(options.text("apps.taskManager")),
            Tool::VolumeMixer => self.start(options.text("apps.volumeMixer")),
        }
        Task::none()
    }
}
