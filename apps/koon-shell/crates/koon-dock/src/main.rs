//! koon-dock: the apps at the bottom edge of every screen.
//!
//! First the pinned ones, then those that run, and a button for the overview.
//!
//! * Each window of an app has a pill under its icon. A click goes to one
//!   window after the other, or starts the app; the middle button starts it
//!   once more and the right one pins or unpins it
//!   (`koon_core::dock_pins`).
//! * The pointer on an app that runs brings up pictures of its windows
//!   ([`preview`]).
//! * The dock is there while no window has the focus, while the pointer is at
//!   the bottom edge (`dock.hoverToReveal`), and always when its first button
//!   keeps it; then windows leave it room.
//!
//! All its options are the `dock.*` ones of `impulse.json`. The Waffle family
//! has its apps on the bar instead.
//!
//! It redraws only when something it shows changes: window titles are filtered
//! out before they reach it. Only the strip at the edge takes the pointer while
//! the dock is away.

mod ignore;
mod preview;

use std::collections::HashMap;
use std::error::Error;
use std::sync::Arc;

use koon_core::config::Config;
use koon_core::desktop::{self, DesktopEntry};
use koon_core::look::{self, Look as ShellLook};
use koon_core::outputs::Screen;
use koon_core::pictures::{self, Pixels, Tinted};
use koon_core::toplevel::{self, Toplevel, ToplevelControl, ToplevelEvent};
use koon_core::ui::{self, present, truncate};
use koon_core::{connect, dock_pins, ipc, locale};
use koon_m3::{Dispatch, Program, Task, sync_keyed};
use koon_wayland::{
    Anchor, InputRegion, KeyboardInteractivity, LayerOptions, LayerWindow, Length, OutputChoice,
    Rect, Shell,
};
use slint::{ComponentHandle, Image, Model, ModelRc, PlatformError, VecModel};

use ignore::Pattern;
use preview::Preview;

slint::include_modules!();
koon_core::ui_bindings!();

/// The longest name shown.
const LONGEST: usize = 60;
/// Around the card: above it, and below it to the edge of the screen.
const ABOVE: f32 = 10.;
const BELOW: f32 = 5.;
/// The card around an app.
const PADDING: f32 = 5.;
/// Of an icon in a card of the usual 60 px.
const ICON: f32 = 35.;
/// What is on the card besides the apps, and beside it.
const REST: f32 = 145.;

koon_core::texts! {
    keep = "Keep the dock in place", "Dock'u sabit tut";
    apps = "All apps", "Tüm uygulamalar";
    close = "Close the window", "Pencereyi kapat";
}

fn main() -> Result<(), Box<dyn Error>> {
    koon_core::init_logging();
    ui::run(|shell, dispatch| {
        shell.refuse_clipboard();
        let (mut dock, task) = Dock::new();
        dock.screens = Screen::all(shell);
        let (send, outputs) = (dispatch.clone(), shell.clone());
        shell.on_outputs_changed(move || send.send(Message::Screens(Screen::all(&outputs))));
        let options = LayerOptions {
            anchor: Anchor::BOTTOM | Anchor::LEFT,
            width: Length::Content,
            height: Length::Content,
            // Over the room that the dock may keep.
            exclusive_zone: -1,
            keyboard: KeyboardInteractivity::None,
            ..LayerOptions::new("koon-dock-preview")
        };
        let preview = shell.layer(options, || preview::window(&dispatch))?;
        let mut surfaces = Surfaces {
            dock,
            shell: shell.clone(),
            dispatch,
            windows: Vec::new(),
            preview,
        };
        surfaces.sync();
        Ok((surfaces, task))
    })?;
    Err(koon_core::outputs::surface_lost())
}

/// The dock on each screen, and the windows of one app.
struct Surfaces {
    dock: Dock,
    shell: Shell,
    dispatch: Dispatch<Message>,
    windows: Vec<(Screen, LayerWindow<DockWindow>)>,
    preview: LayerWindow<PreviewWindow>,
}

impl Program for Surfaces {
    type Message = Message;

    fn update(&mut self, message: Message) -> Task<Message> {
        self.dock.update(message)
    }

    fn sync(&mut self) {
        let dock = &self.dock;
        self.windows
            .retain(|(screen, _)| dock.screens.contains(screen));
        for screen in &dock.screens {
            if self.windows.iter().any(|(known, _)| known == screen) {
                continue;
            }
            let options = LayerOptions {
                anchor: Anchor::BOTTOM,
                width: Length::Content,
                height: Length::Content,
                keyboard: KeyboardInteractivity::None,
                output: OutputChoice::Named(screen.name.clone()),
                ..LayerOptions::new("koon-dock")
            };
            let (dispatch, name) = (&self.dispatch, &screen.name);
            match self.shell.layer(options, || window(dispatch, name)) {
                Ok(window) => self.windows.push((screen.clone(), window)),
                Err(err) => log::error!("no dock on {name}: {err}"),
            }
        }
        for (screen, window) in &self.windows {
            window.update(|options| {
                options.exclusive_zone = dock.exclusive_zone();
                options.input = dock.input(screen);
            });
            present(
                window,
                dock.is_enabled(),
                |ui| dock.sync(ui, screen),
                |_| {},
            );
        }
        let preview = &dock.preview;
        self.preview.update(|options| {
            options.input = if preview.popover.is_open() {
                InputRegion::Everywhere
            } else {
                InputRegion::Only(Vec::new())
            };
            if let Some(screen) = dock.screens.iter().find(|s| s.name == preview.screen) {
                options.output = OutputChoice::Named(screen.name.clone());
                options.margin.left = preview.left(screen.size.0 as f32) as i32;
                options.margin.bottom = (dock.height() + ABOVE + BELOW) as i32;
            }
        });
        present(
            &self.preview,
            preview.popover.is_shown(),
            |ui| dock.sync_preview(ui),
            |_| {},
        );
    }
}

/// An app on the dock.
#[derive(Debug, Clone)]
struct App {
    /// Of its desktop entry (`kitty.desktop`), or what its windows say when
    /// there is none.
    id: String,
    entry: Option<Arc<DesktopEntry>>,
    pinned: bool,
    windows: Vec<Toplevel>,
}

#[derive(Debug, Clone)]
enum Message {
    Look(Box<ShellLook>),
    Toplevel(ToplevelEvent),
    Screens(Vec<Screen>),
    /// The pointer came onto the dock of this screen, or left it.
    Hover(String, bool),
    /// The same for an app on it, whose middle is this far from that of the
    /// screen.
    Over(String, i32, bool, f32),
    Pressed(i32),
    Another(i32),
    Pin(i32),
    Keep,
    Overview,
    Preview(preview::Event),
    Saved(Result<(), String>),
    Icons(Vec<(String, Option<Pixels>)>),
    /// What is installed and its stamp.
    Entries(u64, Vec<DesktopEntry>),
    /// `org.koon.Shell.ReloadConfig` (koon-settings saved something).
    Reload,
}

struct Dock {
    config: Config,
    look: ShellLook,
    screens: Vec<Screen>,
    entries: Vec<Arc<DesktopEntry>>,
    /// Of the folders that `entries` are from.
    stamp: u64,
    /// Desktop ids, also of apps that are not installed: saving never drops
    /// them.
    pins: Vec<String>,
    ignored: Vec<Pattern>,
    /// Their titles are not kept up to date.
    windows: Arc<Vec<Toplevel>>,
    /// The pinned ones first, then the others as their windows come.
    apps: Vec<App>,
    control: Option<ToplevelControl>,
    /// The window that the last click went to.
    visited: u32,
    /// The same number for the same app as long as the dock runs.
    numbers: HashMap<String, i32>,
    /// `None` for an app without one. Those that are not here are being read.
    icons: HashMap<String, Option<Tinted>>,
    /// Kept in place by its button.
    kept: bool,
    /// The screen whose dock the pointer is on.
    hovered: Option<String>,
    preview: Preview,
}

impl Dock {
    fn new() -> (Self, Task<Message>) {
        let config = Config::load();
        let stamp = desktop::apps_stamp();
        let mut dock = Dock::with(config, desktop::load_all());
        dock.stamp = stamp;
        dock.reload_pins();
        if dock.pins.is_empty() {
            log::info!("no pinned apps; right-click an app to pin it");
        }
        // It appears with its icons. Those of other windows come later.
        let missing = dock.missing_icons();
        dock.add_icons(missing.into_iter().map(read_icon).collect());
        let tasks = [
            Task::run(toplevel::states_stream(), Message::Toplevel),
            Task::run(look::stream(), |look| Message::Look(Box::new(look))),
            Task::run(koon_core::dbus::shell::reload_stream(), |()| {
                Message::Reload
            }),
        ];
        (dock, Task::batch(tasks))
    }

    fn with(config: Config, entries: Vec<DesktopEntry>) -> Self {
        locale::set_language(config.impulse.text("language.ui"));
        let mut dock = Dock {
            kept: config.impulse.enabled("dock.pinnedOnStartup"),
            config,
            look: ShellLook::load(),
            screens: Vec::new(),
            entries: entries.into_iter().map(Arc::new).collect(),
            stamp: 0,
            pins: Vec::new(),
            ignored: Vec::new(),
            windows: Arc::default(),
            apps: Vec::new(),
            control: None,
            visited: 0,
            numbers: HashMap::new(),
            icons: HashMap::new(),
            hovered: None,
            preview: Preview::default(),
        };
        dock.read_ignored();
        dock
    }

    /// Reads the file of older versions, if there is one.
    fn reload_pins(&mut self) {
        let installed = |id: &str| self.entries.iter().any(|e| e.id == id);
        self.pins = dock_pins::load(&self.config.impulse, installed);
        self.collect();
    }

    fn read_ignored(&mut self) {
        let pattern = |text: &str| {
            let pattern = Pattern::new(text);
            if pattern.is_none() {
                log::warn!("dock.ignoredAppRegexes: {text:?} is not understood");
            }
            pattern
        };
        let all = self.config.impulse.strings("dock.ignoredAppRegexes");
        self.ignored = all.filter_map(pattern).collect();
    }

    // -----------------------------------------------------------------------
    // The apps
    // -----------------------------------------------------------------------

    /// The place of an app's window in `apps`, by what the window calls itself.
    /// A pinned app comes first when several entries would do.
    fn owner(apps: &[App], app_id: &str) -> Option<usize> {
        apps.iter().position(|app| match &app.entry {
            Some(entry) => entry.matches_app_id(app_id),
            None => app.id == app_id,
        })
    }

    fn collect(&mut self) {
        let entry = |fits: &dyn Fn(&DesktopEntry) -> bool| {
            let found = self.entries.iter().find(|e| fits(e));
            found.cloned()
        };
        let pinned = self.pins.iter().filter_map(|id| {
            Some(App {
                id: id.clone(),
                entry: Some(entry(&|e| e.id == *id)?),
                pinned: true,
                windows: Vec::new(),
            })
        });
        let mut apps: Vec<App> = pinned.collect();
        for window in self.windows.iter() {
            if self.ignored.iter().any(|p| p.matches(&window.app_id)) {
                continue;
            }
            let at = Self::owner(&apps, &window.app_id).unwrap_or_else(|| {
                let entry = entry(&|e| e.matches_app_id(&window.app_id));
                apps.push(App {
                    id: entry
                        .as_ref()
                        .map_or_else(|| window.app_id.clone(), |e| e.id.clone()),
                    entry,
                    pinned: false,
                    windows: Vec::new(),
                });
                apps.len() - 1
            });
            apps[at].windows.push(window.clone());
        }
        for app in &apps {
            let next = self.numbers.len() as i32;
            self.numbers.entry(app.id.clone()).or_insert(next);
        }
        self.apps = apps;
    }

    fn app(&self, number: i32) -> Option<&App> {
        self.apps
            .iter()
            .find(|app| self.numbers.get(&app.id) == Some(&number))
    }

    /// The apps whose icon is not known yet, with its name.
    fn missing_icons(&self) -> Vec<(String, String)> {
        let missing = self
            .apps
            .iter()
            .filter(|app| !self.icons.contains_key(&app.id));
        let name = |app: &App| match &app.entry {
            Some(entry) => entry.icon.clone().unwrap_or_default(),
            None => app.id.clone(),
        };
        missing.map(|app| (app.id.clone(), name(app))).collect()
    }

    fn add_icons(&mut self, icons: Vec<(String, Option<Pixels>)>) {
        let icons = icons.into_iter();
        self.icons
            .extend(icons.map(|(id, icon)| (id, icon.as_ref().map(Tinted::new))));
    }

    /// Looks for what the apps on the dock still lack.
    fn complete(&mut self) -> Task<Message> {
        let missing = self.missing_icons();
        let icons = if missing.is_empty() {
            Task::none()
        } else {
            // Once is enough: the list is not read twice meanwhile.
            self.icons
                .extend(missing.iter().map(|(id, _)| (id.clone(), None)));
            let read = move || missing.into_iter().map(read_icon).collect();
            Task::perform(blocking(read), |icons: Vec<_>| Message::Icons(icons))
        };
        // An app that was just installed has an entry by now.
        let entries = if self.apps.iter().any(|app| app.entry.is_none()) {
            self.look_for_entries()
        } else {
            Task::none()
        };
        Task::batch([icons, entries])
    }

    fn look_for_entries(&self) -> Task<Message> {
        let known = self.stamp;
        let read = move || {
            let stamp = desktop::apps_stamp();
            let entries = if stamp == known {
                Vec::new()
            } else {
                desktop::load_all()
            };
            (stamp, entries)
        };
        Task::perform(blocking(read), |(stamp, entries)| {
            Message::Entries(stamp, entries)
        })
    }

    // -----------------------------------------------------------------------
    // Where it is
    // -----------------------------------------------------------------------

    fn is_enabled(&self) -> bool {
        self.config.impulse.enabled("dock.enable") && !self.config.impulse.waffle()
    }

    /// Of the card.
    fn height(&self) -> f32 {
        let height = self.config.impulse.number("dock.height") as f32;
        height.clamp(40., 120.).round()
    }

    /// The side of an app. All of them fit on the screen.
    fn cell(&self, screen: &Screen) -> f32 {
        let room = screen.size.0 as f32 - REST;
        let each = room / self.apps.len().max(1) as f32 - 2.;
        (self.height() - 2. * PADDING)
            .min(each.floor())
            .clamp(20., 110.)
    }

    fn exclusive_zone(&self) -> i32 {
        if self.kept {
            (self.height() + BELOW) as i32
        } else {
            0
        }
    }

    fn is_revealed(&self, screen: &Screen) -> bool {
        let on = |name: &Option<String>| name.as_ref() == Some(&screen.name);
        self.kept
            || (self.config.impulse.enabled("dock.hoverToReveal") && on(&self.hovered))
            || (self.preview.is_wanted() && self.preview.screen == screen.name)
            || !self.windows.iter().any(|w| w.activated)
    }

    fn input(&self, screen: &Screen) -> InputRegion {
        if self.is_revealed(screen) {
            return InputRegion::Everywhere;
        }
        if !self.config.impulse.enabled("dock.hoverToReveal") {
            return InputRegion::Only(Vec::new());
        }
        let strip = self.config.impulse.number("dock.hoverRegionHeight");
        let strip = strip.clamp(1., 20.) as i32;
        InputRegion::Only(vec![Rect {
            x: 0,
            y: (self.height() + ABOVE + BELOW) as i32 - strip,
            width: screen.size.0,
            height: strip,
        }])
    }

    // -----------------------------------------------------------------------
    // Update
    // -----------------------------------------------------------------------

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Look(look) => self.look = *look,
            Message::Toplevel(ToplevelEvent::Ready(control)) => self.control = Some(control),
            Message::Toplevel(ToplevelEvent::Changed(windows)) => {
                self.windows = windows;
                self.collect();
                return self.complete();
            }
            Message::Toplevel(ToplevelEvent::Unavailable(reason)) => {
                log::warn!("no running apps: {reason}");
            }
            Message::Screens(screens) => self.screens = screens,
            Message::Hover(screen, true) => self.hovered = Some(screen),
            Message::Hover(screen, false) => {
                self.hovered.take_if(|hovered| *hovered == screen);
            }
            Message::Over(screen, number, inside, middle) => {
                return self.point_at(screen, number, inside, middle);
            }
            Message::Pressed(number) => self.press(number),
            Message::Another(number) => self.launch(number),
            Message::Pin(number) => return self.toggle_pin(number),
            Message::Keep => self.kept = !self.kept,
            Message::Overview => {
                if let Err(err) = ipc::send("panel", "overview") {
                    log::error!("cannot open the overview: {err}");
                }
            }
            Message::Preview(event) => return self.update_preview(event),
            Message::Saved(result) => {
                if let Err(err) = result {
                    log::error!("cannot save the pinned apps: {err}");
                }
            }
            Message::Icons(icons) => self.add_icons(icons),
            Message::Entries(stamp, entries) => {
                if stamp == self.stamp {
                    return Task::none();
                }
                self.stamp = stamp;
                self.entries = entries.into_iter().map(Arc::new).collect();
                self.icons.retain(|_, icon| icon.is_some());
                self.reload_pins();
                return self.complete();
            }
            Message::Reload => {
                self.config = Config::load();
                locale::set_language(self.config.impulse.text("language.ui"));
                self.read_ignored();
                self.reload_pins();
                return Task::batch([self.complete(), self.look_for_entries()]);
            }
        }
        Task::none()
    }

    /// Goes to the next window of an app, or starts it.
    fn press(&mut self, number: i32) {
        let Some(app) = self.app(number) else { return };
        let windows = &app.windows;
        if windows.is_empty() {
            return self.launch(number);
        }
        let next = next_window(windows, self.visited);
        if let Some(control) = &self.control {
            control.activate(next);
        }
        self.visited = next;
    }

    fn launch(&self, number: i32) {
        let entry = self.app(number).and_then(|app| app.entry.as_ref());
        if let Some(entry) = entry
            && let Err(err) = koon_core::launch::launch_entry(entry, &self.config.terminal)
        {
            log::error!("cannot start {}: {err}", entry.id);
        }
    }

    fn toggle_pin(&mut self, number: i32) -> Task<Message> {
        // Without an entry there is nothing to start later.
        let Some(App {
            id,
            pinned,
            entry: Some(_),
            ..
        }) = self.app(number).cloned()
        else {
            return Task::none();
        };
        if pinned {
            self.pins.retain(|pin| *pin != id);
        } else {
            self.pins.push(id);
        }
        self.collect();
        let pins = self.pins.clone();
        let save = async move {
            tokio::task::spawn_blocking(move || dock_pins::save(&pins))
                .await
                .map_err(|e| e.to_string())?
                .map_err(|e| e.to_string())?;
            // The settings show them too.
            koon_core::dbus::shell::emit_reload().await
        };
        Task::perform(save, Message::Saved)
    }

    // -----------------------------------------------------------------------
    // View
    // -----------------------------------------------------------------------

    fn sync(&self, ui: &DockWindow, screen: &Screen) {
        apply_look(ui, &self.look);
        let (height, cell) = (self.height(), self.cell(screen));
        let icon = (ICON * cell / (60. - 2. * PADDING)).round();
        ui.set_card(height);
        ui.set_cell(cell);
        ui.set_picture_size(icon);
        ui.set_pinned(self.kept);
        ui.set_shown(self.is_revealed(screen));
        ui.set_keep(keep().into());
        ui.set_apps(apps().into());

        let scale = ui.window().scale_factor();
        let toned = self.config.impulse.enabled("dock.monochromeIcons");
        let ink = toned.then(|| ui.global::<Theme>().get_primary());
        let slot = |app: &App| {
            let picture = self.icons.get(&app.id).and_then(Option::as_ref);
            let name = app.entry.as_ref().map_or(&app.id, |entry| &entry.name);
            Slot {
                key: self.numbers[&app.id],
                name: truncate(name, LONGEST).into(),
                picture: picture.map_or_else(Image::default, |p| p.at(icon, scale, ink)),
                faceless: picture.is_none(),
                windows: app.windows.len() as i32,
                active: app.windows.iter().any(|w| w.activated),
                separator: false,
            }
        };
        let mut slots: Vec<Slot> = self.apps.iter().map(slot).collect();
        let pinned = self.apps.iter().filter(|app| app.pinned).count();
        if pinned > 0 && pinned < slots.len() {
            let line = Slot {
                key: -1,
                separator: true,
                ..Slot::default()
            };
            slots.insert(pinned, line);
        }
        if let Some(model) = ui.get_slots().as_any().downcast_ref::<VecModel<Slot>>() {
            sync_keyed(model, slots, |slot| slot.key);
        }
    }
}

/// The one after the focused window, or after the one that was `visited` last.
/// There is at least one.
fn next_window(windows: &[Toplevel], visited: u32) -> u32 {
    let at = windows
        .iter()
        .position(|w| w.activated)
        .or_else(|| windows.iter().position(|w| w.id == visited));
    windows[at.map_or(0, |at| (at + 1) % windows.len())].id
}

/// Sharp on the sharpest screen.
fn read_icon((id, name): (String, String)) -> (String, Option<Pixels>) {
    let icon = pictures::icon(&name, 2 * ICON as u32 * 2);
    (id, icon)
}

async fn blocking<T: Default + Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
    let done = tokio::task::spawn_blocking(work).await;
    done.unwrap_or_default()
}

fn window(dispatch: &Dispatch<Message>, screen: &str) -> Result<DockWindow, PlatformError> {
    let ui = DockWindow::new()?;
    ui.set_slots(ModelRc::new(VecModel::default()));
    let (here, there) = (screen.to_owned(), screen.to_owned());
    connect!(ui, dispatch, {
        on_hover(inside) => Message::Hover(here.clone(), inside),
        on_over(key, inside, middle) => Message::Over(there.clone(), key, inside, middle),
        on_clicked(key) => Message::Pressed(key),
        on_middle_clicked(key) => Message::Another(key),
        on_alt_clicked(key) => Message::Pin(key),
        on_toggle_pinned() => Message::Keep,
        on_show_apps() => Message::Overview,
    });
    Ok(ui)
}

#[cfg(test)]
mod tests;
