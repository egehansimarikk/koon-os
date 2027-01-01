use koon_core::hyprland::capture;
use koon_core::hyprland::ipc::Client;
use koon_m3::App as M3App;
use koon_m3::testing::Ui;
use koon_theme::testing::settle;
use serde_json::json;
use slint::platform::{PointerEventButton, WindowEvent};
use slint::{LogicalPosition, LogicalSize};

use super::*;
use koon_core::previews::{Event, Window};

fn screen() -> Screen {
    Screen {
        name: "DP-1".into(),
        size: (1280, 720),
        pixels: (1280, 720),
    }
}

impl M3App for Dock {
    type Message = Message;
    type Window = DockWindow;

    fn update(&mut self, message: Message) -> Task<Message> {
        self.update(message)
    }

    fn sync(&self, ui: &DockWindow) {
        self.sync(ui, &screen());
    }
}

/// The same dock, seen through the window with the pictures.
struct Pictures(Dock);

impl M3App for Pictures {
    type Message = Message;
    type Window = PreviewWindow;

    fn update(&mut self, message: Message) -> Task<Message> {
        self.0.update(message)
    }

    fn sync(&self, ui: &PreviewWindow) {
        self.0.sync_preview(ui);
    }
}

fn picture(color: [u8; 4], width: u32, height: u32, radius: f32) -> Pixels {
    let one = pictures::from_rgba(1, 1, color.into()).unwrap();
    pictures::rounded(&one, width, height, radius)
}

/// Two pinned apps, of three.
fn dock(options: &[(&str, serde_json::Value)]) -> Dock {
    let entry = |name: &str| DesktopEntry {
        id: format!("{}.desktop", name.to_lowercase()),
        name: name.into(),
        ..DesktopEntry::default()
    };
    let entries = ["Files", "Editor", "Terminal"].map(entry).into();
    let mut config = Config::default();
    config.impulse = config.impulse.with("language.ui", json!("en"));
    for (key, value) in options {
        config.impulse = config.impulse.with(key, value.clone());
    }
    let mut dock = Dock::with(config, entries);
    dock.screens = vec![screen()];
    dock.pins = ["files.desktop", "gone.desktop", "editor.desktop"]
        .map(String::from)
        .into();
    dock.collect();
    let colors = [[210, 120, 60, 255], [90, 150, 90, 255], [120, 90, 160, 255]];
    let icon = |(name, color): (&str, _)| {
        let id = format!("{name}.desktop");
        (id, Some(picture(color, 70, 70, 16.)))
    };
    let names = ["files", "editor", "terminal"];
    dock.add_icons(names.into_iter().zip(colors).map(icon).collect());
    dock
}

fn window_of(id: u32, app_id: &str) -> Toplevel {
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
    let ui = Ui::new(dock, |_, dispatch| window(&dispatch, "DP-1"));
    fit(&ui);
    ui
}

/// As its surface does.
fn fit(ui: &Ui<Dock>) {
    let size = LogicalSize::new(ui.window.get_wanted_width(), ui.window.get_wanted_height());
    ui.window.window().set_size(size);
    settle();
}

fn press(ui: &mut Ui<Dock>, name: &str, button: PointerEventButton) {
    let [x, y, width, height] = ui.bounds(name);
    let position = LogicalPosition::new(x + width / 2., y + height / 2.);
    for event in [
        WindowEvent::PointerMoved { position },
        WindowEvent::PointerPressed { position, button },
        WindowEvent::PointerReleased { position, button },
    ] {
        let _ = ui.window.window().dispatch_event_with_result(event);
        settle();
        ui.apply_sent();
        settle();
    }
}

fn names(dock: &Dock) -> Vec<&str> {
    dock.shelf.apps.iter().map(|app| app.id.as_str()).collect()
}

#[test]
fn running_apps_follow_the_pinned_ones() {
    let mut ui = ui(dock(&[]));
    assert_eq!(ui.window.get_slots().row_count(), 2, "no line");
    let mut active = window_of(2, "editor");
    active.activated = true;
    ui.send(windows(&[
        window_of(1, "terminal"),
        active,
        window_of(3, "org.example.Unknown"),
        window_of(4, "terminal"),
    ]));
    fit(&ui);
    let all = ["files.desktop", "editor.desktop", "terminal.desktop"];
    assert_eq!(names(&ui.app)[..3], all);
    assert_eq!(names(&ui.app)[3], "org.example.Unknown");
    assert_eq!(ui.app.shelf.apps[2].windows.len(), 2);
    let slots: Vec<Slot> = ui.window.get_slots().iter().collect();
    assert!(slots[2].separator && slots[4].faceless);
    for name in ["Files", "Editor", "Terminal", "org.example.Unknown"] {
        ui.assert_shows(name);
    }
    ui.send(Message::Keep);
    ui.shot("dock", ui.window.get_wanted_width(), 75.);
    // An app keeps its number while others come and go.
    let key = slots[3].key;
    ui.send(windows(&[window_of(4, "terminal")]));
    assert_eq!(ui.app.shelf.number("terminal.desktop"), key);
    ui.send(windows(&[]));
    assert_eq!(names(&ui.app), all[..2]);
}

#[test]
fn ignored_apps_have_no_place() {
    let ignored = ("dock.ignoredAppRegexes", json!(["^TERM", "(bad"]));
    let mut dock = dock(&[ignored]);
    let _ = dock.update(windows(&[window_of(1, "terminal"), window_of(2, "other")]));
    assert_eq!(names(&dock), ["files.desktop", "editor.desktop", "other"]);
}

#[test]
fn it_waits_below_the_edge_while_a_window_has_the_focus() {
    let mut dock = dock(&[]);
    let mut active = window_of(1, "files");
    assert!(dock.is_revealed(&screen()), "nothing is open");
    active.activated = true;
    let _ = dock.update(windows(&[active]));
    assert!(!dock.is_revealed(&screen()));
    let InputRegion::Only(strip) = dock.input(&screen()) else {
        panic!("takes the pointer everywhere");
    };
    assert_eq!((strip[0].y, strip[0].height), (73, 2));
    // The pointer at the edge of this screen brings it, here only.
    let _ = dock.update(Message::Hover("HDMI-A-1".into(), true));
    assert!(!dock.is_revealed(&screen()));
    let _ = dock.update(Message::Hover("DP-1".into(), true));
    assert!(dock.is_revealed(&screen()));
    assert_eq!(dock.input(&screen()), InputRegion::Everywhere);
    // What the other screen says comes late.
    let _ = dock.update(Message::Hover("HDMI-A-1".into(), false));
    assert!(dock.is_revealed(&screen()));
    let _ = dock.update(Message::Hover("DP-1".into(), false));
    assert!(!dock.is_revealed(&screen()));
    assert_eq!(dock.exclusive_zone(), 0);
    let _ = dock.update(Message::Keep);
    assert!(dock.is_revealed(&screen()));
    assert_eq!(dock.exclusive_zone(), 65);
}

#[test]
fn without_hover_the_edge_is_free() {
    let mut dock = dock(&[("dock.hoverToReveal", json!(false))]);
    let mut active = window_of(1, "files");
    active.activated = true;
    let _ = dock.update(windows(&[active]));
    assert_eq!(dock.input(&screen()), InputRegion::Only(Vec::new()));
    let _ = dock.update(Message::Hover("DP-1".into(), true));
    assert!(!dock.is_revealed(&screen()));
}

#[test]
fn clicks_go_round_the_windows() {
    let mut all = [1, 2, 3].map(|id| window_of(id, "files"));
    assert_eq!(next_window(&all, 0), 1);
    assert_eq!(next_window(&all, 1), 2);
    assert_eq!(next_window(&all, 3), 1);
    // What has the focus counts more than the last click.
    all[1].activated = true;
    assert_eq!(next_window(&all, 3), 3);
}

#[test]
fn the_right_button_pins_and_keeps_what_is_not_installed() {
    let mut ui = ui(dock(&[]));
    ui.send(windows(&[window_of(1, "terminal"), window_of(2, "other")]));
    fit(&ui);
    press(&mut ui, "Terminal", PointerEventButton::Right);
    let all = ["files.desktop", "gone.desktop", "editor.desktop"];
    assert_eq!(ui.app.pins[..3], all);
    assert_eq!(ui.app.pins[3], "terminal.desktop");
    press(&mut ui, "Files", PointerEventButton::Right);
    assert_eq!(
        ui.app.pins,
        ["gone.desktop", "editor.desktop", "terminal.desktop"]
    );
    // It could not be started later.
    press(&mut ui, "other", PointerEventButton::Right);
    assert_eq!(ui.app.pins.len(), 3);
}

#[test]
fn many_apps_get_smaller() {
    let mut dock = dock(&[]);
    assert_eq!(dock.cell(&screen()), 50.);
    let many: Vec<_> = (0..40).map(|n| window_of(n, &format!("app{n}"))).collect();
    let _ = dock.update(windows(&many));
    let cell = dock.cell(&screen());
    assert!((20. ..30.).contains(&cell), "{cell}");
    let ui = ui(dock);
    assert!(ui.window.get_wanted_width() <= 1280.);
}

#[test]
fn the_windows_of_an_app_are_shown_above_it() {
    let mut dock = dock(&[]);
    let _ = dock.update(windows(&[window_of(1, "files"), window_of(2, "files")]));
    let (files, editor) = (
        dock.shelf.number("files.desktop"),
        dock.shelf.number("editor.desktop"),
    );
    let over = |app, inside| Message::Over("DP-1".into(), app, inside, -40.);
    let _ = dock.update(over(editor, true));
    assert!(!dock.preview.is_wanted());
    // The new app may say so before the old one does.
    let _ = dock.update(over(files, true));
    let _ = dock.update(over(editor, false));
    let turn = dock.preview.turn();
    let window = |title: &str, size, color| {
        let client = Client {
            size,
            ..Client::default()
        };
        let (width, height) = capture::fit(&client, (300., 200.));
        let picture = picture(color, width as u32, height as u32, 12.);
        Window {
            address: "0x1".into(),
            title: title.into(),
            class: "files".into(),
            size: (width, height),
            picture: Some(picture),
        }
    };
    let two = vec![
        window("Documents", [1600., 900.], [70, 90, 130, 255]),
        window(
            "A narrow window with a long name",
            [300., 900.],
            [130, 90, 70, 255],
        ),
    ];
    let mut ui = Ui::new(Pictures(dock), |_, dispatch| preview::window(&dispatch));
    ui.send(Message::Preview(Event::Loaded(turn - 1, two.clone())));
    assert!(!ui.app.0.preview.popover.is_open(), "out of date");
    ui.send(Message::Preview(Event::Loaded(turn, two)));
    assert!(ui.app.0.preview.popover.is_open());
    ui.shot("dock-preview", ui.window.get_wanted_width(), 225.);
    assert_eq!(ui.window.get_wanted_width(), 300. + 120. + 15.);
    assert_eq!(ui.app.0.preview.left(5.), 640. - 40. - 217.5);
    assert!(ui.can_click("Documents"));
    // The dock stays while the pointer is on the pictures.
    ui.send(Message::Hover("DP-1".into(), false));
    ui.send(over(files, false));
    ui.send(Message::Preview(Event::Hover(true)));
    ui.send(Message::Preview(Event::Settled(ui.app.0.preview.turn())));
    assert!(ui.app.0.preview.is_wanted());
    // Closing one leaves the other.
    ui.send(Message::Preview(Event::Close(0)));
    ui.assert_shows("A narrow window with a long name");
    assert!(!ui.shows("Documents"));
    ui.send(Message::Preview(Event::Hover(false)));
    ui.send(Message::Preview(Event::Settled(ui.app.0.preview.turn())));
    assert!(!ui.app.0.preview.popover.is_open());
}

#[test]
fn the_waffle_family_has_its_apps_on_the_bar() {
    assert!(dock(&[]).is_enabled());
    assert!(!dock(&[("panelFamily", json!("waffle"))]).is_enabled());
    assert!(!dock(&[("dock.enable", json!(false))]).is_enabled());
}
