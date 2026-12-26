//! Connects the window to `files-core`.
//!
//! Everything here runs on the UI thread and returns quickly. Whatever touches
//! the disk runs on a worker thread, which answers with a [`Message`].

use std::cell::RefCell;
use std::path::{Component, Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use files_core::devices::{Device, DeviceEvent, fallback_folder, watch_devices_with};
use files_core::{
    Category, ConflictStrategy, DiskSpace, FileManagerError, History, JobEvent, JobHandle, JobKind,
    JobReport, JobRequest, JobStatus, Listing, Place, PlaceKind, Progress, SortBy, SortOrder,
    ViewOptions, check_name, conflicts, disk_space, format, home_dir, is_in_trash, list_directory,
    places, spawn_job_with, trash_files_dir,
};
use slint::{ComponentHandle, Model, ModelRc, SharedString, Timer, VecModel, Weak};

use crate::config::Config;
use crate::devices::{DeviceBackend, Devices};
use crate::keymap::{self, Command, Modifiers, Motion};
use crate::model::EntryModel;
use crate::selection::Selection;
use crate::ui::{
    Action, Conflict, JobRow, MainWindow, Menu, Pane, PlaceIcon, PlaceRow, SortKey, State,
};

/// A folder that takes longer than this shows “Loading…”.
const SLOW: Duration = Duration::from_millis(200);
/// Quick jobs show no card.
const CARD_DELAY: Duration = Duration::from_millis(250);
/// Rows that Page Up and Page Down move by.
const PAGE: usize = 10;

/// Hands a message to [`App::update`] on the UI thread, from any thread.
pub type Post = Arc<dyn Fn(Message) + Send + Sync>;

/// An answer from a worker thread or a timer.
#[derive(Debug)]
pub enum Message {
    Loaded {
        generation: u64,
        result: files_core::Result<Listing>,
        space: Option<DiskSpace>,
        /// The folder without links in its path.
        real: Option<PathBuf>,
    },
    StillLoading {
        generation: u64,
    },
    /// The path typed into the path bar: the folder to show and the file to
    /// select in it.
    PathChecked {
        typed: String,
        target: Option<(PathBuf, Option<PathBuf>)>,
    },
    PasteChecked {
        paste: Paste,
        conflicts: Vec<PathBuf>,
    },
    Job {
        id: i32,
        event: JobEvent,
    },
    ShowJob {
        id: i32,
    },
    Devices(DeviceEvent),
    /// A device was mounted, and where, or could not be.
    Mounted {
        id: String,
        result: files_core::Result<PathBuf>,
    },
    Unmounted {
        id: String,
        result: files_core::Result<()>,
    },
    Failed(FileManagerError),
}

/// Files on their way from the clipboard to a folder.
#[derive(Debug, Clone)]
pub struct Paste {
    files: Clipboard,
    dest_dir: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Clipboard {
    paths: Vec<PathBuf>,
    cut: bool,
}

struct Job {
    id: i32,
    handle: JobHandle,
    row: JobRow,
    visible: bool,
}

/// What to do once a folder is loaded.
#[derive(Default)]
struct AfterLoad {
    select: Vec<PathBuf>,
    /// Scroll to the selection, or to the top without one.
    reveal: bool,
    rename: bool,
}

pub struct App {
    ui: Weak<MainWindow>,
    post: Post,
    places: Vec<Place>,
    devices: Devices,
    history: History,
    /// The current folder without links in its path, once it is loaded.
    real: Option<PathBuf>,
    view: ViewOptions,
    entries: Rc<EntryModel>,
    columns: usize,
    generation: u64,
    after_load: AfterLoad,
    clipboard: Option<Clipboard>,
    /// Waits for the user to decide about conflicts.
    pending: Option<Paste>,
    jobs: Vec<Job>,
    job_rows: Rc<VecModel<JobRow>>,
    next_job: i32,
    close_warned: bool,
    /// A job finished during a rename; the folder is loaded again after it.
    outdated: bool,
}

impl App {
    /// Applies the config to the window, connects its callbacks and starts
    /// loading `start`.
    pub fn new(ui: &MainWindow, config: &Config, start: PathBuf, post: Post) -> Rc<RefCell<Self>> {
        config.theme.apply(ui);
        let entries = Rc::new(EntryModel::default());
        let job_rows = Rc::new(VecModel::default());
        let state = ui.global::<State>();
        state.set_entries(ModelRc::from(entries.clone()));
        state.set_jobs(ModelRc::from(job_rows.clone()));
        let devices = Devices::new(config.devices);
        state.set_devices(devices.rows());
        state.set_grid(config.view.grid);
        let app = Rc::new(RefCell::new(Self {
            ui: ui.as_weak(),
            post,
            places: places(),
            devices,
            history: History::new(start),
            real: None,
            view: ViewOptions {
                sort_by: config.view.sort_by,
                order: config.view.order,
                show_hidden: config.view.show_hidden,
                filter: String::new(),
            },
            entries,
            columns: 1,
            generation: 0,
            after_load: AfterLoad::default(),
            clipboard: None,
            pending: None,
            jobs: Vec::new(),
            job_rows,
            next_job: 0,
            close_warned: false,
            outdated: false,
        }));
        connect(&app, ui);
        {
            let mut app = app.borrow_mut();
            app.show_view_options();
            app.arrive(Vec::new());
        }
        app
    }

    /// Runs `f` with the window, which is gone only while the program ends.
    fn ui<R: Default>(&self, f: impl FnOnce(&MainWindow, State) -> R) -> R {
        self.ui.upgrade().map(|ui| f(&ui, ui.global::<State>())).unwrap_or_default()
    }

    fn notify(&self, text: &str) {
        self.ui(|_, state| {
            state.set_notice(text.into());
            state.set_notice_serial(state.get_notice_serial().wrapping_add(1));
        });
    }

    /// Runs `work` on its own thread and posts its result.
    fn background(&self, work: impl FnOnce() -> Option<Message> + Send + 'static) {
        let post = self.post.clone();
        let spawned = std::thread::Builder::new().name("disk".into()).spawn(move || {
            if let Some(message) = work() {
                post(message);
            }
        });
        if let Err(error) = spawned {
            self.notify(&FileManagerError::Worker(error.to_string()).to_string());
        }
    }

    fn post_later(&self, delay: Duration, message: Message) {
        let post = self.post.clone();
        Timer::single_shot(delay, move || post(message));
    }

    pub fn update(&mut self, message: Message) {
        match message {
            Message::Loaded { generation, result, space, real }
                if generation == self.generation =>
            {
                self.real = real;
                self.loaded(result, space);
            }
            Message::StillLoading { generation } if generation == self.generation => {
                self.entries.set_entries(Vec::new(), &self.view);
                self.ui(|_, state| {
                    state.set_pane_detail(SharedString::new());
                    state.set_pane(Pane::Loading);
                    state.set_status_items(SharedString::new());
                });
            }
            // Of a folder that was left meanwhile.
            Message::Loaded { .. } | Message::StillLoading { .. } => {}
            Message::PathChecked { typed, target } => match target {
                Some((folder, file)) => {
                    self.ui(|_, state| state.set_path_editing(false));
                    self.go_to(folder, file.into_iter().collect());
                }
                // The field stays open, to correct the path.
                None => self.notify(&format!("There is no folder “{typed}”")),
            },
            Message::PasteChecked { paste, conflicts } => self.paste_checked(paste, &conflicts),
            Message::Job { id, event: JobEvent::Progress(progress) } => {
                self.progress(id, &progress)
            }
            Message::Job { id, event: JobEvent::Finished(report) } => self.finished(id, report),
            Message::ShowJob { id } => {
                if let Some(job) = self.jobs.iter_mut().find(|j| j.id == id) {
                    job.visible = true;
                    self.job_rows.push(job.row.clone());
                }
            }
            Message::Devices(DeviceEvent::Changed(devices)) => self.devices_changed(devices),
            // Not the user's fault, and everything else works without them.
            Message::Devices(DeviceEvent::Unavailable(error)) => eprintln!("koon-files: {error}"),
            Message::Mounted { id, result } => {
                self.set_device_busy(&id, false);
                match result {
                    Ok(mount_point) => self.go_to(mount_point, Vec::new()),
                    Err(error) => self.notify(&error.to_string()),
                }
            }
            Message::Unmounted { id, result } => {
                self.set_device_busy(&id, false);
                if let Err(error) = result {
                    self.notify(&error.to_string());
                }
            }
            Message::Failed(error) => self.notify(&error.to_string()),
        }
    }

    // --- navigation ---

    fn here(&self) -> &Path {
        self.history.current()
    }

    fn go_to(&mut self, path: PathBuf, select: Vec<PathBuf>) {
        self.history.visit(path);
        self.arrive(select);
    }

    fn go_back(&mut self) {
        let from = self.here().to_owned();
        if self.history.go_back().is_some() {
            self.arrive(vec![from]);
        }
    }

    fn go_forward(&mut self) {
        let from = self.here().to_owned();
        if self.history.go_forward().is_some() {
            self.arrive(vec![from]);
        }
    }

    /// Selects the folder we came from, to go back into it with Enter.
    fn go_up(&mut self) {
        if let Some(parent) = self.here().parent().map(Path::to_owned) {
            let from = self.here().to_owned();
            self.go_to(parent, vec![from]);
        }
    }

    /// Shows the new location in the chrome and loads it.
    fn arrive(&mut self, select: Vec<PathBuf>) {
        self.view.filter.clear();
        self.entries.set_renaming(None);
        self.entries.select(Selection::default());
        self.real = None;
        self.show_devices();
        let here = self.here().to_owned();
        let crumbs: Vec<SharedString> =
            self.crumbs().iter().map(|(label, _)| label.into()).collect();
        let place_rows: Vec<PlaceRow> = self
            .places
            .iter()
            .map(|p| PlaceRow {
                label: p.label.into(),
                icon: place_icon(p.kind),
                current: p.path == here,
            })
            .collect();
        self.ui(|ui, state| {
            ui.set_folder_name(crumbs.last().cloned().unwrap_or_default());
            state.set_crumbs(ModelRc::new(VecModel::from(crumbs)));
            state.set_places(ModelRc::new(VecModel::from(place_rows)));
            state.set_path(here.to_string_lossy().as_ref().into());
            state.set_path_editing(false);
            state.set_can_go_back(self.history.can_go_back());
            state.set_can_go_forward(self.history.can_go_forward());
            state.set_can_go_up(here.parent().is_some());
            state.set_filter(SharedString::new());
            state.set_menu(Menu::None);
            ui.invoke_focus_view();
        });
        self.show_selection();
        self.load(AfterLoad { select, reveal: true, rename: false });
    }

    /// The path as labels with the folder each stands for. The home folder and
    /// the trash are one step each.
    fn crumbs(&self) -> Vec<(String, PathBuf)> {
        let here = self.here();
        let roots = [
            trash_files_dir().map(|p| ("Trash", p)),
            Some(("Home", home_dir())).filter(|(_, p)| p.parent().is_some()),
            Some(("/", PathBuf::from("/"))),
        ];
        for (label, root) in roots.into_iter().flatten() {
            let Ok(rest) = here.strip_prefix(&root) else { continue };
            let mut path = root;
            let mut crumbs = vec![(label.to_owned(), path.clone())];
            for part in rest.components() {
                path.push(part);
                crumbs.push((part.as_os_str().to_string_lossy().into_owned(), path.clone()));
            }
            return crumbs;
        }
        vec![(here.to_string_lossy().into_owned(), here.to_owned())]
    }

    fn open_path(&mut self, typed: String) {
        let here = self.here().to_owned();
        self.background(move || {
            let path = resolve(typed.trim(), &here);
            let target = match std::fs::metadata(&path) {
                Ok(meta) if meta.is_dir() => Some((path, None)),
                // A file: show it in its folder.
                Ok(_) => path.parent().map(|parent| (parent.to_owned(), Some(path.clone()))),
                // Going there shows why it can't be opened.
                Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => Some((path, None)),
                Err(_) => None,
            };
            Some(Message::PathChecked { typed: typed.trim().to_owned(), target })
        });
    }

    fn load(&mut self, after: AfterLoad) {
        self.generation += 1;
        self.after_load = after;
        let generation = self.generation;
        let path = self.here().to_owned();
        self.background(move || {
            let result = list_directory(&path);
            let space = disk_space(&path).ok();
            let real = path.canonicalize().ok();
            Some(Message::Loaded { generation, result, space, real })
        });
        self.post_later(SLOW, Message::StillLoading { generation });
    }

    /// Loads the folder again; the selection and the scroll position stay.
    fn reload(&mut self) {
        let select = self.entries.selected_paths();
        self.load(AfterLoad { select, reveal: false, rename: false });
    }

    fn loaded(&mut self, result: files_core::Result<Listing>, space: Option<DiskSpace>) {
        // Outdates the “still loading” timer.
        self.generation += 1;
        let mut after = std::mem::take(&mut self.after_load);
        // The selection may have changed since the reload began.
        if !after.reveal && self.ui(|_, state| state.get_pane()) != Pane::Loading {
            after.select = self.entries.selected_paths();
        }
        let in_trash_root = trash_files_dir().is_some_and(|t| t == self.here());
        let (entries, pane, detail) = match result {
            Ok(listing) => (listing.entries, Pane::Items, String::new()),
            // The trash folder is created with the first deleted file.
            Err(FileManagerError::NotFound { .. }) if in_trash_root => {
                (Vec::new(), Pane::Items, String::new())
            }
            Err(FileManagerError::PermissionDenied { .. }) => {
                (Vec::new(), Pane::Denied, "You don’t have permission to see its contents.".into())
            }
            Err(FileManagerError::NotFound { .. }) => {
                (Vec::new(), Pane::Missing, "It may have been moved, renamed or deleted.".into())
            }
            Err(error) => (Vec::new(), Pane::Failed, error.to_string()),
        };
        self.entries.set_entries(entries, &self.view);
        self.entries.select(self.entries.rows_of(&after.select));
        self.ui(|_, state| {
            state.set_pane_detail(detail.into());
            state.set_pane(pane);
            state.set_status_space(
                space
                    .map(|s| {
                        format!("{} free of {}", format::size(s.available), format::size(s.total))
                    })
                    .unwrap_or_default()
                    .into(),
            );
        });
        self.show_items();
        if after.reveal {
            let row = self.entries.selection().cursor();
            self.ui(|ui, _| ui.invoke_show_row(row.unwrap_or(0) as i32));
        }
        if after.rename {
            self.start_rename();
        }
    }

    // --- devices ---

    /// Shows the devices of this computer from now on. Not part of `new`, so
    /// that tests and pictures don't depend on what is plugged in.
    pub fn watch_devices(&mut self) {
        let post = self.post.clone();
        let sink = move |event| post(Message::Devices(event));
        match watch_devices_with(self.devices.filter, sink) {
            Ok(watcher) => self.devices.watcher = Some(watcher),
            Err(error) => self.notify(&error.to_string()),
        }
    }

    /// Replaces what mounts and unmounts, which is UDisks2 otherwise.
    pub fn set_device_backend(&mut self, backend: Arc<dyn DeviceBackend>) {
        self.devices.backend = backend;
    }

    fn show_devices(&self) {
        if self.devices.show(self.here()) {
            // It may belong to a row that is gone.
            self.ui(|_, state| state.set_tip(SharedString::new()));
        }
    }

    fn set_device_busy(&mut self, id: &str, busy: bool) {
        self.devices.set_busy(id, busy);
        self.show_devices();
    }

    /// Where to go if `mount_point` holds the current folder.
    fn way_out(&self, mount_point: &Path) -> Option<PathBuf> {
        let home = home_dir();
        let folders = [Some(self.here()), self.real.as_deref()];
        folders.into_iter().flatten().find_map(|f| fallback_folder(f, mount_point, &home))
    }

    fn devices_changed(&mut self, devices: Vec<Device>) {
        let gone = self.devices.replace(devices);
        // Another program unmounted it, or it was unplugged.
        let left = gone.into_iter().find_map(|d| Some((self.way_out(d.mount_point.as_ref()?)?, d)));
        match left {
            Some((folder, device)) => {
                self.go_to(folder, Vec::new());
                self.notify(&format!("“{}” is no longer mounted", device.label));
            }
            None => self.show_devices(),
        }
    }

    /// Goes to a device, which is mounted first if needed.
    fn open_device(&mut self, id: &str) {
        let Some(device) = self.devices.idle(id) else { return };
        if let Some(mount_point) = device.mount_point {
            return self.go_to(mount_point, Vec::new());
        }
        self.set_device_busy(id, true);
        let (id, backend) = (id.to_owned(), self.devices.backend.clone());
        self.background(move || Some(Message::Mounted { id, result: backend.mount(&device) }));
    }

    fn unmount_device(&mut self, id: &str) {
        let Some(device) = self.devices.idle(id).filter(Device::can_unmount) else { return };
        // Leave first: the folder must not be in use, nor stay on the screen.
        if let Some(folder) = device.mount_point.as_deref().and_then(|m| self.way_out(m)) {
            self.go_to(folder, Vec::new());
        }
        self.set_device_busy(id, true);
        let (id, backend) = (id.to_owned(), self.devices.backend.clone());
        self.background(move || Some(Message::Unmounted { id, result: backend.unmount(&device) }));
    }

    // --- the view ---

    /// Updates everything that depends on which items are shown.
    fn show_items(&self) {
        let shown = self.entries.row_count();
        let (total, hidden) = {
            let entries = self.entries.entries();
            (entries.len(), entries.iter().filter(|e| e.hidden).count())
        };
        let filtering = !self.view.filter.trim().is_empty();
        let in_trash = trash_files_dir().is_some_and(|t| t == self.here());
        self.ui(|_, state| {
            let pane = state.get_pane();
            if matches!(pane, Pane::Items | Pane::Empty | Pane::NoMatch | Pane::TrashEmpty) {
                state.set_pane(match () {
                    () if shown > 0 => Pane::Items,
                    () if filtering => Pane::NoMatch,
                    () if in_trash => Pane::TrashEmpty,
                    () => Pane::Empty,
                });
                state.set_pane_detail(match () {
                    () if shown > 0 || in_trash => SharedString::new(),
                    () if filtering => {
                        format!("Nothing here contains “{}”.", self.view.filter.trim()).into()
                    }
                    () if hidden > 0 => {
                        format!("{} hidden. Press Ctrl+H to show.", count(hidden, "item")).into()
                    }
                    () => SharedString::new(),
                });
            }
            let visible = if self.view.show_hidden { total } else { total - hidden };
            let mut text = if filtering {
                format!("{shown} of {}", count(visible, "item"))
            } else {
                count(shown, "item")
            };
            if hidden > 0 && !self.view.show_hidden {
                text.push_str(&format!(", {hidden} hidden"));
            }
            // A folder that can't be shown has no known number of items.
            if matches!(pane, Pane::Denied | Pane::Missing | Pane::Failed) {
                text.clear();
            }
            state.set_status_items(text.into());
        });
        self.show_selection();
    }

    /// Updates the status bar and which menu items are enabled.
    fn show_selection(&self) {
        let selected = self.entries.selected();
        let in_trash = is_in_trash(self.here());
        let size: u64 = selected.iter().map(|e| e.size).sum();
        let files = selected.iter().filter(|e| !e.is_dir).count();
        let status = match (selected.len(), files) {
            (0, _) => String::new(),
            (n, 0) => format!("{n} selected"),
            (n, _) => format!("{n} selected, {}", format::size(size)),
        };
        let any = !selected.is_empty();
        self.ui(|_, state| {
            // Not that of a folder which can't be shown.
            let usable = !matches!(
                state.get_pane(),
                Pane::Denied | Pane::Missing | Pane::Failed | Pane::Loading
            );
            state.set_status_selection(status.into());
            state.set_can_open(selected.len() == 1 || any && files == selected.len());
            state.set_can_copy(any);
            state.set_can_cut(any && !in_trash);
            state.set_can_trash(any && !in_trash);
            state.set_can_rename(selected.len() == 1 && !in_trash);
            state.set_can_paste(self.clipboard.is_some() && usable && !in_trash);
            state.set_can_create(usable && !in_trash);
        });
    }

    fn show_view_options(&self) {
        self.ui(|_, state| {
            state.set_show_hidden(self.view.show_hidden);
            state.set_descending(self.view.order == SortOrder::Descending);
            state.set_sort_key(match self.view.sort_by {
                SortBy::Name => SortKey::Name,
                SortBy::Size => SortKey::Size,
                SortBy::Modified => SortKey::Modified,
            });
        });
    }

    fn rearrange(&mut self) {
        self.show_view_options();
        self.entries.arrange(&self.view);
        self.show_items();
    }

    fn set_grid(&mut self, grid: bool) {
        let row = self.entries.selection().cursor();
        self.ui(|ui, state| {
            state.set_grid(grid);
            ui.invoke_show_row(row.unwrap_or(0) as i32);
        });
    }

    fn select(&mut self, selection: Selection) {
        if self.entries.renaming().is_some() {
            self.end_rename();
        }
        self.entries.select(selection);
        self.show_selection();
    }

    fn press_item(&mut self, row: usize, toggle: bool, extend: bool) {
        let mut selection = self.entries.selection();
        selection.click(row, toggle, extend);
        self.select(selection);
        self.ui(|ui, _| ui.invoke_focus_view());
    }

    fn step(&mut self, motion: Motion, extend: bool) {
        let mut selection = self.entries.selection();
        let columns = self.ui(|_, state| if state.get_grid() { self.columns } else { 1 }).max(1);
        selection.step(motion, extend, self.entries.row_count(), columns, PAGE);
        let cursor = selection.cursor();
        self.select(selection);
        self.ui(|ui, _| {
            ui.invoke_focus_view();
            if let Some(row) = cursor {
                ui.invoke_show_row(row as i32);
            }
        });
    }

    /// Right click: on a selected item the menu is for the whole selection.
    fn request_menu(&mut self, row: Option<usize>) {
        let selected = row.is_some_and(|row| self.entries.selection().contains(row));
        if !selected {
            self.select(Selection::of(row));
        }
        self.ui(|ui, state| {
            ui.invoke_focus_view();
            state.set_tip(SharedString::new());
            state.set_menu(Menu::Context);
        });
    }

    // --- commands ---

    fn run(&mut self, command: Command) {
        match command {
            Command::Open => self.open_selected(),
            Command::Cut => self.put_on_clipboard(true),
            Command::Copy => self.put_on_clipboard(false),
            Command::Paste => self.paste(),
            Command::Rename => self.start_rename(),
            Command::Trash => {
                let paths = self.entries.selected_paths();
                if !paths.is_empty() && !is_in_trash(self.here()) {
                    self.start_job(JobRequest::Trash { paths });
                }
            }
            Command::NewFolder => {
                if self.ui(|_, state| state.get_can_create()) {
                    let parent = self.here().to_owned();
                    self.start_job(JobRequest::CreateFolder { parent, name: "New Folder".into() });
                }
            }
            Command::CopyPath => self.copy_path(),
            Command::SelectAll => {
                let mut selection = self.entries.selection();
                selection.select_all(self.entries.row_count());
                self.select(selection);
            }
            Command::ToggleHidden => {
                self.view.show_hidden = !self.view.show_hidden;
                self.rearrange();
            }
            Command::Reload => {
                self.reload();
                self.devices.refresh();
            }
            Command::EditPath => self.ui(|_, state| state.set_path_editing(true)),
            Command::Filter => self.ui(|ui, state| {
                state.set_path_editing(false);
                ui.invoke_focus_filter();
            }),
            Command::Up => self.go_up(),
            Command::Back => self.go_back(),
            Command::Forward => self.go_forward(),
            Command::Escape => self.escape(),
            Command::List => self.set_grid(false),
            Command::Grid => self.set_grid(true),
            Command::Move(motion, extend) => self.step(motion, extend),
        }
    }

    /// Closes the topmost thing that can be closed.
    fn escape(&mut self) {
        let menu = self.ui(|_, state| state.get_menu() != Menu::None);
        let editing_path = self.ui(|_, state| state.get_path_editing());
        if menu {
            self.ui(|_, state| state.set_menu(Menu::None));
        } else if self.entries.renaming().is_some() {
            self.end_rename();
        } else if editing_path {
            self.ui(|ui, state| {
                state.set_path_editing(false);
                ui.invoke_focus_view();
            });
        } else if self.pending.take().is_some() {
            self.ui(|_, state| state.set_conflict(false));
        } else if !self.view.filter.is_empty() {
            self.view.filter.clear();
            self.rearrange();
            self.ui(|ui, state| {
                state.set_filter(SharedString::new());
                ui.invoke_focus_view();
            });
        } else {
            self.select(Selection::default());
            self.ui(|ui, _| ui.invoke_focus_view());
        }
    }

    fn key(&mut self, text: &str, modifiers: Modifiers, typing: bool) -> bool {
        let Some(command) = keymap::command(text, modifiers, typing) else { return false };
        // An open menu is modal: other keys only close it.
        if command != Command::Escape && self.ui(|_, state| state.get_menu() != Menu::None) {
            self.ui(|_, state| state.set_menu(Menu::None));
            return true;
        }
        self.run(command);
        true
    }

    fn open_selected(&mut self) {
        let selected = self.entries.selected();
        match &selected[..] {
            [entry] if entry.is_dir => self.go_to(entry.path.clone(), Vec::new()),
            [entry] if entry.category == Category::BrokenLink => {
                self.notify(&format!(
                    "“{}” is a link to something that no longer exists",
                    entry.name
                ));
            }
            files if files.iter().all(|e| !e.is_dir) => {
                for file in files {
                    let (path, post) = (file.path.clone(), self.post.clone());
                    self.background(move || {
                        files_core::open(&path, move |error| post(Message::Failed(error)))
                            .err()
                            .map(Message::Failed)
                    });
                }
            }
            _ => {}
        }
    }

    fn copy_path(&self) {
        let mut paths = self.entries.selected_paths();
        if paths.is_empty() {
            paths.push(self.here().to_owned());
        }
        let text: Vec<_> = paths.iter().map(|p| p.to_string_lossy()).collect();
        self.ui(|ui, _| ui.invoke_copy_text(text.join("\n").into()));
    }

    // --- cut, copy, paste ---

    fn put_on_clipboard(&mut self, cut: bool) {
        let paths = self.entries.selected_paths();
        if paths.is_empty() || cut && is_in_trash(self.here()) {
            return;
        }
        self.entries.set_cut(if cut { &paths } else { &[] });
        self.clipboard = Some(Clipboard { paths, cut });
        self.show_selection();
    }

    fn paste(&mut self) {
        let Some(files) = self.clipboard.clone() else { return };
        if !self.ui(|_, state| state.get_can_paste()) {
            return;
        }
        let paste = Paste { files, dest_dir: self.here().to_owned() };
        self.background(move || {
            let conflicts = conflicts(&paste.files.paths, &paste.dest_dir);
            Some(Message::PasteChecked { paste, conflicts })
        });
    }

    fn paste_checked(&mut self, paste: Paste, conflicts: &[PathBuf]) {
        let name =
            |path: &Path| path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let title = match conflicts {
            // Copies in the same folder get a new name.
            [] => return self.start_paste(paste, ConflictStrategy::AutoRename),
            [one] => format!("“{}” already exists", name(one)),
            many => format!("{} items already exist", many.len()),
        };
        let detail = format!(
            "In “{}”. Replacing also merges folders of the same name.",
            name(&paste.dest_dir)
        );
        self.pending = Some(paste);
        self.ui(|_, state| {
            state.set_conflict_title(title.into());
            state.set_conflict_detail(detail.into());
            state.set_conflict(true);
        });
    }

    fn resolve_conflict(&mut self, strategy: Option<ConflictStrategy>) {
        self.ui(|_, state| state.set_conflict(false));
        if let (Some(paste), Some(strategy)) = (self.pending.take(), strategy) {
            self.start_paste(paste, strategy);
        }
    }

    fn start_paste(&mut self, paste: Paste, on_conflict: ConflictStrategy) {
        let Paste { files, dest_dir } = paste;
        if files.cut {
            // Cut files can be pasted once.
            if self.clipboard.as_ref() == Some(&files) {
                self.clipboard = None;
                self.entries.set_cut(&[]);
                self.show_selection();
            }
            self.start_job(JobRequest::Move { sources: files.paths, dest_dir, on_conflict });
        } else {
            self.start_job(JobRequest::Copy { sources: files.paths, dest_dir, on_conflict });
        }
    }

    // --- rename ---

    fn start_rename(&mut self) {
        let Some(row) = self.entries.selection().single() else { return };
        let Some(entry) = self.entries.entry(row) else { return };
        if is_in_trash(&entry.path) {
            return;
        }
        // Typing replaces the name but not the extension.
        let stem = if entry.is_dir {
            entry.name.len()
        } else {
            Path::new(&entry.name).file_stem().map_or(entry.name.len(), |s| s.len())
        };
        self.ui(|ui, state| {
            state.set_rename_text(entry.name.as_str().into());
            state.set_rename_stem(stem as i32);
            ui.invoke_show_row(row as i32);
        });
        self.entries.set_renaming(Some(row));
    }

    fn end_rename(&mut self) {
        self.entries.set_renaming(None);
        self.ui(|ui, _| ui.invoke_focus_view());
        if std::mem::take(&mut self.outdated) {
            self.reload();
        }
    }

    fn rename(&mut self, new_name: &str) {
        let Some(entry) = self.entries.renaming().and_then(|row| self.entries.entry(row)) else {
            return;
        };
        if new_name != entry.name {
            // The field stays open, to correct the name.
            if let Err(error) = check_name(new_name) {
                return self.notify(&error.to_string());
            }
            self.start_job(JobRequest::Rename { path: entry.path, new_name: new_name.to_owned() });
        }
        self.end_rename();
    }

    // --- jobs ---

    fn start_job(&mut self, request: JobRequest) {
        let title = match &request {
            JobRequest::Copy { sources, .. } => format!("Copying {}", count(sources.len(), "item")),
            JobRequest::Move { sources, .. } => format!("Moving {}", count(sources.len(), "item")),
            JobRequest::Trash { paths } => {
                format!("Moving {} to the trash", count(paths.len(), "item"))
            }
            JobRequest::Rename { .. } => "Renaming".into(),
            JobRequest::CreateFolder { .. } => "Creating a folder".into(),
        };
        self.next_job += 1;
        let id = self.next_job;
        let post = self.post.clone();
        match spawn_job_with(request, move |event| post(Message::Job { id, event })) {
            Ok(handle) => {
                let row = JobRow {
                    id,
                    title: title.into(),
                    detail: "Preparing…".into(),
                    percent: "0%".into(),
                    fraction: 0.0,
                };
                self.jobs.push(Job { id, handle, row, visible: false });
                self.post_later(CARD_DELAY, Message::ShowJob { id });
            }
            Err(error) => self.notify(&error.to_string()),
        }
    }

    fn progress(&mut self, id: i32, progress: &Progress) {
        let Some(job) = self.jobs.iter_mut().find(|j| j.id == id) else { return };
        let fraction = progress.fraction();
        if let Some(name) = progress.current.as_ref().and_then(|p| p.file_name()) {
            job.row.detail = name.to_string_lossy().as_ref().into();
        }
        job.row.fraction = fraction;
        // 100% only when it is done.
        job.row.percent = format!("{}%", (fraction * 100.0).min(99.0) as u32).into();
        if job.visible
            && let Some(row) = self.job_rows.iter().position(|r| r.id == id)
        {
            self.job_rows.set_row_data(row, job.row.clone());
        }
    }

    fn finished(&mut self, id: i32, report: JobReport) {
        self.jobs.retain(|j| j.id != id);
        if let Some(row) = self.job_rows.iter().position(|r| r.id == id) {
            self.job_rows.remove(row);
        }
        if self.jobs.is_empty() {
            self.close_warned = false;
        }
        // The used space is different now.
        self.devices.refresh();
        if let Some(first) = report.failures.first() {
            let more = report.failures.len() - 1;
            self.notify(&if more > 0 {
                format!("{first} (and {})", count(more, "more problem"))
            } else {
                first.to_string()
            });
        }
        // Don't pull the rug from under a name that is being typed.
        if self.entries.renaming().is_some() {
            self.outdated = true;
            return;
        }
        let new: Vec<PathBuf> =
            report.created.into_iter().filter(|p| p.parent() == Some(self.here())).collect();
        if new.is_empty() {
            self.reload();
        } else {
            let rename =
                report.kind == JobKind::CreateFolder && report.status == JobStatus::Completed;
            self.load(AfterLoad { select: new, reveal: true, rename });
        }
    }

    fn cancel_job(&mut self, id: i32) {
        if let Some(job) = self.jobs.iter().find(|j| j.id == id) {
            job.handle.cancel.cancel();
        }
    }

    /// Whether the window may close. While files are being copied it takes two
    /// tries.
    pub fn may_close(&mut self) -> bool {
        if self.jobs.is_empty() || self.close_warned {
            return true;
        }
        self.close_warned = true;
        self.notify("Files are still being processed. Close again to stop and quit.");
        false
    }

    /// Cancels all jobs and waits until they have cleaned up.
    pub fn shut_down(&mut self) {
        for job in std::mem::take(&mut self.jobs) {
            job.handle.stop();
        }
    }
}

/// Forwards every callback of the window to the app.
fn connect(app: &Rc<RefCell<App>>, ui: &MainWindow) {
    let state = ui.global::<State>();
    // The window holds the callbacks and must not keep the app alive.
    macro_rules! on {
        ($register:ident, |$app:ident $(, $arg:ident)*| $body:expr) => {{
            let weak = Rc::downgrade(app);
            state.$register(move |$($arg),*| {
                let Some(app) = weak.upgrade() else { return Default::default() };
                let mut $app = app.borrow_mut();
                $body
            });
        }};
    }
    on!(on_open_place, |app, index| {
        if let Some(place) = app.places.get(index as usize).cloned() {
            app.go_to(place.path, Vec::new());
        }
    });
    on!(on_open_device, |app, id| app.open_device(&id));
    on!(on_unmount_device, |app, id| app.unmount_device(&id));
    on!(on_open_crumb, |app, index| {
        if let Some((_, path)) = app.crumbs().into_iter().nth(index as usize) {
            app.go_to(path, Vec::new());
        }
    });
    on!(on_open_path, |app, path| app.open_path(path.into()));
    on!(on_go_back, |app| app.go_back());
    on!(on_go_forward, |app| app.go_forward());
    on!(on_go_up, |app| app.go_up());
    on!(on_set_grid, |app, grid| app.set_grid(grid));
    on!(on_toggle_hidden, |app| app.run(Command::ToggleHidden));
    on!(on_set_sort, |app, key| {
        app.view.sort_by = match key {
            SortKey::Name => SortBy::Name,
            SortKey::Size => SortBy::Size,
            SortKey::Modified => SortBy::Modified,
        };
        app.rearrange();
    });
    on!(on_set_descending, |app, descending| {
        app.view.order = if descending { SortOrder::Descending } else { SortOrder::Ascending };
        app.rearrange();
    });
    on!(on_filter_edited, |app, text| {
        app.view.filter = text.into();
        app.rearrange();
    });
    on!(on_columns_changed, |app, columns| app.columns = columns.max(1) as usize);
    on!(on_press_item, |app, row, control, shift| app.press_item(row as usize, control, shift));
    on!(on_open_item, |app, row| {
        app.select(Selection::of([row as usize]));
        app.open_selected();
    });
    on!(on_press_background, |app| {
        app.select(Selection::default());
        app.ui(|ui, state| {
            state.set_path_editing(false);
            ui.invoke_focus_view();
        });
    });
    on!(on_request_menu, |app, row| app.request_menu(usize::try_from(row).ok()));
    on!(on_rename, |app, name| app.rename(&name));
    on!(on_run, |app, action| {
        app.run(match action {
            Action::Open => Command::Open,
            Action::Cut => Command::Cut,
            Action::Copy => Command::Copy,
            Action::Paste => Command::Paste,
            Action::Rename => Command::Rename,
            Action::Trash => Command::Trash,
            Action::NewFolder => Command::NewFolder,
            Action::CopyPath => Command::CopyPath,
        });
    });
    on!(on_cancel_job, |app, id| app.cancel_job(id));
    on!(on_resolve_conflict, |app, choice| {
        app.resolve_conflict(Some(match choice {
            Conflict::Skip => ConflictStrategy::Skip,
            Conflict::Overwrite => ConflictStrategy::Overwrite,
            Conflict::AutoRename => ConflictStrategy::AutoRename,
        }));
    });
    on!(on_cancel_conflict, |app| app.resolve_conflict(None));
    on!(on_key, |app, text, control, shift, alt, typing| {
        app.key(&text, Modifiers { control, shift, alt }, typing)
    });
}

fn place_icon(kind: PlaceKind) -> PlaceIcon {
    match kind {
        PlaceKind::Home => PlaceIcon::Home,
        PlaceKind::Desktop => PlaceIcon::Desktop,
        PlaceKind::Documents => PlaceIcon::Documents,
        PlaceKind::Downloads => PlaceIcon::Downloads,
        PlaceKind::Music => PlaceIcon::Music,
        PlaceKind::Pictures => PlaceIcon::Pictures,
        PlaceKind::Videos => PlaceIcon::Videos,
        PlaceKind::Trash => PlaceIcon::Trash,
    }
}

/// `1 item`, `3 items`.
fn count(n: usize, noun: &str) -> String {
    format!("{n} {noun}{}", if n == 1 { "" } else { "s" })
}

/// A typed path: `~`, `~/x`, absolute, or relative to the current folder.
fn resolve(typed: &str, here: &Path) -> PathBuf {
    let path = match typed.strip_prefix('~') {
        Some("") => home_dir(),
        Some(rest) if rest.starts_with('/') => home_dir().join(rest.trim_start_matches('/')),
        // `join` with an absolute path gives that path.
        _ => here.join(typed),
    };
    // `components` drops `.` and extra slashes; `..` goes back one step of the
    // path that is shown, as in a shell.
    let mut clean = PathBuf::new();
    for part in path.components() {
        if part == Component::ParentDir {
            clean.pop();
        } else {
            clean.push(part);
        }
    }
    clean
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_paths() {
        let here = Path::new("/a/b");
        let of = |typed| resolve(typed, here);
        assert_eq!(of("c"), Path::new("/a/b/c"));
        assert_eq!(of("./c//d/"), Path::new("/a/b/c/d"));
        assert_eq!(of(".."), Path::new("/a"));
        assert_eq!(of("../../../.."), Path::new("/"));
        assert_eq!(of("../x/../y"), Path::new("/a/y"));
        assert_eq!(of("/etc/"), Path::new("/etc"));
        assert_eq!(of("~"), home_dir());
        assert_eq!(of("~/Music"), home_dir().join("Music"));
        assert_eq!(of("~name"), Path::new("/a/b/~name"));
    }
}
