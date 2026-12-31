//! Mini OSD: a small level indicator at the bottom centre (above the dock)
//! that appears for `[osd].timeout_ms` when volume or brightness changes.
//! It fades in and out, and its bar glides to a new level.

use std::time::Duration;

use koon_core::icons::{glyph, symbolic};
use koon_core::ui::Popover;
use koon_m3::Task;
use koon_wayland::{Anchor, InputRegion, Layer, LayerOptions, Margin};

use crate::{Message, OsdWindow, Panel, apply_look};

/// Gap above whatever reserves the bottom edge (the dock).
const BOTTOM_MARGIN: i32 = 16;

/// UI strings.
mod strings {
    koon_core::texts! {
        volume = "Volume", "Ses düzeyi";
        brightness = "Brightness", "Parlaklık";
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
    generation: u64,
}

/// Exclusive zone 0: the compositor keeps it clear of the dock's reserved
/// area, so it floats just above the dock.
pub fn options() -> LayerOptions {
    LayerOptions {
        layer: Layer::Overlay,
        anchor: Anchor::BOTTOM,
        margin: Margin {
            bottom: BOTTOM_MARGIN,
            ..Margin::default()
        },
        input: InputRegion::Only(Vec::new()),
        ..LayerOptions::new("koon-osd")
    }
}

impl Panel {
    pub(crate) fn show_osd(&mut self, kind: OsdKind, level: u8, muted: bool) -> Task<Message> {
        let osd = &mut self.osd;
        let same_kind = osd.level.is_some_and(|(shown, ..)| shown == kind);
        osd.glide = same_kind && osd.popover.is_shown();
        osd.level = Some((kind, level, muted));
        osd.popover.open();
        osd.generation += 1;
        let timeout = Duration::from_millis(self.config.osd.timeout_ms.max(300));
        Task::after(timeout, Message::OsdTimeout(osd.generation))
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
        ui.shot("osd", 240.0, 44.0);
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
}
