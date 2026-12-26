//! The Slint side: its colours and how the controls answer to clicks and keys.

use std::cell::Cell;
use std::rc::Rc;

use i_slint_backend_testing::{AccessibleRole, ElementHandle, init_no_event_loop};
use koon_theme::{Palette, Seed, Style};
use slint::platform::{Key, WindowEvent};
use slint::{ComponentHandle, SharedString};

slint::slint! {
    #[edition = "1.19"]
    #[style = "fluent"]
    export { Theme, Scheme } from "../ui/koon-theme.slint";
    import { M3Input, M3Toggle, PillButton, PillRail, PillTabs, Theme } from "../ui/koon-theme.slint";

    export component Controls inherits Window {
        in-out property <int> page: 0;
        in-out property <int> view: 0;
        in-out property <bool> on;
        in-out property <bool> busy;
        out property <string> typed <=> input.text;
        out property <color> background-now: Theme.surface;
        callback pressed();
        callback accepted(text: string);
        width: 600px;
        height: 600px;
        VerticalLayout {
            alignment: start;
            PillRail {
                tabs: [{ text: "One" }, { text: "Two" }, { text: "Three" }];
                current: root.page;
                selected(index) => { root.page = index; }
            }
            PillTabs {
                tabs: [{ text: "Left" }, { text: "Right" }];
                current: root.view;
                selected(index) => { root.view = index; }
            }
            M3Toggle { label: "Switch"; checked: root.on; toggled(on) => { root.on = on; } }
            PillButton { text: "Go"; busy: root.busy; clicked => { root.pressed(); } }
            input := M3Input { placeholder: "Name"; accepted(text) => { root.accepted(text); } }
        }
    }
}
koon_theme::theme_bindings!();

fn key(ui: &Controls, text: impl Into<SharedString>) {
    let text = text.into();
    ui.window().dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
    ui.window().dispatch_event(WindowEvent::KeyReleased { text });
}

fn element(ui: &Controls, label: &str) -> ElementHandle {
    let mut found = ElementHandle::find_by_accessible_label(ui, label);
    found.next().unwrap_or_else(|| panic!("nothing is called {label}"))
}

fn click(ui: &Controls, label: &str) {
    let element = element(ui, label);
    let (at, size) = (element.absolute_position(), element.size());
    let position = slint::LogicalPosition::new(at.x + size.width / 2.0, at.y + size.height / 2.0);
    let button = slint::platform::PointerEventButton::Left;
    ui.window().dispatch_event(WindowEvent::PointerPressed { position, button });
    ui.window().dispatch_event(WindowEvent::PointerReleased { position, button });
}

/// The literals in `theme.slint` are the palette without a wallpaper.
#[test]
fn starts_with_the_fallback_palette() {
    init_no_event_loop();
    let ui = Controls::new().unwrap();
    let theme = ui.global::<Theme>();
    let palette = Palette::default();
    assert_eq!(theme.get_dark_scheme(), palette.dark.into());
    assert_eq!(theme.get_light_scheme(), palette.light.into());
}

#[test]
fn colours_change_while_it_is_open() {
    init_no_event_loop();
    let ui = Controls::new().unwrap();
    let orange = Palette::new(Seed::new(0xf9_7316), Style::Tonal);
    apply_theme(&ui, &orange);
    ui.global::<Theme>().set_appearance(2);
    assert_eq!(ui.get_background_now(), orange.dark.surface);
    ui.global::<Theme>().set_appearance(1);
    assert_eq!(ui.get_background_now(), orange.light.surface);
}

#[test]
fn navigation_answers_to_clicks_and_arrow_keys() {
    init_no_event_loop();
    let ui = Controls::new().unwrap();
    click(&ui, "Three");
    assert_eq!(ui.get_page(), 2);
    assert_eq!(element(&ui, "Three").accessible_item_selected(), Some(true));
    assert_eq!(element(&ui, "One").accessible_item_selected(), Some(false));
    // Tab reaches the rail as a whole; the arrow keys stop at its ends.
    key(&ui, Key::Tab);
    key(&ui, Key::DownArrow);
    assert_eq!(ui.get_page(), 2);
    key(&ui, Key::UpArrow);
    assert_eq!(ui.get_page(), 1);
    key(&ui, Key::Home);
    assert_eq!(ui.get_page(), 0);
    key(&ui, Key::Tab);
    key(&ui, Key::RightArrow);
    assert_eq!((ui.get_page(), ui.get_view()), (0, 1));
    click(&ui, "Left");
    assert_eq!(ui.get_view(), 0);
}

#[test]
fn switches_buttons_and_fields_work_with_the_keyboard() {
    init_no_event_loop();
    let ui = Controls::new().unwrap();
    let presses = Rc::new(Cell::new(0));
    ui.on_pressed({
        let presses = presses.clone();
        move || presses.set(presses.get() + 1)
    });
    click(&ui, "Switch");
    assert!(ui.get_on());
    assert_eq!(element(&ui, "Switch").accessible_role(), Some(AccessibleRole::Switch));
    // Rail, tabs, switch.
    (0..3).for_each(|_| key(&ui, Key::Tab));
    key(&ui, " ");
    assert!(!ui.get_on());
    key(&ui, Key::Tab);
    key(&ui, Key::Return);
    click(&ui, "Go");
    assert_eq!(presses.get(), 2);
    ui.set_busy(true);
    click(&ui, "Go");
    element(&ui, "Go").invoke_accessible_default_action();
    assert_eq!(presses.get(), 2, "a busy button does nothing");

    let accepted = Rc::new(Cell::new(false));
    ui.on_accepted({
        let accepted = accepted.clone();
        move |text| accepted.set(text == "ağ")
    });
    click(&ui, "Name");
    key(&ui, "a");
    key(&ui, "ğ");
    assert_eq!(ui.get_typed(), "ağ");
    key(&ui, Key::Return);
    assert!(accepted.get());
}
