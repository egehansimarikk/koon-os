//! What the pages show (Sound, Power, Date & time and Startup in their own modules). Each
//! describes its cards with a [`Form`]; nothing is changed here.

mod datetime;
pub mod impulse;
mod power;
mod sound;
mod startup;

use koon_core::config::{Accent, GLASS_OPACITY_RANGE, Motion, NotifyPosition};
use koon_core::dbus::network::NetworkStatus;
use koon_core::display::SCALES;
use koon_core::icons::symbolic;
use koon_core::night_light::{self, NightLight};
use koon_core::setup::Libinput;

use crate::form::{Button, Field, Form, Item, Slider, option};
use crate::system::{Level, SystemMessage};
use crate::{
    App, BtAction, GITHUB_URL, ICON_SIZES, KOFI_URL, KREOSUS_URL, Kind, Layout, Message, Module,
    Page, RowKind, SECURE_BOOT_COMMAND, TOAST_SECS, clock_flags, strings,
};

/// Networks listed (strongest first).
const MAX_NETWORKS: usize = 12;
/// Size of the icons of pinned apps, as in `ui/rows.slint`.
const PIN_ICON: f32 = 28.0;

/// The cards of the open page. `dark` is how the window looks, `scale` its
/// scale factor.
pub fn form(app: &App, dark: bool, scale: f32) -> Form {
    let mut form = Form::default();
    let page = &mut form;
    match app.page {
        Page::Quick
        | Page::General
        | Page::Bar
        | Page::Background
        | Page::Interface
        | Page::Services
        | Page::Advanced => impulse::form(app, page),
        Page::Network => network(app, page),
        Page::Display => display(app, page),
        Page::Sound => sound::form(app, page),
        Page::Power => power::form(app, page),
        Page::DateTime => datetime::form(app, page),
        Page::Input => input(app, page),
        Page::Appearance => appearance(app, page, dark),
        Page::Panel => panel(app, page),
        Page::Dock => dock(app, page, scale),
        Page::Startup => startup::form(app, page),
        Page::Shortcuts => shortcuts(app, page),
        Page::About => about(app, page),
    }
    form
}

/// A volume or brightness slider in percent.
fn level_slider(page: &mut Form, label: &'static str, level: Level, percent: u8) {
    let slider = Slider {
        label,
        text: format!("{percent}%"),
        value: f32::from(percent.min(100)),
        range: (0.0, 100.0),
        step: 1.0,
    };
    let set = move |v: f32| Message::System(SystemMessage::Level(level, v.round() as u8));
    page.slider(slider, set, None);
}

// ---------------------------------------------------------------------------
// Appearance
// ---------------------------------------------------------------------------

fn appearance(app: &App, page: &mut Form, dark: bool) {
    let a = &app.config.appearance;

    page.card("");
    let label = strings::PERFORMANCE.get();
    page.toggle(label, a.performance_mode, Message::PerformanceMode);
    page.hint(strings::PERFORMANCE_HINT.get());
    if app.light && !a.performance_mode {
        page.hint(strings::PERFORMANCE_AUTO.get());
    }

    // Accent: the presets, and the colour typed below them.
    page.card(strings::ACCENT.get());
    let typed = crate::typed_accent(&app.accent_input);
    let custom = match a.accent {
        Accent::Custom(_) => typed.or(Some(a.accent)),
        _ => typed,
    };
    let swatches = Accent::NAMED.into_iter().chain(custom).map(|accent| {
        let picked = a.accent == accent;
        option(accent_label(accent), picked, Message::Accent(accent))
            .color(app.swatch(accent, dark))
    });
    page.choose(RowKind::Swatches, "", swatches);
    let submit = typed
        .filter(|t| *t != a.accent)
        .map(|_| Message::AccentSubmit);
    let field = Field {
        title: strings::ACCENT_CUSTOM_LABEL.get().into(),
        width: 140.0,
        text: app.accent_input.clone(),
        placeholder: koon_theme::Seed::FALLBACK.to_string(),
        invalid: typed.is_none() && !app.accent_input.trim().is_empty(),
        buttons: vec![Button::tonal(strings::SET.get(), submit.clone())],
        submit,
        ..Field::default()
    };
    page.field(field, Message::AccentInput);

    // Glass: the opacity only counts while the blur is on.
    page.card(strings::GLASS.get());
    page.toggle(strings::BLUR.get(), a.blur, Message::Blur);
    page.hint(strings::BLUR_HINT.get());
    if a.blur {
        let value = a.glass();
        let slider = Slider {
            label: strings::GLASS_LABEL.get(),
            text: format!("{:.0}%", value * 100.0),
            value,
            range: GLASS_OPACITY_RANGE,
            step: 0.01,
        };
        page.slider(slider, Message::Glass, Some(Message::GlassRelease));
    }

    page.card(strings::MOTION.get());
    let motions = Motion::ALL.map(|motion| {
        let (title, detail) = match motion {
            Motion::Smooth => (strings::MOTION_SMOOTH, strings::MOTION_SMOOTH_HINT),
            Motion::Fast => (strings::MOTION_FAST, strings::MOTION_FAST_HINT),
            Motion::Reduced => (strings::MOTION_REDUCED, strings::MOTION_REDUCED_HINT),
        };
        let message = Message::Motion(motion);
        option(title.get(), a.motion == motion, message).detail(detail.get())
    });
    page.choose(RowKind::Tiles, "", motions);

    // App style
    page.card(strings::THEME.get());
    match app.dark {
        None => page.hint(strings::NO_GSETTINGS.get()),
        Some(dark) => {
            let styles = [(strings::THEME_DARK, true), (strings::THEME_LIGHT, false)];
            let styles = styles.map(|(t, on)| option(t.get(), dark == on, Message::Dark(on)));
            page.choose(RowKind::Tiles, "", styles);
            page.hint(strings::THEME_HINT.get());
        }
    }

    page.card(strings::LANGUAGE.get());
    let turkish = strings::turkish();
    let languages = [(strings::LANG_TR, true), (strings::LANG_EN, false)];
    let languages = languages.map(|(t, on)| option(t, turkish == on, Message::Language(on)));
    page.choose(RowKind::Tiles, "", languages);
    page.hint(strings::LANGUAGE_HINT.get());

    // Can be very long, so it comes last.
    page.card(strings::WALLPAPER.get());
    wallpaper(app, page);
}

fn wallpaper(app: &App, page: &mut Form) {
    page.hint(strings::WALLPAPER_HINT.get());
    if !app.wallpapers_loaded {
        page.hint(strings::LOADING.get());
    } else if app.wallpapers.is_empty() {
        page.hint(strings::NO_WALLPAPERS.get());
    } else {
        let pictures = app.wallpapers.iter().map(|w| {
            let picked = app.wallpaper.as_deref() == Some(w.path.as_path());
            let name = w.path.file_name().unwrap_or_default().to_string_lossy();
            option(&*name, picked, Message::PickWallpaper(w.path.clone())).picture(w.thumb.clone())
        });
        page.choose(RowKind::Pictures, "", pictures);
    }
    let submit = (!app.wallpaper_input.trim().is_empty()).then_some(Message::WallpaperPathSubmit);
    let mut buttons = vec![Button::tonal(strings::SET.get(), submit.clone())];
    if app.file_chooser.is_some() {
        let choose = Button::tonal(strings::CHOOSE_FILE.get(), Some(Message::ChooseFile));
        buttons.push(choose.icon(symbolic::FOLDER));
    }
    let field = Field {
        text: app.wallpaper_input.clone(),
        placeholder: strings::WALLPAPER_PATH.get().into(),
        submit,
        buttons,
        ..Field::default()
    };
    page.field(field, Message::WallpaperPath);
}

fn accent_label(accent: Accent) -> &'static str {
    match accent {
        Accent::Auto => strings::ACCENT_AUTO,
        Accent::Sky => strings::ACCENT_SKY,
        Accent::Indigo => strings::ACCENT_INDIGO,
        Accent::Emerald => strings::ACCENT_EMERALD,
        Accent::Rose => strings::ACCENT_ROSE,
        Accent::Amber => strings::ACCENT_AMBER,
        Accent::Custom(_) => strings::ACCENT_CUSTOM,
    }
    .get()
}

// ---------------------------------------------------------------------------
// Panel & notifications
// ---------------------------------------------------------------------------

fn panel(app: &App, page: &mut Form) {
    let p = &app.config.panel;
    let (h24, seconds) = clock_flags(&p.clock_format);
    page.card(strings::CLOCK.get());
    page.toggle(strings::CLOCK_24H.get(), h24, Message::Clock24);
    page.toggle(strings::CLOCK_SECONDS.get(), seconds, Message::ClockSeconds);
    page.toggle(strings::CLOCK_DATE.get(), p.show_date, Message::ShowDate);

    page.card(strings::MODULES.get());
    for module in Module::ALL {
        let message = move |on| Message::Module(module, on);
        page.toggle(module.label(), module.get(p), message);
    }

    let n = &app.config.notify;
    page.card(strings::NOTIFICATIONS.get());
    match app.center {
        Some(center) => {
            let label = strings::DND.get();
            page.toggle_with(Some(symbolic::MOON), label, center.dnd, Message::Dnd);
        }
        None => page.item(Item {
            name: strings::DND.get().into(),
            icon: Some(symbolic::MOON),
            remark: strings::NOTIFY_OFFLINE.get(),
            flat: true,
            ..Item::default()
        }),
    }
    page.hint(strings::DND_HINT.get());
    let secs = (n.default_timeout_ms as f32 / 1000.0).clamp(TOAST_SECS.0, TOAST_SECS.1);
    let slider = Slider {
        label: strings::TOAST_DURATION.get(),
        text: format!("{secs:.0} s"),
        value: secs,
        range: TOAST_SECS,
        step: 1.0,
    };
    page.slider(slider, Message::ToastSecs, Some(Message::ToastRelease));
    page.heading(strings::POSITION.get(), None);
    let positions = [
        (strings::TOP_RIGHT, NotifyPosition::TopRight),
        (strings::BOTTOM_RIGHT, NotifyPosition::BottomRight),
    ];
    let positions = positions.map(|(title, position)| {
        option(
            title.get(),
            n.position == position,
            Message::Position(position),
        )
    });
    page.choose(RowKind::Tiles, "", positions);
}

// ---------------------------------------------------------------------------
// Dock
// ---------------------------------------------------------------------------

fn dock(app: &App, page: &mut Form, scale: f32) {
    let d = &app.config.dock;
    let size = f32::from(d.icon_size).clamp(ICON_SIZES.0, ICON_SIZES.1);
    page.card(strings::DOCK_LOOK.get());
    let slider = Slider {
        label: strings::ICON_SIZE.get(),
        text: format!("{size:.0} px"),
        value: size,
        range: ICON_SIZES,
        step: 1.0,
    };
    page.slider(slider, Message::IconSize, Some(Message::IconSizeRelease));
    let label = strings::MAGNIFICATION.get();
    page.toggle(label, d.magnification, Message::Magnification);
    page.toggle(
        strings::INTELLI_HIDE.get(),
        d.intelli_hide,
        Message::IntelliHide,
    );
    page.hint(strings::INTELLI_HIDE_HINT.get());

    page.card(strings::PINNED.get());
    if app.pins.is_empty() {
        page.hint(strings::NO_PINS.get());
    }
    let last = app.pins.len().saturating_sub(1);
    for (i, id) in app.pins.iter().enumerate() {
        let entry = app.entry(id);
        let icon = app.pin_icons.get(id).and_then(Option::as_ref);
        let up = (i > 0).then_some(Message::PinMove(i, true));
        let down = (i < last).then_some(Message::PinMove(i, false));
        page.item(Item {
            key: id.clone(),
            name: entry.map_or_else(|| id.clone(), |e| e.name.clone()),
            detail: match entry {
                Some(_) => id.clone(),
                None => format!("{id} · {}", strings::NOT_INSTALLED.get()),
            },
            // Without an icon, or while it is being read.
            icon: icon.is_none().then_some(symbolic::APP_FALLBACK),
            picture: icon.map(|icon| icon.at(PIN_ICON, scale)),
            buttons: vec![
                Button::round(symbolic::CHEVRON_UP, strings::MOVE_UP.get(), up),
                Button::round(symbolic::CHEVRON_DOWN, strings::MOVE_DOWN.get(), down),
                Button::round(
                    symbolic::TRASH,
                    strings::REMOVE.get(),
                    Some(Message::PinRemove(i)),
                ),
            ],
            ..Item::default()
        });
    }
}

// ---------------------------------------------------------------------------
// Display & night light
// ---------------------------------------------------------------------------

fn display(app: &App, page: &mut Form) {
    page.card(strings::DISPLAYS.get());
    match &app.outputs {
        None => page.hint(strings::LOADING.get()),
        Some(Err(err)) => page.hint(&*strings::error(err)),
        Some(Ok(outputs)) => {
            page.hint(strings::DISPLAY_HINT.get());
            for output in outputs {
                screen(app, page, output);
            }
        }
    }
    night_light_card(app, page);
}

fn screen(app: &App, page: &mut Form, o: &koon_core::display::Output) {
    if o.description.is_empty() {
        page.heading(&o.name, None);
    } else {
        page.heading(&format!("{} — {}", o.name, o.description), None);
    }
    let Some(choice) = app.output_choice.get(&o.name).copied() else {
        page.hint(strings::DISABLED.get());
        return;
    };
    let resolutions = o.resolutions().into_iter().take(8).map(|(w, h)| {
        let message = Message::OutputResolution(o.name.clone(), (w, h));
        option(format!("{w}×{h}"), choice.resolution == (w, h), message)
    });
    page.choose(RowKind::Chips, strings::RESOLUTION.get(), resolutions);
    let modes = o.modes_for(choice.resolution.0, choice.resolution.1);
    let rates = modes.into_iter().map(|m| {
        let title = match m.hz() {
            // Virtual outputs have no refresh rate.
            0 => "—".to_string(),
            hz => format!("{hz} Hz"),
        };
        let message = Message::OutputRefresh(o.name.clone(), m.hz());
        option(title, choice.hz == m.hz(), message)
    });
    page.choose(RowKind::Chips, strings::REFRESH.get(), rates);
    let scales = SCALES.into_iter().map(|s| {
        let message = Message::OutputScale(o.name.clone(), s);
        option(
            format!("{:.0}%", s * 100.0),
            (choice.scale - s).abs() < 0.01,
            message,
        )
    });
    page.choose(RowKind::Chips, strings::SCALE.get(), scales);

    let busy = app.applying_output.as_deref() == Some(o.name.as_str());
    let changed = o.current_mode().is_none_or(|m| {
        (m.width, m.height) != choice.resolution || m.hz() != choice.hz || o.scale != choice.scale
    });
    let apply =
        (app.applying_output.is_none() && changed).then(|| Message::OutputApply(o.name.clone()));
    let label = if busy {
        strings::APPLYING
    } else {
        strings::APPLY
    };
    page.button_row(vec![Button::filled(label.get(), apply)]);
}

fn night_light_card(app: &App, page: &mut Form) {
    let title = strings::NIGHT_LIGHT.get();
    page.card(title);
    if !app.has_wlsunset {
        page.hint(strings::NO_WLSUNSET.get());
        return;
    }
    let night = app.night;
    let set = |night: NightLight| Message::System(SystemMessage::Night(night));
    page.toggle(title, night.enabled, move |enabled| {
        set(NightLight { enabled, ..night })
    });
    if !night.enabled {
        return;
    }
    let (lo, hi) = night_light::TEMPERATURE;
    let slider = Slider {
        label: strings::NIGHT_TEMPERATURE.get(),
        text: format!("{} K", night.temperature),
        value: f32::from(night.temperature),
        range: (f32::from(lo), f32::from(hi)),
        step: 100.0,
    };
    let preview = move |v: f32| {
        let temperature = v as u16;
        Message::System(SystemMessage::NightPreview(NightLight {
            temperature,
            ..night
        }))
    };
    let apply = Message::System(SystemMessage::NightApply);
    page.slider(slider, preview, Some(apply));
    let times = [
        (strings::NIGHT_SUNSET, strings::NIGHT_SUNSET_HINT, false),
        (strings::NIGHT_ALL_DAY, strings::NIGHT_ALL_DAY_HINT, true),
    ];
    let times = times.map(|(title, detail, all_day)| {
        let message = set(NightLight { all_day, ..night });
        option(title.get(), night.all_day == all_day, message).detail(detail.get())
    });
    page.choose(RowKind::Tiles, "", times);
}

// ---------------------------------------------------------------------------
// Mouse & keyboard
// ---------------------------------------------------------------------------

fn input(app: &App, page: &mut Form) {
    page.card(strings::KEYBOARD.get());
    let layouts = [
        (strings::LAYOUT_TR, Layout::Turkish),
        (strings::LAYOUT_US, Layout::Us),
    ];
    let layouts =
        layouts.map(|(title, l)| option(title.get(), app.layout == Some(l), Message::Layout(l)));
    page.choose(RowKind::Tiles, "", layouts);

    let p = app.libinput;
    let speed = |page: &mut Form, value: f32, with: fn(Libinput, f32) -> Libinput| {
        let slider = Slider {
            label: strings::POINTER_SPEED.get(),
            text: format!("{value:+.1}"),
            value,
            range: (-1.0, 1.0),
            step: 0.1,
        };
        let preview = move |v| Message::PointerPreview(with(p, v));
        page.slider(slider, preview, Some(Message::PointerSave));
    };
    page.card(strings::MOUSE.get());
    speed(page, p.mouse_speed, |p, mouse_speed| Libinput {
        mouse_speed,
        ..p
    });
    let natural = strings::NATURAL_SCROLL.get();
    page.toggle(
        natural,
        p.mouse_natural_scroll,
        move |mouse_natural_scroll| {
            Message::Pointer(Libinput {
                mouse_natural_scroll,
                ..p
            })
        },
    );

    page.card(strings::TOUCHPAD.get());
    speed(page, p.touchpad_speed, |p, touchpad_speed| Libinput {
        touchpad_speed,
        ..p
    });
    page.toggle(
        natural,
        p.touchpad_natural_scroll,
        move |touchpad_natural_scroll| {
            Message::Pointer(Libinput {
                touchpad_natural_scroll,
                ..p
            })
        },
    );
    page.toggle(
        strings::TAP_TO_CLICK.get(),
        p.tap_to_click,
        move |tap_to_click| Message::Pointer(Libinput { tap_to_click, ..p }),
    );
}

// ---------------------------------------------------------------------------
// Shortcuts
// ---------------------------------------------------------------------------

fn shortcuts(app: &App, page: &mut Form) {
    page.card(strings::PAGE_SHORTCUTS.get());
    if app.keybinds.is_empty() {
        page.hint(strings::SHORTCUTS_EMPTY.get());
        return;
    }
    page.hint(strings::SHORTCUTS_HINT.get());
    for (i, k) in app.keybinds.iter().enumerate() {
        let action = strings::action(&k.action).into_owned();
        let Some((_, typed)) = app.key_edit.as_ref().filter(|(at, _)| *at == i) else {
            page.item(Item {
                key: i.to_string(),
                name: action,
                text: k.pretty_key(),
                remark: if k.on_release {
                    strings::ON_RELEASE.get()
                } else {
                    ""
                },
                flat: true,
                buttons: vec![Button::tonal(
                    strings::EDIT.get(),
                    Some(Message::KeyEdit(i)),
                )],
                ..Item::default()
            });
            continue;
        };
        let valid = koon_core::keybinds::valid_key(typed.trim());
        let save = valid.then_some(Message::KeySave);
        let field = Field {
            title: action,
            detail: strings::SHORTCUTS_KEY_HINT.get(),
            text: typed.clone(),
            placeholder: k.key.clone(),
            invalid: !valid,
            submit: save.clone(),
            buttons: vec![
                Button::filled(strings::SAVE.get(), save),
                Button::tonal(strings::CANCEL.get(), Some(Message::KeyCancel)),
            ],
            ..Field::default()
        };
        page.field(field, Message::KeyInput);
    }
}

// ---------------------------------------------------------------------------
// Network & Bluetooth
// ---------------------------------------------------------------------------

fn network(app: &App, page: &mut Form) {
    wifi(app, page);
    links(app, page);
    bluetooth(app, page);
}

/// Wired and Wi-Fi adapters with their addresses.
fn links(app: &App, page: &mut Form) {
    page.card(strings::CONNECTIONS.get());
    if app.net.status.is_none() {
        return page.hint(strings::LOADING.get());
    }
    if app.net.links.is_empty() {
        return page.hint(strings::NO_LINKS.get());
    }
    for link in &app.net.links {
        let (icon, kind) = if link.wifi {
            (symbolic::WIFI, strings::WIFI)
        } else {
            (symbolic::ETHERNET, strings::ETHERNET)
        };
        let badge = if link.connected {
            (strings::CONNECTED.get(), Kind::Ok)
        } else {
            (strings::NOT_CONNECTED.get(), Kind::Idle)
        };
        page.item(Item {
            name: format!("{} ({})", kind.get(), link.interface),
            icon: Some(icon),
            badge: Some(badge),
            active: link.connected,
            ..Item::default()
        });
        for (label, value) in [
            (strings::IP, link.addresses.join(", ")),
            (strings::GATEWAY.get(), link.gateway.clone()),
            (strings::DNS, link.dns.join(", ")),
            (strings::MAC, link.mac.clone()),
        ] {
            if !value.is_empty() {
                page.fact(label, value, true);
            }
        }
    }
}

fn wifi(app: &App, page: &mut Form) {
    let net = &app.net;
    page.card(strings::WIFI.get());
    if !net.has_wifi {
        return page.hint(strings::NO_WIFI.get());
    }
    let enabled = net.wifi_enabled.unwrap_or(false);
    page.toggle(strings::ENABLE_WIFI.get(), enabled, Message::WifiToggle);
    page.text(match &net.status {
        None => strings::LOADING.get().to_string(),
        Some(NetworkStatus::Disconnected | NetworkStatus::Unknown) => {
            strings::NOT_CONNECTED.get().to_string()
        }
        Some(s) => format!("{} {}", strings::CONNECTED_TO.get(), s.label()),
    });
    if !enabled {
        return;
    }
    let scan = Button::tonal(strings::SCAN.get(), Some(Message::WifiScan));
    page.heading(strings::NETWORKS.get(), Some(scan));
    if app.access_points.is_empty() {
        page.hint(strings::NO_NETWORKS.get());
    }
    for ap in app.access_points.iter().take(MAX_NETWORKS) {
        let selected = app.selected_ap.as_deref() == Some(ap.ssid.as_str());
        let mut buttons = Vec::new();
        if ap.saved {
            let forget = (!app.wifi_busy).then(|| Message::WifiForget(ap.ssid.clone()));
            buttons.push(Button::outlined(strings::FORGET.get(), forget));
        }
        page.item(Item {
            name: ap.ssid.clone(),
            icon: Some(symbolic::wifi(ap.strength)),
            text: format!("{}%", ap.strength),
            active: ap.active,
            chosen: selected || ap.active,
            locked: ap.secured,
            press: Some(Message::ApPick(ap.ssid.clone())),
            disabled: ap.active || app.wifi_busy,
            buttons,
            ..Item::default()
        });
        if !selected {
            continue;
        }
        // New here, or its saved profile didn't connect.
        if ap.secured && (!ap.known || app.wifi_error.is_some()) {
            let connect = (!app.wifi_busy).then_some(Message::WifiConnect);
            let label = if app.wifi_busy {
                strings::CONNECTING
            } else {
                strings::CONNECT
            };
            let field = Field {
                text: app.password.clone(),
                placeholder: strings::PASSWORD.get().into(),
                secret: true,
                invalid: app.wifi_error.is_some(),
                submit: connect.clone(),
                buttons: vec![Button::filled(label.get(), connect)],
                ..Field::default()
            };
            page.field(field, Message::Password);
        } else if app.wifi_busy {
            page.hint(strings::CONNECTING.get());
        }
        if let Some(err) = &app.wifi_error {
            page.error(&*strings::error(err));
        }
    }
}

fn bluetooth(app: &App, page: &mut Form) {
    let bt = &app.net.bluetooth;
    page.card(strings::BLUETOOTH.get());
    if bt.adapter.is_none() {
        return page.hint(strings::NO_BLUETOOTH.get());
    }
    page.toggle(strings::BLUETOOTH.get(), bt.powered, Message::BtPower);
    if !bt.powered {
        return;
    }

    let action = |path: &String, label: strings::Text, action: BtAction| {
        let free = !app.bt_busy.contains(path);
        let message = free.then(|| Message::BtDevice(path.clone(), action));
        match action {
            BtAction::Forget => Button::outlined(label.get(), message),
            _ => Button::tonal(label.get(), message),
        }
    };
    page.heading(strings::MY_DEVICES.get(), None);
    if bt.devices.is_empty() {
        page.hint(strings::NO_DEVICES.get());
    }
    for dev in &bt.devices {
        let state = if dev.connected {
            strings::CONNECTED
        } else {
            strings::PAIRED
        };
        let toggle = if dev.connected {
            action(&dev.path, strings::DISCONNECT, BtAction::Disconnect)
        } else {
            action(&dev.path, strings::CONNECT, BtAction::Connect)
        };
        page.item(Item {
            key: dev.path.clone(),
            name: dev.name.clone(),
            detail: match dev.battery {
                Some(battery) => format!("{} · {battery}%", state.get()),
                None => state.get().into(),
            },
            icon: Some(symbolic::BLUETOOTH),
            active: dev.connected,
            buttons: vec![toggle, action(&dev.path, strings::FORGET, BtAction::Forget)],
            ..Item::default()
        });
    }

    let label = if app.bt_scanning {
        strings::SEARCHING
    } else {
        strings::SEARCH_DEVICES
    };
    let search = Button::tonal(label.get(), (!app.bt_scanning).then_some(Message::BtScan));
    page.heading(strings::AVAILABLE.get(), Some(search));
    for dev in &bt.available {
        page.item(Item {
            key: dev.path.clone(),
            name: dev.name.clone(),
            detail: dev.rssi.map(|r| format!("{r} dBm")).unwrap_or_default(),
            icon: Some(symbolic::BLUETOOTH),
            buttons: vec![action(&dev.path, strings::PAIR, BtAction::Pair)],
            ..Item::default()
        });
    }
}

// ---------------------------------------------------------------------------
// About
// ---------------------------------------------------------------------------

fn about(app: &App, page: &mut Form) {
    let version = env!("CARGO_PKG_VERSION");
    page.card("");
    page.about(
        symbolic::LOGO,
        strings::OS_NAME,
        format!("koon-shell v{version}"),
    );

    page.card(strings::SOFTWARE.get());
    if let Some(s) = &app.sys {
        page.fact(strings::OS.get(), &s.os, false);
        if let Some(version) = &s.image_version {
            page.fact(strings::IMAGE_VERSION.get(), version, false);
        }
        page.fact("koon-shell", version, false);
        let hyprland = s
            .hyprland
            .as_deref()
            .unwrap_or(strings::NOT_INSTALLED.get());
        page.fact("Hyprland", hyprland, false);
        page.fact(strings::KERNEL.get(), &s.kernel, false);
        page.fact(strings::HOSTNAME.get(), &s.hostname, false);
    } else {
        page.hint(strings::LOADING.get());
    }

    page.card(strings::HARDWARE.get());
    if let Some(s) = &app.sys {
        let cpu = match s.threads {
            0 => s.cpu.clone(),
            n => format!("{} ({n} {})", s.cpu, strings::THREADS.get()),
        };
        page.fact(strings::CPU.get(), cpu, false);
        for gpu in &s.gpus {
            page.fact(strings::GPU.get(), gpu, false);
        }
        page.fact(strings::MEMORY.get(), s.memory_label(), false);
    } else {
        page.hint(strings::LOADING.get());
    }

    page.card(strings::SECURE_BOOT.get());
    page.text(strings::SECURE_BOOT_BODY.get());
    let password = (strings::PASSWORD.get(), strings::MOK_PASSWORD);
    page.codes(&[("", SECURE_BOOT_COMMAND), password]);
    let enroll = app.has_ujust.then_some(Message::EnrollKey);
    let enroll = Button::filled(strings::ENROLL.get(), enroll).icon(symbolic::LOCK);
    page.button_row(vec![enroll]);
    if !app.has_ujust {
        page.hint(strings::NO_UJUST.get());
    }

    page.card(strings::PROJECT.get());
    let link = |icon, label, url| Button::tonal(label, Some(Message::OpenUrl(url))).icon(icon);
    page.button_row(vec![
        link(symbolic::CODE, strings::GITHUB, GITHUB_URL),
        link(symbolic::HEART, strings::KOFI, KOFI_URL),
        link(symbolic::HEART, strings::KREOSUS, KREOSUS_URL),
    ]);
}
