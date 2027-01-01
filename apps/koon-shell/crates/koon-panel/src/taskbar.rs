//! The bar of the Waffle family ([`WaffleBarWindow`]): the start menu and the
//! programs in the middle, the state of the computer at the end. A program
//! shows its windows while the pointer rests on it, and has a menu.

use std::time::Duration;

use koon_core::connect;
use koon_core::dbus::network::NetworkStatus;
use koon_core::desktop::DesktopEntry;
use koon_core::finder::Deed;
use koon_core::icons::{glyph, symbolic};
use koon_core::impulse::format_clock;
use koon_core::locale::text;
use koon_core::outputs::Screen;
use koon_core::previews::{self, Previews, Style, Target, Window};
use koon_core::shelf::{App, Shelf};
use koon_core::ui::{Popover, refreshed, truncate};
use koon_m3::{Dispatch, Task};
use koon_wayland::{Layer, LayerOptions, LayerWindow, OutputChoice, Shell};
use slint::{ComponentHandle, Image, PlatformError};

use crate::bar::{Edge, Place};
use crate::views::{self, View};
use crate::{
    BarMenuWindow, Glyph, Message, Panel, PopItem, TaskItem, TaskPreviewWindow, TaskShot, Tips,
    WaffleBarWindow, WaffleBarWords, apply_look, bar, present_popover,
};

const STYLE: Style = Style {
    most: (200., 110.),
    least: 80.,
    inset: 5.,
    padding: 4.,
    corner: 4.,
    delay: Duration::from_millis(400),
};
/// Of the surface of a menu.
const MENU: u32 = 300;
/// The longest name of something.
const LONGEST: usize = 48;

#[derive(Debug, Clone)]
pub enum Event {
    /// The pointer is on a program of a screen, or left it.
    Over(Place, i32, bool),
    Clicked(Place, i32),
    Again(i32),
    Menu(Place, i32),
    StartMenu(Place),
    Picked(usize),
    MenuGone,
    Preview(previews::Event),
}

/// What a row of a menu does.
#[derive(Debug, Clone)]
enum Action {
    /// What this option says.
    Start(&'static str),
    Settings,
    Files,
    Search,
    Do(Deed),
    Pin(String),
    Close(Vec<u32>),
}

struct Item {
    icon: &'static [u8],
    /// Of a program, instead.
    picture: String,
    label: String,
    parted: bool,
    action: Action,
}

impl Item {
    fn new(icon: &'static [u8], label: &str, action: Action) -> Self {
        Self {
            icon,
            picture: String::new(),
            label: truncate(label, LONGEST),
            parted: false,
            action,
        }
    }
}

pub struct Taskbar {
    shelf: Shelf<DesktopEntry>,
    previews: Previews,
    pub menu: Popover,
    items: Vec<Item>,
    place: Place,
}

impl Default for Taskbar {
    fn default() -> Self {
        Self {
            shelf: Shelf::default(),
            previews: Previews::new(STYLE),
            menu: Popover::default(),
            items: Vec::new(),
            place: Place::default(),
        }
    }
}

impl Taskbar {
    /// Something beside the bar is open.
    pub fn is_busy(&self) -> bool {
        self.menu.is_open() || self.previews.popover.is_open()
    }

    pub fn lost(&mut self) {
        self.menu = Popover::Closed;
        self.previews.popover = Popover::Closed;
    }
}

fn event(event: Event) -> Message {
    Message::Taskbar(event)
}

fn preview(happened: previews::Event) -> Message {
    event(Event::Preview(happened))
}

impl Panel {
    /// Sorts the windows to their programs again.
    pub fn gather_tasks(&mut self) {
        if !self.config.impulse.waffle() {
            return;
        }
        let shelf = &mut self.taskbar.shelf;
        shelf.configure(&self.config.impulse);
        let programs = &self.programs;
        shelf.collect(&programs.library.apps, &programs.pins, &self.windows);
    }

    pub fn close_taskbar(&mut self) -> Task<Message> {
        let pace = self.menu_pace();
        let taskbar = &mut self.taskbar;
        let menu = taskbar.menu.close(pace, event(Event::MenuGone));
        Task::batch([menu, taskbar.previews.close(&self.look, preview)])
    }

    fn target(&self, place: Place, number: i32) -> Target {
        let screens = &self.desktop.screens;
        let screen = screens.iter().find(|s| s.name == place.screen);
        let app = self.taskbar.shelf.app(number);
        Target {
            width: screen.map_or(1280., |s| s.size.0 as f32),
            screen: place.screen,
            app: number,
            classes: app.map(App::classes).unwrap_or_default(),
            middle: place.at,
        }
    }

    /// Starts a program once more.
    fn launch_task(&mut self, number: i32) -> Task<Message> {
        let app = self.taskbar.shelf.app(number);
        match app.and_then(|app| app.entry.as_ref()) {
            Some(entry) => self.do_deed(&Deed::Open(entry.id.clone())),
            None => Task::none(),
        }
    }

    pub fn update_taskbar(&mut self, message: Event) -> Task<Message> {
        match message {
            Event::Over(place, number, inside) => {
                // A menu is not covered by what the pointer passes.
                if inside && (self.taskbar.menu.is_open() || self.views.any_is_open()) {
                    return Task::none();
                }
                let target = self.target(place, number);
                (self.taskbar.previews).point_at(target, inside, preview)
            }
            Event::Clicked(place, number) => {
                let closing = Task::batch([self.close_view(), self.close_popovers()]);
                let Some(app) = self.taskbar.shelf.app(number) else {
                    return closing;
                };
                let next = match &app.windows[..] {
                    [] => self.launch_task(number),
                    [window] => {
                        if let Some(control) = &self.control {
                            control.activate(window.id);
                        }
                        Task::none()
                    }
                    _ => {
                        let target = self.target(place, number);
                        self.taskbar.previews.open(target, preview)
                    }
                };
                Task::batch([closing, next])
            }
            Event::Again(number) => self.launch_task(number),
            Event::Menu(place, number) => {
                let Some(app) = self.taskbar.shelf.app(number) else {
                    return Task::none();
                };
                let items = task_items(app);
                self.open_task_menu(place, items)
            }
            Event::StartMenu(place) => self.open_task_menu(place, start_items()),
            Event::Picked(i) => {
                let items = &self.taskbar.items;
                let action = items.get(i).map(|item| item.action.clone());
                let closing = self.close_taskbar();
                let done = action.map_or_else(Task::none, |action| self.act_on_task(action));
                Task::batch([closing, done])
            }
            Event::MenuGone => {
                self.taskbar.menu.gone();
                if !self.taskbar.menu.is_shown() {
                    self.taskbar.items.clear();
                }
                Task::none()
            }
            Event::Preview(event) => self.taskbar.previews.update(event, &self.look, preview),
        }
    }

    fn open_task_menu(&mut self, place: Place, items: Vec<Item>) -> Task<Message> {
        let open = self.taskbar.menu.is_open() && self.taskbar.place == place;
        let closing = Task::batch([self.close_view(), self.close_popovers()]);
        if open {
            return closing;
        }
        let taskbar = &mut self.taskbar;
        (taskbar.place, taskbar.items) = (place, items);
        taskbar.menu.open();
        closing
    }

    fn act_on_task(&mut self, action: Action) -> Task<Message> {
        match action {
            Action::Start(option) => self.start(self.config.impulse.text(option)),
            Action::Settings => self.start("koon-settings"),
            Action::Files => self.start("xdg-open \"$HOME\""),
            Action::Search => return self.update_view(views::Event::Toggle(View::Start)),
            Action::Do(deed) => return self.do_deed(&deed),
            Action::Pin(id) => return self.toggle_pin(&id),
            Action::Close(windows) => {
                if let Some(control) = &self.control {
                    windows.into_iter().for_each(|id| control.close(id));
                }
            }
        }
        Task::none()
    }

    /// Network, volume and battery, each with what it has to say.
    fn system_glyphs(&self) -> Vec<Glyph> {
        let status = &self.status;
        let item = |icon, tip: String, faint| Glyph {
            icon: glyph(icon),
            text: tip.into(),
            faint,
            ..Glyph::default()
        };
        let online = |name: &str| {
            let access = text("Internet access", "İnternet erişimi");
            format!("{name}\n{access}")
        };
        let mut items = vec![match &status.network {
            Some(NetworkStatus::Wifi { ssid, strength }) => {
                item(symbolic::wifi(*strength), online(ssid), false)
            }
            Some(NetworkStatus::Wired { name } | NetworkStatus::Other { name }) => {
                item(symbolic::ETHERNET, online(name), false)
            }
            _ => {
                let tip = text("Not connected", "Bağlı değil");
                item(symbolic::OFFLINE, tip.into(), true)
            }
        }];
        if let Some(volume) = status.volume {
            let level = if volume.muted {
                text("Muted", "Sessiz").into()
            } else {
                format!("{}%", volume.percent)
            };
            let tip = format!("{}: {level}", text("Speakers", "Hoparlörler"));
            items.push(item(crate::volume_icon(volume.muted), tip, false));
        }
        if let Some(battery) = status.battery {
            let plugged = if battery.charging {
                text(" (plugged in)", " (prize takılı)")
            } else {
                ""
            };
            let name = text("Battery", "Pil");
            let tip = format!("{name}: {}%{plugged}", battery.percent);
            let icon = symbolic::battery(battery.percent, battery.charging);
            items.push(item(icon, tip, false));
        }
        items
    }

    pub fn sync_waffle(&self, ui: &WaffleBarWindow, screen: &Screen) {
        apply_look(ui, &self.look);
        let o = &self.config.impulse;
        let scale = ui.window().scale_factor();
        ui.global::<Tips>().set_screen(screen.name.as_str().into());
        ui.set_bottom(Edge::of(o).far);
        ui.set_left_align(o.enabled("waffles.bar.leftAlignApps"));
        ui.set_center_open(self.views.is_open(View::ActionCenter));
        ui.set_bell_open(self.views.is_open(View::NotificationCenter));
        ui.set_tasks_open(self.views.is_open(View::Overview));
        let (start, searches) = (
            self.views.is_open(View::Start),
            self.views.start.is_searching(),
        );
        ui.set_start_open(start && !searches);
        ui.set_search_open(start && searches);

        let task = |app: &App<DesktopEntry>| TaskItem {
            number: self.taskbar.shelf.number(&app.id),
            name: truncate(app.name(), LONGEST).into(),
            icon: self.programs.icon(app.icon(), 26., scale),
            windows: app.windows.len() as i32,
            active: app.is_active(),
        };
        let tasks = self.taskbar.shelf.apps.iter().map(task).collect();
        ui.set_tasks(refreshed(ui.get_tasks(), tasks));

        ui.set_time(
            self.now
                .format(&self.config.impulse.clock_format())
                .to_string()
                .into(),
        );
        let date = |format: &str| self.now.format_localized(format, self.locale).to_string();
        ui.set_date(date(&format_clock(o.text("time.dateWithYearFormat"))).into());
        ui.set_time_tip(date("%A, %-d %B %Y").into());
        ui.set_silent(self.center.is_some_and(|center| center.dnd));
        ui.set_recording(self.replay || self.recording);
        let (tray, hidden) = self
            .tray
            .icons(16., scale, self.ink("tray.monochromeIcons"), o);
        ui.set_tray(refreshed(ui.get_tray(), tray));
        ui.set_tray_more(!hidden.is_empty());
        ui.set_tray_open(self.bar.takes_clicks());
        ui.set_updates(self.updates_shown() > 0);
        let urgent = o.number("updates.stronglyAdviseUpdateThreshold");
        ui.set_updates_urgent(f64::from(self.updates) > urgent);
        let about = text(
            "Get the latest features and security improvements",
            "En yeni özellikleri ve güvenlik düzeltmelerini al",
        );
        let packages = text("packages", "paket");
        ui.set_updates_tip(format!("{about}\n{} {packages}", self.updates).into());
        ui.set_system(refreshed(ui.get_system(), self.system_glyphs()));
    }

    fn sync_previews(&self, ui: &TaskPreviewWindow) {
        apply_look(ui, &self.look);
        let previews = &self.taskbar.previews;
        let scale = ui.window().scale_factor();
        ui.set_open(previews.popover.is_open());
        ui.set_bottom(Edge::of(&self.config.impulse).far);
        ui.set_close_label(text("Close window", "Pencereyi kapat").into());
        let shot = |(window, picture): &(Window, Image)| TaskShot {
            title: window.title.as_str().into(),
            icon: (self.programs).icon(self.programs.window_icon(&window.class), 16., scale),
            picture: picture.clone(),
            width: previews.wide(window),
            height: window.size.1,
        };
        let shots = previews.windows.iter().map(shot).collect();
        ui.set_shots(refreshed(ui.get_shots(), shots));
    }

    fn sync_task_menu(&self, ui: &BarMenuWindow, along: i32) {
        apply_look(ui, &self.look);
        let taskbar = &self.taskbar;
        let scale = ui.window().scale_factor();
        ui.set_open(taskbar.menu.is_open());
        ui.set_bottom(Edge::of(&self.config.impulse).far);
        ui.set_place(taskbar.place.at - along as f32);
        let row = |item: &Item| PopItem {
            icon: if item.picture.is_empty() {
                glyph(item.icon)
            } else {
                self.programs.icon(&item.picture, 16., scale)
            },
            colourful: !item.picture.is_empty(),
            label: item.label.as_str().into(),
            parted: item.parted,
        };
        let items = taskbar.items.iter().map(row).collect();
        ui.set_items(refreshed(ui.get_items(), items));
    }
}

fn start_items() -> Vec<Item> {
    vec![
        Item::new(
            symbolic::TERMINAL,
            "Terminal",
            Action::Start("apps.terminal"),
        ),
        Item::new(
            symbolic::TASKS,
            text("Task Manager", "Görev Yöneticisi"),
            Action::Start("apps.taskManager"),
        ),
        Item::new(
            symbolic::GEAR,
            text("Settings", "Ayarlar"),
            Action::Settings,
        ),
        Item::new(
            symbolic::FOLDER,
            text("File Explorer", "Dosya Gezgini"),
            Action::Files,
        ),
        Item::new(symbolic::SEARCH, text("Search", "Ara"), Action::Search),
    ]
}

fn task_items(app: &App<DesktopEntry>) -> Vec<Item> {
    let mut items = Vec::new();
    if let Some(entry) = &app.entry {
        for (i, action) in entry.actions.iter().enumerate() {
            let deed = Deed::OpenWith(entry.id.clone(), i);
            items.push(Item::new(symbolic::OPEN, &action.name, Action::Do(deed)));
        }
        let parted = !items.is_empty();
        let open = Action::Do(Deed::Open(entry.id.clone()));
        items.push(Item {
            picture: app.icon().to_owned(),
            parted,
            ..Item::new(symbolic::APPS, app.name(), open)
        });
        let pin = if app.pinned {
            text("Unpin from taskbar", "Görev çubuğundan çıkar")
        } else {
            text("Pin to taskbar", "Görev çubuğuna sabitle")
        };
        items.push(Item::new(symbolic::PIN, pin, Action::Pin(app.id.clone())));
    }
    if !app.windows.is_empty() {
        let close = if app.windows.len() > 1 {
            text("Close all windows", "Tüm pencereleri kapat")
        } else {
            text("Close window", "Pencereyi kapat")
        };
        let windows = app.windows.iter().map(|w| w.id).collect();
        items.push(Item::new(symbolic::CLOSE, close, Action::Close(windows)));
    }
    items
}

pub fn window(dispatch: &Dispatch<Message>) -> Result<WaffleBarWindow, PlatformError> {
    let ui = WaffleBarWindow::new()?;
    ui.set_logo(glyph(symbolic::LOGO));
    ui.set_words(WaffleBarWords {
        widgets: text("Widgets", "Araçlar").into(),
        start: text("Start", "Başlat").into(),
        search: text("Search", "Ara").into(),
        tasks: text("Task View", "Görev Görünümü").into(),
        more_icons: text("Show hidden icons", "Gizli simgeleri göster").into(),
        recording: text("Recording", "Kaydediliyor").into(),
        updates: text("Updates", "Güncellemeler").into(),
    });
    let at = |screen: slint::SharedString, at| Place {
        screen: screen.into(),
        at,
    };
    connect!(ui, dispatch, {
        on_toggle(name) => match View::parse(&name) {
            Some(view) => Message::View(views::Event::Toggle(view)),
            None => Message::Finished,
        },
        on_start_menu(screen, x) => event(Event::StartMenu(at(screen, x))),
        on_task_over(screen, number, x, inside) => event(Event::Over(at(screen, x), number, inside)),
        on_task_clicked(screen, number, x) => event(Event::Clicked(at(screen, x), number)),
        on_task_again(number) => event(Event::Again(number)),
        on_task_menu(screen, number, x) => event(Event::Menu(at(screen, x), number)),
        on_open_recorder() => Message::Recorder,
        on_open_updates() => Message::Update,
        on_scroll_volume(up) => Message::VolumeScroll(up),
        on_tray_pressed(screen, key, button, place) => Message::Bar(bar::Event::Tray {
            screen: screen.into(), key: key.into(), button: button.into(), place,
        }),
        on_tray_more_pressed(screen, x) => Message::Bar(bar::Event::MoreTray(screen.into(), x)),
    });
    let tips = ui.global::<Tips>();
    connect!(tips, dispatch, {
        on_show(screen, text, x, there) => Message::Bar(bar::Event::Tip(at(screen, x), text.into(), there)),
    });
    Ok(ui)
}

fn preview_window(dispatch: &Dispatch<Message>) -> Result<TaskPreviewWindow, PlatformError> {
    let ui = TaskPreviewWindow::new()?;
    connect!(ui, dispatch, {
        on_hover(inside) => preview(previews::Event::Hover(inside)),
        on_clicked(i) => preview(previews::Event::Clicked(i as usize)),
        on_closed(i) => preview(previews::Event::Close(i as usize)),
    });
    Ok(ui)
}

fn menu_window(dispatch: &Dispatch<Message>) -> Result<BarMenuWindow, PlatformError> {
    let ui = BarMenuWindow::new()?;
    connect!(ui, dispatch, {
        on_picked(i) => event(Event::Picked(i as usize)),
        on_leave() => Message::ClosePopovers,
    });
    Ok(ui)
}

/// What comes out of the bar.
pub struct Extras {
    previews: LayerWindow<TaskPreviewWindow>,
    menu: LayerWindow<BarMenuWindow>,
}

impl Extras {
    pub fn new(shell: &Shell, dispatch: &Dispatch<Message>) -> Result<Self, PlatformError> {
        let over = |name| LayerOptions {
            layer: Layer::Overlay,
            exclusive_zone: -1,
            ..LayerOptions::new(name)
        };
        let previews = shell.layer(over("koon-task-preview"), || preview_window(dispatch))?;
        let menu = shell.layer(over("koon-bar-menu"), || menu_window(dispatch))?;
        let send = dispatch.clone();
        let lost = move || send.send(Message::PopoversLost);
        previews.on_closed(lost.clone());
        menu.on_closed(lost);
        Ok(Self { previews, menu })
    }

    pub fn sync(&self, panel: &Panel) {
        let taskbar = &panel.taskbar;
        let at = &taskbar.previews.at;
        if taskbar.previews.popover.is_shown() {
            let place = Place {
                screen: at.screen.clone(),
                at: at.middle,
            };
            let (anchor, mut margin, _) = panel.beside_bar(&place, 0);
            margin.left = taskbar.previews.left(12.) as i32;
            // Its surface reaches down to the bar.
            (margin.top, margin.bottom) = (
                (margin.top - bar::GAP as i32).max(0),
                (margin.bottom - bar::GAP as i32).max(0),
            );
            self.previews.update(|options| {
                (options.anchor, options.margin) = (anchor, margin);
                options.output = OutputChoice::Named(at.screen.clone());
            });
        }
        let sync = |ui: &TaskPreviewWindow| panel.sync_previews(ui);
        present_popover(&self.previews, &taskbar.previews.popover, sync, |_| {});

        let (anchor, margin, along) = panel.beside_bar(&taskbar.place, MENU);
        if taskbar.menu.is_shown() {
            self.menu.update(|options| {
                (options.anchor, options.margin) = (anchor, margin);
                options.output = OutputChoice::Named(taskbar.place.screen.clone());
            });
        }
        let sync = |ui: &BarMenuWindow| panel.sync_task_menu(ui, along);
        present_popover(&self.menu, &taskbar.menu, sync, |_| {});
    }
}

#[cfg(test)]
mod tests {
    use koon_core::audio::Volume;
    use koon_core::dbus::battery::Battery;
    use koon_core::desktop::AppAction;
    use koon_core::finder::Library;
    use koon_core::pictures::{self, Pixels};
    use koon_core::toplevel::{Toplevel, ToplevelEvent};
    use koon_m3::App as M3App;
    use koon_m3::testing::Ui;
    use koon_theme::testing::settle;
    use slint::Model;
    use std::sync::Arc;

    use super::*;
    use crate::programs;
    use crate::tests::{screen, waffle};

    macro_rules! shown {
        ($name:ident, $window:ty, |$panel:ident, $ui:ident| $sync:expr) => {
            struct $name(Panel);
            impl M3App for $name {
                type Message = Message;
                type Window = $window;
                fn update(&mut self, message: Message) -> Task<Message> {
                    self.0.update(message)
                }
                fn sync(&self, $ui: &$window) {
                    let $panel = &self.0;
                    $sync
                }
            }
        };
    }
    shown!(Bar, WaffleBarWindow, |panel, ui| panel
        .sync_waffle(ui, &screen()));
    shown!(Shots, TaskPreviewWindow, |panel, ui| panel
        .sync_previews(ui));
    shown!(Menu, BarMenuWindow, |panel, ui| panel.sync_task_menu(
        ui,
        panel.beside_bar(&panel.taskbar.place, MENU).2
    ));

    fn square(color: [u8; 4], width: u32, height: u32, corner: f32) -> Pixels {
        let one = pictures::from_rgba(1, 1, color.into()).unwrap();
        pictures::rounded(&one, width, height, corner)
    }

    fn entry(name: &str) -> DesktopEntry {
        DesktopEntry {
            id: format!("{}.desktop", name.to_lowercase()),
            name: name.into(),
            icon: Some(name.to_lowercase()),
            actions: if name == "Prism" {
                vec![AppAction {
                    name: "New window".into(),
                    ..AppAction::default()
                }]
            } else {
                Vec::new()
            },
            ..DesktopEntry::default()
        }
    }

    fn window_of(id: u32, app_id: &str, activated: bool) -> Toplevel {
        Toplevel {
            id,
            app_id: app_id.into(),
            activated,
            ..Toplevel::default()
        }
    }

    /// Two pinned programs, one of them with two windows, and another that runs.
    fn panel(options: &[(&str, serde_json::Value)]) -> Panel {
        let mut panel = waffle();
        for (key, value) in options {
            panel.config.impulse = panel.config.impulse.with(key, value.clone());
        }
        panel.desktop.screens = vec![screen()];
        let windows = vec![
            window_of(1, "prism", false),
            window_of(2, "prism", true),
            window_of(3, "kitty", false),
        ];
        let _ = panel.update(Message::Toplevel(ToplevelEvent::Changed(Arc::new(windows))));
        let library = Library {
            apps: ["Files", "Prism", "Kitty"].map(entry).into(),
            stamp: 1,
            ..Library::default()
        };
        let pins = vec!["files.desktop".into(), "prism.desktop".into()];
        let _ = panel.update(Message::Programs(programs::Event::Loaded(
            pins,
            Box::new((library, None)),
        )));
        let icons = [
            ("files", [70, 140, 220, 255]),
            ("prism", [200, 90, 160, 255]),
        ];
        let icons = icons.map(|(name, color)| (name.to_owned(), square(color, 96, 96, 20.)));
        let _ = panel.update(Message::Programs(programs::Event::Icons(icons.into())));
        panel.status.network = Some(NetworkStatus::Wifi {
            ssid: "Home".into(),
            strength: 80,
        });
        panel.status.volume = Some(Volume {
            percent: 40,
            muted: false,
        });
        panel.status.battery = Some(Battery {
            percent: 64,
            charging: true,
        });
        panel
    }

    fn at(x: f32) -> Place {
        Place {
            screen: "DP-1".into(),
            at: x,
        }
    }

    fn bar_of(panel: Panel, name: &str, width: f32) -> Ui<Bar> {
        let ui = Ui::new(Bar(panel), |_, dispatch| window(&dispatch));
        ui.sync();
        settle();
        ui.shot(name, width, 48.);
        (ui.window.window()).set_size(slint::LogicalSize::new(width, 48.));
        settle();
        ui
    }

    #[test]
    fn the_programs_are_in_the_middle() {
        let mut ui = bar_of(
            panel(&[("updates.enableCheck", true.into())]),
            "waffle-bar",
            1920.,
        );
        for name in [
            "Widgets",
            "Start",
            "Search",
            "Task View",
            "Files",
            "Prism",
            "Kitty",
        ] {
            assert!(ui.can_click(name), "{name}");
        }
        let [first, last] = ["Start", "Kitty"].map(|name| ui.bounds(name));
        let middle = (first[0] + last[0] + last[2]) / 2.;
        assert!((middle - 960.).abs() < 1., "{middle}");
        let tasks = |ui: &Ui<Bar>| {
            let tasks = ui.window.get_tasks();
            tasks
                .iter()
                .map(|t| (t.windows, t.active))
                .collect::<Vec<_>>()
        };
        assert_eq!(tasks(&ui), [(0, false), (2, true), (1, false)]);
        // The start menu and the centres open from here.
        ui.click("Start");
        assert!(ui.app.0.views.is_open(View::Start));
        ui.click("Task View");
        assert!(ui.app.0.views.is_open(View::Overview));
    }

    #[test]
    fn programs_on_the_left_leave_the_widgets_on_the_right() {
        let left = ("waffles.bar.leftAlignApps", true.into());
        let mut panel = panel(&[left]);
        panel.updates = 3;
        panel.center = Some(koon_core::dbus::notify_center::CenterState {
            dnd: true,
            count: 2,
            revision: 0,
        });
        let ui = bar_of(panel, "waffle-bar-left", 1920.);
        assert_eq!(ui.bounds("Start")[0], 12.);
        assert!(ui.bounds("Widgets")[0] > 1400.);
        assert!(ui.can_click("Updates"));
    }

    #[test]
    fn a_narrow_screen_keeps_what_is_at_the_end() {
        let ui = bar_of(panel(&[]), "waffle-bar-narrow", 480.);
        let [start, tasks] = ["Start", "Task View"].map(|name| ui.bounds(name));
        assert!(start[0] >= 60. && tasks[0] + tasks[2] < 480.);
    }

    #[test]
    fn a_program_with_many_windows_shows_them() {
        let mut panel = panel(&[]);
        let prism = panel.taskbar.shelf.number("prism.desktop");
        let files = panel.taskbar.shelf.number("files.desktop");
        let _ = panel.update(event(Event::Over(at(900.), files, true)));
        assert!(!panel.taskbar.previews.is_wanted());
        let _ = panel.update(event(Event::Clicked(at(960.), prism)));
        let turn = panel.taskbar.previews.turn();
        let window = |title: &str, color, size: (f32, f32)| Window {
            address: "0x1".into(),
            title: title.into(),
            class: "prism".into(),
            size,
            picture: Some(square(color, size.0 as u32, size.1 as u32, 4.)),
        };
        let two = vec![
            window("Kōon OS", [70, 90, 130, 255], (196., 110.)),
            window(
                "A narrow one with a long name",
                [130, 90, 70, 255],
                (50., 110.),
            ),
        ];
        let mut ui = Ui::new(Shots(panel), |_, dispatch| preview_window(&dispatch));
        ui.send(preview(previews::Event::Loaded(turn, two)));
        let width = ui.app.0.taskbar.previews.width();
        assert_eq!(width, 206. + 90. + 12.);
        ui.shot("waffle-previews", width, 170.);
        assert!(ui.can_click("Kōon OS"));
        // A menu takes its place.
        ui.send(event(Event::Menu(at(960.), prism)));
        assert!(!ui.app.0.taskbar.previews.is_wanted());
        assert!(ui.app.0.taskbar.menu.is_open());
    }

    #[test]
    fn a_menu_has_what_can_be_done_with_a_program() {
        let mut panel = panel(&[]);
        let prism = panel.taskbar.shelf.number("prism.desktop");
        let _ = panel.update(event(Event::Menu(at(960.), prism)));
        let mut ui = Ui::new(Menu(panel), |_, dispatch| menu_window(&dispatch));
        ui.sync();
        settle();
        ui.shot("waffle-task-menu", MENU as f32, 170.);
        for label in [
            "New window",
            "Prism",
            "Unpin from taskbar",
            "Close all windows",
        ] {
            assert!(ui.can_click(label), "{label}");
        }
        ui.click("Unpin from taskbar");
        let panel = &ui.app.0;
        assert_eq!(panel.programs.pins, ["files.desktop"]);
        // It still runs, so it stays, behind the pinned ones.
        assert_eq!(panel.taskbar.shelf.apps.len(), 3);
        assert!(!panel.taskbar.menu.is_open());
        ui.send(event(Event::StartMenu(at(800.))));
        ui.shot("waffle-start-menu", MENU as f32, 190.);
        ui.click("Search");
        assert!(ui.app.0.views.is_open(View::Start));
    }

    #[test]
    fn the_pointer_rests_before_it_is_told() {
        let mut panel = panel(&[]);
        let tip = |there| Message::Bar(bar::Event::Tip(at(300.), "Start".into(), there));
        let _ = panel.update(tip(true));
        let _ = panel.update(tip(false));
        let _ = panel.update(Message::Bar(bar::Event::Rested(1)));
        assert!(!panel.bar.has_tip(), "it went on");
        let _ = panel.update(tip(true));
        let _ = panel.update(Message::Bar(bar::Event::Rested(3)));
        assert!(panel.bar.has_tip());
        let _ = panel.update(tip(false));
        assert!(!panel.bar.has_tip());
    }
}
