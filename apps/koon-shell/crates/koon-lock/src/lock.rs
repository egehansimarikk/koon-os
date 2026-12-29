//! What the lock screen shows and does: the password and its check, the media
//! and power buttons, and the look. All screens show the same [`Lock`].

use std::time::{Duration, Instant};

use koon_core::config::Config;
use koon_core::connect;
use koon_core::dbus::mpris::{self, MediaCommand, MediaInfo};
use koon_core::dbus::session::{self, SessionAction};
use koon_core::icons::{glyph, symbolic};
use koon_core::keyboard as kb;
use koon_core::look::{self, Look as ShellLook};
use koon_core::media::{Art, NowPlaying};
use koon_core::pam::{self, Progress, Secret};
use koon_core::pictures::{self, Pixels, Scalable};
use koon_core::session_screen::{self, Screen};
use koon_core::ui::refreshed;
use koon_core::users::{self, UserAccount};
use koon_m3::{App, Dispatch, Job, Task};
use koon_wayland::LockUpdate;
use slint::{ComponentHandle, PlatformError};

use crate::{Action, LockWindow, Strings, apply_look, apply_screen, media, strings, this_program};

/// How long a power button waits for its confirming second click.
const CONFIRM_WINDOW: Duration = Duration::from_secs(4);
/// A password check that takes this long can be given up with Escape. Must be
/// longer than PAM's delay after a wrong password (2 to 3 s), which Escape
/// would skip otherwise.
const SLOW: Duration = Duration::from_secs(5);
/// Size of the picture on the card.
const AVATAR: u32 = 80;
/// The power buttons. Lock and log out make no sense here.
const ACTIONS: [SessionAction; 3] = [
    SessionAction::Suspend,
    SessionAction::Reboot,
    SessionAction::PowerOff,
];

#[derive(Debug, Clone)]
pub enum Message {
    /// The compositor's answer to the lock request.
    Session(LockUpdate),
    /// A screen was added, removed or changed.
    Outputs,
    Screen(session_screen::Event),
    /// A window has another size, in pixels.
    Resized(u32, u32),
    Look(Box<ShellLook>),
    Avatar(Option<Pixels>),
    Password(String),
    Submit,
    /// From the password check with this number.
    Auth(u64, Progress),
    /// That check has been running for [`SLOW`].
    Slow(u64),
    Typed(String, bool),
    /// The Caps Lock key was pressed.
    CapsLock,
    Caps(Option<bool>),
    /// [`CONFIRM_WINDOW`] of a power button may be over.
    Disarm,
    Escape,
    Media(Option<MediaInfo>),
    Art(Art),
    MediaCommand(MediaCommand),
    /// Click on a power button: the first arms it, the second (within
    /// [`CONFIRM_WINDOW`]) performs the action.
    Power(usize),
    Done(Result<(), String>),
}

struct Check {
    /// Running for longer than [`SLOW`].
    slow: bool,
    /// Dropping it ends the check.
    _job: Job,
}

pub struct Lock {
    look: ShellLook,
    screen: Screen,
    user: Option<UserAccount>,
    avatar: Option<Scalable>,
    service: String,
    password: String,
    /// The running password check.
    check: Option<Check>,
    /// Number of the newest check; what older ones report is ignored.
    attempt: u64,
    /// The password was right: the session may be unlocked.
    accepted: bool,
    /// What PAM says while it is checking.
    info: Option<String>,
    error: Option<String>,
    caps: bool,
    playing: NowPlaying,
    /// Power button waiting for its confirming click, and since when.
    allow_power: bool,
    centered: bool,
    armed: Option<(usize, Instant)>,
    /// How often a password was wrong; each time shakes the card.
    failures: i32,
    /// How often the password field was given the keyboard back.
    prompts: i32,
}

impl Lock {
    pub fn new() -> (Self, Task<Message>) {
        let lock = Self::with(&Config::load(), users::current_user());
        let mut boot = vec![
            Task::run(lock.screen.events(), Message::Screen),
            Task::run(look::stream(), |look| Message::Look(Box::new(look))),
            Task::run(mpris::stream(), Message::Media),
            Task::perform(kb::caps_lock(Duration::ZERO), Message::Caps),
        ];
        if let Some(path) = lock.user.as_ref().and_then(|u| u.avatar.clone()) {
            let picture = pictures::avatar(path, AVATAR);
            boot.push(Task::perform(picture, Message::Avatar));
        }
        (lock, Task::batch(boot))
    }

    fn with(config: &Config, user: Option<UserAccount>) -> Self {
        let lock = &config.lock;
        Self {
            look: ShellLook::load(),
            screen: Screen::new(&lock.wallpaper, &lock.clock_format, &lock.date_format),
            user,
            avatar: None,
            service: pam::resolve_service(&lock.pam_service),
            password: String::new(),
            check: None,
            attempt: 0,
            accepted: false,
            info: None,
            error: (!pam::available()).then(|| strings::NO_PAM.to_string()),
            caps: false,
            playing: NowPlaying::offline(),
            allow_power: !config
                .impulse
                .enabled("lock.security.requirePasswordToPower"),
            centered: config.impulse.enabled("lock.centerClock"),
            armed: None,
            failures: 0,
            prompts: 0,
        }
    }

    /// Whether the right password has been given since the last call.
    pub fn take_accepted(&mut self) -> bool {
        std::mem::take(&mut self.accepted)
    }

    fn checking(&self) -> bool {
        self.check.is_some()
    }

    fn submit(&mut self) -> Task<Message> {
        if self.checking() || self.password.is_empty() {
            return Task::none();
        }
        let Some(user) = self.user.as_ref().map(|u| u.name.clone()) else {
            self.error = Some(strings::UNKNOWN_USER.into());
            return Task::none();
        };
        self.error = None;
        self.armed = None;
        let secret = Secret::new(&std::mem::take(&mut self.password));
        let mut helper = this_program("--check");
        helper.args([&self.service, &user]);
        self.attempt += 1;
        let attempt = self.attempt;
        let (check, job) = Task::job(pam::check(helper.into(), secret), move |progress| {
            Message::Auth(attempt, progress)
        });
        self.check = Some(Check {
            slow: false,
            _job: job,
        });
        Task::batch([check, Task::after(SLOW, Message::Slow(attempt))])
    }

    /// The first click arms the button, the second does it.
    fn power(&mut self, index: usize) -> Task<Message> {
        if !self.allow_power {
            return Task::none();
        }
        let Some(&action) = ACTIONS.get(index) else {
            return Task::none();
        };
        let confirmed = self
            .armed
            .is_some_and(|(i, since)| i == index && since.elapsed() <= CONFIRM_WINDOW);
        if confirmed {
            self.armed = None;
            self.prompts += 1;
            // `lock_command` is for the lock action only.
            let perform = async move { session::perform(action, "").await };
            Task::perform(perform, Message::Done)
        } else {
            self.armed = Some((index, Instant::now()));
            Task::after(CONFIRM_WINDOW, Message::Disarm)
        }
    }
}

impl App for Lock {
    type Message = Message;
    type Window = LockWindow;

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            // For whoever holds the lock.
            Message::Session(_) | Message::Outputs => Task::none(),
            Message::Screen(event) => {
                self.screen.update(event);
                Task::none()
            }
            Message::Resized(width, height) => match self.screen.fit((width, height)) {
                Some(read) => Task::perform(read, Message::Screen),
                None => Task::none(),
            },
            Message::Look(look) => {
                self.look = *look;
                Task::none()
            }
            Message::Avatar(picture) => {
                self.avatar = picture.as_ref().map(Scalable::new);
                Task::none()
            }
            Message::CapsLock => Task::perform(kb::caps_lock(kb::CAPS_LED_DELAY), Message::Caps),
            Message::Caps(caps) => {
                if let Some(caps) = caps {
                    self.caps = caps;
                }
                Task::none()
            }
            Message::Typed(text, shift) => {
                if let Some(caps) = kb::caps_from_typed(&text, shift) {
                    self.caps = caps;
                }
                Task::none()
            }
            Message::Disarm => {
                let over = |since: Instant| since.elapsed() >= CONFIRM_WINDOW;
                if self.armed.is_some_and(|(_, since)| over(since)) {
                    self.armed = None;
                }
                Task::none()
            }
            Message::Password(password) => {
                self.password = password;
                if self.error.as_deref() != Some(strings::NO_PAM) {
                    self.error = None;
                }
                Task::none()
            }
            Message::Escape => {
                self.armed = None;
                if self.check.as_ref().is_none_or(|check| check.slow) {
                    self.check = None;
                    self.info = None;
                    self.password.clear();
                }
                self.prompts += 1;
                Task::none()
            }
            Message::Submit => self.submit(),
            Message::Slow(attempt) | Message::Auth(attempt, _)
                if attempt != self.attempt || self.check.is_none() =>
            {
                Task::none()
            }
            Message::Slow(_) => {
                if let Some(check) = &mut self.check {
                    check.slow = true;
                }
                self.info = Some(strings::SLOW.into());
                Task::none()
            }
            Message::Auth(_, Progress::Message(text)) => {
                self.info = Some(text);
                Task::none()
            }
            Message::Auth(_, Progress::Done(result)) => {
                self.check = None;
                self.info = None;
                match result.map_err(|e| e.0) {
                    Ok(()) => self.accepted = true,
                    Err(err) => {
                        log::info!("authentication failed: {err}");
                        self.error = Some(friendly_error(&err));
                        self.failures += 1;
                        self.prompts += 1;
                    }
                }
                Task::none()
            }
            Message::Media(info) => match self.playing.set(info) {
                Some(art) => Task::perform(art, Message::Art),
                None => Task::none(),
            },
            Message::Art(art) => {
                self.playing.show(art);
                Task::none()
            }
            Message::MediaCommand(command) => match self.playing.info() {
                Some(info) => {
                    let player = info.player.clone();
                    Task::perform(
                        async move { mpris::command(&player, command).await },
                        Message::Done,
                    )
                }
                None => Task::none(),
            },
            Message::Power(index) => self.power(index),
            Message::Done(result) => {
                if let Err(err) = result {
                    log::warn!("{err}");
                }
                Task::none()
            }
        }
    }

    fn sync(&self, ui: &LockWindow) {
        apply_look(ui, &self.look);
        apply_screen(ui, &self.screen);
        let scale = ui.window().scale_factor();
        let user = self.user.as_ref();
        ui.set_user_name(user.map_or("", |u| &u.real_name).into());
        ui.set_initial(user.map_or('?', UserAccount::initial).into());
        let avatar = self.avatar.as_ref().map(|a| a.at(AVATAR as f32, scale));
        ui.set_picture(avatar.unwrap_or_default());

        let checking = self.checking();
        ui.set_password(self.password.as_str().into());
        ui.set_checking(checking);
        ui.set_placeholder(
            if checking {
                strings::CHECKING
            } else {
                strings::PASSWORD
            }
            .into(),
        );
        ui.set_error(self.error.as_deref().unwrap_or_default().into());
        ui.set_caps_lock(if self.caps { strings::CAPS_LOCK } else { "" }.into());
        ui.set_info(self.info.as_deref().unwrap_or_default().into());
        ui.set_failures(self.failures);
        ui.set_prompts(self.prompts);

        ui.set_show_media(self.playing.info().is_some());
        ui.set_media(media(&self.playing, scale));
        ui.set_allow_power(self.allow_power);
        ui.set_centered(self.centered);
        ui.set_armed(self.armed.map_or(-1, |(index, _)| index as i32));
    }
}

/// A window for one screen.
pub fn window(dispatch: &Dispatch<Message>) -> Result<LockWindow, PlatformError> {
    let ui = LockWindow::new()?;
    let text = ui.global::<Strings>();
    text.set_unlock(strings::UNLOCK.into());
    text.set_show_password(strings::SHOW_PASSWORD.into());
    text.set_hide_password(strings::HIDE_PASSWORD.into());
    let action = |action: SessionAction| {
        let (icon, confirm) = match action {
            SessionAction::Reboot => (symbolic::RESTART, strings::CONFIRM_REBOOT),
            SessionAction::PowerOff => (symbolic::POWER, strings::CONFIRM_POWER_OFF),
            _ => (symbolic::SUSPEND, strings::CONFIRM_SUSPEND),
        };
        Action {
            icon: glyph(icon),
            label: action.label().into(),
            confirm: confirm.into(),
        }
    };
    ui.set_actions(refreshed(ui.get_actions(), ACTIONS.map(action).into()));

    connect!(ui, dispatch, {
        on_edited(text) => Message::Password(text.into()),
        on_submit() => Message::Submit,
        on_previous() => Message::MediaCommand(MediaCommand::Previous),
        on_toggle_playing() => Message::MediaCommand(MediaCommand::PlayPause),
        on_next() => Message::MediaCommand(MediaCommand::Next),
        on_act(index) => Message::Power(usize::try_from(index).unwrap_or(usize::MAX)),
        on_escape() => Message::Escape,
        on_typed(text, shift) => Message::Typed(text.into(), shift),
        on_caps_lock_pressed() => Message::CapsLock,
    });
    let (send, window) = (dispatch.clone(), ui.as_weak());
    ui.on_resized(move || {
        if let Some(ui) = window.upgrade() {
            let size = ui.window().size();
            send.send(Message::Resized(size.width, size.height));
        }
    });
    Ok(ui)
}

/// PAM's generic strings are cryptic ("Authentication failure").
fn friendly_error(err: &str) -> String {
    let lower = err.to_lowercase();
    if lower.contains("authentication failure") || lower.contains("auth_err") {
        strings::WRONG.to_string()
    } else {
        err.to_string()
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use koon_core::dbus::battery::Battery;
    use koon_core::dbus::mpris::PlaybackStatus;
    use koon_core::dbus::network::NetworkStatus;
    use koon_m3::testing::Ui;
    use koon_theme::testing::settle;

    use super::*;

    fn done(attempt: u64, result: Result<(), &str>) -> Message {
        let result = result.map_err(|e| pam::AuthError(e.into()));
        Message::Auth(attempt, Progress::Done(result))
    }

    /// The tasks are never run.
    fn lock() -> Lock {
        let user = UserAccount {
            name: "someone".into(),
            real_name: "Someone".into(),
            uid: 1000,
            home: PathBuf::new(),
            avatar: None,
        };
        let mut lock = Lock::with(&Config::default(), Some(user));
        lock.error = None;
        lock
    }

    /// A lock screen checking a password.
    fn checking() -> Lock {
        let mut lock = lock();
        lock.password = "secret".into();
        let _ = lock.update(Message::Submit);
        assert!(lock.checking() && lock.password.is_empty());
        lock
    }

    fn ui(lock: Lock) -> Ui<Lock> {
        Ui::new(lock, |_, dispatch| window(&dispatch))
    }

    #[test]
    fn the_right_password_unlocks() {
        let mut lock = checking();
        assert!(!lock.take_accepted());
        let attempt = lock.attempt;
        let _ = lock.update(done(attempt, Ok(())));
        assert!(!lock.checking());
        assert!(lock.take_accepted());
        assert!(!lock.take_accepted(), "once");
    }

    #[test]
    fn nothing_else_unlocks() {
        let mut lock = checking();
        let attempt = lock.attempt;
        for message in [
            Message::Session(LockUpdate::Locked),
            Message::Session(LockUpdate::Finished),
            Message::Outputs,
            Message::Auth(attempt, Progress::Message("Welcome".into())),
            Message::Slow(attempt),
            Message::Escape,
            Message::Submit,
            Message::Done(Ok(())),
            Message::Power(0),
        ] {
            let _ = lock.update(message);
            assert!(!lock.accepted);
        }
        let mut lock = checking();
        let _ = lock.update(done(lock.attempt, Err("Authentication failure")));
        assert!(!lock.accepted && lock.failures == 1);
    }

    #[test]
    fn an_abandoned_check_never_unlocks() {
        let mut lock = checking();
        let old = lock.attempt;
        let _ = lock.update(Message::Slow(old));
        let _ = lock.update(Message::Escape);
        assert!(!lock.checking(), "Escape gives up a slow check");
        let _ = lock.update(done(old, Ok(())));
        assert!(!lock.accepted);

        // Nor does it disturb the next one.
        lock.password = "secret".into();
        let _ = lock.update(Message::Submit);
        let _ = lock.update(done(old, Ok(())));
        let _ = lock.update(done(old, Err("no finger")));
        assert!(lock.checking() && !lock.accepted);
        assert_eq!(lock.error, None);
    }

    /// Otherwise Escape would skip PAM's delay after a wrong password.
    #[test]
    fn a_check_cannot_be_given_up_early() {
        let mut lock = checking();
        let _ = lock.update(Message::Escape);
        assert!(lock.checking());
        // The timer of an earlier attempt doesn't count.
        let _ = lock.update(Message::Slow(lock.attempt - 1));
        let _ = lock.update(Message::Escape);
        assert!(lock.checking());
    }

    #[test]
    fn says_what_a_check_waits_for() {
        let mut lock = checking();
        let attempt = lock.attempt;
        let text = "Place your finger on the reader";
        let _ = lock.update(Message::Auth(attempt, Progress::Message(text.into())));
        assert_eq!(lock.info.as_deref(), Some(text));
        let _ = lock.update(Message::Slow(attempt));
        assert_eq!(lock.info.as_deref(), Some(strings::SLOW));
        let _ = lock.update(done(attempt, Err("Authentication failure")));
        assert_eq!(lock.info, None);
        assert_eq!(lock.error.as_deref(), Some(strings::WRONG));
    }

    #[test]
    fn maps_pam_failure_to_friendly_text() {
        assert_eq!(friendly_error("Authentication failure"), strings::WRONG);
        assert_eq!(
            friendly_error("Account locked due to 3 failed logins"),
            "Account locked due to 3 failed logins"
        );
    }

    #[test]
    fn a_wrong_password_can_be_typed_again() {
        let mut ui = ui(lock());
        assert!(!ui.can_click(strings::UNLOCK), "nothing typed");
        ui.send(Message::Password("secret".into()));
        ui.send(Message::Typed("T".into(), false));
        settle();
        ui.assert_shows(strings::CAPS_LOCK);
        ui.click(strings::UNLOCK);
        settle();
        assert!(ui.app.checking() && ui.window.get_password().is_empty());
        assert!(!ui.can_click(strings::UNLOCK));
        ui.send(done(1, Err("Authentication failure")));
        ui.assert_shows(strings::WRONG);
        ui.send(Message::Password("s".into()));
        settle();
        assert!(!ui.shows(strings::WRONG) && ui.can_click(strings::UNLOCK));
    }

    /// It would come back as soon as something is typed.
    #[test]
    fn a_missing_pam_stays_on_screen() {
        let mut lock = lock();
        lock.error = Some(strings::NO_PAM.into());
        let _ = lock.update(Message::Password("s".into()));
        assert_eq!(lock.error.as_deref(), Some(strings::NO_PAM));
    }

    #[test]
    fn power_buttons_want_a_second_click() {
        let mut ui = ui(lock());
        ui.click("Restart");
        assert_eq!(ui.app.armed.map(|(i, _)| i), Some(1));
        ui.assert_shows(strings::CONFIRM_REBOOT);
        // Another button takes its place; too late is too late.
        ui.click("Shut Down");
        assert!(ui.shows(strings::CONFIRM_POWER_OFF) && !ui.shows(strings::CONFIRM_REBOOT));
        ui.send(Message::Disarm);
        assert!(ui.app.armed.is_some(), "that was for the first button");
        ui.app.armed = Some((2, Instant::now() - CONFIRM_WINDOW));
        ui.click(strings::CONFIRM_POWER_OFF);
        assert!(ui.app.armed.is_some(), "armed again, nothing done");
        ui.send(Message::Escape);
        assert!(ui.app.armed.is_none() && ui.shows("Shut Down"));
    }

    #[test]
    fn pictures_of_the_lock_screen() {
        let mut ui = ui(lock());
        assert!(!ui.shows("Previous"));
        ui.send(Message::Screen(session_screen::Event::Battery(Some(
            Battery {
                percent: 80,
                charging: true,
            },
        ))));
        ui.send(Message::Screen(session_screen::Event::Network(
            NetworkStatus::Wifi {
                ssid: "Home".into(),
                strength: 80,
            },
        )));
        ui.send(Message::Media(Some(MediaInfo {
            player: "p".into(),
            identity: "Player".into(),
            title: "A Song".into(),
            artist: "Some Band".into(),
            album: String::new(),
            art: None,
            status: PlaybackStatus::Playing,
            can_go_previous: true,
            can_go_next: true,
        })));
        ui.window.invoke_enter();
        settle();
        ui.shot("lock", 1600.0, 900.0);
        ui.click("Suspend");
        ui.send(Message::Password("secret".into()));
        ui.send(Message::Submit);
        ui.send(Message::Auth(
            1,
            Progress::Message("Place your finger on the reader".into()),
        ));
        ui.click("Shut Down");
        settle();
        ui.shot("lock-checking", 1000.0, 700.0);
        ui.send(done(1, Err("Authentication failure")));
        settle();
        ui.shot("lock-small", 800.0, 600.0);
    }
}
