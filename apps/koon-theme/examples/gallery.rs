//! Every shared control, in the colours of `~/.config/koon/theme.toml`:
//! `cargo run -p koon-theme --example gallery`. Edit the file while it runs.

slint::slint! {
    #[edition = "1.19"]
    #[style = "fluent"]
    export { Theme, Scheme } from "../ui/koon-theme.slint";
    import {
        Body, ButtonStyle, Caption, Heading, Kind, M3Card, M3History, M3Input, M3Progress, M3Select, M3Slider,
        M3StatusBadge, M3TextArea, M3Toggle, PillButton, PillIconButton, PillRail, PillTab, PillTabs,
        SettingRow, Theme, Title, ToggleRow,
    } from "../ui/koon-theme.slint";

    component Swatch inherits Rectangle {
        in property <color> on;
        in property <string> name;
        height: 44px;
        border-radius: Theme.radius-small;
        Text { text: root.name; color: root.on; font-size: Theme.text-caption; }
    }

    component Fields inherits VerticalLayout {
        in property <image> glyph;
        property <float> volume: 40;
        property <int> output: 1;
        property <bool> on: true;
        spacing: 16px;
        alignment: start;
        M3Card {
            title: "Sound";
            SettingRow {
                text: "Output";
                detail: "Where everything plays";
                icon: root.glyph;
                M3Select {
                    width: 260px;
                    label: "Output";
                    options: ["Speakers", "Headphones", "A very long name of a digital output (S/PDIF)", "Monitor", "TV",
                        "Bluetooth", "Virtual", "Another one"];
                    current: root.output;
                    selected(index) => { root.output = index; }
                }
            }
            ToggleRow {
                text: "Louder than 100 %";
                detail: "Can distort";
                checked: root.on;
                toggled(on) => { root.on = on; }
            }
            HorizontalLayout {
                spacing: 16px;
                M3Slider {
                    label: "Volume";
                    value: root.volume;
                    maximum: root.on ? 150 : 100;
                    changed(value) => { root.volume = value; }
                }
                Body { width: 48px; text: root.volume + "%"; font-family: Theme.mono; vertical-alignment: center; }
                M3Slider { label: "Disabled"; value: 70; enabled: false; }
            }
        }
        M3Card {
            title: "Equalizer";
            HorizontalLayout {
                height: 160px;
                spacing: 16px;
                for gain[index] in [6, 3, 0, -2, -4, 1, 5, 9]: M3Slider {
                    property <float> mine: gain;
                    label: "Band " + (index + 1);
                    vertical: true;
                    minimum: -12;
                    maximum: 12;
                    step: 0.5;
                    origin: 0;
                    value: self.mine;
                    changed(value) => { self.mine = value; }
                }
                M3TextArea { placeholder: "Notes"; horizontal-stretch: 1; }
            }
            M3History { values: [0.2, 0.3, 0.25, 0.5, 0.8, 1, 0.7, 0.4, 0.42, 0.38, 0.1, 0, 0.2, 0.6]; capacity: 40; }
        }
    }

    export component Gallery inherits Window {
        property <int> page: 0;
        property <int> view: 0;
        property <bool> on: true;
        in property <image> glyph: @image-url("../../koon-apps/crates/koon-m3/ui/icons/tune.svg");
        title: "Kōon theme";
        background: Theme.surface;
        preferred-width: 1080px;
        preferred-height: 720px;
        HorizontalLayout {
            padding: 24px;
            spacing: 24px;
            VerticalLayout {
                spacing: 16px;
                width: 200px;
                alignment: start;
                Title { text: "Gallery"; }
                PillRail {
                    tabs: [
                        { text: "Controls", icon: root.glyph },
                        { text: "Fields", icon: root.glyph, badge: "3" },
                        { text: "Nothing", icon: root.glyph },
                    ];
                    current: root.page;
                    selected(index) => { root.page = index; }
                }
                Caption { text: Theme.dark ? "Dark" : "Light"; }
                M3Toggle {
                    label: "Light theme";
                    checked: Theme.appearance == 1;
                    toggled(light) => { Theme.appearance = light ? 1 : 2; }
                }
            }
            if root.page == 1: Fields { glyph: root.glyph; }
            if root.page == 0: VerticalLayout {
                spacing: 16px;
                alignment: start;
                HorizontalLayout {
                    alignment: start;
                    PillTabs {
                        tabs: [{ text: "Overview" }, { text: "Details" }, { text: "History" }];
                        current: root.view;
                        selected(index) => { root.view = index; }
                    }
                }
                M3Card {
                    title: "Buttons";
                    icon: root.glyph;
                    badge: "Working";
                    badge-kind: Kind.info;
                    badge-busy: true;
                    HorizontalLayout {
                        spacing: 8px;
                        alignment: start;
                        PillButton { text: "Filled"; }
                        PillButton { text: "Tonal"; style: ButtonStyle.tonal; icon: root.glyph; }
                        PillButton { text: "Outlined"; style: ButtonStyle.outlined; }
                        PillButton { text: "Plain"; style: ButtonStyle.plain; }
                        PillButton { text: "Delete"; style: ButtonStyle.danger; }
                        PillButton { text: "Disabled"; enabled: false; }
                        PillButton { text: "Busy"; busy: true; }
                    }
                    HorizontalLayout {
                        spacing: 8px;
                        alignment: start;
                        PillButton { text: "Compact"; compact: true; style: ButtonStyle.tonal; }
                        PillButton { text: "Compact"; compact: true; icon: root.glyph; }
                        PillIconButton { icon: root.glyph; label: "Tune"; size: 32px; icon-size: 18px; }
                        PillIconButton { icon: root.glyph; label: "Tune"; checked: true; size: 32px; icon-size: 18px; }
                        PillTab { text: "Alone"; active: true; }
                        PillTab { text: "Alone"; }
                    }
                }
                M3Card {
                    HorizontalLayout {
                        spacing: 16px;
                        M3Input { placeholder: "Search settings"; icon: root.glyph; }
                        M3Input { text: "secret"; password: true; label: "Password"; }
                        M3Input { text: "wrong"; invalid: true; label: "Wrong"; }
                    }
                    HorizontalLayout {
                        spacing: 16px;
                        VerticalLayout {
                            alignment: center;
                            horizontal-stretch: 1;
                            spacing: 4px;
                            Heading { text: "Follow the wallpaper"; }
                            Body { text: "The palette is made from its most suitable colour."; color: Theme.on-surface-variant; }
                        }
                        VerticalLayout {
                            alignment: center;
                            M3Toggle { label: "Follow"; checked: root.on; toggled(on) => { root.on = on; } }
                        }
                        VerticalLayout { alignment: center; M3Toggle { label: "Off"; } }
                        VerticalLayout { alignment: center; M3Toggle { label: "Disabled"; checked: true; enabled: false; } }
                    }
                    M3Progress { value: 0.62; }
                    HorizontalLayout {
                        spacing: 8px;
                        alignment: start;
                        M3StatusBadge { text: "Idle"; }
                        M3StatusBadge { text: "Info"; kind: Kind.info; }
                        M3StatusBadge { text: "Ready"; kind: Kind.ok; }
                        M3StatusBadge { text: "Old"; kind: Kind.warn; }
                        M3StatusBadge { text: "Failed"; kind: Kind.err; }
                    }
                }
                HorizontalLayout {
                    spacing: 8px;
                    Swatch { name: "primary"; background: Theme.primary; on: Theme.on-primary; }
                    Swatch { name: "secondary"; background: Theme.secondary; on: Theme.on-secondary; }
                    Swatch { name: "tertiary"; background: Theme.tertiary; on: Theme.on-tertiary; }
                    Swatch { name: "lowest"; background: Theme.surface-container-lowest; on: Theme.on-surface; }
                    Swatch { name: "low"; background: Theme.surface-container-low; on: Theme.on-surface; }
                    Swatch { name: "container"; background: Theme.surface-container; on: Theme.on-surface; }
                    Swatch { name: "high"; background: Theme.surface-container-high; on: Theme.on-surface; }
                    Swatch { name: "highest"; background: Theme.surface-container-highest; on: Theme.on-surface; }
                }
            }
        }
    }
}
koon_theme::theme_bindings!();

fn main() -> Result<(), slint::PlatformError> {
    let ui = Gallery::new()?;
    koon_theme::watch::start(&ui, apply_theme);
    ui.run()
}
