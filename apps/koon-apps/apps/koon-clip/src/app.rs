//! The Super+V popup: searchable clipboard history plus a Quick Notes pad.
//!
//! The popup always owns `org.koon.Clip.Popup` (so the daemon can close or
//! focus it). Without a daemon it also takes `org.koon.Clip` and records the
//! clipboard itself while open.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant, SystemTime};

use futures::StreamExt;
use koon_ipc::{CLIP_BUS_NAME, CLIP_POPUP_BUS_NAME, ClipHandle, ClipRequest, ServiceEvent};
use koon_m3::appearance::{Shared, theme_updates};
use koon_m3::koon_theme::ThemeFile;
use koon_m3::task::WindowCommand;
use koon_m3::{Dispatch, Kind, Task, sync_model};
use slint::{ComponentHandle, Image, Rgba8Pixel, SharedPixelBuffer, SharedString, VecModel};

use crate::recorder::{self, RecordEvent};
use crate::store::{Content, Entry, Filter, History, Settings, Store, now_unix};
use crate::{Clip, ClipEntry, ClipWindow, Tab, bind_shared, sync_shared, watcher};

const POLL_INTERVAL: Duration = Duration::from_secs(1);
const NOTES_DEBOUNCE: Duration = Duration::from_millis(750);
const PREVIEW_CHARS: usize = 140;
/// Twice the size of the list's previews, for screens with a scale of 2.
const PREVIEW_SIZE: (u32, u32) = (200, 112);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    History,
    Notes,
}

impl Page {
    const ALL: [Page; 2] = [Self::History, Self::Notes];
}

#[derive(Debug, Clone)]
pub enum Message {
    Theme(ThemeFile),
    Page(usize),
    Query(String),
    Filter(usize),
    Move(i32),
    Activate,
    Copy(u64),
    Copied(u64, Result<(), String>),
    Pin(u64, bool),
    Delete(u64),
    Clear,
    CloseAfterCopy(bool),
    Poll,
    /// The preview of the picture in this file.
    Preview(String, Result<SharedPixelBuffer<Rgba8Pixel>, String>),
    Notes(String),
    FlushNotes,
    /// Requests to the popup's own name (`org.koon.Clip.Popup`).
    Popup(ServiceEvent<ClipHandle, ClipRequest>),
    /// `org.koon.Clip`, owned only when no daemon is running.
    Primary(ServiceEvent<ClipHandle, ClipRequest>),
    Record(RecordEvent),
    /// Other programs know about the change.
    Published,
    DismissNotice,
    Close,
}

pub struct App {
    shared: Shared,
    store: Store,
    history: History,
    modified: Option<SystemTime>,
    page: Page,
    query: String,
    filter: Filter,
    selected: usize,
    settings: Settings,
    notes: String,
    notes_dirty: Option<Instant>,
    wl_clipboard: bool,
    /// We own `org.koon.Clip` (no daemon), so we record while open.
    primary: Option<ClipHandle>,
    _popup: Option<ClipHandle>,
    notice: Option<(Kind, String)>,
    /// Pictures of the history by file name.
    previews: HashMap<String, Image>,
    /// Pictures that were asked for, whether they could be read or not.
    requested: HashSet<String>,
    entries: Rc<VecModel<ClipEntry>>,
}

/// The small version of a copied picture (blocking).
fn preview(path: &std::path::Path) -> Result<SharedPixelBuffer<Rgba8Pixel>, String> {
    let small = image::ImageReader::open(path)
        .map_err(|e| e.to_string())?
        .with_guessed_format()
        .map_err(|e| e.to_string())?
        .decode()
        .map_err(|e| e.to_string())?
        .thumbnail(PREVIEW_SIZE.0, PREVIEW_SIZE.1)
        .into_rgba8();
    Ok(SharedPixelBuffer::clone_from_slice(&small, small.width(), small.height()))
}

/// Reads the pictures one after the other, away from the window's thread.
fn load_previews(files: Vec<(String, PathBuf)>) -> Task<Message> {
    if files.is_empty() {
        return Task::none();
    }
    let previews = futures::stream::iter(files).then(|(file, path)| async move {
        let result = tokio::task::spawn_blocking(move || preview(&path)).await;
        (file, result.unwrap_or_else(|e| Err(e.to_string())))
    });
    Task::run(previews, |(file, result)| Message::Preview(file, result))
}

impl App {
    pub fn new(shared: Shared, store: Store, wl_clipboard: bool) -> (Self, Task<Message>) {
        let mut app = Self {
            shared,
            history: store.load(),
            modified: store.modified(),
            page: Page::History,
            query: String::new(),
            filter: Filter::All,
            selected: 0,
            settings: store.load_settings(),
            notes: store.load_notes(),
            notes_dirty: None,
            wl_clipboard,
            primary: None,
            _popup: None,
            notice: None,
            previews: HashMap::new(),
            requested: HashSet::new(),
            entries: Rc::default(),
            store,
        };
        let entries = app.history.len() as u32;
        let boot = Task::batch([
            app.missing_previews(),
            Task::every(POLL_INTERVAL, Message::Poll),
            Task::run(theme_updates(), Message::Theme),
            Task::run(ClipHandle::serve_stream(CLIP_POPUP_BUS_NAME, entries), Message::Popup),
            Task::run(ClipHandle::serve_stream(CLIP_BUS_NAME, entries), Message::Primary),
        ]);
        (app, boot)
    }

    fn visible(&self) -> Vec<&Entry> {
        self.history.search(&self.query, self.filter)
    }

    /// Loads the pictures that came into the history since the last call.
    fn missing_previews(&mut self) -> Task<Message> {
        let files = self.history.entries.iter().filter_map(|e| match &e.content {
            Content::Image { file, .. } if !self.requested.contains(file) => Some(file.clone()),
            _ => None,
        });
        let files: Vec<_> = files.map(|file| (file.clone(), self.store.image_path(&file))).collect();
        self.requested.extend(files.iter().map(|(file, _)| file.clone()));
        load_previews(files)
    }

    fn reload(&mut self) {
        self.history = self.store.load();
        self.modified = self.store.modified();
        self.selected = self.selected.min(self.visible().len().saturating_sub(1));
        let kept: HashSet<&str> = self
            .history
            .entries
            .iter()
            .filter_map(|e| match &e.content {
                Content::Image { file, .. } => Some(file.as_str()),
                Content::Text { .. } => None,
            })
            .collect();
        self.previews.retain(|file, _| kept.contains(file.as_str()));
        self.requested.retain(|file| kept.contains(file.as_str()));
    }

    fn save_notes(&mut self) {
        if self.notes_dirty.take().is_some()
            && let Err(err) = self.store.save_notes(&self.notes)
        {
            self.notice = Some((Kind::Err, format!("Saving notes failed: {err}")));
        }
    }

    fn store_result(&mut self, result: std::io::Result<impl Sized>) {
        if let Err(err) = result {
            self.notice = Some((Kind::Err, format!("Updating history failed: {err}")));
        }
        self.reload();
    }

    fn close(&mut self) -> Task<Message> {
        self.save_notes();
        Task::exit()
    }

    fn handle_request(&mut self, request: ClipRequest) -> Task<Message> {
        match request {
            ClipRequest::Toggle | ClipRequest::Hide => self.close(),
            ClipRequest::Show => Task::window(WindowCommand::Attention),
        }
    }

    fn handle(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Theme(theme) => self.shared.palette = theme.palette(),
            Message::Page(index) => {
                if let Some(page) = Page::ALL.get(index) {
                    self.page = *page;
                }
            }
            Message::Query(query) => {
                self.query = query;
                self.selected = 0;
            }
            Message::Filter(index) => {
                if let Some(filter) = Filter::ALL.get(index) {
                    self.filter = *filter;
                    self.selected = 0;
                }
            }
            Message::Move(delta) => {
                let len = self.visible().len();
                if self.page == Page::History && len > 0 {
                    self.selected =
                        (self.selected as i64 + i64::from(delta)).clamp(0, len as i64 - 1) as usize;
                }
            }
            Message::Activate => {
                if self.page == Page::History
                    && let Some(id) = self.visible().get(self.selected).map(|e| e.id)
                {
                    return self.handle(Message::Copy(id));
                }
            }
            Message::Copy(id) => {
                let Some(entry) = self.history.get(id) else { return Task::none() };
                if !self.wl_clipboard {
                    self.notice = Some((Kind::Err, "wl-copy is not installed".into()));
                    return Task::none();
                }
                let (store, content) = (self.store.clone(), entry.content.clone());
                return Task::perform(async move { watcher::copy(&store, &content).await }, move |r| {
                    Message::Copied(id, r)
                });
            }
            Message::Copied(id, result) => match result {
                Ok(()) => {
                    let touched = self.store.touch(id, now_unix());
                    self.store_result(touched);
                    if self.settings.close_after_copy {
                        return self.close();
                    }
                    self.selected = 0;
                    self.notice = Some((Kind::Ok, "Copied to clipboard".into()));
                }
                Err(err) => self.notice = Some((Kind::Err, format!("Copy failed: {err}"))),
            },
            Message::Pin(id, pinned) => {
                let result = self.store.set_pinned(id, pinned);
                self.store_result(result);
            }
            Message::Delete(id) => {
                let result = self.store.remove(id);
                self.store_result(result);
            }
            Message::Clear => {
                let result = self.store.clear(true);
                self.store_result(result);
            }
            Message::CloseAfterCopy(on) => {
                self.settings.close_after_copy = on;
                if let Err(err) = self.store.save_settings(self.settings) {
                    self.notice = Some((Kind::Err, format!("Saving settings failed: {err}")));
                }
            }
            Message::Poll => {
                if self.store.modified() != self.modified {
                    self.reload();
                }
            }
            Message::Preview(file, Ok(pixels)) => {
                self.previews.insert(file, Image::from_rgba8(pixels));
            }
            Message::Preview(file, Err(err)) => tracing::warn!("preview of {file}: {err}"),
            Message::Notes(text) => {
                self.notes = text;
                self.notes_dirty = Some(Instant::now());
                return Task::after(NOTES_DEBOUNCE, Message::FlushNotes);
            }
            Message::FlushNotes => {
                // Typing goes on: the timer of the last change saves them.
                if self.notes_dirty.is_some_and(|t| t.elapsed() >= NOTES_DEBOUNCE) {
                    self.save_notes();
                }
            }
            Message::Popup(ServiceEvent::Ready(handle)) => self._popup = Some(handle),
            Message::Popup(ServiceEvent::Request(request)) => return self.handle_request(request),
            Message::Primary(ServiceEvent::Ready(handle)) => {
                if handle.is_active() && self.wl_clipboard {
                    // No daemon: record while the popup is open.
                    self.primary = Some(handle);
                    return Task::run(recorder::record(self.store.clone()), Message::Record);
                }
            }
            Message::Primary(ServiceEvent::Request(request)) => return self.handle_request(request),
            Message::Record(event) => match event {
                RecordEvent::Recorded { entries } => {
                    self.reload();
                    if let Some(handle) = self.primary.clone() {
                        return Task::perform(
                            async move { handle.publish_changed(entries as u32).await },
                            |_| Message::Published,
                        );
                    }
                }
                RecordEvent::Polling(_) => {}
                RecordEvent::Error(err) => self.notice = Some((Kind::Warn, format!("Clipboard: {err}"))),
            },
            Message::Published => {}
            Message::DismissNotice => self.notice = None,
            Message::Close => return self.close(),
        }
        Task::none()
    }

    fn sync_history(&self, clip: &Clip<'_>) {
        let visible = self.visible();
        let (title, text) = if !visible.is_empty() {
            ("", "")
        } else if self.history.len() == 0 {
            ("Nothing copied yet", "Copy some text or an image and it shows up here.")
        } else {
            ("No matches", "Try another word or filter.")
        };
        clip.set_empty_title(title.into());
        clip.set_empty_text(text.into());
        let entry = |e: &Entry| ClipEntry {
            id: e.id.to_string().into(),
            text: e.preview(PREVIEW_CHARS).into(),
            preview: match &e.content {
                Content::Image { file, .. } => self.previews.get(file).cloned().unwrap_or_default(),
                Content::Text { .. } => Image::default(),
            },
            is_picture: e.is_image(),
            pinned: e.pinned,
        };
        sync_model(&self.entries, visible.into_iter().map(entry).collect());
        clip.set_selected(i32::try_from(self.selected).unwrap_or(-1));
        clip.set_can_clear(self.history.len() > 0);
    }
}

/// Makes the window and connects it to `dispatch`.
pub fn window(app: &App, dispatch: Dispatch<Message>) -> Result<ClipWindow, slint::PlatformError> {
    let ui = ClipWindow::new()?;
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
    let entry = |message: fn(u64) -> Message| {
        let dispatch = dispatch.clone();
        move |id: SharedString| {
            if let Ok(id) = id.parse() {
                dispatch.send(message(id));
            }
        }
    };
    let text = |message: fn(String) -> Message| {
        let dispatch = dispatch.clone();
        move |text: SharedString| dispatch.send(message(text.into()))
    };
    // Nothing to choose here: the popup follows the other windows.
    bind_shared(&ui, &app.shared, |_| {}, || {});

    let clip = ui.global::<Clip>();
    clip.set_entries(app.entries.clone().into());
    let filters: Vec<_> = Filter::ALL.map(|f| Tab { text: f.label().into(), ..Tab::default() }).into();
    clip.set_filters(Rc::new(VecModel::from(filters)).into());
    clip.set_no_clipboard(!app.wl_clipboard);
    clip.set_notes_path(app.store.notes_path().display().to_string().into());

    clip.on_choose_page(choose(Message::Page));
    clip.on_choose_filter(choose(Message::Filter));
    clip.on_search(text(Message::Query));
    clip.on_edit_notes(text(Message::Notes));
    clip.on_move_selection({
        let dispatch = dispatch.clone();
        move |by| dispatch.send(Message::Move(by))
    });
    clip.on_copy_selected(send(Message::Activate));
    clip.on_copy(entry(Message::Copy));
    clip.on_delete(entry(Message::Delete));
    clip.on_pin({
        let dispatch = dispatch.clone();
        move |id, on| {
            if let Ok(id) = id.parse() {
                dispatch.send(Message::Pin(id, on));
            }
        }
    });
    clip.on_clear(send(Message::Clear));
    clip.on_set_close_after_copy({
        let dispatch = dispatch.clone();
        move |on| dispatch.send(Message::CloseAfterCopy(on))
    });
    clip.on_dismiss_notice(send(Message::DismissNotice));
    clip.on_close(send(Message::Close));
    Ok(ui)
}

impl koon_m3::App for App {
    type Message = Message;
    type Window = ClipWindow;

    fn update(&mut self, message: Message) -> Task<Message> {
        let task = self.handle(message);
        Task::batch([task, self.missing_previews()])
    }

    fn sync(&self, ui: &ClipWindow) {
        sync_shared(ui, &self.shared);
        let clip = ui.global::<Clip>();
        let (kind, notice) = self.notice.as_ref().map_or((Kind::Idle, ""), |(kind, text)| (*kind, text));
        clip.set_notice(notice.into());
        clip.set_notice_kind(kind.into());
        let index = |found: Option<usize>| found.and_then(|i| i32::try_from(i).ok()).unwrap_or(-1);
        clip.set_page(index(Page::ALL.iter().position(|p| *p == self.page)));
        clip.set_filter(index(Filter::ALL.iter().position(|f| *f == self.filter)));
        clip.set_query(self.query.as_str().into());
        clip.set_close_after_copy(self.settings.close_after_copy);
        clip.set_notes(self.notes.as_str().into());
        clip.set_notes_state(if self.notes_dirty.is_some() { "Saving…" } else { "Saved" }.into());
        self.sync_history(&clip);
    }

    /// Closing the window saves the notes too.
    fn close_requested(&mut self) -> Task<Message> {
        self.close()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Captured;
    use koon_i18n::Lang;
    use koon_m3::testing::Ui;
    use slint::platform::Key;

    /// A popup with three texts, the newest first: "gamma", "beta", "alpha".
    fn ui(wl_clipboard: bool) -> (tempfile::TempDir, Ui<App>) {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::at(dir.path());
        for (i, text) in ["alpha", "beta", "gamma"].into_iter().enumerate() {
            store.ingest(Captured::Text(text.into()), i as i64).unwrap();
        }
        let app = App::new(Shared::plain(Lang::En), store, wl_clipboard).0;
        (dir, Ui::new(app, window))
    }

    fn key(ui: &mut Ui<App>, key: impl Into<SharedString>) -> Vec<WindowCommand> {
        let text = key.into();
        let window = ui.window.window();
        for event in [
            slint::platform::WindowEvent::KeyPressed { text: text.clone() },
            slint::platform::WindowEvent::KeyReleased { text },
        ] {
            window.dispatch_event_with_result(event).unwrap();
        }
        ui.apply_sent()
    }

    #[test]
    fn the_history_is_searched_and_changed() {
        let (_dir, mut ui) = ui(true);
        ui.assert_shows("gamma");
        ui.send(Message::Query("bet".into()));
        assert!(ui.shows("beta") && !ui.shows("gamma"));
        ui.send(Message::Query("nothing like it".into()));
        ui.assert_shows("No matches");
        ui.send(Message::Query(String::new()));

        ui.click("Pin");
        assert!(ui.app.history.get(ui.app.visible()[0].id).unwrap().pinned);
        ui.click("Pinned");
        assert!(ui.shows("gamma") && !ui.shows("beta"));
        // What is pinned stays.
        ui.click("Clear");
        ui.click("All");
        assert!(ui.shows("gamma") && !ui.shows("beta"));
        ui.click("Delete");
        ui.assert_shows("Nothing copied yet");
        assert!(!ui.can_click("Clear"));
    }

    #[test]
    fn the_keyboard_is_enough() {
        let (_dir, mut ui) = ui(true);
        // The search field has the focus: letters go there, arrows move.
        for letter in ["a", "m"] {
            key(&mut ui, letter);
        }
        assert_eq!(ui.app.query, "am");
        key(&mut ui, Key::Backspace);
        assert_eq!(ui.app.visible().len(), 3);
        key(&mut ui, Key::DownArrow);
        key(&mut ui, Key::DownArrow);
        key(&mut ui, Key::DownArrow);
        assert_eq!(ui.app.selected, 2);
        key(&mut ui, Key::UpArrow);
        assert_eq!(ui.app.selected, 1);

        // Enter copies the selected entry, which then closes the popup.
        let id = ui.app.visible()[1].id;
        key(&mut ui, Key::Return);
        ui.app.settings.close_after_copy = false;
        ui.send(Message::Copied(id, Ok(())));
        ui.assert_shows("Copied to clipboard");
        assert_eq!((ui.app.visible()[0].id, ui.app.selected), (id, 0));
        ui.app.settings.close_after_copy = true;
        assert_eq!(ui.send(Message::Copied(id, Ok(()))), [WindowCommand::Exit]);
    }

    #[test]
    fn notes_are_saved_when_the_popup_closes() {
        let (dir, mut ui) = ui(true);
        ui.click("Notes");
        ui.assert_shows("Saved");
        for letter in ["o", "k", " "] {
            key(&mut ui, letter);
        }
        key(&mut ui, Key::Return);
        key(&mut ui, Key::UpArrow);
        ui.assert_shows("Saving…");
        assert_eq!(ui.app.notes, "ok \n", "Enter and the arrows belong to the text");
        // Too early: it is still being typed.
        ui.send(Message::FlushNotes);
        ui.assert_shows("Saving…");
        assert_eq!(key(&mut ui, Key::Escape), [WindowCommand::Exit]);
        assert_eq!(std::fs::read_to_string(dir.path().join("notes.md")).unwrap(), "ok \n");
    }

    #[test]
    fn pictures_have_a_preview() {
        let (_dir, mut ui) = ui(false);
        ui.assert_shows("wl-clipboard is not installed: history cannot be recorded or copied back.");
        let mut png = std::io::Cursor::new(Vec::new());
        image::RgbImage::from_pixel(800, 100, image::Rgb([200, 90, 40]))
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        ui.app.store.ingest(Captured::Png(png.into_inner()), 9).unwrap();
        ui.send(Message::Poll);
        let entry = ui.app.visible()[0].clone();
        let Content::Image { file, .. } = &entry.content else { panic!("not a picture") };
        assert!(ui.app.requested.contains(file));
        let pixels = preview(&ui.app.store.image_path(file)).unwrap();
        assert_eq!((pixels.width(), pixels.height()), (200, 25));
        ui.send(Message::Preview(file.clone(), Ok(pixels)));
        assert!(ui.app.previews.contains_key(file));
        // It goes with its entry.
        ui.send(Message::Delete(entry.id));
        assert!(ui.app.previews.is_empty() && ui.app.requested.is_empty());
        // Nothing can be copied without wl-copy.
        ui.click("gamma");
        ui.assert_shows("wl-copy is not installed");
    }
}
