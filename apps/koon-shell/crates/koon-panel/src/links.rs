//! The global `Links` of the sidebar and the action center: networks,
//! Bluetooth, sound devices and the night light, and what can be done with
//! them. Their state is in [`crate::controls`] and the sidebar's.

use koon_core::audio::Shape;
use koon_core::connect;
use koon_core::icons::{glyph, symbolic};
use koon_core::locale::text;
use koon_core::night_light::{self, NightLight};
use koon_core::ui::{refreshed, truncate};
use koon_m3::Dispatch;
use slint::{ComponentHandle, Global};

use crate::views::sidebar_right::Event;
use crate::{AudioDevice, Links, Message, Panel, SideDialog};

fn event(event: Event) -> Message {
    Message::View(crate::views::Event::SidebarRight(event))
}

pub fn connect<'a, W: ComponentHandle>(ui: &'a W, dispatch: &Dispatch<Message>)
where
    Links<'a>: Global<'a, W>,
{
    let links = ui.global::<Links>();
    connect!(links, dispatch, {
        on_toggle_wifi() => Message::WifiToggle,
        on_pick_network(ssid) => Message::WifiPick(ssid.into()),
        on_leave_network() => Message::WifiLeave,
        on_password_edited(password) => Message::WifiPassword(password.into()),
        on_connect_network() => Message::WifiConnect,
        on_rescan() => Message::WifiOpen,
        on_toggle_bluetooth() => Message::BluetoothToggle,
        on_use_device(path, connected) => Message::BluetoothDevice(path.into(), connected),
        on_pair_device(path) => Message::BluetoothPair(path.into()),
        on_device_menu(path, open) => Message::BluetoothMenu(open.then(|| path.into())),
        on_forget_device(path) => Message::BluetoothForget(path.into()),
        on_scan_devices() => Message::BluetoothScan,
        on_pick_audio(key) => event(Event::PickAudio(key.into())),
        on_toggle_night() => event(Event::NightToggle),
        on_toggle_night_automatic() => event(Event::NightAutomatic),
        on_warmth(value) => event(Event::Warmth(value)),
        on_details() => event(Event::Details),
    });
}

impl Panel {
    pub fn sync_links<'a, W: ComponentHandle>(&self, ui: &'a W)
    where
        Links<'a>: Global<'a, W>,
    {
        let links = ui.global::<Links>();
        let (side, qs) = (&self.views.sidebar_right, &self.qs);
        links.set_wifi(qs.wifi_on());
        links.set_networks(refreshed(links.get_networks(), qs.networks()));
        links.set_asks_password(qs.asks_password());
        links.set_password(qs.password().into());
        links.set_connecting(qs.connecting());
        links.set_wifi_error(qs.wifi_error());
        links.set_bluetooth(qs.bluetooth_on());
        links.set_scanning(qs.scanning());
        links.set_devices(refreshed(links.get_devices(), qs.paired()));
        links.set_available(refreshed(links.get_available(), qs.available()));
        links.set_nothing_available(qs.nothing_available().into());
        links.set_bluetooth_error(qs.bluetooth_error());
        let dialog = side.seen_dialog();
        let devices = match dialog {
            SideDialog::Output => qs.sinks(),
            SideDialog::Input => &side.state.sources,
            _ => &[],
        };
        let devices = devices.iter().map(|device| AudioDevice {
            key: device.key.as_str().into(),
            icon: glyph(match device.shape {
                _ if dialog == SideDialog::Input => symbolic::MIC,
                Shape::Speaker => symbolic::SPEAKER,
                Shape::Headphones => symbolic::HEADPHONES,
                Shape::Headset => symbolic::HEADSET,
                Shape::Screen => symbolic::DISPLAY,
            }),
            name: truncate(&device.name, 120).into(),
            chosen: device.default,
        });
        links.set_audio_devices(refreshed(links.get_audio_devices(), devices.collect()));
        links.set_night(side.state.night.enabled);
        let options = &self.config.impulse;
        let automatic = options.enabled("light.night.automatic");
        links.set_night_automatic(automatic);
        let (warm, cold) = night_light::TEMPERATURE;
        let kelvin = options.number("light.night.colorTemperature");
        let warmth = (f64::from(cold) - kelvin) / f64::from(cold - warm) * 100.;
        links.set_night_warmth(warmth.round().clamp(0., 100.) as i32);
        let hours = NightLight::of(options, true).hours;
        let time = |minute: u16| format!("{:02}:{:02}", minute / 60, minute % 60);
        links.set_night_hours(match hours {
            Some((from, to)) => format!("{} – {}", time(from), time(to)).into(),
            None if automatic => text("Sunset to sunrise", "Gün batımından doğumuna").into(),
            None => text("All day", "Bütün gün").into(),
        });
    }
}
