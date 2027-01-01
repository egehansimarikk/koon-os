//! Pictures of the windows of the app under the pointer. They are taken again
//! every second, only while they are seen.

use std::time::Duration;

use koon_core::connect;
use koon_core::hyprland::{capture, ipc};
use koon_core::pictures::{self, Pixels};
use koon_core::ui::{Popover, refreshed};
use koon_m3::{Dispatch, Task};
use slint::{Image, PlatformError};

use crate::{App, Dock, Message, PreviewWindow, Shot, apply_look, close};

/// The largest picture.
const MOST: (f32, f32) = (300., 200.);
/// A narrow window still has room for its name.
const LEAST: f32 = 120.;
const PADDING: f32 = 5.;
const CORNER: f32 = 12.;
/// The pointer may pass over an app, or from it to its windows.
const SETTLE: Duration = Duration::from_millis(100);
const AGAIN: Duration = Duration::from_secs(1);

#[derive(Debug, Clone)]
pub enum Event {
    /// Of the pointer, on the pictures themselves.
    Hover(bool),
    /// It has been where it is for a moment.
    Settled(u64),
    Loaded(u64, Vec<Window>),
    Again(u64),
    Clicked(usize),
    Close(usize),
    Gone,
    Done(Result<(), String>),
}

#[derive(Debug, Clone)]
pub struct Window {
    address: String,
    title: String,
    size: (f32, f32),
    picture: Option<Pixels>,
}

#[derive(Default)]
pub struct Preview {
    pub popover: Popover,
    pub screen: String,
    /// The app whose windows are shown.
    app: i32,
    /// Its middle, from that of the screen.
    middle: f32,
    /// Where the pointer is: on that app, on the pictures.
    over_app: bool,
    over_self: bool,
    windows: Vec<(Window, Image)>,
    /// Of the last thing that was asked for; older answers are out of date.
    turn: u64,
}

impl Preview {
    /// Shown, or about to be.
    pub fn is_wanted(&self) -> bool {
        self.popover.is_open() || self.over_self
    }

    #[cfg(test)]
    pub fn turn(&self) -> u64 {
        self.turn
    }

    fn width(&self) -> f32 {
        let all: f32 = self.windows.iter().map(|(w, _)| wide(w) + PADDING).sum();
        all + PADDING
    }

    /// The distance from the left edge of a screen this wide.
    pub fn left(&self, screen: f32) -> f32 {
        let left = screen / 2. + self.middle - self.width() / 2.;
        left.min(screen - self.width() - PADDING).max(PADDING)
    }
}

#[cfg(test)]
impl Window {
    pub fn new(address: &str, title: &str, size: (f32, f32), picture: Option<Pixels>) -> Self {
        Self {
            address: address.into(),
            title: title.into(),
            size,
            picture,
        }
    }
}

fn wide(window: &Window) -> f32 {
    window.size.0.max(LEAST)
}

/// The windows of an app and what is in them. `names` are those that they give
/// themselves.
async fn load(names: Vec<String>, screen: f32) -> Vec<Window> {
    let clients = match ipc::clients().await {
        Ok(clients) => clients,
        Err(err) => {
            log::warn!("cannot ask Hyprland for its windows: {err}");
            return Vec::new();
        }
    };
    let own = |c: &ipc::Client| c.mapped && names.contains(&c.class);
    let clients: Vec<_> = clients.into_iter().filter(own).collect();
    // Many windows share the width of the screen.
    let each = (screen - 2. * PADDING) / clients.len().max(1) as f32 - PADDING;
    let most = (MOST.0.min(each.max(LEAST)), MOST.1);
    let window = |client: ipc::Client| async move {
        Window {
            picture: capture::window(&client, most, CORNER).await,
            size: capture::fit(&client, most),
            address: client.address,
            title: client.title,
        }
    };
    futures::future::join_all(clients.into_iter().map(window)).await
}

impl Dock {
    pub fn point_at(
        &mut self,
        screen: String,
        app: i32,
        inside: bool,
        middle: f32,
    ) -> Task<Message> {
        let preview = &mut self.preview;
        if !inside {
            if preview.app != app || preview.screen != screen {
                return Task::none();
            }
            preview.over_app = false;
            return self.settle();
        }
        let running = self.app(app).is_some_and(|a| !a.windows.is_empty());
        let preview = &mut self.preview;
        if !running {
            preview.over_app = false;
            return self.settle();
        }
        if preview.screen != screen {
            // The surface goes to the other screen once it is gone here.
            preview.popover = Popover::Closed;
        }
        (preview.screen, preview.app) = (screen, app);
        (preview.middle, preview.over_app) = (middle, true);
        self.settle()
    }

    fn settle(&mut self) -> Task<Message> {
        self.preview.turn += 1;
        let turn = self.preview.turn;
        Task::after(SETTLE, Message::Preview(Event::Settled(turn)))
    }

    fn load_windows(&self) -> Task<Message> {
        let Some(App { windows, .. }) = self.app(self.preview.app) else {
            return Task::none();
        };
        let names = windows.iter().map(|w| w.app_id.clone()).collect();
        let screen = self.screens.iter().find(|s| s.name == self.preview.screen);
        let width = screen.map_or(1280., |s| s.size.0 as f32);
        let turn = self.preview.turn;
        Task::perform(load(names, width), move |windows| {
            Message::Preview(Event::Loaded(turn, windows))
        })
    }

    fn close_preview(&mut self) -> Task<Message> {
        self.preview.over_self = false;
        let gone = Message::Preview(Event::Gone);
        self.preview.popover.close(self.look.pace, gone)
    }

    pub fn update_preview(&mut self, event: Event) -> Task<Message> {
        let preview = &mut self.preview;
        match event {
            Event::Hover(inside) => {
                preview.over_self = inside && preview.popover.is_open();
                self.settle()
            }
            Event::Settled(turn) | Event::Again(turn) if turn != preview.turn => Task::none(),
            Event::Settled(_) | Event::Again(_) => {
                if preview.over_app || preview.over_self {
                    self.load_windows()
                } else {
                    self.close_preview()
                }
            }
            Event::Loaded(turn, windows) => {
                if turn != preview.turn {
                    return Task::none();
                }
                if windows.is_empty() {
                    return self.close_preview();
                }
                let with_image = |window: Window| {
                    let picture = window.picture.clone();
                    (window, picture.map_or_else(Image::default, pictures::image))
                };
                preview.windows = windows.into_iter().map(with_image).collect();
                preview.popover.open();
                if self.look.calm {
                    return Task::none();
                }
                Task::after(AGAIN, Message::Preview(Event::Again(turn)))
            }
            Event::Clicked(index) => {
                let Some((window, _)) = preview.windows.get(index) else {
                    return Task::none();
                };
                let address = window.address.clone();
                let focus = async move { ipc::focus_window(&address).await };
                let focus = Task::perform(focus, |done| Message::Preview(Event::Done(done)));
                preview.turn += 1;
                preview.over_app = false;
                Task::batch([focus, self.close_preview()])
            }
            Event::Close(index) => {
                if index >= preview.windows.len() {
                    return Task::none();
                }
                let (window, _) = preview.windows.remove(index);
                let close = async move { ipc::close_window(&window.address).await };
                let close = Task::perform(close, |done| Message::Preview(Event::Done(done)));
                if preview.windows.is_empty() {
                    preview.turn += 1;
                    preview.over_app = false;
                    return Task::batch([close, self.close_preview()]);
                }
                close
            }
            Event::Gone => {
                preview.popover.gone();
                if !preview.popover.is_shown() {
                    preview.windows.clear();
                }
                Task::none()
            }
            Event::Done(result) => {
                if let Err(err) = result {
                    log::error!("{err}");
                }
                Task::none()
            }
        }
    }

    pub fn sync_preview(&self, ui: &PreviewWindow) {
        apply_look(ui, &self.look);
        ui.set_open(self.preview.popover.is_open());
        ui.set_close_label(close().into());
        let shot = |(window, picture): &(Window, Image)| Shot {
            title: window.title.as_str().into(),
            picture: picture.clone(),
            width: wide(window),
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
