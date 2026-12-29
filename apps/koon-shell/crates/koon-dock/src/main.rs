//! koon-dock: floating, centred application dock on the bottom edge.
//!
//! Shows pinned apps followed by running apps that are not pinned (after a
//! thin divider), plus an "all apps" button that opens `koon-launcher`.
//!
//! * Icons grow gently in a wave that follows the pointer and settle when it
//!   leaves; a name bubble above the hovered icon glides from icon to icon.
//! * Running apps show a dot, the focused one a pill.
//! * Left click focuses, cycles, minimises or launches; middle click opens
//!   a new window; right click opens a small menu: New Window, Pin / Unpin
//!   (saved to `~/.config/koon-shell/dock-pins.json` by
//!   `koon_core::dock_pins`), Close.
//! * Optional intelli-hide (`[dock].intelli_hide`): the dock slides off the
//!   screen while a window overlaps its card and comes back when the
//!   pointer touches the bottom 2 px of the screen.
//!
//! The layer surface is taller and wider than the card so the bubble and
//! the menu fit; an input region limits pointer input to what is
//! interactive. [`layout`] holds all the numbers.
//!
//! The dock redraws only when something it shows changes: window titles are
//! filtered out before they reach it, and the window only asks for frames
//! while something moves.

mod layout;
mod strings;

use std::cell::RefCell;
use std::collections::HashMap;
use std::error::Error;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use koon_core::config::Config;
use koon_core::desktop::{self, DesktopEntry};
use koon_core::dock_pins;
use koon_core::look::{self, Look as ShellLook};
use koon_core::pictures::{self, Pixels, Scalable};
use koon_core::toplevel::{self, Toplevel, ToplevelControl, ToplevelEvent};
use koon_core::ui::{self, Popover, refreshed, truncate};
use koon_m3::{Dispatch, Program, Task, sync_keyed};
use koon_wayland::{Anchor, InputRegion, LayerOptions, LayerWindow, Length, Rect, Shell};
use slint::{ComponentHandle, Model, ModelRc, PlatformError, VecModel};
use tokio::sync::watch;
use wayland_client::Connection;

use layout::{
    BOTTOM_GAP, CELL_PAD, Input, Layout, MENU_GAP, MENU_WIDTH, TIP_GAP, TIP_HEIGHT, falloff,
};

slint::include_modules!();
koon_core::ui_bindings!();

/// The longest name shown.
const TIP_MAX_CHARS: usize = 24;
/// Delay before the dock slides away once it is no longer in use.
const HIDE_DELAY: Duration = Duration::from_millis(700);
/// Suppress duplicate dock clicks during the workspace transition.
const MINIMIZE_TIME: Duration = Duration::from_millis(320);

fn main() -> Result<(), Box<dyn Error>> {
    koon_core::init_logging();
    ui::run(|shell, dispatch| {
        shell.refuse_clipboard();
        let (mut dock, task) = Dock::new(shell.connection());
        dock.room = narrowest(shell);
        let (send, screens) = (dispatch.clone(), shell.clone());
        shell.on_outputs_changed(move || send.send(Message::Room(narrowest(&screens))));
        let options = LayerOptions {
            anchor: Anchor::BOTTOM,
            ..LayerOptions::new("koon-dock")
        };
        let window = shell.layer(options, || dock_window(&dock, &dispatch))?;
        let send = dispatch.clone();
        window.on_placed(move || send.send(Message::Placed));
        window.on_closed(move || dispatch.send(Message::Lost));
        let (card, changes) = watch::channel(None);
        let overlap = Task::run(
            koon_core::hyprland::overlap::stream(changes),
            Message::Overlap,
        );
        let mut surface = Surface {
            card,
            moved: false,
            dock,
            window,
            places: Vec::new(),
        };
        surface.sync();

        Ok((surface, Task::batch([task, overlap])))
    })?;
    Err(koon_core::outputs::surface_lost())
}

/// The width of the narrowest screen, in logical pixels. The compositor puts
/// the dock on the screen in use and doesn't say which one that is.
fn narrowest(shell: &Shell) -> Option<f32> {
    let widths = shell.outputs().into_iter().map(|o| o.size.0);
    widths.filter(|w| *w > 0).min().map(|w| w as f32)
}

/// The dock on its layer surface.
struct Surface {
    dock: Dock,
    window: LayerWindow<DockWindow>,
    /// Where the compositor thinks the icon of each window is.
    places: Vec<(u32, Rect)>,
    /// The resting card in surface coordinates, even while hidden.
    card: watch::Sender<Option<Rect>>,
    moved: bool,
}

impl Program for Surface {
    type Message = Message;

    fn update(&mut self, message: Message) -> Task<Message> {
        if matches!(message, Message::Placed) {
            // The places were relative to where the surface was.
            self.places.clear();
        }
        self.moved |= matches!(message, Message::Placed | Message::Room(_));
        self.dock.update(message)
    }

    fn sync(&mut self) {
        let dock = &self.dock;
        let enabled = dock.config.impulse.enabled("dock.enable") && !dock.config.impulse.waffle();
        if !enabled {
            if self.window.is_shown() {
                let _ = self.window.hide();
            }
            return;
        }
        let layout = dock.layout();
        // The surface can move on the output without changing the local card.
        let card = (dock.placed && dock.config.dock.intelli_hide)
            .then(|| layout.region(Input::Card { gap: false }));
        if (self.moved && card.is_some()) || *self.card.borrow() != card {
            self.card.send_replace(card);
        }
        self.moved = false;
        self.window.update(|options| {
            let (width, height) = layout.surface();
            options.width = Length::Px(width as u32);
            options.height = Length::Px(height as u32);
            options.exclusive_zone = dock.exclusive_zone();
            let input = dock.input();
            let mut region = layout.region(input);
            if input == Input::Strip {
                let strip = dock
                    .config
                    .impulse
                    .number("dock.hoverRegionHeight")
                    .clamp(1., 20.) as i32;
                region.y += region.height - strip;
                region.height = strip;
            }
            options.input = InputRegion::Only(vec![region]);
        });
        dock.sync(&self.window);
        if !self.window.is_shown()
            && let Err(err) = self.window.show()
        {
            log::error!("Dock: {err}");
        }
        self.send_places();
    }
}

impl Surface {
    /// Windows are minimised into their icon and come back out of it. Costs
    /// nothing while neither the icons nor the surface move.
    fn send_places(&mut self) {
        let Some(control) = self.dock.control.as_ref().filter(|_| self.dock.placed) else {
            return;
        };
        let places = self.dock.places();
        if places == self.places {
            return;
        }
        let Some(surface) = self.window.surface() else {
            return;
        };
        for place in places.iter().filter(|p| !self.places.contains(p)) {
            control.set_rectangle(place.0, &surface, place.1);
        }
        self.places = places;
    }
}

/// What a dock slot represents.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum AppKey {
    /// An installed application (index into `Dock::entries`).
    Entry(usize),
    /// A running window with no matching `.desktop` file.
    Orphan(String),
}

/// One rendered slot.
#[derive(Debug, Clone)]
struct Item {
    key: AppKey,
    /// The same number for the same key as long as the dock runs.
    id: i32,
    windows: Vec<Toplevel>,
}

impl Item {
    fn active(&self) -> bool {
        self.windows.iter().any(|w| w.activated)
    }
}

/// What a click on the icon of an app with windows does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Click {
    Activate(u32),
    Minimize(u32),
    /// Nothing: the window is still on its way from the last click.
    Ignore,
}

/// Entries of the right-click menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MenuAction {
    NewWindow,
    Pin,
    Unpin,
    Close,
}

impl MenuAction {
    fn label(self, windows: usize) -> &'static str {
        match self {
            MenuAction::NewWindow => strings::NEW_WINDOW,
            MenuAction::Pin => strings::PIN,
            MenuAction::Unpin => strings::UNPIN,
            MenuAction::Close if windows > 1 => strings::CLOSE_ALL,
            MenuAction::Close => strings::CLOSE,
        }
    }
}

/// The context menu of an icon; it stays while the menu closes.
struct Menu {
    id: i32,
    /// Left edge in the surface.
    x: f32,
    actions: Vec<MenuAction>,
    windows: usize,
}

/// The icons of the apps by their number, for the window. The numbers are not
/// used again, so a new picture is seen.
#[derive(Default)]
struct Pictures {
    all: RefCell<HashMap<i32, Scalable>>,
}

/// The icon with this name, as large as it gets on a sharp screen.
fn draw_icon(name: &str, icon_size: u16) -> Option<Pixels> {
    pictures::icon(name, (f32::from(icon_size) * 1.16).ceil() as u32 * 2)
}

/// The pins file, or `[dock].pinned` with its alternatives resolved
/// against the installed entries.
fn load_pins(config: &Config, entries: &[DesktopEntry]) -> Vec<String> {
    dock_pins::choose(
        if config.impulse.changed("dock.pinnedApps") {
            None
        } else {
            dock_pins::load()
        },
        &config.dock.pinned,
        |id| entries.iter().any(|e| e.id == id),
    )
}

#[derive(Debug, Clone)]
enum Message {
    Look(Box<ShellLook>),
    Toplevel(ToplevelEvent),
    /// Click on the slot with this number.
    Pressed(i32),
    /// Middle click.
    NewWindow(i32),
    ContextMenu(i32),
    /// The n-th entry of the menu.
    Menu(usize),
    /// The menu has closed.
    MenuGone,
    /// Click on the surface outside any button.
    Backdrop,
    /// The pointer came onto the surface or left it.
    Hover(bool),
    /// Where the pointer is inside the card.
    Pointer(Option<f32>),
    /// None when the compositor cannot report positions.
    Overlap(Option<bool>),
    HideNow(u64),
    PinsSaved(Result<(), String>),
    OpenLauncher,
    /// The icons that were missing, for this icon size.
    Icons(u16, Vec<(AppKey, Option<Pixels>)>),
    /// `org.koon.Shell.ReloadConfig` (koon-settings saved something).
    ReloadConfig,
    /// The screens changed; the width there is now.
    Room(Option<f32>),
    /// The surface is on the screen, or got another place there.
    Placed,
    /// The compositor took the surface away, for example with its screen.
    Lost,
}

struct Dock {
    config: Config,
    /// How wide the dock can be, if that is known.
    room: Option<f32>,
    look: ShellLook,
    entries: Arc<Vec<DesktopEntry>>,
    /// Pinned desktop ids (pins file or `shell.toml`), including ones that
    /// are not installed, so saving never drops them.
    pin_ids: Vec<String>,
    /// Installed pinned apps (indices into `entries`), in order.
    pinned: Vec<usize>,
    /// Open windows. Their titles are not kept up to date.
    windows: Arc<Vec<Toplevel>>,
    /// The surface is on the screen.
    placed: bool,
    /// Pinned apps first, then running apps in window order.
    items: Vec<Item>,
    control: Option<ToplevelControl>,
    /// The window last minimised or restored from here, and when.
    toggled: Option<(u32, Instant)>,
    ids: HashMap<AppKey, i32>,
    /// The number of each app's icon in `pictures`: 0 if it has none, -1 while
    /// it is read.
    icons: HashMap<AppKey, i32>,
    pictures: Rc<Pictures>,
    last_picture: i32,
    /// How often each app was started from here.
    launches: HashMap<AppKey, i32>,
    /// Pointer x inside the card, while it is over the card.
    cursor_x: Option<f32>,
    /// Pointer is somewhere on the surface.
    pointer_inside: bool,
    menu: Option<Menu>,
    menu_state: Popover,
    /// Intelli-hide: slid away, and a generation counter that cancels pending
    /// delayed hides.
    hidden: bool,
    hide_generation: u64,
    hide_pending: bool,
    overlap: Option<bool>,
}

impl Dock {
    /// `connection` is the one of the dock's surface.
    fn new(connection: Connection) -> (Self, Task<Message>) {
        let config = Config::load();
        let entries = desktop::load_all();
        let pins = load_pins(&config, &entries);
        let mut dock = Dock::with(config, entries, pins);
        if dock.pinned.is_empty() {
            log::info!("no pinned apps installed; right-click an app to pin it");
        }
        // It appears with its icons. Those of other windows come later.
        let size = dock.config.dock.icon_size;
        let names = dock.missing_icons().into_iter();
        let icons = names.map(|(key, name)| (key, draw_icon(&name, size)));
        dock.add_icons(icons.collect());
        let tasks = [
            Task::run(toplevel::states_stream_on(connection), Message::Toplevel),
            Task::run(look::stream(), |look| Message::Look(Box::new(look))),
            Task::run(koon_core::dbus::shell::reload_stream(), |()| {
                Message::ReloadConfig
            }),
        ];
        (dock, Task::batch(tasks))
    }

    fn with(config: Config, entries: Vec<DesktopEntry>, pin_ids: Vec<String>) -> Self {
        let mut dock = Dock {
            config,
            room: None,
            look: ShellLook::load(),
            entries: Arc::new(entries),
            pin_ids,
            pinned: Vec::new(),
            windows: Arc::default(),
            placed: false,
            items: Vec::new(),
            control: None,
            toggled: None,
            ids: HashMap::new(),
            icons: HashMap::new(),
            pictures: Rc::default(),
            last_picture: 0,
            launches: HashMap::new(),
            cursor_x: None,
            pointer_inside: false,
            menu: None,
            menu_state: Popover::Closed,
            hidden: false,
            hide_generation: 0,
            hide_pending: false,
            overlap: None,
        };
        dock.resolve_pins();
        dock.collect_items();
        dock
    }

    // -----------------------------------------------------------------------
    // Model
    // -----------------------------------------------------------------------

    /// Rebuild the slots after the pins or the windows changed.
    fn sync_items(&mut self) -> Task<Message> {
        self.collect_items();
        self.read_icons()
    }

    /// Map `pin_ids` to installed entries (first match, no duplicates).
    fn resolve_pins(&mut self) {
        let mut pinned = Vec::new();
        for id in &self.pin_ids {
            if let Some(idx) = self.entries.iter().position(|e| &e.id == id)
                && !pinned.contains(&idx)
            {
                pinned.push(idx);
            }
        }
        self.pinned = pinned;
    }

    /// Pinned apps first, then running apps in window order.
    fn collect_items(&mut self) {
        let mut apps: Vec<(AppKey, Vec<Toplevel>)> = Vec::new();
        for &idx in &self.pinned {
            apps.push((AppKey::Entry(idx), Vec::new()));
        }
        for window in self.windows.iter() {
            let key = self.key_for_window(window);
            match apps.iter_mut().find(|(k, _)| *k == key) {
                Some((_, windows)) => windows.push(window.clone()),
                None => apps.push((key, vec![window.clone()])),
            }
        }
        let ids = &mut self.ids;
        let item = |(key, windows): (AppKey, _)| {
            let next = ids.len() as i32;
            let id = *ids.entry(key.clone()).or_insert(next);
            Item { key, id, windows }
        };
        self.items = apps.into_iter().map(item).collect();
    }

    fn key_for_window(&self, window: &Toplevel) -> AppKey {
        // Prefer pinned entries so a pinned app's windows land on its icon.
        self.pinned
            .iter()
            .copied()
            .find(|&i| self.entries[i].matches_app_id(&window.app_id))
            .or_else(|| {
                self.entries
                    .iter()
                    .position(|e| e.matches_app_id(&window.app_id))
            })
            .map(AppKey::Entry)
            .unwrap_or_else(|| AppKey::Orphan(window.app_id.clone()))
    }

    fn item(&self, id: i32) -> Option<&Item> {
        self.items.iter().find(|i| i.id == id)
    }

    fn name_of(&self, key: &AppKey) -> String {
        let name = match key {
            AppKey::Entry(i) => self.entries[*i].name.as_str(),
            AppKey::Orphan(app_id) => app_id.as_str(),
        };
        truncate(name, TIP_MAX_CHARS)
    }

    /// The apps whose icon is not known yet, with its name.
    fn missing_icons(&self) -> Vec<(AppKey, String)> {
        let missing = |i: &&Item| !self.icons.contains_key(&i.key);
        let name = |key: &AppKey| match key {
            AppKey::Entry(i) => self.entries[*i].icon.clone().unwrap_or_default(),
            AppKey::Orphan(app_id) => app_id.clone(),
        };
        let items = self.items.iter().filter(missing);
        items.map(|i| (i.key.clone(), name(&i.key))).collect()
    }

    /// Reads the icons of new slots.
    fn read_icons(&mut self) -> Task<Message> {
        let names = self.missing_icons();
        if names.is_empty() {
            return Task::none();
        }
        for (key, _) in &names {
            self.icons.insert(key.clone(), -1);
        }
        let size = self.config.dock.icon_size;
        let read = async move {
            let draw = move |(key, name): (AppKey, String)| (key, draw_icon(&name, size));
            let all = move || names.into_iter().map(draw).collect();
            tokio::task::spawn_blocking(all).await.unwrap_or_default()
        };
        Task::perform(read, move |icons| Message::Icons(size, icons))
    }

    fn add_icons(&mut self, icons: Vec<(AppKey, Option<Pixels>)>) {
        for (key, icon) in icons {
            let mut number = 0;
            if let Some(icon) = icon {
                self.last_picture += 1;
                number = self.last_picture;
                let mut all = self.pictures.all.borrow_mut();
                all.insert(number, Scalable::new(&icon));
            }
            self.icons.insert(key, number);
        }
    }

    // -----------------------------------------------------------------------
    // Geometry
    // -----------------------------------------------------------------------

    fn layout(&self) -> Layout {
        let layout = Layout {
            icon: f32::from(self.config.dock.icon_size),
            screen: None,
            pinned: self.pinned.len(),
            slots: self.items.len(),
        };
        self.room.map_or(layout, |width| layout.fitted(width))
    }

    /// Where the icon of each window is in the surface. The wave under the
    /// pointer is left out: it would move all of them all the time.
    fn places(&self) -> Vec<(u32, Rect)> {
        let layout = self.layout();
        let slots = self.items.iter().enumerate();
        slots
            .flat_map(|(pos, item)| {
                let area = layout.icon_area(pos);
                item.windows.iter().map(move |w| (w.id, area))
            })
            .collect()
    }

    fn exclusive_zone(&self) -> i32 {
        if self.config.dock.exclusive && !self.config.dock.intelli_hide {
            self.layout().exclusive_zone().ceil() as i32
        } else {
            0
        }
    }

    /// What takes pointer input.
    fn input(&self) -> Input {
        if self.menu_state.is_open() {
            Input::Surface
        } else if self.hidden {
            Input::Strip
        } else {
            Input::Card {
                gap: self.config.dock.intelli_hide,
            }
        }
    }

    /// The slot whose name is shown: the one under the pointer, unless there
    /// is a menu.
    fn tip(&self) -> Option<usize> {
        let quiet = self.hidden || self.menu_state.is_shown();
        self.cursor_x
            .filter(|_| !quiet)
            .and_then(|x| self.layout().slot_at(x))
    }

    // -----------------------------------------------------------------------
    // Intelli-hide
    // -----------------------------------------------------------------------

    /// Only fall back to the focused window's flags without Hyprland geometry.
    fn covered(&self) -> bool {
        if let Some(covered) = self.overlap {
            return covered;
        }
        self.windows
            .iter()
            .any(|w| w.activated && !w.minimized && (w.maximized || w.fullscreen))
    }

    fn engaged(&self) -> bool {
        self.pointer_inside || self.cursor_x.is_some() || self.menu_state.is_open()
    }

    /// Schedule a hide or reveal according to the current state.
    fn sync_visibility(&mut self) -> Task<Message> {
        if self.config.dock.intelli_hide && self.covered() && !self.engaged() {
            // Focus changes during an overlap must not restart the delay.
            if self.hidden || self.hide_pending {
                return Task::none();
            }
            self.hide_generation += 1;
            self.hide_pending = true;
            let generation = self.hide_generation;
            Task::after(HIDE_DELAY, Message::HideNow(generation))
        } else {
            // Cancel a pending hide.
            self.hide_generation += 1;
            self.hide_pending = false;
            self.hidden = false;
            Task::none()
        }
    }

    // -----------------------------------------------------------------------
    // Context menu
    // -----------------------------------------------------------------------

    fn open_menu(&mut self, id: i32) {
        let Some(pos) = self.items.iter().position(|i| i.id == id) else {
            return;
        };
        let item = &self.items[pos];
        let windows = item.windows.len();
        let mut actions = Vec::new();
        if let AppKey::Entry(idx) = &item.key {
            actions.push(MenuAction::NewWindow);
            actions.push(if self.pinned.contains(idx) {
                MenuAction::Unpin
            } else {
                MenuAction::Pin
            });
        }
        if windows > 0 {
            actions.push(MenuAction::Close);
        }
        if actions.is_empty() {
            return;
        }
        self.menu = Some(Menu {
            id,
            x: self.layout().menu_x(pos),
            actions,
            windows,
        });
        self.menu_state.open();
    }

    fn close_menu(&mut self) -> Task<Message> {
        if !self.menu_state.is_open() {
            return Task::none();
        }
        let close = self.menu_state.close(self.look.pace, Message::MenuGone);
        Task::batch([close, self.sync_visibility()])
    }

    fn run_menu_action(&mut self, index: usize) -> Task<Message> {
        let menu = self.menu.as_ref().filter(|_| self.menu_state.is_open());
        let action = menu.and_then(|m| Some((m.id, *m.actions.get(index)?)));
        let Some((id, action)) = action else {
            return Task::none();
        };
        let mut tasks = vec![self.close_menu()];
        let Some(Item { key, windows, .. }) = self.item(id).cloned() else {
            return Task::batch(tasks);
        };
        match (action, &key) {
            (MenuAction::NewWindow, _) => self.launch(&key),
            (MenuAction::Pin, AppKey::Entry(idx)) => {
                let id = self.entries[*idx].id.clone();
                if !self.pin_ids.contains(&id) {
                    self.pin_ids.push(id);
                }
                tasks.push(self.pins_changed());
            }
            (MenuAction::Unpin, AppKey::Entry(idx)) => {
                let id = &self.entries[*idx].id;
                self.pin_ids.retain(|p| p != id);
                tasks.push(self.pins_changed());
            }
            (MenuAction::Close, _) => {
                if let Some(control) = &self.control {
                    for window in &windows {
                        control.close(window.id);
                    }
                }
            }
            _ => {}
        }
        Task::batch(tasks)
    }

    /// Start a new instance of an installed app.
    fn launch(&mut self, key: &AppKey) {
        let AppKey::Entry(idx) = key else {
            return;
        };
        let entry = &self.entries[*idx];
        match koon_core::launch::launch_entry(entry, &self.config.terminal) {
            Ok(()) => *self.launches.entry(key.clone()).or_default() += 1,
            Err(err) => log::error!("failed to launch {}: {err}", entry.id),
        }
    }

    /// Apply a reloaded `shell.toml` (and pins file): icon size,
    /// magnification, intelli-hide, exclusive zone, pins.
    fn reload_config(&mut self) -> Task<Message> {
        log::info!("reloading config");
        let config = Config::load();
        if config.dock.icon_size != self.config.dock.icon_size {
            // Icons are drawn for the configured size.
            self.icons.clear();
            self.pictures.all.borrow_mut().clear();
        }
        self.pin_ids = load_pins(&config, &self.entries);
        self.config = config;
        self.resolve_pins();
        let icons = self.sync_items();
        if !self.config.dock.intelli_hide {
            self.overlap = None;
        }
        Task::batch([icons, self.sync_visibility()])
    }

    /// Re-layout after a pin change and save the pins in the background.
    fn pins_changed(&mut self) -> Task<Message> {
        self.resolve_pins();
        let icons = self.sync_items();
        let pins = self.pin_ids.clone();
        let save = Task::perform(
            async move {
                match tokio::task::spawn_blocking(move || dock_pins::save(&pins)).await {
                    Ok(Ok(())) => Ok(()),
                    Ok(Err(err)) => Err(err.to_string()),
                    Err(err) => Err(err.to_string()),
                }
            },
            Message::PinsSaved,
        );
        Task::batch([icons, save])
    }

    // -----------------------------------------------------------------------
    // Update
    // -----------------------------------------------------------------------

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Look(look) => {
                self.look = *look;
                Task::none()
            }
            Message::Toplevel(ToplevelEvent::Ready(control)) => {
                self.control = Some(control);
                Task::none()
            }
            Message::Toplevel(ToplevelEvent::Changed(windows)) => {
                self.windows = windows;
                let icons = self.sync_items();
                Task::batch([icons, self.sync_visibility()])
            }
            Message::Toplevel(ToplevelEvent::Unavailable(reason)) => {
                log::warn!("running-app indicators disabled: {reason}");
                Task::none()
            }
            Message::Pressed(id) => {
                let close = self.close_menu();
                if let Some(item) = self.item(id).cloned()
                    && !self.activate(&item.windows)
                {
                    self.launch(&item.key);
                }
                close
            }
            Message::NewWindow(id) => {
                let close = self.close_menu();
                if let Some(item) = self.item(id).cloned() {
                    self.launch(&item.key);
                }
                close
            }
            Message::ContextMenu(id) => {
                if self.hidden {
                    return Task::none();
                }
                let open = self.menu_state.is_open();
                if open && self.menu.as_ref().is_some_and(|m| m.id == id) {
                    return self.close_menu();
                }
                self.open_menu(id);
                Task::none()
            }
            Message::Menu(index) => self.run_menu_action(index),
            Message::MenuGone => {
                self.menu_state.gone();
                Task::none()
            }
            Message::Backdrop => self.close_menu(),
            Message::Hover(true) => {
                // While hidden only the bottom strip takes input, so the
                // pointer touched the screen edge.
                self.pointer_inside = true;
                self.sync_visibility()
            }
            Message::Hover(false) => {
                self.pointer_inside = false;
                self.cursor_x = None;
                let close = self.close_menu();
                Task::batch([close, self.sync_visibility()])
            }
            Message::Pointer(x) => {
                self.cursor_x = x;
                Task::none()
            }
            Message::Overlap(covered) => {
                self.overlap = covered.filter(|_| self.config.dock.intelli_hide);
                self.sync_visibility()
            }
            Message::HideNow(generation) => {
                if generation != self.hide_generation {
                    return Task::none();
                }
                self.hide_pending = false;
                if self.config.dock.intelli_hide && self.covered() && !self.engaged() {
                    self.hidden = true;
                    self.cursor_x = None;
                }
                Task::none()
            }
            Message::PinsSaved(result) => {
                if let Err(err) = result {
                    log::error!("cannot save {}: {err}", dock_pins::path().display());
                }
                Task::none()
            }
            Message::Icons(size, icons) => {
                if size == self.config.dock.icon_size {
                    self.add_icons(icons);
                }
                Task::none()
            }
            Message::ReloadConfig => self.reload_config(),
            Message::OpenLauncher => {
                if let Err(err) = koon_core::launch::spawn_shell("koon-launcher", None) {
                    log::error!("cannot start koon-launcher: {err}");
                }
                Task::none()
            }
            Message::Room(room) => {
                self.room = room;
                Task::none()
            }
            Message::Placed => {
                self.placed = true;
                Task::none()
            }
            Message::Lost => Task::exit(),
        }
    }

    /// Focus, cycle or minimise the app's windows. `false` if it has none.
    fn activate(&mut self, windows: &[Toplevel]) -> bool {
        if self.control.is_none() || windows.is_empty() {
            return false;
        }
        let click = self.click(windows, Instant::now());
        if let Some(control) = &self.control {
            match click {
                Click::Activate(id) => control.activate(id),
                Click::Minimize(id) => control.minimize(id),
                Click::Ignore => {}
            }
        }
        true
    }

    /// `windows` are those of one app, at least one.
    fn click(&mut self, windows: &[Toplevel], now: Instant) -> Click {
        let (window, click) = match windows.iter().position(|w| w.activated) {
            // A single focused window: minimise it (macOS/Windows behaviour).
            Some(0) if windows.len() == 1 => (&windows[0], Click::Minimize(windows[0].id)),
            // Several windows: cycle to the next one.
            Some(pos) => {
                let next = &windows[(pos + 1) % windows.len()];
                (next, Click::Activate(next.id))
            }
            None => (&windows[0], Click::Activate(windows[0].id)),
        };
        if window.minimized || matches!(click, Click::Minimize(_)) {
            // A double click, or one after the other, would turn the window
            // round half-way each time, which looks like flicker.
            let moving = |(id, since)| id == window.id && now < since + MINIMIZE_TIME;
            if self.toggled.is_some_and(moving) {
                return Click::Ignore;
            }
            self.toggled = Some((window.id, now));
        }
        click
    }

    // -----------------------------------------------------------------------
    // View
    // -----------------------------------------------------------------------

    fn sync(&self, ui: &DockWindow) {
        apply_look(ui, &self.look);
        let layout = self.layout();
        let sizes = ui.global::<DockSizes>();
        ui.set_monochrome(self.config.impulse.enabled("dock.monochromeIcons"));
        sizes.set_icon(layout.icon);
        sizes.set_card_x(layout.card_x());
        sizes.set_card_width(layout.card_width());
        sizes.set_card_height(layout.card_height());
        sizes.set_pitch(layout.pitch());
        sizes.set_magnification(self.config.dock.magnification);
        let of = |map: &HashMap<AppKey, i32>, item: &Item| map.get(&item.key).copied();
        let slot = |(pos, item): (usize, &Item)| Slot {
            key: item.id,
            name: self.name_of(&item.key).into(),
            picture: of(&self.icons, item).unwrap_or(-1),
            x: layout.slot_x(pos),
            running: !item.windows.is_empty(),
            focused: item.active(),
            launches: of(&self.launches, item).unwrap_or(0),
        };
        let slots = self.items.iter().enumerate().map(slot).collect();
        if let Some(model) = ui.get_slots().as_any().downcast_ref::<VecModel<Slot>>() {
            sync_keyed(model, slots, |s| s.key);
        }
        ui.set_dividers(refreshed(ui.get_dividers(), layout.dividers()));
        ui.set_apps_x(layout.slot_x(layout.slots));
        ui.set_hidden(self.hidden);
        let tip = self.tip();
        ui.set_tip_shown(tip.is_some());
        if let Some(pos) = tip {
            let name = self.items.get(pos).map(|item| self.name_of(&item.key));
            ui.set_tip(name.unwrap_or_else(|| strings::APPS.into()).into());
            ui.set_tip_x(layout.card_x() + layout.center(pos));
        }
        ui.set_menu_open(self.menu_state.is_open());
        if let Some(menu) = &self.menu {
            ui.set_menu_x(menu.x);
            let action = |action: &MenuAction| Action {
                text: action.label(menu.windows).into(),
                danger: *action == MenuAction::Close,
            };
            let actions = menu.actions.iter().map(action).collect();
            ui.set_menu(refreshed(ui.get_menu(), actions));
        }
    }
}

fn dock_window(dock: &Dock, dispatch: &Dispatch<Message>) -> Result<DockWindow, PlatformError> {
    let ui = DockWindow::new()?;
    let sizes = ui.global::<DockSizes>();
    sizes.set_gap(BOTTOM_GAP);
    sizes.set_cell_pad(CELL_PAD);
    sizes.set_tip_height(TIP_HEIGHT);
    sizes.set_tip_gap(TIP_GAP);
    sizes.set_menu_width(MENU_WIDTH);
    sizes.set_menu_gap(MENU_GAP);
    sizes.on_falloff(falloff);
    let pictures = dock.pictures.clone();
    sizes.on_picture(move |id, pixels| {
        let all = pictures.all.borrow();
        all.get(&id)
            .map_or_else(slint::Image::default, |icon| icon.at(pixels as f32, 1.0))
    });
    ui.set_apps(strings::APPS.into());
    ui.set_slots(ModelRc::new(VecModel::default()));
    let send = dispatch.clone();
    ui.on_hover(move |inside| send.send(Message::Hover(inside)));
    let send = dispatch.clone();
    ui.on_pointer(move |x| send.send(Message::Pointer(Some(x))));
    let send = dispatch.clone();
    ui.on_pointer_left(move || send.send(Message::Pointer(None)));
    let send = dispatch.clone();
    ui.on_clicked(move |id| send.send(Message::Pressed(id)));
    let send = dispatch.clone();
    ui.on_middle_clicked(move |id| send.send(Message::NewWindow(id)));
    let send = dispatch.clone();
    ui.on_show_menu(move |id| send.send(Message::ContextMenu(id)));
    let send = dispatch.clone();
    ui.on_act(move |index| send.send(Message::Menu(index as usize)));
    let send = dispatch.clone();
    ui.on_show_apps(move || send.send(Message::OpenLauncher));
    let send = dispatch.clone();
    ui.on_beside(move || send.send(Message::Backdrop));
    Ok(ui)
}

#[cfg(test)]
mod tests {
    use koon_m3::App;
    use koon_m3::testing::Ui;
    use koon_theme::testing::settle;
    use slint::platform::{PointerEventButton, WindowEvent};
    use slint::{LogicalPosition, LogicalSize};

    use super::*;

    impl App for Dock {
        type Message = Message;
        type Window = DockWindow;

        fn update(&mut self, message: Message) -> Task<Message> {
            self.update(message)
        }

        fn sync(&self, ui: &DockWindow) {
            self.sync(ui);
        }
    }

    /// Two pinned apps, of three.
    fn dock() -> Dock {
        let entry = |name: &str| DesktopEntry {
            id: format!("{}.desktop", name.to_lowercase()),
            name: name.into(),
            ..DesktopEntry::default()
        };
        let entries = ["Files", "Editor", "Terminal"].map(entry).into();
        let pins = ["files.desktop", "gone.desktop", "editor.desktop"].map(String::from);
        let mut config = Config::default();
        config.dock.intelli_hide = false;
        config.dock.magnification = true;
        assert_eq!(config.dock.icon_size, 48);
        let mut dock = Dock::with(config, entries, pins.into());
        let colors = [[210, 120, 60, 255], [90, 150, 90, 255], [120, 90, 160, 255]];
        let icon = |(i, color): (usize, [u8; 4])| {
            let picture = pictures::from_rgba(1, 1, color.into()).unwrap();
            let icon = pictures::rounded(&picture, 98, 98, 22.0);
            (AppKey::Entry(i), Some(icon))
        };
        dock.add_icons(colors.into_iter().enumerate().map(icon).collect());
        dock
    }

    fn window(id: u32, app_id: &str) -> Toplevel {
        Toplevel {
            id,
            app_id: app_id.into(),
            ..Toplevel::default()
        }
    }

    fn windows(windows: &[Toplevel]) -> Message {
        Message::Toplevel(ToplevelEvent::Changed(Arc::new(windows.to_vec())))
    }

    fn ui(dock: Dock) -> Ui<Dock> {
        let ui = Ui::new(dock, |dock, dispatch| dock_window(dock, &dispatch));
        resize(&ui);
        ui
    }

    fn resize(ui: &Ui<Dock>) {
        let (width, height) = ui.app.layout().surface();
        ui.window.window().set_size(LogicalSize::new(width, height));
        settle();
    }

    fn event(ui: &mut Ui<Dock>, event: WindowEvent) {
        let _ = ui.window.window().dispatch_event_with_result(event);
        settle();
        ui.apply_sent();
        settle();
    }

    /// The middle of a cell.
    fn cell(ui: &Ui<Dock>, pos: usize) -> LogicalPosition {
        let layout = ui.app.layout();
        let y = layout.surface().1 - BOTTOM_GAP - layout.card_height() / 2.0;
        LogicalPosition::new(layout.card_x() + layout.center(pos), y)
    }

    fn point_at(ui: &mut Ui<Dock>, pos: usize) {
        let position = cell(ui, pos);
        event(ui, WindowEvent::PointerMoved { position });
    }

    fn press(ui: &mut Ui<Dock>, pos: usize, button: PointerEventButton) {
        let position = cell(ui, pos);
        event(ui, WindowEvent::PointerPressed { position, button });
        event(ui, WindowEvent::PointerReleased { position, button });
    }

    fn shot(ui: &Ui<Dock>, name: &str) {
        let (width, height) = ui.app.layout().surface();
        ui.shot(name, width, height);
    }

    #[test]
    fn running_apps_follow_the_pinned_ones() {
        let mut ui = ui(dock());
        ui.send(windows(&[
            window(1, "terminal"),
            window(2, "editor"),
            window(3, "org.example.Unknown"),
            window(4, "terminal"),
        ]));
        let names: Vec<String> = ui
            .app
            .items
            .iter()
            .map(|i| ui.app.name_of(&i.key))
            .collect();
        assert_eq!(
            names,
            ["Files", "Editor", "Terminal", "org.example.Unknown"]
        );
        assert_eq!(ui.app.items[2].windows.len(), 2);
        for name in names {
            ui.assert_shows(&name);
        }
        assert_eq!(ui.app.icons[&ui.app.items[3].key], -1, "is being read");
        let key = ui.app.items[3].key.clone();
        ui.send(Message::Icons(48, vec![(key.clone(), None)]));
        assert_eq!(ui.app.icons[&key], 0);
        // An app keeps its number while others come and go.
        let id = ui.app.items[2].id;
        ui.send(windows(&[window(4, "terminal")]));
        assert_eq!(ui.app.items[2].id, id);
        ui.send(windows(&[]));
        assert_eq!(ui.app.items.len(), 2);
    }

    #[test]
    fn windows_go_to_the_icon_of_their_app() {
        let mut dock = dock();
        let open = [window(7, "editor"), window(8, "other"), window(9, "editor")];
        let _ = dock.update(windows(&open));
        let layout = dock.layout();
        let mut places = dock.places();
        places.sort_by_key(|p| p.0);
        let area = |pos| layout.icon_area(pos);
        assert_eq!(places, [(7, area(1)), (8, area(2)), (9, area(1))]);

        // The pointer's wave moves no place.
        let _ = dock.update(Message::Pointer(Some(layout.center(1))));
        let mut same = dock.places();
        same.sort_by_key(|p| p.0);
        assert_eq!(same, places);
    }

    #[test]
    fn the_name_of_the_app_under_the_pointer() {
        let mut ui = ui(dock());
        assert_eq!(ui.app.tip(), None);
        point_at(&mut ui, 0);
        assert_eq!(ui.app.tip(), Some(0));
        assert!(ui.app.pointer_inside);
        assert_eq!(ui.window.get_tip(), "Files");
        shot(&ui, "dock-tip");
        point_at(&mut ui, 2);
        assert_eq!(ui.window.get_tip(), strings::APPS);
        assert!(ui.window.get_tip_shown());
        event(&mut ui, WindowEvent::PointerExited);
        assert!(!ui.window.get_tip_shown() && !ui.app.pointer_inside);
    }

    #[test]
    fn the_menu_acts_on_its_app() {
        let mut ui = ui(dock());
        let mut focused = window(1, "terminal");
        focused.activated = true;
        ui.send(windows(&[
            focused,
            window(2, "terminal"),
            window(3, "files"),
        ]));
        resize(&ui);
        point_at(&mut ui, 2);
        press(&mut ui, 2, PointerEventButton::Right);
        assert_eq!(ui.app.input(), Input::Surface);
        assert_eq!(ui.app.tip(), None, "the menu is in its place");
        for entry in [strings::NEW_WINDOW, strings::PIN, strings::CLOSE_ALL] {
            assert!(ui.can_click(entry), "{entry}");
        }
        shot(&ui, "dock-menu");
        // A second click closes it.
        press(&mut ui, 2, PointerEventButton::Right);
        assert!(!ui.app.menu_state.is_open() && ui.app.menu_state.is_shown());
        ui.send(Message::MenuGone);
        assert!(!ui.app.menu_state.is_shown());
        // So does one beside it, and that starts nothing.
        ui.send(Message::ContextMenu(ui.app.items[0].id));
        settle();
        ui.assert_shows(strings::UNPIN);
        let position = LogicalPosition::new(ui.app.layout().surface().0 - 5.0, 5.0);
        let button = PointerEventButton::Left;
        event(&mut ui, WindowEvent::PointerPressed { position, button });
        event(&mut ui, WindowEvent::PointerReleased { position, button });
        assert!(!ui.app.menu_state.is_open());
    }

    #[test]
    fn pins_that_are_not_installed_are_kept() {
        let mut dock = dock();
        assert_eq!(dock.pinned, [0, 1]);
        let _ = dock.update(windows(&[window(1, "terminal")]));
        let act = |dock: &mut Dock, id: i32, action| {
            dock.open_menu(id);
            let actions = &dock.menu.as_ref().unwrap().actions;
            let index = actions.iter().position(|a| *a == action).unwrap();
            // Only the task saves it, and it is not run here.
            let _ = dock.update(Message::Menu(index));
        };
        let terminal = dock.items[2].id;
        act(&mut dock, terminal, MenuAction::Pin);
        assert_eq!(dock.pinned, [0, 1, 2]);
        let files = dock.items[0].id;
        act(&mut dock, files, MenuAction::Unpin);
        assert_eq!(dock.pinned, [1, 2]);
        let kept = ["gone.desktop", "editor.desktop", "terminal.desktop"];
        assert_eq!(dock.pin_ids, kept);
    }

    #[test]
    fn clicks_wait_until_the_window_has_arrived() {
        let mut dock = dock();
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut shown = window(1, "files");
        shown.activated = true;
        let mut away = window(1, "files");
        away.minimized = true;

        assert_eq!(dock.click(&[shown.clone()], at(0)), Click::Minimize(1));
        for ms in [20, 120, 319] {
            assert_eq!(dock.click(&[away.clone()], at(ms)), Click::Ignore, "{ms}");
        }
        assert_eq!(dock.click(&[away.clone()], at(320)), Click::Activate(1));
        assert_eq!(dock.click(&[shown.clone()], at(400)), Click::Ignore);
        assert_eq!(dock.click(&[shown.clone()], at(640)), Click::Minimize(1));

        // Another window does not wait for this one, nor does mere focus.
        let mut other = window(2, "editor");
        other.minimized = true;
        assert_eq!(dock.click(&[other], at(650)), Click::Activate(2));
        let behind = window(2, "editor");
        assert_eq!(dock.click(&[behind], at(660)), Click::Activate(2));
        let next = window(3, "files");
        for ms in [670, 680] {
            let click = dock.click(&[shown.clone(), next.clone()], at(ms));
            assert_eq!(click, Click::Activate(3));
        }
    }

    #[test]
    fn hides_behind_a_window_that_fills_the_screen() {
        let mut dock = dock();
        dock.config.dock.exclusive = true;
        assert_eq!(dock.exclusive_zone(), 80);
        dock.config.dock.intelli_hide = true;
        assert_eq!(dock.exclusive_zone(), 0);
        let mut big = window(1, "files");
        (big.activated, big.maximized) = (true, true);
        let _ = dock.update(windows(&[big.clone()]));
        assert!(!dock.hidden, "only after a while");
        let _ = dock.update(Message::HideNow(dock.hide_generation));
        assert!(dock.hidden);
        assert_eq!(dock.input(), Input::Strip);
        // The pointer at the edge of the screen brings it back.
        let _ = dock.update(Message::Hover(true));
        assert!(!dock.hidden);
        let _ = dock.update(Message::HideNow(dock.hide_generation));
        assert!(!dock.hidden, "it is in use");
        let _ = dock.update(Message::Hover(false));
        let old = dock.hide_generation;
        big.maximized = false;
        let _ = dock.update(windows(&[big]));
        let _ = dock.update(Message::HideNow(old));
        assert!(!dock.hidden, "nothing covers it any more");
    }

    #[test]
    fn an_overlap_survives_focus_changes_but_not_the_pointer_or_a_move_away() {
        let mut dock = dock();
        dock.config.dock.intelli_hide = true;
        let _ = dock.update(Message::Overlap(Some(true)));
        let first = dock.hide_generation;
        let mut small = window(1, "files");
        small.activated = true;
        let _ = dock.update(windows(&[small]));
        assert!(dock.hide_pending && !dock.hidden);
        let _ = dock.update(Message::HideNow(first));
        assert_eq!(dock.input(), Input::Strip);
        let _ = dock.update(Message::Hover(true));
        assert_eq!(dock.input(), Input::Card { gap: true });
        let _ = dock.update(Message::Hover(false));
        let pending = dock.hide_generation;
        let _ = dock.update(Message::Overlap(Some(false)));
        let _ = dock.update(Message::HideNow(pending));
        assert!(!dock.hidden);
    }

    #[test]
    fn geometry_takes_precedence_over_a_maximised_window_elsewhere() {
        let mut dock = dock();
        dock.config.dock.intelli_hide = true;
        let mut big = window(1, "editor");
        (big.activated, big.maximized) = (true, true);
        let _ = dock.update(windows(&[big]));
        let _ = dock.update(Message::Overlap(Some(false)));
        assert!(!dock.covered());
        let _ = dock.update(Message::Overlap(None));
        assert!(dock.covered(), "fall back when the compositor loses IPC");
    }

    #[test]
    fn many_apps_fit_a_small_screen() {
        let mut ui = ui(dock());
        let open: Vec<Toplevel> = (0..20).map(|i| window(i, &format!("app{i}"))).collect();
        ui.send(windows(&open));
        assert!(ui.app.layout().card_width() > 1280.0);
        ui.send(Message::Room(Some(1280.0)));
        resize(&ui);
        let layout = ui.app.layout();
        assert!(layout.card_width() <= 1280.0 && layout.icon < 48.0);
        assert_eq!(
            ui.window.global::<DockSizes>().get_card_height(),
            layout.card_height()
        );
        // The last button is where it is drawn.
        point_at(&mut ui, 22);
        assert_eq!(ui.window.get_tip(), strings::APPS);
        shot(&ui, "dock-crowded");
    }

    #[test]
    fn pictures_of_the_dock() {
        let mut dock = dock();
        dock.config.dock.magnification = false;
        let mut ui = ui(dock);
        let mut focused = window(1, "terminal");
        focused.activated = true;
        ui.send(windows(&[focused, window(2, "editor")]));
        resize(&ui);
        shot(&ui, "dock");
        point_at(&mut ui, 1);
        shot(&ui, "dock-hover");
        ui.app.config.dock.icon_size = 64;
        ui.send(Message::Pointer(None));
        resize(&ui);
        shot(&ui, "dock-large");
    }
}
