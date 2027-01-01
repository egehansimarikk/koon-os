//! What opens over the windows: the overview, the session screen, the
//! cheatsheet, the sidebars and so on. Each has a surface of its own, a state
//! that lives while it is open, and messages of its own.
//!
//! Only one of these is open at a time, as only one can have the keyboard.
//! What stays beside the windows (the keyboard on the screen, the widgets of
//! the overlay, the corners) is not among them.

pub mod action_center;
pub mod cheatsheet;
pub mod media;
pub mod notification_center;
pub mod overview;
pub mod session;
pub mod sidebar_left;
pub mod sidebar_right;
pub mod start;
pub mod task_view;
pub mod timers;
pub mod waffle;
pub mod wallpapers;

use chrono::{DateTime, Local, Locale};
use koon_core::dbus::session::SessionAction;
use koon_m3::Task;

use crate::{Message, Panel};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum View {
    Overview,
    Session,
    Cheatsheet,
    SidebarLeft,
    SidebarRight,
    Media,
    Wallpapers,
    /// Of the Waffle family, in the place of the sidebars and of what plays.
    ActionCenter,
    NotificationCenter,
    Start,
}

impl View {
    pub const ALL: [(&'static str, View); 10] = [
        ("overview", View::Overview),
        ("session", View::Session),
        ("cheatsheet", View::Cheatsheet),
        ("sidebar-left", View::SidebarLeft),
        ("sidebar-right", View::SidebarRight),
        ("media", View::Media),
        ("wallpaper-selector", View::Wallpapers),
        ("action-center", View::ActionCenter),
        ("notification-center", View::NotificationCenter),
        ("start", View::Start),
    ];

    pub fn parse(name: &str) -> Option<Self> {
        let known = Self::ALL.iter().find(|(known, _)| *known == name);
        known.map(|(_, view)| *view)
    }

    /// What the family has in the place of this.
    fn of_family(self, waffle: bool) -> Self {
        match self {
            View::SidebarRight if waffle => View::NotificationCenter,
            View::SidebarLeft | View::Media if waffle => View::ActionCenter,
            View::ActionCenter | View::NotificationCenter if !waffle => View::SidebarRight,
            view => view,
        }
    }
}

#[derive(Debug, Clone)]
pub enum Event {
    /// Opens it, or closes it if it is open.
    Toggle(View),
    Close,
    /// Opens the launcher with something typed.
    Search(String),
    Overview(overview::Event),
    Session(session::Event),
    Cheatsheet(cheatsheet::Event),
    SidebarLeft(sidebar_left::Event),
    SidebarRight(sidebar_right::Event),
    Media(media::Event),
    Wallpapers(wallpapers::Event),
    ActionCenter(action_center::Event),
    NotificationCenter(notification_center::Event),
    Start(start::Event),
}

#[derive(Default)]
pub struct Views {
    open: Option<View>,
    pub overview: overview::Overview,
    pub session: session::Session,
    pub cheatsheet: cheatsheet::Cheatsheet,
    pub sidebar_left: sidebar_left::Sidebar,
    pub sidebar_right: sidebar_right::Sidebar,
    pub media: media::Media,
    pub wallpapers: wallpapers::Picker,
    pub action_center: action_center::ActionCenter,
    pub notification_center: notification_center::NotificationCenter,
    pub start: start::Start,
}

impl Views {
    pub fn is_open(&self, view: View) -> bool {
        self.open == Some(view)
    }

    pub fn any_is_open(&self) -> bool {
        self.open.is_some()
    }

    /// The notifications, the month and what can be switched: the sidebar of
    /// the one family, and the centers of the other, which share its state.
    pub fn shows_day(&self) -> bool {
        matches!(
            self.open,
            Some(View::SidebarRight | View::ActionCenter | View::NotificationCenter)
        )
    }

    /// Another minute.
    pub fn tick(&mut self, now: DateTime<Local>, locale: Locale) {
        if self.shows_day() {
            self.sidebar_right.group_notes(now, locale);
        }
    }
}

/// Runs what tells nobody how it went, except for the log.
pub fn quietly<T>(work: impl Future<Output = Result<T, String>> + Send + 'static) -> Task<Message>
where
    T: Send + 'static,
{
    Task::perform(work, |result| {
        if let Err(err) = result {
            log::warn!("{err}");
        }
        Message::Finished
    })
}

/// Work that blocks. None if it panicked.
pub async fn blocking<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    tokio::task::spawn_blocking(work).await.ok()
}

impl Panel {
    pub fn close_view(&mut self) -> Task<Message> {
        match self.views.open.take() {
            Some(View::Overview) => self.views.overview.close(),
            Some(View::Session) => self.views.session = session::Session::default(),
            Some(View::Cheatsheet) => self.views.cheatsheet.close(),
            Some(View::Media) => self.views.media.close(),
            Some(View::Wallpapers) => self.views.wallpapers.close(),
            // Pinned, it stays beside the windows.
            Some(View::SidebarLeft) if self.views.sidebar_left.pinned => {}
            Some(View::SidebarLeft) => return self.close_sidebar_left(),
            Some(View::SidebarRight) => return self.close_sidebar_right(),
            Some(View::ActionCenter) => return self.close_action_center(),
            Some(View::NotificationCenter) => return self.close_notification_center(),
            Some(View::Start) => return self.close_start(),
            None => {}
        }
        Task::none()
    }

    pub fn update_view(&mut self, event: Event) -> Task<Message> {
        match event {
            // The search of this family is a program of its own.
            Event::Toggle(View::Start) if !self.look.waffle => {
                self.update_view(Event::Search(String::new()))
            }
            Event::Toggle(view) => {
                let view = view.of_family(self.look.waffle);
                let left = view == View::SidebarLeft && self.views.sidebar_left.is_open();
                let was_open = left || self.views.is_open(view);
                let mut closing = self.close_view();
                if left {
                    closing = Task::batch([closing, self.close_sidebar_left()]);
                }
                if was_open {
                    return closing;
                }
                let popovers = self.close_popovers();
                let _ = self.deck_event(crate::deck::Event::Close);
                self.views.open = Some(view);
                let opening = match view {
                    View::Overview => self.open_overview(),
                    View::Session => self.open_session(),
                    View::Cheatsheet => self.open_cheatsheet(),
                    View::SidebarLeft => self.open_sidebar_left(),
                    View::SidebarRight => self.open_sidebar_right(),
                    View::Media => self.open_media(),
                    View::Wallpapers => self.open_wallpapers(),
                    View::ActionCenter => self.open_action_center(),
                    View::NotificationCenter => self.open_notification_center(),
                    View::Start => self.open_start(),
                };
                Task::batch([closing, popovers, opening])
            }
            // Escape in the pinned one.
            Event::Close if self.views.sidebar_left.pinned && self.views.open.is_none() => {
                self.close_sidebar_left()
            }
            Event::Close => self.close_view(),
            Event::Search(text) if self.look.waffle => {
                self.update_start(start::Event::Search(text))
            }
            Event::Search(text) => {
                let closing = self.close_view();
                let command = if text.is_empty() {
                    "koon-launcher".to_owned()
                } else {
                    let quoted = koon_core::launch::shell_quote(&text);
                    format!("koon-launcher --query {quoted}")
                };
                self.start(&command);
                closing
            }
            Event::Overview(event) => self.update_overview(event),
            Event::Session(event) => self.update_session(event),
            Event::SidebarLeft(event) => self.update_sidebar_left(event),
            Event::SidebarRight(event) => self.update_sidebar_right(event),
            Event::Media(event) => self.update_media(event),
            Event::Wallpapers(event) => self.update_wallpapers(event),
            Event::ActionCenter(event) => self.update_action_center(event),
            Event::NotificationCenter(event) => self.update_notification_center(event),
            Event::Start(event) => self.update_start(event),
            Event::Cheatsheet(event) => {
                self.views.cheatsheet.update(event, &self.config.impulse);
                Task::none()
            }
        }
    }

    /// Starts a program of the user's choice.
    pub fn start(&self, command: &str) {
        if let Err(err) = koon_core::launch::spawn_shell(command, None) {
            log::error!("cannot start {command}: {err}");
        }
    }

    /// Ends or interrupts the session, once what is open has gone.
    pub fn end_session(&mut self, action: SessionAction) -> Task<Message> {
        Task::batch([self.close_view(), Task::done(Message::Session(action))])
    }
}
