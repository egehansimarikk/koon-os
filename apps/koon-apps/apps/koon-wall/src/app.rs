//! The window: the pictures, and what the chosen one does to the colours.

use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;

use futures::StreamExt;
use koon_ipc::WallHandle;
use koon_m3::appearance::{Shared, theme_updates};
use koon_m3::{Dispatch, Kind, Task, sync_model};
use koon_theme::{Palette, Seed, ThemeFile};
use slint::{ComponentHandle, Image, ModelRc, Rgb8Pixel, SharedPixelBuffer, VecModel};

use crate::config::{self, Applied};
use crate::gallery::{self, Wallpaper};
use crate::setter::{self, Backend};
use crate::{Look, Picture, Wall, WallWindow, bind_shared, sync_shared};

#[derive(Debug, Clone)]
pub enum Message {
    /// `theme.toml` changed: by this window, `koon-wall --set` or by hand.
    Theme(ThemeFile),
    NextAppearance,
    Saved,
    IpcReady(WallHandle),
    Scanned(Vec<Wallpaper>),
    Thumb(PathBuf, Result<SharedPixelBuffer<Rgb8Pixel>, String>),
    Select(usize),
    Previewed(PathBuf, Result<Option<Seed>, String>),
    Apply,
    Applied(Result<Applied, String>),
    Import,
    Imported(Result<Option<PathBuf>, String>),
    Rescan,
    Reset,
    ResetDone(Result<ThemeFile, String>),
    DismissNotice,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Busy {
    Applying,
    Resetting,
}

/// What the chosen picture would do to the colours.
struct Preview {
    path: PathBuf,
    colors: Result<(Palette, Option<Seed>), String>,
}

pub struct App {
    shared: Shared,
    theme: ThemeFile,
    ipc: WallHandle,
    backend: Option<Backend>,
    wallpapers: Vec<Wallpaper>,
    scanning: bool,
    thumbs: HashMap<PathBuf, Image>,
    selected: Option<usize>,
    /// Select this wallpaper once the next scan lands (after an import).
    pending_select: Option<PathBuf>,
    preview: Option<Preview>,
    busy: Option<Busy>,
    notice: Option<(Kind, String)>,
    pictures: Rc<VecModel<Picture>>,
}

fn scan() -> Task<Message> {
    Task::perform(
        async {
            tokio::task::spawn_blocking(|| gallery::scan(&gallery::default_dirs())).await.unwrap_or_default()
        },
        Message::Scanned,
    )
}

fn load_thumbs(paths: Vec<PathBuf>) -> Task<Message> {
    let cache = gallery::thumb_cache();
    let thumbs = futures::stream::iter(paths).then(move |path| {
        let cache = cache.clone();
        async move {
            let picture = path.clone();
            let result = tokio::task::spawn_blocking(move || gallery::thumbnail(&cache, &picture))
                .await
                .unwrap_or_else(|e| Err(e.to_string()));
            (path, result)
        }
    });
    Task::run(thumbs, |(path, result)| Message::Thumb(path, result))
}

/// Where the colours of a theme come from.
fn source(seed: Option<Seed>, without: &str) -> String {
    seed.map_or_else(|| without.to_owned(), |seed| format!("Made from {seed}"))
}

impl App {
    pub fn new(shared: Shared, theme: ThemeFile) -> (Self, Task<Message>) {
        let announced = config::shared_palette(&theme);
        let app = Self {
            shared,
            theme,
            ipc: WallHandle::disabled(),
            backend: Backend::detect(),
            wallpapers: Vec::new(),
            scanning: true,
            thumbs: HashMap::new(),
            selected: None,
            pending_select: None,
            preview: None,
            busy: None,
            notice: None,
            pictures: Rc::default(),
        };
        let boot = Task::batch([
            scan(),
            Task::perform(WallHandle::serve(announced), Message::IpcReady),
            Task::run(theme_updates(), Message::Theme),
        ]);
        (app, boot)
    }

    /// Uses `theme` and tells other programs.
    fn adopt(&mut self, theme: ThemeFile) -> Task<Message> {
        self.shared.palette = theme.palette();
        self.theme = theme;
        let (ipc, palette) = (self.ipc.clone(), config::shared_palette(&self.theme));
        Task::perform(async move { ipc.publish_palette(palette).await }, |()| Message::Saved)
    }

    fn chosen(&self) -> Option<&Wallpaper> {
        self.wallpapers.get(self.selected?)
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            // Also what this window saved itself, which it has adopted already.
            Message::Theme(theme) => {
                if theme != self.theme {
                    return self.adopt(theme);
                }
            }
            Message::NextAppearance => {
                self.shared.mode = self.shared.mode.next();
                return Task::perform(self.shared.mode.save(), |_| Message::Saved);
            }
            Message::Saved => {}
            Message::IpcReady(handle) => self.ipc = handle,
            Message::Scanned(wallpapers) => {
                self.scanning = false;
                let selected = self
                    .pending_select
                    .take()
                    .or_else(|| self.chosen().map(|w| w.path.clone()))
                    .or_else(|| self.theme.wallpaper.clone());
                self.wallpapers = wallpapers;
                self.selected = selected.and_then(|p| self.wallpapers.iter().position(|w| w.path == p));
                let paths = self.wallpapers.iter().map(|w| &w.path);
                let missing = paths.filter(|p| !self.thumbs.contains_key(*p)).cloned().collect();
                let select = self.selected.map_or_else(Task::none, |i| self.update(Message::Select(i)));
                return Task::batch([load_thumbs(missing), select]);
            }
            Message::Thumb(path, Ok(pixels)) => {
                self.thumbs.insert(path, Image::from_rgb8(pixels));
            }
            Message::Thumb(_, Err(err)) => tracing::warn!("thumbnail: {err}"),
            Message::Select(i) => {
                let Some(wallpaper) = self.wallpapers.get(i) else { return Task::none() };
                self.selected = Some(i);
                let path = wallpaper.path.clone();
                if self.preview.as_ref().is_some_and(|p| p.path == path) {
                    return Task::none();
                }
                self.preview = None;
                return Task::perform(config::seed_of(path.clone()), move |r| Message::Previewed(path, r));
            }
            Message::Previewed(path, result) => {
                if self.chosen().is_some_and(|w| w.path == path) {
                    let palette = |seed| ThemeFile { seed, ..self.theme.clone() }.palette();
                    self.preview = Some(Preview { path, colors: result.map(|seed| (palette(seed), seed)) });
                }
            }
            Message::Apply => {
                let Some(path) = self.chosen().map(|w| w.path.clone()) else { return Task::none() };
                if self.busy.is_some() {
                    return Task::none();
                }
                self.busy = Some(Busy::Applying);
                let (backend, theme) = (self.backend, self.theme.clone());
                return Task::perform(
                    async move { config::apply_wallpaper(&path, backend, theme).await },
                    Message::Applied,
                );
            }
            Message::Applied(result) => {
                self.busy = None;
                match result {
                    Ok(applied) => {
                        self.notice = Some(match applied.warning {
                            Some(w) => (Kind::Warn, w),
                            None => (Kind::Ok, "Wallpaper and colours applied".into()),
                        });
                        return self.adopt(applied.theme);
                    }
                    Err(err) => self.notice = Some((Kind::Err, err)),
                }
            }
            Message::Import => {
                return Task::perform(
                    async {
                        let picked = rfd::AsyncFileDialog::new()
                            .set_title("Import wallpaper")
                            .add_filter("Images", &gallery::EXTENSIONS)
                            .pick_file()
                            .await;
                        match picked {
                            Some(file) => gallery::import(file.path().to_path_buf()).await.map(Some),
                            None => Ok(None),
                        }
                    },
                    Message::Imported,
                );
            }
            Message::Imported(Ok(Some(path))) => {
                self.notice = Some((Kind::Ok, format!("Imported {}", path.display())));
                self.pending_select = Some(path);
                self.scanning = true;
                return scan();
            }
            Message::Imported(Ok(None)) => {}
            Message::Imported(Err(err)) => {
                self.notice = Some((Kind::Err, format!("Import failed: {err}")));
            }
            Message::Rescan => {
                self.scanning = true;
                return scan();
            }
            Message::Reset => {
                self.busy = Some(Busy::Resetting);
                let theme = config::without_seed(&self.theme);
                return Task::perform(
                    async move { config::save(&theme).await.map(|()| theme) },
                    Message::ResetDone,
                );
            }
            Message::ResetDone(result) => {
                self.busy = None;
                match result {
                    Ok(theme) => {
                        self.notice = Some((Kind::Ok, "The colours are warm charcoal again".into()));
                        return self.adopt(theme);
                    }
                    Err(err) => self.notice = Some((Kind::Err, format!("Reset failed: {err}"))),
                }
            }
            Message::DismissNotice => self.notice = None,
        }
        Task::none()
    }

    fn rows(&self) -> Vec<Picture> {
        let row = |w: &Wallpaper| Picture {
            name: w.name.as_str().into(),
            thumb: self.thumbs.get(&w.path).cloned().unwrap_or_default(),
            current: self.theme.wallpaper.as_ref() == Some(&w.path),
        };
        self.wallpapers.iter().map(row).collect()
    }
}

/// Makes the window and connects it to `dispatch`.
pub fn window(app: &App, dispatch: Dispatch<Message>) -> Result<WallWindow, slint::PlatformError> {
    let ui = WallWindow::new()?;
    let send = |message: Message| {
        let dispatch = dispatch.clone();
        move || dispatch.send(message.clone())
    };
    bind_shared(&ui, &app.shared, |_| {}, send(Message::NextAppearance));
    let wall = ui.global::<Wall>();
    wall.set_pictures(ModelRc::from(app.pictures.clone()));
    wall.set_tool(app.backend.map_or("", Backend::name).into());
    wall.set_tool_missing(setter::MISSING.into());
    let (system, user) = (gallery::SYSTEM_DIR, gallery::user_dir());
    wall.set_empty_text(format!("No wallpapers in {system} or {}. Import… adds one.", user.display()).into());
    wall.on_apply(send(Message::Apply));
    wall.on_import(send(Message::Import));
    wall.on_rescan(send(Message::Rescan));
    wall.on_reset(send(Message::Reset));
    wall.on_dismiss(send(Message::DismissNotice));
    wall.on_select(move |index| {
        if let Ok(index) = usize::try_from(index) {
            dispatch.send(Message::Select(index));
        }
    });
    Ok(ui)
}

impl koon_m3::App for App {
    type Message = Message;
    type Window = WallWindow;

    fn update(&mut self, message: Message) -> Task<Message> {
        Self::update(self, message)
    }

    fn sync(&self, ui: &WallWindow) {
        sync_shared(ui, &self.shared);
        sync_model(&self.pictures, self.rows());
        let wall = ui.global::<Wall>();
        wall.set_selected(self.selected.and_then(|i| i32::try_from(i).ok()).unwrap_or(-1));
        wall.set_scanning(self.scanning);
        let (kind, notice) = self.notice.clone().unwrap_or_default();
        wall.set_notice(notice.into());
        wall.set_notice_kind(kind.into());

        let mut note = String::new();
        let mut has_preview = false;
        match self.preview.as_ref().map(|p| &p.colors) {
            Some(Ok((colors, seed))) => {
                has_preview = true;
                wall.set_preview(Look {
                    dark: colors.dark.into(),
                    light: colors.light.into(),
                    source: source(*seed, "This picture has no colour of its own: warm charcoal").into(),
                });
            }
            Some(Err(err)) => note.clone_from(err),
            None if self.selected.is_some() => note = "Looking at the colours…".into(),
            None => {}
        }
        wall.set_has_preview(has_preview);
        wall.set_preview_note(note.into());
        wall.set_applying(self.busy == Some(Busy::Applying));

        wall.set_current_source(
            source(self.theme.seed, "Warm charcoal, without a wallpaper's colour").into(),
        );
        wall.set_can_reset(self.theme.seed.is_some());
        wall.set_resetting(self.busy == Some(Busy::Resetting));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use koon_i18n::Lang;
    use koon_m3::testing::Ui;

    fn wallpaper(name: &str) -> Wallpaper {
        Wallpaper { path: format!("/w/{name}.png").into(), name: name.into() }
    }

    fn ui() -> Ui<App> {
        let theme = ThemeFile { wallpaper: Some("/w/Dunes.png".into()), ..ThemeFile::default() };
        let mut app = App::new(Shared::plain(Lang::En), theme).0;
        app.backend = Some(Backend::Swaybg);
        let mut ui = Ui::new(app, window);
        ui.send(Message::Scanned(vec![wallpaper("Aurora"), wallpaper("Dunes")]));
        ui
    }

    fn seed(rgb: u32) -> Option<Seed> {
        Some(Seed::new(rgb))
    }

    #[test]
    fn the_current_wallpaper_is_chosen_first() {
        let ui = ui();
        let wall = ui.window.global::<Wall>();
        assert_eq!(wall.get_selected(), 1);
        assert!(!wall.get_scanning());
        ui.assert_shows("Current");
        ui.assert_shows("Looking at the colours…");
    }

    #[test]
    fn a_picture_shows_its_colours_before_it_is_applied() {
        let mut ui = ui();
        ui.click("Aurora");
        assert_eq!(ui.app.selected, Some(0));
        // The answer for the picture chosen before comes too late.
        ui.send(Message::Previewed("/w/Dunes.png".into(), Ok(seed(0xf9_7316))));
        assert!(!ui.window.global::<Wall>().get_has_preview());
        ui.send(Message::Previewed("/w/Aurora.png".into(), Ok(seed(0x22_aa55))));
        ui.assert_shows("Made from #22aa55");
        let look = ui.window.global::<Wall>().get_preview();
        let green = ThemeFile { seed: seed(0x22_aa55), ..ThemeFile::default() }.palette();
        assert_eq!(look.dark, green.dark.into());
        assert_eq!(ui.app.shared.palette, Palette::default(), "nothing is applied yet");

        ui.send(Message::Previewed("/w/Aurora.png".into(), Ok(None)));
        ui.assert_shows("This picture has no colour of its own: warm charcoal");
        ui.send(Message::Previewed("/w/Aurora.png".into(), Err("Aurora.png: broken".into())));
        ui.assert_shows("Aurora.png: broken");
    }

    #[test]
    fn applying_changes_the_colours_of_this_window_too() {
        let mut ui = ui();
        ui.click("Aurora");
        ui.click("Apply wallpaper");
        assert_eq!(ui.app.busy, Some(Busy::Applying));
        assert!(ui.press("Reset colours").is_empty(), "one thing at a time");
        let theme = ThemeFile {
            seed: seed(0x22_aa55),
            wallpaper: Some("/w/Aurora.png".into()),
            ..Default::default()
        };
        ui.send(Message::Applied(Ok(Applied { theme: theme.clone(), warning: None })));
        ui.assert_shows("Wallpaper and colours applied");
        assert_eq!(ui.app.shared.palette, theme.palette());
        assert!(ui.app.rows()[0].current && !ui.app.rows()[1].current);

        ui.click("Reset colours");
        ui.send(Message::ResetDone(Ok(config::without_seed(&theme))));
        assert_eq!(ui.app.shared.palette, Palette::default());
        assert!(!ui.can_click("Reset colours"), "there is nothing left to reset");
        assert!(ui.app.rows()[0].current, "the picture stays");
    }

    #[test]
    fn a_change_from_outside_is_followed() {
        let mut ui = ui();
        let theme = ThemeFile { seed: seed(0xf9_7316), ..ui.app.theme.clone() };
        ui.send(Message::Theme(theme.clone()));
        assert_eq!(ui.app.shared.palette, theme.palette());
        assert_eq!(ui.app.theme, theme);
    }

    #[test]
    fn an_import_is_chosen_after_the_next_scan() {
        let mut ui = ui();
        ui.send(Message::Imported(Ok(Some("/w/New.png".into()))));
        assert!(ui.app.scanning);
        ui.send(Message::Scanned(vec![wallpaper("Aurora"), wallpaper("Dunes"), wallpaper("New")]));
        assert_eq!(ui.app.selected, Some(2));
        ui.send(Message::Imported(Err("not an image".into())));
        ui.assert_shows("Import failed: not an image");
        ui.click("Close");
        assert!(ui.app.notice.is_none());
    }
}
