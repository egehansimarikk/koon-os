//! System tray: the icons of the bar, and the menu popover.
//!
//! Items come from [`koon_core::dbus::tray::stream`] (the panel is the
//! StatusNotifierWatcher and host). Left click calls `Activate` (or opens
//! the menu for menu-only items and for apps that don't implement
//! `Activate`), middle click `SecondaryActivate`, right click opens the
//! item's DBusMenu in a Kōon popover; items without a DBusMenu get
//! their own `ContextMenu` instead.
//!
//! The popover shares the click-catcher with Quick Settings; only one of
//! the two is open at a time. The icon of the open menu is filled.

use std::sync::Arc;

use koon_core::connect;
use koon_core::dbus::tray::{self, MenuEntry, MenuKind, Toggle, TrayEvent};
use koon_core::pictures::Tinted;
use koon_core::ui::{Popover, refreshed, truncate};
use koon_m3::{Dispatch, Task};
use slint::{Color, Image, PlatformError};

use crate::{MenuLine, Message, Panel, TrayIcon, TrayMenuWindow, apply_look};

/// More of a title is never seen.
const LONGEST: usize = 120;
/// Width of the menu.
pub const MENU: u32 = 260;

/// The items, and their pictures.
#[derive(Default)]
pub struct Tray {
    items: Arc<Vec<tray::TrayItem>>,
    pictures: Vec<Option<Tinted>>,
    pub popover: Popover,
    /// The menu shown, also while it closes.
    menu: Option<TrayMenu>,
}

/// Which item the menu belongs to and its flattened entries.
#[derive(Debug, Clone)]
struct TrayMenu {
    key: String,
    bus: String,
    menu_path: String,
    title: String,
    entries: Vec<MenuEntry>,
}

impl Tray {
    fn item(&self, key: &str) -> Option<&tray::TrayItem> {
        self.items.iter().find(|i| i.key == key)
    }

    /// The menu of the item `key` is open.
    fn is_open(&self, key: &str) -> bool {
        self.popover.is_open() && self.menu.as_ref().is_some_and(|m| m.key == key)
    }

    /// The items that are on the bar, and those that the user keeps off it.
    /// With `ink` they have hardly a colour of their own.
    pub fn icons(
        &self,
        size: f32,
        scale: f32,
        ink: Option<Color>,
        o: &koon_core::impulse::Options,
    ) -> (Vec<TrayIcon>, Vec<TrayIcon>) {
        let icon = |(item, picture): (&tray::TrayItem, &Option<Tinted>)| TrayIcon {
            key: item.key.as_str().into(),
            title: if o.enabled("tray.showItemId") {
                format!("{} [{}]", item.title, item.id).into()
            } else {
                truncate(&item.title, LONGEST).into()
            },
            picture: picture
                .as_ref()
                .map_or_else(Image::default, |p| p.at(size, scale, ink)),
            attention: item.status == tray::ItemStatus::NeedsAttention,
            open: self.is_open(&item.key),
        };
        let shown = |item: &tray::TrayItem| {
            let listed = o.strings("tray.pinnedItems").any(|id| id == item.id);
            // What asks for attention is not to be missed.
            listed != o.enabled("tray.invertPinnedItems")
                || item.status == tray::ItemStatus::NeedsAttention
        };
        let items = self.items.iter().zip(&self.pictures);
        let (shown, hidden): (Vec<_>, Vec<_>) = items
            .filter(|(i, _)| i.visible() || !o.enabled("tray.filterPassive"))
            .partition(|(i, _)| shown(i));
        let icons = |list: Vec<_>| list.into_iter().map(icon).collect();
        (icons(shown), icons(hidden))
    }

    /// The popover's surface has gone.
    pub fn gone(&mut self) {
        self.popover.gone();
        if !self.popover.is_shown() {
            self.menu = None;
        }
    }
}

fn line(entry: &MenuEntry) -> MenuLine {
    let checkable = entry.toggle != Toggle::None;
    MenuLine {
        id: entry.id,
        label: truncate(&entry.label, LONGEST).into(),
        heading: entry.kind == MenuKind::Submenu,
        separator: entry.kind == MenuKind::Separator,
        enabled: entry.enabled,
        checkable,
        checked: matches!(entry.toggle, Toggle::Check(true) | Toggle::Radio(true)),
        depth: entry.depth.into(),
    }
}

pub fn menu_window(dispatch: &Dispatch<Message>) -> Result<TrayMenuWindow, PlatformError> {
    let ui = TrayMenuWindow::new()?;
    connect!(ui, dispatch, {
        on_chosen(id) => Message::TrayMenuClick(id),
        on_leave() => Message::ClosePopovers,
    });
    Ok(ui)
}

impl Panel {
    pub(crate) fn update_tray(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Tray(TrayEvent::Items(items)) => {
                let picture = |i: &tray::TrayItem| i.icon.as_ref().map(Tinted::new);
                self.tray.pictures = items.iter().map(picture).collect();
                self.tray.items = items;
                let menu = self.tray.menu.as_ref();
                if menu.is_some_and(|m| self.tray.item(&m.key).is_none()) {
                    return self.close_tray_menu();
                }
                Task::none()
            }
            Message::Tray(TrayEvent::Unavailable(_)) => {
                self.tray.items = Arc::default();
                self.tray.pictures.clear();
                Task::none()
            }
            Message::TrayActivate(key) => {
                let Some(item) = self.tray.item(&key) else {
                    return Task::none();
                };
                if item.item_is_menu && item.menu.is_some() {
                    return Task::done(Message::TrayMenuOpen(key));
                }
                let (bus, path) = (item.bus.clone(), item.path.clone());
                let task = Task::perform(tray::activate(bus, path), move |r| {
                    Message::TrayActivated(key, r)
                });
                Task::batch([self.close_tray_menu(), task])
            }
            Message::TrayActivated(key, result) => match result {
                Ok(()) => Task::none(),
                Err(err) => {
                    // libappindicator items have no Activate: show the menu.
                    log::debug!("tray: Activate failed ({err}); opening the menu");
                    match self.tray.item(&key) {
                        Some(item) if item.menu.is_some() => Task::done(Message::TrayMenuOpen(key)),
                        _ => Task::none(),
                    }
                }
            },
            Message::TraySecondary(key) => match self.tray.item(&key) {
                Some(item) => Task::perform(
                    tray::secondary_activate(item.bus.clone(), item.path.clone()),
                    Message::Done,
                ),
                None => Task::none(),
            },
            Message::TrayMenuOpen(key) => {
                // Right-clicking the icon of the open menu closes it.
                if self.tray.is_open(&key) {
                    return self.close_tray_menu();
                }
                let Some(item) = self.tray.item(&key) else {
                    return Task::none();
                };
                let (bus, path) = (item.bus.clone(), item.path.clone());
                match item.menu.clone() {
                    Some(menu_path) => Task::perform(tray::menu(bus, menu_path), move |r| {
                        Message::TrayMenuLoaded(key, r)
                    }),
                    None => Task::perform(tray::context_menu(bus, path), Message::Done),
                }
            }
            Message::TrayMenuLoaded(key, result) => {
                let Some(item) = self.tray.item(&key) else {
                    return Task::none();
                };
                match result {
                    Ok(entries) if !entries.is_empty() => {
                        self.tray.menu = Some(TrayMenu {
                            bus: item.bus.clone(),
                            menu_path: item.menu.clone().unwrap_or_default(),
                            title: item.title.clone(),
                            key,
                            entries,
                        });
                        self.tray.popover.open();
                        // Only one popover at a time.
                        self.close_quick_settings()
                    }
                    other => {
                        if let Err(err) = other {
                            log::debug!("tray: no DBusMenu for {key} ({err})");
                        }
                        Task::perform(
                            tray::context_menu(item.bus.clone(), item.path.clone()),
                            Message::Done,
                        )
                    }
                }
            }
            Message::TrayMenuClick(id) => {
                // A menu that is closing no longer takes clicks.
                if !self.tray.popover.is_open() {
                    return Task::none();
                }
                let Some(menu) = self.tray.menu.clone() else {
                    return Task::none();
                };
                let click = Task::perform(
                    tray::menu_clicked(menu.bus, menu.menu_path, id),
                    Message::Done,
                );
                Task::batch([self.close_tray_menu(), click])
            }
            Message::TrayMenuGone => {
                self.tray.gone();
                Task::none()
            }
            _ => Task::none(),
        }
    }

    pub(crate) fn close_tray_menu(&mut self) -> Task<Message> {
        let pace = self.look.pace;
        self.tray.popover.close(pace, Message::TrayMenuGone)
    }

    pub(crate) fn sync_tray_menu(&self, ui: &TrayMenuWindow) {
        apply_look(ui, &self.look);
        ui.set_open(self.tray.popover.is_open());
        ui.set_rises(crate::bar::Edge::of(&self.config.impulse).far);
        let Some(menu) = &self.tray.menu else {
            ui.set_owner(Default::default());
            ui.set_lines(Default::default());
            return;
        };
        ui.set_owner(truncate(&menu.title, LONGEST).into());
        let lines = menu.entries.iter().map(line).collect();
        ui.set_lines(refreshed(ui.get_lines(), lines));
    }
}

#[cfg(test)]
mod tests {
    use koon_core::dbus::tray::{ItemStatus, TrayItem};
    use koon_core::pictures::Pixels;
    use koon_m3::App;
    use koon_m3::testing::Ui;
    use koon_theme::testing::settle;
    use slint::ComponentHandle;

    use super::*;
    use crate::tests::{bar, panel};

    struct Menu(Panel);

    impl App for Menu {
        type Message = Message;
        type Window = TrayMenuWindow;

        fn update(&mut self, message: Message) -> Task<Message> {
            self.0.update(message)
        }

        fn sync(&self, ui: &TrayMenuWindow) {
            self.0.sync_tray_menu(ui);
        }
    }

    fn entry(id: i32, label: &str) -> MenuEntry {
        MenuEntry {
            id,
            label: label.into(),
            enabled: true,
            kind: MenuKind::Item,
            toggle: Toggle::None,
            depth: 0,
        }
    }

    fn item(key: &str) -> TrayItem {
        TrayItem {
            key: key.into(),
            bus: ":1.7".into(),
            path: "/StatusNotifierItem".into(),
            id: key.into(),
            title: key.into(),
            status: ItemStatus::Active,
            icon: Some(Pixels::new(32, 32)),
            menu: Some("/Menu".into()),
            item_is_menu: false,
        }
    }

    fn items(items: Vec<TrayItem>) -> Message {
        Message::Tray(TrayEvent::Items(Arc::new(items)))
    }

    fn loaded(key: &str, entries: Vec<MenuEntry>) -> Message {
        Message::TrayMenuLoaded(key.into(), Ok(entries))
    }

    fn height(ui: &Ui<Menu>) -> f32 {
        settle();
        ui.window.get_wanted_height()
    }

    #[test]
    fn height_follows_rows_and_caps() {
        let mut ui = Ui::new(Menu(panel()), |_, dispatch| menu_window(&dispatch));
        ui.send(items(vec![item("app")]));
        ui.send(loaded("app", vec![entry(1, "One")]));
        assert_eq!(height(&ui), 8.0 + 28.0 + 32.0);
        let separator = MenuEntry {
            kind: MenuKind::Separator,
            ..entry(2, "")
        };
        let rows = vec![entry(1, "One"), separator.clone(), entry(3, "Three")];
        ui.send(loaded("app", rows));
        assert_eq!(height(&ui), 8.0 + 28.0 + 2.0 * 32.0 + 9.0);
        ui.send(loaded("app", vec![entry(1, "Many"); 100]));
        assert_eq!(height(&ui), 8.0 + 28.0 + 440.0);
        let heading = MenuEntry {
            kind: MenuKind::Submenu,
            ..entry(4, "Status")
        };
        let choice = |id, label, on| MenuEntry {
            depth: 1,
            toggle: Toggle::Radio(on),
            ..entry(id, label)
        };
        let off = MenuEntry {
            enabled: false,
            ..entry(8, "Not available")
        };
        let rows = vec![
            entry(1, "Open"),
            heading,
            choice(5, "Online", true),
            choice(6, "Away", false),
            separator,
            off,
            entry(7, "Quit"),
        ];
        ui.send(loaded("app", rows));
        let height = height(&ui);
        ui.shot("tray-menu", 260.0, height);
        assert!(!ui.can_click("Not available"));
        assert!(matches!(ui.press("Away")[..], [Message::TrayMenuClick(6)]));
    }

    #[test]
    fn the_menu_goes_with_its_item() {
        let mut ui = bar(panel());
        ui.send(items(vec![item("one"), item("two")]));
        ui.send(loaded("one", vec![entry(1, "Open")]));
        assert!(ui.app.0.tray.is_open("one") && !ui.app.0.tray.is_open("two"));
        // Another item's menu takes its place.
        ui.send(loaded("two", vec![entry(1, "Open")]));
        assert!(ui.app.0.tray.is_open("two"));
        ui.send(Message::TrayMenuOpen("two".into()));
        assert!(
            !ui.app.0.tray.popover.is_open(),
            "the second click closes it"
        );
        ui.send(loaded("two", vec![entry(1, "Open")]));
        ui.send(items(vec![item("one")]));
        assert!(!ui.app.0.tray.popover.is_open());
        assert!(ui.app.0.tray.menu.is_some(), "still seen while it closes");
        ui.send(Message::TrayMenuGone);
        assert!(ui.app.0.tray.menu.is_none());
    }

    #[test]
    fn the_icons_are_one_row() {
        let mut ui = bar(panel());
        let icon = Some(Pixels::clone_from_slice(
            &[90_u8, 110, 240, 255].repeat(64 * 64),
            64,
            64,
        ));
        let one = TrayItem {
            icon,
            ..item("one")
        };
        ui.send(items(vec![one, item("two")]));
        ui.shot("bar-tray", 1920., 63.);
        settle();
        ui.window
            .window()
            .set_size(slint::LogicalSize::new(1920., 63.));
        let [one, two] = ["one", "two"].map(|name| ui.bounds(name));
        assert_eq!(one[0] + one[2] + 4., two[0], "side by side");
        assert_eq!((one[1], one[2], one[3]), (6., 28., 28.));
        assert_eq!(two[1..], one[1..]);
    }

    #[test]
    fn some_icons_are_kept_off_the_bar() {
        let mut ui = bar(panel());
        let o = &ui.app.0.config.impulse;
        ui.app.0.config.impulse = o.with("tray.pinnedItems", serde_json::json!(["two"]));
        ui.send(items(vec![item("one"), item("two")]));
        assert!(ui.shows("one") && !ui.shows("two") && ui.shows("Hidden icons"));
        ui.click("Hidden icons");
        assert!(ui.app.0.bar.takes_clicks());
        // It is chosen there, and its menu comes where they were.
        ui.send(Message::Bar(crate::bar::Event::Tray {
            screen: "DP-1".into(),
            key: "two".into(),
            button: "right".into(),
            place: 12.,
        }));
        assert!(!ui.app.0.bar.takes_clicks());
        assert!(ui.app.0.bar.menu.as_ref().is_some_and(|p| p.at > 100.));
        let o = &ui.app.0.config.impulse;
        ui.app.0.config.impulse = o.with("tray.invertPinnedItems", serde_json::json!(false));
        ui.sync();
        assert!(!ui.shows("one") && ui.shows("two"));
    }

    #[test]
    fn the_bar_shows_items_that_want_to_be_seen() {
        let mut ui = bar(panel());
        let passive = TrayItem {
            status: ItemStatus::Passive,
            ..item("passive")
        };
        let bare = TrayItem {
            icon: None,
            status: ItemStatus::NeedsAttention,
            ..item("bare")
        };
        ui.send(items(vec![item("app"), passive, bare]));
        assert!(ui.shows("app") && ui.shows("bare") && !ui.shows("passive"));
        assert!(matches!(
            &ui.press("app")[..],
            [Message::Bar(crate::bar::Event::Tray { key, button, .. })] if key == "app" && button == "left"
        ));
        ui.app.0.config.panel.show_tray = false;
        ui.sync();
        assert!(!ui.shows("app"));
    }
}
