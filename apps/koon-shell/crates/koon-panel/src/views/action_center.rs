//! The action center of the Waffle family. What it shows is the state of the
//! sidebar of the other one ([`super::sidebar_right`]), which also does most of
//! what can be done here.

use koon_core::audio;
use koon_core::connect;
use koon_core::dbus::mpris::MediaCommand;
use koon_core::icons::glyph;
use koon_core::locale::text;
use koon_core::ui::{Popover, refreshed, truncate};
use koon_m3::{Dispatch, Task};
use slint::{ComponentHandle, Image, PlatformError, SharedString};

use super::media::clean_title;
use super::{sidebar_right, waffle};
use crate::controls::fill_strings;
use crate::{
    ActionCenterWindow, Message, Panel, QuickToggle, SideDialog, apply_look, battery_look, overlay,
};

const TOGGLES: &str = "waffles.actionCenter.toggles";

#[derive(Debug, Clone)]
pub enum Event {
    Gone,
    Switch(usize),
    Open(usize),
    Mute(i32),
    Dsp(bool),
}

#[derive(Default)]
pub struct ActionCenter {
    pub popover: Popover,
}

fn event(event: Event) -> Message {
    Message::View(super::Event::ActionCenter(event))
}

fn side(event: sidebar_right::Event) -> Message {
    Message::View(super::Event::SidebarRight(event))
}

pub fn window(dispatch: &Dispatch<Message>) -> Result<ActionCenterWindow, PlatformError> {
    let ui = ActionCenterWindow::new()?;
    crate::links::connect(&ui, dispatch);
    connect!(ui, dispatch, {
        on_leave() => Message::View(super::Event::Close),
        on_switched(i) => event(Event::Switch(i as usize)),
        on_opened(i) => event(Event::Open(i as usize)),
        on_show(page) => side(sidebar_right::Event::Dialog(page)),
        on_level(which, value) => side(sidebar_right::Event::Level(which, value)),
        on_level_set(which, value) => side(sidebar_right::Event::LevelSet(which, value)),
        on_mute(which) => event(Event::Mute(which)),
        on_app_volume(id, value) => Message::Overlay(overlay::Event::AppVolume(id.cast_unsigned(), value)),
        on_app_mute(id) => Message::Overlay(overlay::Event::AppMute(id.cast_unsigned())),
        on_use_dsp(on) => event(Event::Dsp(on)),
        on_toggle_flash() => side(sidebar_right::Event::Toggle("antiFlashbang")),
        on_settings() => Message::OpenSettings,
        on_media(what) => Message::Media(match what {
            0 => MediaCommand::Previous,
            1 => MediaCommand::PlayPause,
            _ => MediaCommand::Next,
        }),
    });
    Ok(ui)
}

impl Panel {
    /// The chosen toggles, by the names that the sidebar has for them.
    fn action_toggles(&self) -> Vec<String> {
        let names = self.config.impulse.strings(TOGGLES);
        let names = names.map(|name| match name {
            "koonDsp" => "easyEffects",
            name => name,
        });
        names
            .filter(|name| sidebar_right::TOGGLES.contains(name))
            .map(str::to_owned)
            .collect()
    }

    pub(super) fn open_action_center(&mut self) -> Task<Message> {
        self.views.action_center.popover.open();
        self.open_day()
    }

    pub(super) fn close_action_center(&mut self) -> Task<Message> {
        let pace = self.look.pace;
        let popover = &mut self.views.action_center.popover;
        let gone = popover.close_far(pace, event(Event::Gone));
        // The mixer is not followed any longer.
        let mixer = self.follow_overlay();
        Task::batch([gone, mixer, self.close_day()])
    }

    pub(super) fn update_action_center(&mut self, message: Event) -> Task<Message> {
        match message {
            Event::Gone => {
                self.views.action_center.popover.gone();
                self.day_gone();
                Task::none()
            }
            Event::Switch(i) => match self.action_toggles().get(i) {
                Some(kind) => self.use_toggle(kind),
                None => Task::none(),
            },
            Event::Open(i) => match self.action_toggles().get(i) {
                Some(kind) => self.open_menu(kind),
                None => Task::none(),
            },
            Event::Mute(2) => self.use_toggle("mic"),
            Event::Mute(_) => Task::perform(audio::toggle_mute(), |()| Message::QsRefresh),
            Event::Dsp(on) if self.views.sidebar_right.state.dsp == Some(!on) => {
                self.use_toggle("easyEffects")
            }
            Event::Dsp(_) => Task::none(),
        }
    }

    pub fn sync_action_center(&self, ui: &ActionCenterWindow) {
        apply_look(ui, &self.look);
        fill_strings(ui);
        waffle::fill(ui);
        self.sync_links(ui);
        let side = &self.views.sidebar_right;
        let options = &self.config.impulse;
        ui.set_open(self.views.action_center.popover.is_open());
        let even = self
            .config
            .impulse
            .enabled("waffles.tweaks.switchHandlePositionFix");
        ui.global::<crate::Tweaks>().set_switch_handle(even);
        ui.set_bottom(options.enabled("waffles.bar.bottom"));
        ui.set_page(side.dialog);
        let toggles = self.action_toggles().into_iter().map(|kind| {
            let toggle = self.toggle(&kind, 1, (0, 0));
            // These say what they are on.
            let says = matches!(kind.as_str(), "network" | "bluetooth" | "powerProfile");
            let menu = matches!(
                kind.as_str(),
                "network" | "bluetooth" | "nightLight" | "antiFlashbang" | "mic" | "audio"
            );
            QuickToggle {
                name: if says && toggle.on && !toggle.status.is_empty() {
                    toggle.status.clone()
                } else {
                    toggle.name.clone()
                },
                menu: menu && toggle.enabled,
                ..toggle
            }
        });
        ui.set_toggles(refreshed(ui.get_toggles(), toggles.collect()));
        let level = |level: Option<u8>| level.map_or(-1, i32::from);
        ui.set_brightness(level(self.qs.brightness_level()));
        ui.set_volume(level(self.qs.volume_level()));
        ui.set_muted(self.status.volume.is_some_and(|v| v.muted));
        let microphone = side.microphone();
        ui.set_microphone(level(microphone.map(|(level, _)| level)));
        ui.set_microphone_muted(microphone.is_some_and(|(_, muted)| muted));
        ui.set_dsp(side.state.dsp.map_or(-1, i32::from));
        ui.set_flash(options.enabled("light.antiFlashbang.enable"));
        let mixer = matches!(side.dialog, SideDialog::Output | SideDialog::Input);
        let apps = if mixer { self.mixer_apps() } else { Vec::new() };
        ui.set_apps(refreshed(ui.get_apps(), apps));
        ui.set_battery(match self.status.battery {
            Some(battery) => format!("{}%", battery.percent).into(),
            None => SharedString::new(),
        });
        if let Some(battery) = self.status.battery {
            ui.set_battery_icon(glyph(battery_look(battery).0));
        }
        let playing = self.qs.playing();
        let info = playing.info();
        ui.set_plays(info.is_some());
        let Some(info) = info else {
            return;
        };
        let or = |text: &str, other: &str| match text {
            "" => other.to_owned(),
            text => truncate(text, 200),
        };
        let unknown = text("Unknown title", "Bilinmeyen parça");
        ui.set_player(or(&info.identity, text("Media", "Medya")).into());
        ui.set_track(or(clean_title(&info.title), unknown).into());
        ui.set_artist(or(&info.artist, text("Unknown artist", "Bilinmeyen sanatçı")).into());
        ui.set_playing(playing.is_playing());
        ui.set_has_previous(info.can_go_previous);
        ui.set_has_next(info.can_go_next);
        let (art, size): (Image, f32) = playing.art(ui.window().scale_factor());
        ui.set_art(art);
        ui.set_art_size(size);
    }
}

#[cfg(test)]
mod tests {
    use koon_m3::App;
    use koon_m3::testing::Ui;
    use koon_theme::testing::settle;

    use super::super::View;
    use super::*;

    struct Shown(Panel);

    impl App for Shown {
        type Message = Message;
        type Window = ActionCenterWindow;
        fn update(&mut self, message: Message) -> Task<Message> {
            self.0.update(message)
        }
        fn sync(&self, ui: &ActionCenterWindow) {
            self.0.sync_action_center(ui);
        }
    }

    fn open() -> Ui<Shown> {
        let mut panel = crate::tests::waffle();
        let _ = panel.update_view(super::super::Event::Toggle(View::ActionCenter));
        let snapshot = crate::controls::tests::full();
        let _ = panel.update(Message::QsSnapshot(Box::new(snapshot)));
        panel.views.sidebar_right.state.dsp = Some(true);
        let ui = Ui::new(Shown(panel), |_, dispatch| window(&dispatch));
        ui.sync();
        ui.window.invoke_opening();
        settle();
        ui
    }

    #[test]
    fn what_can_be_switched_is_on_pages() {
        let mut ui = open();
        ui.shot("action-center", 384., 800.);
        assert!(ui.can_click("Keep awake") && !ui.can_click("Dark mode"));
        ui.click("Next page");
        settle();
        ui.shot("action-center-page", 384., 800.);
        assert!(ui.can_click("Dark mode"));
        ui.click("Sound output");
        settle();
        ui.shot("action-center-sound", 384., 800.);
        assert!(ui.shows("Kōon DSP"));
        ui.click("Back");
        ui.send(side(sidebar_right::Event::Dialog(SideDialog::Night)));
        settle();
        ui.shot("action-center-night", 384., 800.);
        assert!(ui.can_click("Enable now"));
    }

    #[test]
    fn a_network_opens_before_it_is_joined() {
        let mut ui = open();
        ui.send(side(sidebar_right::Event::Dialog(SideDialog::Wifi)));
        let access = |ssid: &str, active, secured| koon_core::dbus::network::AccessPoint {
            ssid: ssid.into(),
            strength: 70,
            secured,
            sae_only: false,
            active,
            known: false,
            saved: false,
            path: "/".into(),
            device: "/".into(),
        };
        ui.send(Message::WifiList(vec![
            access("Home", true, true),
            access("Café", false, true),
            access("Street", false, false),
        ]));
        settle();
        ui.shot("action-center-wifi", 384., 800.);
        assert!(!ui.shows("Connect"));
        ui.click("Café");
        ui.click("Connect");
        ui.shot("action-center-wifi-password", 384., 800.);
        assert!(ui.shows("Password") && !ui.can_click("Connect"));
        ui.send(side(sidebar_right::Event::Dialog(SideDialog::Bluetooth)));
        settle();
        ui.shot("action-center-bluetooth", 384., 800.);
        let _ = ui.app.0.close_view();
        assert!(ui.app.0.qs.password().is_empty());
    }
}
