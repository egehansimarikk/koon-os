//! The Slint side: its colours and how the controls answer to clicks and keys.

use std::cell::Cell;
use std::rc::Rc;

use i_slint_backend_testing::{AccessibleRole, ElementHandle, ElementRoot, init_no_event_loop};
use koon_theme::{Mode, Palette, Seed, Style, contrast};
use slint::platform::{Key, PointerEventButton, WindowEvent};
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
        in property <string> wanted <=> input.value;
        out property <color> background-now: Theme.surface;
        callback pressed();
        callback accepted(text: string);
        width: 600px;
        height: 600px;
        VerticalLayout {
            alignment: start;
            PillRail {
                tabs: [{ text: "One", detail: "The first" }, { text: "Two" }, { text: "Three" }];
                tab-height: 56px;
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

mod framed {
    slint::slint! {
        #[edition = "1.19"]
        #[style = "fluent"]
        import { KoonWindow, Theme } from "../ui/koon-theme.slint";

        export component Framed inherits KoonWindow {
            in property <bool> own-frame <=> Theme.own-frame;
            in property <bool> small;
            out property <length> strip: root.frame-height;
            out property <length> page-height: page.height;
            dialog: root.small;
            preferred-width: 400px;
            height: 300px;
            page := Rectangle { }
        }
    }
}

mod fields {
    slint::slint! {
        #[edition = "1.19"]
        #[style = "fluent"]
        import { M3Select, M3Slider, M3TextArea, ToggleRow } from "../ui/koon-theme.slint";

        export component Fields inherits Window {
            in-out property <float> volume: 40;
            in-out property <float> gain: 0;
            in-out property <int> output: -1;
            in-out property <bool> on;
            out property <string> notes <=> area.text;
            callback released(value: float);
            width: 420px;
            height: 600px;
            VerticalLayout {
                alignment: start;
                // 400px between the ends of the knob's way.
                M3Slider {
                    label: "Volume";
                    value: root.volume;
                    changed(value) => { root.volume = value; }
                    released(value) => { root.released(value); }
                }
                M3Slider {
                    label: "Gain";
                    vertical: true;
                    height: 120px;
                    minimum: -10;
                    maximum: 10;
                    origin: 0;
                    step: 0.5;
                    value: root.gain;
                    changed(value) => { root.gain = value; }
                }
                M3Select {
                    label: "Output";
                    placeholder: "Automatic";
                    options: ["Speakers", "Headphones", "Monitor", "TV", "S/PDIF", "USB", "Bluetooth", "Virtual"];
                    current: root.output;
                    selected(index) => { root.output = index; }
                }
                ToggleRow { text: "Louder"; detail: "Can distort"; checked: root.on; toggled(on) => { root.on = on; } }
                area := M3TextArea { placeholder: "Notes"; }
            }
        }
    }
}
use fields::Fields;

fn key(ui: &impl ComponentHandle, text: impl Into<SharedString>) {
    let text = text.into();
    ui.window().dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
    ui.window().dispatch_event(WindowEvent::KeyReleased { text });
}

fn element(ui: &impl ElementRoot, label: &str) -> ElementHandle {
    let mut found = ElementHandle::find_by_accessible_label(ui, label);
    found.next().unwrap_or_else(|| panic!("nothing is called {label}"))
}

/// A point in an element, from its top left (0) to its bottom right (1).
fn point(element: &ElementHandle, across: f32, down: f32) -> slint::LogicalPosition {
    let (at, size) = (element.absolute_position(), element.size());
    slint::LogicalPosition::new(at.x + size.width * across, at.y + size.height * down)
}

fn click(ui: &(impl ElementRoot + ComponentHandle), label: &str) {
    let position = point(&element(ui, label), 0.5, 0.5);
    let button = PointerEventButton::Left;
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
    apply_theme(&ui, &orange, Mode::Dark);
    assert_eq!(ui.get_background_now(), orange.dark.surface);
    apply_theme(&ui, &orange, Mode::Light);
    assert_eq!(ui.get_background_now(), orange.light.surface);
}

/// How far apart they are from each other was checked when they were chosen: at
/// least 10 (OKLab x 100) between any two, also with protanopia or deuteranopia.
#[test]
fn colours_of_data_stand_out_and_can_be_written_on() {
    init_no_event_loop();
    let ui = Controls::new().unwrap();
    let theme = ui.global::<Theme>();
    for (mode, scheme) in [(Mode::Dark, Palette::default().dark), (Mode::Light, Palette::default().light)] {
        apply_theme(&ui, &Palette::default(), mode);
        let colors: Vec<_> = (0..6).map(|i| theme.invoke_series(i)).collect();
        for (i, color) in colors.iter().enumerate() {
            assert!(contrast(*color, scheme.surface_container) >= 3.0, "{mode:?} {i} on a card");
            let ink = theme.invoke_on_series(i32::try_from(i).unwrap());
            assert!(contrast(*color, ink) >= 4.5, "text on {mode:?} {i}");
            assert!(!colors[..i].contains(color));
        }
        for none in [-1, 6] {
            assert_eq!(theme.invoke_series(none), scheme.outline);
        }
    }
}

#[test]
fn navigation_answers_to_clicks_and_arrow_keys() {
    init_no_event_loop();
    let ui = Controls::new().unwrap();
    click(&ui, "Three");
    assert_eq!(ui.get_page(), 2);
    assert_eq!(element(&ui, "Three").accessible_item_selected(), Some(true));
    assert_eq!(element(&ui, "One").accessible_item_selected(), Some(false));
    assert_eq!(element(&ui, "One").accessible_description().as_deref(), Some("The first"));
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
    // What the program wants still arrives after something was typed.
    ui.set_wanted("Ege".into());
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(1));
    assert_eq!(ui.get_typed(), "Ege");
}

#[test]
fn sliders_follow_the_pointer_and_the_keyboard() {
    init_no_event_loop();
    let ui = Fields::new().unwrap();
    let released = Rc::new(Cell::new((0, 0.0)));
    ui.on_released({
        let released = released.clone();
        move |value| released.set((released.get().0 + 1, value))
    });
    let button = PointerEventButton::Left;
    let volume = element(&ui, "Volume");
    ui.window().dispatch_event(WindowEvent::PointerPressed { position: point(&volume, 0.5, 0.5), button });
    assert_eq!((ui.get_volume(), released.get().0), (50.0, 0), "a press jumps there");
    // Outside of it, too, as long as the button is held.
    ui.window().dispatch_event(WindowEvent::PointerMoved { position: point(&volume, 1.5, 9.0) });
    assert_eq!((ui.get_volume(), released.get().0), (100.0, 0));
    ui.window().dispatch_event(WindowEvent::PointerMoved { position: point(&volume, 0.25, 0.5) });
    let position = point(&volume, 0.25, 0.5);
    ui.window().dispatch_event(WindowEvent::PointerReleased { position, button });
    assert_eq!((ui.get_volume(), released.get()), (24.0, (1, 24.0)), "whole steps");

    key(&ui, Key::Tab);
    key(&ui, Key::RightArrow);
    assert_eq!((ui.get_volume(), released.get()), (25.0, (2, 25.0)));
    key(&ui, Key::Home);
    key(&ui, Key::LeftArrow);
    assert_eq!((ui.get_volume(), released.get().0), (0.0, 3), "nothing below the minimum");

    // The top of a vertical one is its maximum.
    let position = point(&element(&ui, "Gain"), 0.5, 0.0);
    ui.window().dispatch_event(WindowEvent::PointerPressed { position, button });
    ui.window().dispatch_event(WindowEvent::PointerReleased { position, button });
    assert_eq!(ui.get_gain(), 10.0);
    key(&ui, Key::Tab);
    key(&ui, Key::DownArrow);
    assert_eq!(ui.get_gain(), 9.5);
    element(&ui, "Gain").invoke_accessible_increment_action();
    assert_eq!(ui.get_gain(), 10.0);
}

#[test]
fn options_are_chosen_from_a_menu_or_with_the_arrow_keys() {
    init_no_event_loop();
    let ui = Fields::new().unwrap();
    assert_eq!(element(&ui, "Output").accessible_value().as_deref(), Some("Automatic"));
    click(&ui, "Output");
    // The menu's elements know their place in the menu only.
    element(&ui, "Headphones").invoke_accessible_default_action();
    assert_eq!(ui.get_output(), 1);
    assert_eq!(element(&ui, "Output").accessible_value().as_deref(), Some("Headphones"));

    // Volume, gain, output.
    (0..3).for_each(|_| key(&ui, Key::Tab));
    key(&ui, Key::DownArrow);
    assert_eq!(ui.get_output(), 2);
    key(&ui, Key::Return);
    (0..9).for_each(|_| key(&ui, Key::DownArrow));
    assert_eq!(ui.get_output(), 2, "only marked");
    key(&ui, Key::Return);
    assert_eq!(ui.get_output(), 7);
    key(&ui, Key::Return);
    key(&ui, Key::UpArrow);
    key(&ui, Key::Escape);
    assert_eq!(ui.get_output(), 7, "Escape changes nothing");
}

#[test]
fn a_setting_can_be_pressed_anywhere() {
    init_no_event_loop();
    let ui = Fields::new().unwrap();
    click(&ui, "Can distort");
    assert!(ui.get_on());
    click(&ui, "Notes");
    key(&ui, "a");
    key(&ui, Key::Return);
    key(&ui, "b");
    assert_eq!(ui.get_notes(), "a\nb");
}

#[test]
fn a_window_draws_its_frame_only_where_the_desktop_does_not() {
    use framed::Framed;
    init_no_event_loop();
    let ui = Framed::new().unwrap();
    ui.show().unwrap();
    let labels = ["Minimize", "Maximize", "Close"];
    let shown =
        |ui: &Framed, label: &str| ElementHandle::find_by_accessible_label(ui, label).next().is_some();
    assert!(!labels.iter().any(|label| shown(&ui, label)));
    assert_eq!((ui.get_strip(), ui.get_page_height()), (0.0, 300.0));

    ui.set_own_frame(true);
    assert!(labels.iter().all(|label| shown(&ui, label)));
    assert_eq!((ui.get_strip(), ui.get_page_height()), (36.0, 264.0));
    click(&ui, "Maximize");
    assert!(ui.window().is_maximized() && shown(&ui, "Restore"));
    click(&ui, "Restore");
    assert!(!ui.window().is_maximized());
    click(&ui, "Minimize");
    assert!(ui.window().is_minimized());
    // Nobody says when it is back, and the button has to work again then.
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(250));
    assert!(!ui.window().is_minimized());

    // The app is asked, as by the compositor's button.
    let asked = Rc::new(Cell::new(false));
    let note = asked.clone();
    ui.window().on_close_requested(move || {
        note.set(true);
        slint::CloseRequestResponse::HideWindow
    });
    click(&ui, "Close");
    assert!(asked.get());

    ui.set_small(true);
    assert!(shown(&ui, "Close") && !shown(&ui, "Minimize") && !shown(&ui, "Maximize"));
}

#[test]
fn numbers_have_a_font_of_their_own() {
    init_no_event_loop();
    let ui = Controls::new().unwrap();
    apply_theme(&ui, &Palette::default(), Mode::System);
    let name = ui.global::<Theme>().get_mono();
    let mut fonts = slint::fontique_012::shared_collection();
    // A build machine may have no fonts at all.
    let any = fonts.generic_families(slint::fontique_012::fontique::GenericFamily::Monospace).next();
    assert!(any.is_none() || fonts.family_id(&name).is_some(), "{name:?} is not installed");
    assert!(koon_theme::fonts::init(""));
    assert!(!koon_theme::fonts::init("No such font"));
}
