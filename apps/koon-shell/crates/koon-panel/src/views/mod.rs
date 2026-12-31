//! What opens over the windows: the overview, the session screen, the
//! cheatsheet, the sidebars and so on. Each has a surface of its own, a state
//! that lives while it is open, and messages of its own.
//!
//! Only one of these is open at a time, as only one can have the keyboard.
//! What stays beside the windows (the keyboard on the screen, the widgets of
//! the overlay, the corners) is not among them.

pub mod cheatsheet;
pub mod overview;
pub mod session;
pub mod sidebar_right;
pub mod timers;

use chrono::{DateTime, Local, Locale};
use koon_core::dbus::session::SessionAction;
use koon_m3::Task;

use crate::{Message, Panel};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum View {
    Overview,
    Session,
    Cheatsheet,
    SidebarRight,
}

impl View {
    pub const ALL: [(&'static str, View); 4] = [
        ("overview", View::Overview),
        ("session", View::Session),
        ("cheatsheet", View::Cheatsheet),
        ("sidebar-right", View::SidebarRight),
    ];

    pub fn parse(name: &str) -> Option<Self> {
        let known = Self::ALL.iter().find(|(known, _)| *known == name);
        known.map(|(_, view)| *view)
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
    SidebarRight(sidebar_right::Event),
}

#[derive(Default)]
pub struct Views {
    open: Option<View>,
    pub overview: overview::Overview,
    pub session: session::Session,
    pub cheatsheet: cheatsheet::Cheatsheet,
    pub sidebar_right: sidebar_right::Sidebar,
}

impl Views {
    pub fn is_open(&self, view: View) -> bool {
        self.open == Some(view)
    }

    /// Another minute.
    pub fn tick(&mut self, now: DateTime<Local>, locale: Locale) {
        if self.is_open(View::SidebarRight) {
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
            Some(View::SidebarRight) => return self.close_sidebar_right(),
            None => {}
        }
        Task::none()
    }

    pub fn update_view(&mut self, event: Event) -> Task<Message> {
        match event {
            Event::Toggle(view) => {
                let was_open = self.views.is_open(view);
                let closing = self.close_view();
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
                    View::SidebarRight => self.open_sidebar_right(),
                };
                Task::batch([closing, popovers, opening])
            }
            Event::Close => self.close_view(),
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
            Event::SidebarRight(event) => self.update_sidebar_right(event),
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
    fn end_session(&mut self, action: SessionAction) -> Task<Message> {
        Task::batch([self.close_view(), Task::done(Message::Session(action))])
    }
}
