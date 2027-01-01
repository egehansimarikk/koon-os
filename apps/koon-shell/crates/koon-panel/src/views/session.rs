//! The session screen: lock, sleep, log out, restart and so on.

use koon_core::connect;
use koon_core::dbus::session::SessionAction;
use koon_core::icons::{glyph, symbolic};
use koon_core::locale::text;
use koon_core::ui::refreshed;
use koon_m3::{Dispatch, Task};
use slint::{PlatformError, SharedString};

use super::blocking;
use crate::{Message, Panel, SessionChoice, SessionWindow, WaffleSessionWindow, apply_look};

#[derive(Debug, Clone)]
pub enum Event {
    Choose(usize),
    Warnings(Vec<Warning>),
}

/// What should be finished before the computer is switched off.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Warning {
    Update,
    Download,
}

#[derive(Default)]
pub struct Session {
    warnings: Vec<Warning>,
}

#[derive(Clone, Copy)]
enum Choice {
    End(SessionAction),
    Tasks,
    Password,
}

/// Four in a row.
const CHOICES: [Choice; 8] = [
    Choice::End(SessionAction::Lock),
    Choice::End(SessionAction::Suspend),
    Choice::End(SessionAction::Logout),
    Choice::Tasks,
    Choice::End(SessionAction::Hibernate),
    Choice::End(SessionAction::PowerOff),
    Choice::End(SessionAction::Reboot),
    Choice::End(SessionAction::Firmware),
];

/// What the Waffle family has: the last two are behind its power button.
const WAFFLE: [Choice; 6] = [
    Choice::End(SessionAction::Lock),
    Choice::End(SessionAction::Logout),
    Choice::Password,
    Choice::Tasks,
    Choice::End(SessionAction::PowerOff),
    Choice::End(SessionAction::Reboot),
];

impl Choice {
    fn look(self) -> (&'static str, &'static [u8]) {
        match self {
            Choice::Tasks => (text("Task Manager", "Görev Yöneticisi"), symbolic::TASKS),
            Choice::Password => (text("Change password", "Parolayı değiştir"), symbolic::USER),
            Choice::End(action) => match action {
                SessionAction::Lock => (text("Lock", "Kilitle"), symbolic::LOCK),
                SessionAction::Suspend => (text("Sleep", "Uyku"), symbolic::SUSPEND),
                SessionAction::Logout => (text("Logout", "Oturumu Kapat"), symbolic::LOGOUT),
                SessionAction::Hibernate => (text("Hibernate", "Hazırda Beklet"), symbolic::DISK),
                SessionAction::PowerOff => (text("Shutdown", "Kapat"), symbolic::POWER),
                SessionAction::Reboot => (text("Reboot", "Yeniden Başlat"), symbolic::RESTART),
                SessionAction::Firmware => (
                    text(
                        "Reboot to firmware settings",
                        "Donanım ayarlarına yeniden başlat",
                    ),
                    symbolic::CHIP,
                ),
            },
        }
    }
}

fn event(event: Event) -> Message {
    Message::View(super::Event::Session(event))
}

/// Looks at the programs that run and at unfinished downloads.
fn warnings() -> Vec<Warning> {
    let names: Vec<String> = std::fs::read_dir("/proc")
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| std::fs::read_to_string(entry.path().join("comm")).ok())
        .map(|name| name.trim_end().to_owned())
        .collect();
    let mut found = of_programs(&names);
    let downloads =
        std::env::var_os("HOME").map(|home| std::path::Path::new(&home).join("Downloads"));
    let unfinished = downloads
        .and_then(|folder| std::fs::read_dir(folder).ok())
        .into_iter()
        .flatten()
        .flatten()
        .any(|file| {
            let path = file.path();
            let kind = path.extension().and_then(|e| e.to_str());
            let new =
                |time: std::time::SystemTime| time.elapsed().is_ok_and(|age| age.as_secs() < 60);
            matches!(kind, Some("crdownload" | "part" | "aria2"))
                && file.metadata().and_then(|m| m.modified()).is_ok_and(new)
        });
    if unfinished && !found.contains(&Warning::Download) {
        found.push(Warning::Download);
    }
    found
}

fn of_programs(names: &[String]) -> Vec<Warning> {
    let runs = |list: &[&str]| names.iter().any(|name| list.contains(&name.as_str()));
    let mut found = Vec::new();
    // `rpm-ostreed` and flatpak's helper stay when they have nothing to do.
    if runs(&["bootc", "rpm-ostree", "dnf", "dnf5", "flatpak", "ostree"]) {
        found.push(Warning::Update);
    }
    if runs(&["curl", "wget", "wget2", "aria2c", "yt-dlp"]) {
        found.push(Warning::Download);
    }
    found
}

pub fn window(dispatch: &Dispatch<Message>) -> Result<SessionWindow, PlatformError> {
    let ui = SessionWindow::new()?;
    connect!(ui, dispatch, {
        on_leave() => Message::View(super::Event::Close),
        on_chosen(index) => event(Event::Choose(index as usize)),
    });
    Ok(ui)
}

pub fn waffle_window(dispatch: &Dispatch<Message>) -> Result<WaffleSessionWindow, PlatformError> {
    let ui = WaffleSessionWindow::new()?;
    connect!(ui, dispatch, {
        on_leave() => Message::View(super::Event::Close),
        on_chosen(index) => event(Event::Choose(index as usize)),
    });
    Ok(ui)
}

impl Panel {
    pub(super) fn open_session(&mut self) -> Task<Message> {
        let look = async { blocking(warnings).await.unwrap_or_default() };
        Task::perform(look, |found| event(Event::Warnings(found)))
    }

    pub(super) fn update_session(&mut self, message: Event) -> Task<Message> {
        match message {
            Event::Warnings(found) => {
                self.views.session.warnings = found;
                Task::none()
            }
            Event::Choose(index) => {
                let choices: &[Choice] = if self.config.impulse.waffle() {
                    &WAFFLE
                } else {
                    &CHOICES
                };
                let app = match choices.get(index) {
                    Some(Choice::End(action)) => return self.end_session(*action),
                    Some(Choice::Tasks) => "apps.taskManager",
                    Some(Choice::Password) => "apps.changePassword",
                    None => return Task::none(),
                };
                self.start(self.config.impulse.text(app));
                self.close_view()
            }
        }
    }

    pub fn sync_session(&self, ui: &SessionWindow) {
        apply_look(ui, &self.look);
        ui.set_blurred(self.look.glass < self.look.solid);
        ui.set_heading(text("Session", "Oturum").into());
        ui.set_hint(
            text(
                "Arrow keys to navigate, Enter to select\nEsc or click anywhere to cancel",
                "Gezinmek için ok tuşları, seçmek için Enter\nVazgeçmek için Esc ya da boş bir yere tıkla",
            )
            .into(),
        );
        ui.set_choices(refreshed(ui.get_choices(), shown(&CHOICES)));
        ui.set_warnings(refreshed(ui.get_warnings(), self.session_warnings()));
    }

    pub fn sync_waffle_session(&self, ui: &WaffleSessionWindow) {
        apply_look(ui, &self.look);
        super::waffle::fill(ui);
        ui.set_choices(refreshed(ui.get_choices(), words()));
        ui.set_warnings(refreshed(ui.get_warnings(), self.session_warnings()));
    }

    fn session_warnings(&self) -> Vec<SharedString> {
        let warnings = self.views.session.warnings.iter().map(|warning| {
            match warning {
                Warning::Update => text(
                    "An update or installation is running",
                    "Bir güncelleme ya da kurulum sürüyor",
                ),
                Warning::Download => text(
                    "There might be a download in progress",
                    "Süren bir indirme olabilir",
                ),
            }
            .into()
        });
        warnings.collect()
    }
}

/// The family has the names of its start menu.
fn words() -> Vec<SessionChoice> {
    let choices = WAFFLE.iter().zip(shown(&WAFFLE)).map(|(choice, shown)| {
        let label = match choice {
            Choice::End(action) => action.label().into(),
            _ => shown.label,
        };
        SessionChoice { label, ..shown }
    });
    choices.collect()
}

fn shown(choices: &[Choice]) -> Vec<SessionChoice> {
    let choices = choices.iter().map(|choice| {
        let (label, icon) = choice.look();
        SessionChoice {
            label: label.into(),
            icon: glyph(icon),
        }
    });
    choices.collect()
}

#[cfg(test)]
mod tests {
    use koon_m3::App;
    use koon_m3::testing::Ui;
    use koon_theme::testing::settle;

    use super::super::View;
    use super::*;

    struct Shown(Panel);

    impl App for Shown {
        type Message = Message;
        type Window = SessionWindow;
        fn update(&mut self, message: Message) -> Task<Message> {
            self.0.update(message)
        }
        fn sync(&self, ui: &SessionWindow) {
            self.0.sync_session(ui);
        }
    }

    #[test]
    fn every_choice_does_what_it_says() {
        koon_core::locale::set_language("en");
        let mut panel = crate::tests::panel();
        let _ = panel.update_view(super::super::Event::Toggle(View::Session));
        let mut ui = Ui::new(Shown(panel), |_, dispatch| window(&dispatch));
        ui.send(event(Event::Warnings(vec![Warning::Download])));
        ui.window.invoke_opening();
        settle();
        ui.shot("session", 1280., 720.);
        for label in [
            "Lock",
            "Sleep",
            "Logout",
            "Task Manager",
            "Hibernate",
            "Shutdown",
            "Reboot",
        ] {
            assert!(ui.shows(label), "{label}");
        }
        let sent = ui.press("Hibernate");
        assert!(matches!(
            sent[..],
            [Message::View(super::super::Event::Session(Event::Choose(
                4
            )))]
        ));
    }

    #[test]
    fn an_idle_daemon_is_no_update() {
        let names = |list: &[&str]| list.iter().map(|n| n.to_string()).collect::<Vec<_>>();
        assert_eq!(
            of_programs(&names(&["systemd", "rpm-ostreed", "kitty"])),
            []
        );
        assert_eq!(
            of_programs(&names(&["bootc", "aria2c"])),
            [Warning::Update, Warning::Download]
        );
    }

    struct Words(Panel);

    impl App for Words {
        type Message = Message;
        type Window = WaffleSessionWindow;
        fn update(&mut self, message: Message) -> Task<Message> {
            self.0.update(message)
        }
        fn sync(&self, ui: &WaffleSessionWindow) {
            self.0.sync_waffle_session(ui);
        }
    }

    #[test]
    fn the_waffle_family_has_the_rest_behind_a_button() {
        let mut panel = crate::tests::waffle();
        let _ = panel.update_view(super::super::Event::Toggle(View::Session));
        let mut ui = Ui::new(Words(panel), |_, dispatch| waffle_window(&dispatch));
        ui.sync();
        ui.window.invoke_opening();
        ui.shot("session-waffle", 1280., 720.);
        assert!(ui.can_click("Change password") && !ui.can_click("Restart"));
        ui.click("Power");
        ui.shot("session-waffle-power", 1280., 720.);
        let sent = ui.press("Restart");
        assert!(matches!(
            sent[..],
            [Message::View(super::super::Event::Session(Event::Choose(
                5
            )))]
        ));
        ui.click("Cancel");
        assert!(!ui.app.0.views.is_open(View::Session));
    }
}
