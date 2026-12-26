//! State and updates of the Date & time page (systemd-timedated).
//!
//! A change is shown at once and then asked of the system, which may ask for
//! an administrator's password. When that fails, the page says why and goes
//! back to what the system has.

use chrono::{DateTime, Local, NaiveDateTime};
use koon_core::dbus::{shell, timedate, timedate::TimeDate};
use koon_m3::Task;

use crate::{App, Message, Status};

/// Time zones listed under the search field.
const MAX_ZONES: usize = 8;
/// How the date and time are typed.
pub const TIME_FORMAT: &str = "%Y-%m-%d %H:%M";

#[derive(Debug, Clone, Default)]
pub struct Clock {
    /// `None` until timedated has answered.
    pub state: Option<Result<TimeDate, String>>,
    pub zones: Vec<String>,
    pub query: String,
    /// The date and time being typed.
    pub typed: String,
    /// A change is being made.
    pub busy: bool,
    /// The change is [`timedate::sync_now`], which takes a while.
    pub syncing: bool,
    /// Why the last change failed.
    pub error: Option<String>,
}

#[derive(Debug, Clone)]
pub enum ClockMessage {
    Refresh,
    Loaded(u64, Result<TimeDate, String>),
    Zones(Result<Vec<String>, String>),
    Query(String),
    Zone(String),
    Ntp(bool),
    Sync,
    LocalRtc(bool),
    Typed(String),
    SetTime,
    Changed(Result<(), String>),
}

use ClockMessage as M;

/// Lower case, words separated by spaces, and without the Turkish i's, so
/// that "istanbul" and "İstanbul" both find `Europe/Istanbul`.
fn searchable(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            '_' | '/' => ' ',
            'İ' | 'ı' => 'i',
            c => c,
        })
        .flat_map(char::to_lowercase)
        .collect()
}

impl Clock {
    /// The time zones matching the search field; those with a word that
    /// starts with it come first.
    pub fn matches(&self) -> Vec<&str> {
        let query = searchable(self.query.trim());
        if query.is_empty() {
            return Vec::new();
        }
        let mut found: Vec<(bool, &str)> = self
            .zones
            .iter()
            .filter_map(|zone| {
                let name = searchable(zone);
                let at = name.find(&query)?;
                let inside = at > 0 && !name[..at].ends_with(' ');
                Some((inside, zone.as_str()))
            })
            .collect();
        found.sort_by_key(|(inside, _)| *inside);
        found.truncate(MAX_ZONES);
        found.into_iter().map(|(_, zone)| zone).collect()
    }

    /// The typed date and time. A time that daylight saving repeats is the
    /// first of the two; one that it skips is none.
    pub fn typed_time(&self) -> Option<DateTime<Local>> {
        NaiveDateTime::parse_from_str(self.typed.trim(), TIME_FORMAT)
            .ok()?
            .and_local_timezone(Local)
            .earliest()
    }
}

fn perform<T: Send + 'static>(
    work: impl Future<Output = T> + Send + 'static,
    message: impl Fn(T) -> ClockMessage + Send + 'static,
) -> Task<Message> {
    Task::perform(work, move |out| Message::Clock(message(out)))
}

impl App {
    pub fn enter_clock(&mut self) -> Task<Message> {
        self.clock.error = None;
        self.clock.query.clear();
        self.clock.typed = Local::now().format(TIME_FORMAT).to_string();
        let zones = if self.clock.zones.is_empty() {
            perform(timedate::timezones(), M::Zones)
        } else {
            Task::none()
        };
        Task::batch([zones, Task::done(Message::Clock(M::Refresh))])
    }

    /// Shows `change` at once and asks the system for it. One at a time:
    /// each may have a password prompt open.
    fn change_clock(
        &mut self,
        change: impl FnOnce(&mut TimeDate),
        work: impl Future<Output = Result<(), String>> + Send + 'static,
    ) -> Task<Message> {
        if self.clock.busy {
            return Task::none();
        }
        self.revision += 1;
        self.clock.busy = true;
        self.clock.error = None;
        if let Some(Ok(state)) = &mut self.clock.state {
            change(state);
        }
        perform(work, M::Changed)
    }

    pub fn update_clock(&mut self, message: ClockMessage) -> Task<Message> {
        match message {
            M::Refresh => {
                let revision = self.revision;
                perform(timedate::state(), move |s| M::Loaded(revision, s))
            }
            M::Loaded(revision, state) => {
                if revision == self.revision && !self.clock.busy {
                    self.clock.state = Some(state);
                }
                Task::none()
            }
            M::Zones(zones) => {
                match zones {
                    Ok(zones) => self.clock.zones = zones,
                    Err(err) => self.failed(err),
                }
                Task::none()
            }
            M::Query(query) => {
                self.clock.query = query;
                Task::none()
            }
            M::Zone(zone) => {
                let name = zone.clone();
                self.change_clock(|state| state.timezone = zone, async move {
                    timedate::set_timezone(&name).await
                })
            }
            M::Ntp(on) => {
                self.clock.typed = Local::now().format(TIME_FORMAT).to_string();
                self.change_clock(|state| state.ntp = on, timedate::set_ntp(on))
            }
            M::Sync => {
                self.clock.syncing = !self.clock.busy || self.clock.syncing;
                self.change_clock(|state| state.synchronized = false, timedate::sync_now())
            }
            M::LocalRtc(on) => {
                self.change_clock(|state| state.local_rtc = on, timedate::set_local_rtc(on))
            }
            M::Typed(typed) => {
                self.clock.typed = typed;
                Task::none()
            }
            M::SetTime => match self.clock.typed_time() {
                Some(time) => {
                    self.change_clock(|_| {}, timedate::set_time(time.timestamp_micros()))
                }
                None => Task::none(),
            },
            M::Changed(result) => {
                self.revision += 1;
                self.clock.busy = false;
                self.clock.syncing = false;
                let told = match result {
                    Ok(()) => {
                        self.status = Status::Saved;
                        self.clock.query.clear();
                        // The panel shows the new time at once.
                        Task::perform(shell::emit_reload(), Message::Done)
                    }
                    Err(err) => {
                        self.clock.error = Some(err.clone());
                        self.failed(err);
                        Task::none()
                    }
                };
                Task::batch([told, self.update_clock(M::Refresh)])
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_time_zone_is_found_by_its_city() {
        let zones = [
            "America/New_York",
            "Asia/Istanbul",
            "Europe/Istanbul",
            "Europe/York",
        ];
        let mut clock = Clock {
            zones: zones.map(String::from).to_vec(),
            ..Clock::default()
        };
        let mut find = |query: &str| {
            clock.query = query.into();
            clock
                .matches()
                .into_iter()
                .map(String::from)
                .collect::<Vec<_>>()
        };
        assert_eq!(find("İstanbul"), ["Asia/Istanbul", "Europe/Istanbul"]);
        assert_eq!(find("europe/ist"), ["Europe/Istanbul"]);
        assert_eq!(find("new york"), ["America/New_York"]);
        // Starts of words before the middle of one.
        assert_eq!(find("europe")[0], "Europe/Istanbul");
        assert_eq!(find("an"), ["Asia/Istanbul", "Europe/Istanbul"]);
        assert!(find("  ").is_empty() && find("atlantis").is_empty());
    }

    #[test]
    fn only_a_whole_date_and_time_can_be_set() {
        let typed = |text: &str| {
            let clock = Clock {
                typed: text.into(),
                ..Clock::default()
            };
            clock
                .typed_time()
                .map(|t| t.format(TIME_FORMAT).to_string())
        };
        let noon = "2026-12-26 12:00";
        assert_eq!(typed(&format!(" {noon} ")).as_deref(), Some(noon));
        for text in [
            "",
            "12:00",
            "2026-12-26",
            "2026-13-01 12:00",
            "2026-12-26 25:00",
        ] {
            assert_eq!(typed(text), None, "{text}");
        }
    }
}
