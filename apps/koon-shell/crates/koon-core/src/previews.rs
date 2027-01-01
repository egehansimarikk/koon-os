//! Pictures of the windows of the app under the pointer. They are taken again
//! every second, only while they are seen.

use std::time::Duration;

use koon_m3::Task;
use slint::Image;

use crate::hyprland::{capture, ipc};
use crate::look::Look;
use crate::pictures::{self, Pixels};
use crate::ui::Popover;

/// The pointer may pass from an app to its windows.
const SETTLE: Duration = Duration::from_millis(100);
const AGAIN: Duration = Duration::from_secs(1);

/// What the pictures look like, in logical pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Style {
    /// The largest picture.
    pub most: (f32, f32),
    /// A narrow window still has room for its name.
    pub least: f32,
    /// Around a picture, beside what `padding` says.
    pub inset: f32,
    /// Around each window, and at both ends.
    pub padding: f32,
    pub corner: f32,
    /// How long the pointer rests on an app before its windows come.
    pub delay: Duration,
}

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
    pub address: String,
    pub title: String,
    pub class: String,
    pub size: (f32, f32),
    pub picture: Option<Pixels>,
}

/// An app that the pointer is on.
#[derive(Debug, Clone, Default)]
pub struct Target {
    pub screen: String,
    /// The width of that.
    pub width: f32,
    pub app: i32,
    /// What its windows call themselves; none if it does not run.
    pub classes: Vec<String>,
    /// From the left edge of the screen.
    pub middle: f32,
}

pub struct Previews {
    pub style: Style,
    pub popover: Popover,
    pub at: Target,
    /// Where the pointer is: on that app, on the pictures.
    over_app: bool,
    over_self: bool,
    pub windows: Vec<(Window, Image)>,
    /// Of the last thing that was asked for; older answers are out of date.
    turn: u64,
}

impl Previews {
    pub fn new(style: Style) -> Self {
        Self {
            style,
            popover: Popover::default(),
            at: Target::default(),
            over_app: false,
            over_self: false,
            windows: Vec::new(),
            turn: 0,
        }
    }

    /// Shown, or about to be.
    pub fn is_wanted(&self) -> bool {
        self.popover.is_open() || self.over_self
    }

    pub fn turn(&self) -> u64 {
        self.turn
    }

    /// The room that a window takes, without the padding around it.
    pub fn wide(&self, window: &Window) -> f32 {
        window.size.0.max(self.style.least) + 2. * self.style.inset
    }

    pub fn width(&self) -> f32 {
        let padding = self.style.padding;
        let all = self.windows.iter().map(|(w, _)| self.wide(w) + padding);
        all.sum::<f32>() + padding
    }

    /// The distance from the left edge of the screen, `gap` from both at least.
    pub fn left(&self, gap: f32) -> f32 {
        let left = self.at.middle - self.width() / 2.;
        left.min(self.at.width - self.width() - gap).max(gap)
    }
}

/// The windows of an app and what is in them. `names` are those that they give
/// themselves.
async fn load(names: Vec<String>, screen: f32, style: Style) -> Vec<Window> {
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
    let around = style.padding + 2. * style.inset;
    let each = (screen - 2. * style.padding) / clients.len().max(1) as f32 - around;
    let most = (style.most.0.min(each.max(style.least)), style.most.1);
    let window = |client: ipc::Client| async move {
        Window {
            picture: capture::window(&client, most, style.corner).await,
            size: capture::fit(&client, most),
            address: client.address,
            title: client.title,
            class: client.class,
        }
    };
    futures::future::join_all(clients.into_iter().map(window)).await
}

impl Previews {
    /// The pointer came to an app, or left it.
    pub fn point_at<M: Send + 'static>(
        &mut self,
        target: Target,
        inside: bool,
        wrap: fn(Event) -> M,
    ) -> Task<M> {
        if !inside {
            if (self.at.app, &self.at.screen) != (target.app, &target.screen) {
                return Task::none();
            }
            self.over_app = false;
            return self.settle(SETTLE, wrap);
        }
        if target.classes.is_empty() {
            self.over_app = false;
            return self.settle(SETTLE, wrap);
        }
        if self.at.screen != target.screen {
            // The surface goes to the other screen once it is gone here.
            self.popover = Popover::Closed;
        }
        self.at = target;
        self.over_app = true;
        let delay = if self.popover.is_open() {
            SETTLE
        } else {
            self.style.delay
        };
        self.settle(delay, wrap)
    }

    /// Shows the windows of an app at once.
    pub fn open<M: Send + 'static>(&mut self, target: Target, wrap: fn(Event) -> M) -> Task<M> {
        let _ = self.point_at(target, true, wrap);
        self.load(wrap)
    }

    fn settle<M: Send + 'static>(&mut self, delay: Duration, wrap: fn(Event) -> M) -> Task<M> {
        self.turn += 1;
        Task::after(delay, wrap(Event::Settled(self.turn)))
    }

    fn load<M: Send + 'static>(&self, wrap: fn(Event) -> M) -> Task<M> {
        let turn = self.turn;
        let load = load(self.at.classes.clone(), self.at.width, self.style);
        Task::perform(load, move |windows| wrap(Event::Loaded(turn, windows)))
    }

    pub fn close<M: Send + 'static>(&mut self, look: &Look, wrap: fn(Event) -> M) -> Task<M> {
        self.turn += 1;
        (self.over_app, self.over_self) = (false, false);
        self.popover.close(look.pace, wrap(Event::Gone))
    }

    pub fn update<M: Send + 'static>(
        &mut self,
        event: Event,
        look: &Look,
        wrap: fn(Event) -> M,
    ) -> Task<M> {
        match event {
            Event::Hover(inside) => {
                self.over_self = inside && self.popover.is_open();
                self.settle(SETTLE, wrap)
            }
            Event::Settled(turn) | Event::Again(turn) if turn != self.turn => Task::none(),
            Event::Settled(_) | Event::Again(_) => {
                if self.over_app || self.over_self {
                    self.load(wrap)
                } else {
                    self.close(look, wrap)
                }
            }
            Event::Loaded(turn, windows) => {
                if turn != self.turn {
                    return Task::none();
                }
                if windows.is_empty() {
                    return self.close(look, wrap);
                }
                let with_image = |window: Window| {
                    let picture = window.picture.clone();
                    (window, picture.map_or_else(Image::default, pictures::image))
                };
                self.windows = windows.into_iter().map(with_image).collect();
                self.popover.open();
                if look.calm {
                    return Task::none();
                }
                Task::after(AGAIN, wrap(Event::Again(turn)))
            }
            Event::Clicked(index) => {
                let Some((window, _)) = self.windows.get(index) else {
                    return Task::none();
                };
                let address = window.address.clone();
                let focus = async move { ipc::focus_window(&address).await };
                let focus = Task::perform(focus, move |done| wrap(Event::Done(done)));
                Task::batch([focus, self.close(look, wrap)])
            }
            Event::Close(index) => {
                if index >= self.windows.len() {
                    return Task::none();
                }
                let (window, _) = self.windows.remove(index);
                let close = async move { ipc::close_window(&window.address).await };
                let close = Task::perform(close, move |done| wrap(Event::Done(done)));
                if self.windows.is_empty() {
                    return Task::batch([close, self.close(look, wrap)]);
                }
                close
            }
            Event::Gone => {
                self.popover.gone();
                if !self.popover.is_shown() {
                    self.windows.clear();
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
}
