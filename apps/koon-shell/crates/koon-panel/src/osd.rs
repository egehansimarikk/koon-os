//! How loud or bright it is now, for `osd.timeout` after a change: a pill at
//! the edge with the bar. In the Waffle family it slides out of the bar. It
//! goes when the pointer comes near.

use std::time::Duration;

use koon_core::audio::{self, Breach, Volume};
use koon_core::connect;
use koon_core::icons::{glyph, symbolic};
use koon_core::impulse::Options;
use koon_core::ui::Popover;
use koon_m3::{Dispatch, Task};
use koon_wayland::{Anchor, Layer, LayerOptions, Margin};
use slint::PlatformError;

use crate::{Message, OsdWindow, Panel, apply_look};

/// Between it and the bar.
const MARGIN: i32 = 10;

/// UI strings.
mod strings {
    koon_core::texts! {
        volume = "Volume", "Ses düzeyi";
        brightness = "Brightness", "Parlaklık";
        jump = "Too loud at once", "Birden fazla yükseldi";
        too_loud = "Louder than allowed", "İzin verilenden yüksek";
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OsdKind {
    Volume,
    Brightness,
}

/// The level that is or was last shown.
#[derive(Default)]
pub struct Osd {
    pub popover: Popover,
    level: Option<(OsdKind, u8, bool)>,
    /// The bar moves to the level instead of starting there.
    glide: bool,
    /// The sound was turned down again.
    warning: Option<Breach>,
    generation: u64,
}

pub fn options() -> LayerOptions {
    LayerOptions {
        layer: Layer::Overlay,
        ..LayerOptions::new("koon-osd")
    }
}

/// It stands at the edge with the bar, beside what that reserves.
pub fn place(o: &Options, options: &mut LayerOptions) {
    let bottom = at_bottom(o);
    let margin = if o.waffle() { 0 } else { MARGIN };
    options.anchor = if bottom { Anchor::BOTTOM } else { Anchor::TOP };
    options.margin = if bottom {
        Margin {
            bottom: margin,
            ..Margin::default()
        }
    } else {
        Margin {
            top: margin,
            ..Margin::default()
        }
    };
}

fn at_bottom(o: &Options) -> bool {
    o.enabled(if o.waffle() {
        "waffles.bar.bottom"
    } else {
        "bar.bottom"
    })
}

pub fn window(dispatch: &Dispatch<Message>) -> Result<OsdWindow, PlatformError> {
    let ui = OsdWindow::new()?;
    connect!(ui, dispatch, { on_leave() => Message::OsdLeave });
    Ok(ui)
}

impl Panel {
    pub(crate) fn show_osd(&mut self, kind: OsdKind, level: u8, muted: bool) -> Task<Message> {
        let osd = &mut self.osd;
        let same_kind = osd.level.is_some_and(|(shown, ..)| shown == kind);
        osd.glide = same_kind && osd.popover.is_shown();
        osd.level = Some((kind, level, muted));
        osd.popover.open();
        osd.warning = None;
        osd.generation += 1;
        let timeout = Duration::from_millis(
            (self.config.impulse.number("osd.timeout") as u64).clamp(100, 60_000),
        );
        Task::after(timeout, Message::OsdTimeout(osd.generation))
    }

    /// Any program changed the volume. What `audio.protection` forbids is
    /// undone.
    pub(crate) fn volume_changed(&mut self, before: Volume, now: Volume) -> Task<Message> {
        let o = &self.config.impulse;
        if let Some((breach, allowed)) = audio::breach(before.percent, now.percent, o) {
            let back = Task::perform(audio::set_volume(allowed), |()| Message::Finished);
            self.status.volume = Some(Volume {
                percent: allowed,
                ..now
            });
            let shown = self.show_osd(OsdKind::Volume, allowed, now.muted);
            self.osd.warning = Some(breach);
            return Task::batch([back, shown]);
        }
        // Not beside a slider that shows it.
        if before == now || self.views.any_is_open() {
            return Task::none();
        }
        self.show_osd(OsdKind::Volume, now.percent.min(100), now.muted)
    }

    pub(crate) fn osd_leave(&mut self) -> Task<Message> {
        self.osd_timeout(self.osd.generation)
    }

    pub(crate) fn osd_timeout(&mut self, generation: u64) -> Task<Message> {
        if generation != self.osd.generation {
            return Task::none();
        }
        self.osd.popover.close(self.look.pace, Message::OsdGone)
    }

    pub(crate) fn sync_osd(&self, ui: &OsdWindow) {
        apply_look(ui, &self.look);
        ui.set_open(self.osd.popover.is_open());
        let Some((kind, level, muted)) = self.osd.level else {
            return;
        };
        let (icon, label) = match (kind, muted) {
            (OsdKind::Volume, true) => (symbolic::VOLUME_MUTED, strings::volume()),
            (OsdKind::Volume, false) => (symbolic::VOLUME, strings::volume()),
            (OsdKind::Brightness, _) => (symbolic::SUN, strings::brightness()),
        };
        ui.set_glide(self.osd.glide);
        ui.set_picture(glyph(icon));
        ui.set_label(label.into());
        ui.set_muted(muted);
        ui.set_level(level.into());
        ui.set_grows(kind == OsdKind::Brightness);
        ui.set_numbered(!self.look.waffle || kind == OsdKind::Volume);
        ui.set_bottom(at_bottom(&self.config.impulse));
        let warning = match self.osd.warning {
            Some(Breach::Jump) => strings::jump(),
            Some(Breach::TooLoud) => strings::too_loud(),
            None => "",
        };
        ui.set_warning(warning.into());
    }
}

#[cfg(test)]
mod tests {
    use koon_m3::App;
    use koon_m3::testing::Ui;
    use koon_theme::testing::settle;
    use slint::ComponentHandle;

    use super::*;
    use crate::tests::panel;

    struct OsdUi(Panel);

    impl App for OsdUi {
        type Message = Message;
        type Window = OsdWindow;

        fn update(&mut self, message: Message) -> Task<Message> {
            self.0.update(message)
        }

        fn sync(&self, ui: &OsdWindow) {
            self.0.sync_osd(ui);
        }
    }

    #[test]
    fn only_the_last_key_hides_it() {
        let mut ui = Ui::new(OsdUi(panel()), |_, _| OsdWindow::new());
        let osd = |ui: &Ui<OsdUi>| (ui.app.0.osd.popover.is_open(), ui.app.0.osd.glide);
        ui.send(Message::Osd(OsdKind::Volume, None, false));
        assert!(!ui.app.0.osd.popover.is_shown(), "no level is known");
        ui.send(Message::Osd(OsdKind::Volume, Some(40), false));
        assert_eq!(osd(&ui), (true, false));
        settle();
        ui.shot("osd", 180.0, 48.0);
        ui.send(Message::Osd(OsdKind::Volume, Some(45), false));
        assert_eq!(osd(&ui), (true, true));
        ui.send(Message::OsdTimeout(1));
        assert_eq!(osd(&ui), (true, true), "a newer one is shown");
        // Another level starts where it is.
        ui.send(Message::Osd(OsdKind::Brightness, Some(80), false));
        assert_eq!(osd(&ui), (true, false));
        ui.send(Message::OsdTimeout(3));
        assert!(!ui.window.get_open() && ui.app.0.osd.popover.is_shown());
        ui.send(Message::OsdGone);
        assert!(!ui.app.0.osd.popover.is_shown());
        ui.window.hide().unwrap();
    }

    #[test]
    fn a_loud_program_is_turned_down() {
        let mut ui = Ui::new(OsdUi(panel()), |_, _| OsdWindow::new());
        let levels = |percent| {
            Message::Bar(crate::bar::Event::Levels(audio::Levels {
                output: Some(Volume {
                    percent,
                    muted: false,
                }),
                input: None,
            }))
        };
        ui.send(levels(30));
        assert!(!ui.app.0.osd.popover.is_shown(), "that was so before");
        ui.send(levels(60));
        assert!(ui.app.0.osd.popover.is_shown());
        assert_eq!(ui.window.get_warning(), "");
        let o = &ui.app.0.config.impulse;
        ui.app.0.config.impulse = o.with("audio.protection.enable", true.into());
        ui.send(levels(90));
        assert_eq!(ui.window.get_level(), 60);
        assert_eq!(ui.window.get_warning(), "Too loud at once");
        settle();
        ui.shot("osd-warning", 220.0, 104.0);
    }

    #[test]
    fn it_looks_like_its_family() {
        let mut ui = Ui::new(OsdUi(crate::tests::waffle()), |_, _| OsdWindow::new());
        ui.send(Message::Osd(OsdKind::Volume, Some(40), false));
        settle();
        ui.shot("osd-waffle", 218.0, 72.0);
        let mut options = options();
        place(&ui.app.0.config.impulse, &mut options);
        assert_eq!(options.anchor, Anchor::BOTTOM);
    }
}
