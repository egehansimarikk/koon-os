//! The pictures of the windows of an app, above the dock.

use std::time::Duration;

use koon_core::connect;
use koon_core::previews::{Event, Style, Target, Window};
use koon_core::ui::refreshed;
use koon_m3::{Dispatch, Task};
use slint::{Image, PlatformError};

use crate::{Dock, Message, PreviewWindow, Shot, apply_look, close};

pub const PADDING: f32 = 5.;
pub const STYLE: Style = Style {
    most: (300., 200.),
    least: 120.,
    inset: 0.,
    padding: PADDING,
    corner: 12.,
    delay: Duration::from_millis(100),
};

impl Dock {
    /// The pointer is on an app, `middle` from that of the screen.
    pub fn point_at(
        &mut self,
        screen: String,
        number: i32,
        inside: bool,
        middle: f32,
    ) -> Task<Message> {
        let known = self.screens.iter().find(|s| s.name == screen);
        let width = known.map_or(1280., |s| s.size.0 as f32);
        let app = self.shelf.app(number);
        let target = Target {
            screen,
            width,
            app: number,
            classes: app.map(|app| app.classes()).unwrap_or_default(),
            middle: width / 2. + middle,
        };
        self.preview.point_at(target, inside, Message::Preview)
    }

    pub fn update_preview(&mut self, event: Event) -> Task<Message> {
        self.preview.update(event, &self.look, Message::Preview)
    }

    pub fn sync_preview(&self, ui: &PreviewWindow) {
        apply_look(ui, &self.look);
        ui.set_open(self.preview.popover.is_open());
        ui.set_close_label(close().into());
        let shot = |(window, picture): &(Window, Image)| Shot {
            title: window.title.as_str().into(),
            picture: picture.clone(),
            width: self.preview.wide(window),
            height: window.size.1,
        };
        let shots = self.preview.windows.iter().map(shot).collect();
        ui.set_shots(refreshed(ui.get_shots(), shots));
    }
}

pub fn window(dispatch: &Dispatch<Message>) -> Result<PreviewWindow, PlatformError> {
    let ui = PreviewWindow::new()?;
    connect!(ui, dispatch, {
        on_hover(inside) => Message::Preview(Event::Hover(inside)),
        on_clicked(index) => Message::Preview(Event::Clicked(index as usize)),
        on_closed(index) => Message::Preview(Event::Close(index as usize)),
    });
    Ok(ui)
}
