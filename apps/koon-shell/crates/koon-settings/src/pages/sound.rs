//! Sound: devices, levels and the PipeWire buffer.

use koon_core::audio::{QUANTA, Sink, Volume};

use super::level_slider;
use crate::form::{Form, option};
use crate::system::{Level, SystemMessage as M};
use crate::{App, Message, RowKind, strings};

pub fn form(app: &App, page: &mut Form) {
    if !app.sound_loaded {
        return page.hint(strings::LOADING.get());
    }
    let s = &app.sound;
    page.card(strings::OUTPUT.get());
    device(
        page,
        strings::NO_OUTPUT.get(),
        Level::Output,
        s.output,
        &s.sinks,
    );
    page.card(strings::INPUT.get());
    device(
        page,
        strings::NO_INPUT.get(),
        Level::Input,
        s.input,
        &s.sources,
    );
    buffer(page, s.quantum);
}

fn device(page: &mut Form, none: &str, level: Level, volume: Option<Volume>, devices: &[Sink]) {
    if let Some(v) = volume {
        level_slider(page, strings::SOUND_VOLUME.get(), level, v.percent);
        let mute = move |_| Message::System(M::Mute(level));
        page.toggle(strings::MUTED.get(), v.muted, mute);
    }
    if devices.is_empty() {
        return page.hint(none);
    }
    let options = devices.iter().map(|device| {
        let message = Message::System(M::Device(level, device.key.clone()));
        let option = option(&device.name, device.default, message);
        if device.plugged {
            option
        } else {
            option.detail(strings::UNPLUGGED.get())
        }
    });
    page.choose(RowKind::List, "", options);
}

fn buffer(page: &mut Form, quantum: Option<Option<u32>>) {
    page.card(strings::BUFFER.get());
    let Some(current) = quantum else {
        return page.hint(strings::NO_PIPEWIRE.get());
    };
    page.hint(strings::BUFFER_HINT.get());
    let option = |title: String, text: strings::Text, value: Option<u32>| {
        let message = Message::System(M::Quantum(value));
        option(title, current == value, message).detail(text.get())
    };
    let auto = strings::BUFFER_AUTO.get().to_owned();
    let auto = option(auto, strings::BUFFER_AUTO_HINT, None);
    let fixed = QUANTA.map(|quantum| {
        let text = match quantum {
            256 => strings::BUFFER_256,
            512 => strings::BUFFER_512,
            1024 => strings::BUFFER_1024,
            _ => strings::BUFFER_2048,
        };
        option(quantum.to_string(), text, Some(quantum))
    });
    page.choose(RowKind::List, "", std::iter::once(auto).chain(fixed));
}
