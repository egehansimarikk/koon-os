//! koon-greeter: the Kōon login screen for greetd.
//!
//! greetd runs it inside a minimal Hyprland (`hyprland -c
//! /etc/greetd/hyprland-greeter.ini`, whose `[autostart]` starts it; see
//! `assets/greeter/greetd.toml`). It draws one full-screen `Overlay` layer
//! surface with the same visual language as `koon-lock`: big clock and
//! date, user picker with avatars, password field with Caps Lock warning,
//! keyboard-layout indicator, session picker (`/usr/share/wayland-sessions`,
//! Kōon Desktop preselected) and network/battery/power controls.
//!
//! The login card rises on start, and a failed login shakes it briefly. The
//! greeter account has no `theme.toml`, so the colours come from the wallpaper
//! of the login screen.
//!
//! The window is `ui/main.slint`, made of `ui/session.slint`; what it shares
//! with the lock screen is in `koon_core::session_screen`.
//!
//! On success it asks greetd to start the session and ends Hyprland
//! (`$KOON_HYPRLAND_PID`) so greetd can launch it. Without `$GREETD_SOCK` (e.g. `cargo run -p koon-greeter`
//! in a desktop session) it runs in demo mode: the UI works, logging in
//! reports an error, and Escape quits.

mod greetd;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use koon_core::config::Config;
use koon_core::dbus::session::{self, SessionAction};
use koon_core::keyboard as kb;
use koon_core::look::Look as ShellLook;
use koon_core::pictures::{self, Pixels, Scalable};
use koon_core::session_screen::{self, Screen};
use koon_core::sessions::{self, Session as DesktopSession};
use koon_core::ui::{Overlay, refreshed, run_overlay, truncate};
use koon_core::users::{self, UserAccount};
use koon_m3::{Dispatch, Task};
use koon_theme::ThemeFile;
use koon_wayland::LayerOptions;
use slint::{ComponentHandle, PlatformError};

use greetd::Step;

slint::include_modules!();
koon_core::ui_bindings!();
koon_core::session_bindings!();

/// Accounts offered as pictures.
const MAX_USERS: usize = 8;
/// Size of the picture on the card, and of those to choose from.
const AVATAR: u32 = 80;
const SMALL_AVATAR: f32 = 32.0;

/// UI strings.
mod strings {
    pub const PASSWORD: &str = "Password";
    pub const ANSWER: &str = "Answer";
    pub const USERNAME: &str = "User name";
    pub const CAPS_LOCK: &str = "Caps Lock is on";
    pub const CHECKING: &str = "Logging in…";
    pub const LOG_IN: &str = "Log in";
    pub const SHOW_PASSWORD: &str = "Show password";
    pub const HIDE_PASSWORD: &str = "Hide password";
    pub const SESSION: &str = "Session";
    pub const NO_USERNAME: &str = "Enter a user name";
    pub const NO_SESSIONS: &str = "No Wayland sessions installed";
}

fn main() -> Result<(), String> {
    koon_core::init_logging();
    run_overlay(
        LayerOptions::overlay("koon-greeter"),
        |shell| {
            // The password must never reach the clipboard.
            shell.refuse_clipboard();
            Greeter::new(Config::load(), users::login_users())
        },
        new_window,
    )
}

type SharedClient = Arc<Mutex<Option<greetd::Client>>>;

#[derive(Debug, Clone)]
enum Message {
    Screen(session_screen::Event),
    /// The window has another size, in pixels.
    Resized(u32, u32),
    Avatar(usize, Option<Pixels>),
    SelectUser(usize),
    Username(String),
    Input(String),
    Submit,
    Step(Result<Step, String>),
    Started(Result<(), String>),
    Typed(Option<String>, bool),
    /// The Caps Lock key was pressed.
    CapsLock,
    Caps(Option<bool>),
    Escape,
    ToggleSessions,
    SelectSession(usize),
    Power(SessionAction),
    Done(Result<(), String>),
    /// The compositor took the window away.
    Closed,
}

enum Phase {
    /// Waiting for user + password.
    Idle,
    /// A request to greetd is in flight.
    Busy,
    /// greetd asked an extra question (OTP, new password…).
    Prompt { message: String, secret: bool },
}

struct Greeter {
    config: Config,
    look: ShellLook,
    screen: Screen,
    users: Vec<UserAccount>,
    /// Of all users; `None` for one without a picture.
    avatars: Vec<Option<Scalable>>,
    user: usize,
    /// Free-form user name when no accounts could be listed.
    manual_user: String,
    sessions: Vec<DesktopSession>,
    session: usize,
    sessions_open: bool,
    input: String,
    phase: Phase,
    error: Option<String>,
    notes: Vec<String>,
    caps: bool,
    client: SharedClient,
    /// Not started by greetd: Escape quits (the surface grabs the keyboard).
    demo: bool,
    /// How often a login has failed; each time shakes the card.
    failures: i32,
    /// How often the password field was given the keyboard back.
    prompts: i32,
}

impl Greeter {
    fn new(config: Config, users: Vec<UserAccount>) -> (Self, Task<Message>) {
        let sessions = sessions::wayland_sessions();
        let remembered = state::load();

        let user = remembered
            .user
            .as_deref()
            .and_then(|name| users.iter().position(|u| u.name == name))
            .unwrap_or(0);
        let greeter = &config.greeter;
        let session = remembered
            .session
            .as_deref()
            .and_then(|id| sessions.iter().position(|s| s.id == id))
            .or_else(|| {
                sessions
                    .iter()
                    .position(|s| s.id == greeter.default_session)
            })
            .unwrap_or(0);
        let screen = Screen::new(
            &greeter.wallpaper,
            &greeter.clock_format,
            &greeter.date_format,
        );

        let greeter = Greeter {
            look: ShellLook::new(&config, &ThemeFile::load(), false),
            screen,
            avatars: users.iter().map(|_| None).collect(),
            users,
            user,
            manual_user: String::new(),
            sessions,
            session,
            sessions_open: false,
            input: String::new(),
            phase: Phase::Idle,
            error: None,
            notes: Vec::new(),
            caps: false,
            client: Arc::new(Mutex::new(None)),
            demo: std::env::var_os("GREETD_SOCK").is_none(),
            failures: 0,
            prompts: 0,
            config,
        };
        if greeter.demo {
            log::warn!("GREETD_SOCK not set: demo mode, press Escape to quit");
        }
        let avatars = greeter.users.iter().enumerate().filter_map(|(i, user)| {
            let picture = pictures::avatar(user.avatar.clone()?, AVATAR);
            Some(Task::perform(picture, move |p| Message::Avatar(i, p)))
        });
        let mut boot = vec![
            Task::run(greeter.screen.events(), Message::Screen),
            Task::perform(kb::caps_lock(Duration::ZERO), Message::Caps),
        ];
        boot.extend(avatars);
        (greeter, Task::batch(boot))
    }

    fn username(&self) -> Option<String> {
        match self.users.get(self.user) {
            Some(u) => Some(u.name.clone()),
            None => Some(self.manual_user.trim().to_string()).filter(|s| !s.is_empty()),
        }
    }

    fn busy(&self) -> bool {
        matches!(self.phase, Phase::Busy)
    }

    /// Gives the password field the keyboard back.
    fn focus(&mut self) -> Task<Message> {
        self.prompts += 1;
        Task::none()
    }

    fn handle(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Screen(event) => {
                let before = self.screen.seed();
                self.screen.update(event);
                if self.screen.seed() != before {
                    // The colour in an own `theme.toml` comes first.
                    let mut theme = ThemeFile::load();
                    theme.seed = theme.seed.or(self.screen.seed());
                    self.look = ShellLook::new(&self.config, &theme, false);
                }
                Task::none()
            }
            Message::Resized(width, height) => match self.screen.fit((width, height), 1.) {
                Some(read) => Task::perform(read, Message::Screen),
                None => Task::none(),
            },
            Message::Avatar(i, picture) => {
                if let Some(avatar) = self.avatars.get_mut(i) {
                    *avatar = picture.as_ref().map(Scalable::new);
                }
                Task::none()
            }
            Message::Closed => {
                // Started again by the compositor's config.
                log::warn!("the compositor closed the login screen");
                Task::exit()
            }
            Message::CapsLock => Task::perform(kb::caps_lock(kb::CAPS_LED_DELAY), Message::Caps),
            Message::Caps(caps) => {
                if let Some(caps) = caps {
                    self.caps = caps;
                }
                Task::none()
            }
            Message::SelectUser(i) => {
                if !self.busy() && i < self.users.len() {
                    self.user = i;
                    self.reset();
                }
                self.focus()
            }
            Message::Username(name) => {
                self.manual_user = name;
                Task::none()
            }
            Message::Input(value) => {
                self.input = value;
                self.error = None;
                Task::none()
            }
            Message::Typed(text, shift) => {
                if let Some(caps) = text.as_deref().and_then(|t| kb::caps_from_typed(t, shift)) {
                    self.caps = caps;
                }
                Task::none()
            }
            Message::Escape => {
                if self.demo {
                    return Task::exit();
                }
                if self.sessions_open {
                    self.sessions_open = false;
                } else if !self.busy() {
                    self.reset();
                }
                Task::none()
            }
            Message::Submit => self.submit(),
            Message::Step(result) => match result {
                Ok(Step::Authenticated { notes }) => {
                    self.notes = notes;
                    self.start_session()
                }
                Ok(Step::Prompt {
                    message,
                    secret,
                    notes,
                }) => {
                    self.notes = notes;
                    self.phase = Phase::Prompt { message, secret };
                    self.focus()
                }
                Err(err) => {
                    log::info!("login failed: {err}");
                    self.phase = Phase::Idle;
                    self.error = Some(err);
                    self.failures += 1;
                    self.focus()
                }
            },
            Message::Started(result) => match result {
                Ok(()) => {
                    if let Some(name) = self.username() {
                        state::save(
                            &name,
                            self.sessions.get(self.session).map(|s| s.id.as_str()),
                        );
                    }
                    log::info!("session starting; exiting greeter");
                    // We run inside the greeter's Hyprland: end it so greetd
                    // can start the session on this VT (a no-op in demo
                    // mode, where KOON_HYPRLAND_PID is not set).
                    if let Err(err) = koon_core::hyprland::terminate_compositor() {
                        log::warn!("cannot end the greeter compositor: {err}");
                    }
                    Task::exit()
                }
                Err(err) => {
                    self.phase = Phase::Idle;
                    self.error = Some(err);
                    Task::none()
                }
            },
            Message::ToggleSessions => {
                self.sessions_open = !self.sessions_open;
                Task::none()
            }
            Message::SelectSession(i) => {
                if i < self.sessions.len() {
                    self.session = i;
                }
                self.sessions_open = false;
                self.focus()
            }
            Message::Power(action) => Task::perform(
                async move { session::perform(action, "").await },
                Message::Done,
            ),
            Message::Done(result) => {
                if let Err(err) = result {
                    self.error = Some(err);
                }
                Task::none()
            }
        }
    }

    /// Back to a fresh password prompt (cancels a half-done conversation).
    fn reset(&mut self) {
        self.input.clear();
        self.error = None;
        self.notes.clear();
        if matches!(self.phase, Phase::Prompt { .. }) {
            let client = self.client.clone();
            std::thread::spawn(move || {
                if let Ok(mut guard) = client.lock()
                    && let Some(c) = guard.as_mut()
                    && let Err(err) = c.cancel()
                {
                    log::warn!("cannot cancel the login: {err}");
                    // Reconnect next time.
                    *guard = None;
                }
            });
        }
        self.phase = Phase::Idle;
    }

    fn submit(&mut self) -> Task<Message> {
        if self.busy() || self.input.is_empty() {
            return Task::none();
        }
        let Some(user) = self.username() else {
            self.error = Some(strings::NO_USERNAME.into());
            return Task::none();
        };
        let answer = std::mem::take(&mut self.input);
        let first = matches!(self.phase, Phase::Idle);
        self.phase = Phase::Busy;
        self.error = None;
        let client = self.client.clone();
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || {
                    let mut guard = client.lock().map_err(|_| "greetd client poisoned")?;
                    if guard.is_none() {
                        *guard = Some(greetd::Client::connect()?);
                    }
                    let c = guard.as_mut().ok_or("greetd unavailable")?;
                    let result = if first {
                        c.begin(&user, answer)
                    } else {
                        c.respond(answer)
                    };
                    if result.is_err() {
                        // Drop the connection on I/O errors; reconnect next time.
                        if result.as_ref().is_err_and(|e| e.starts_with("greetd:")) {
                            *guard = None;
                        }
                    }
                    result
                })
                .await
                .unwrap_or_else(|e| Err(e.to_string()))
            },
            Message::Step,
        )
    }

    fn start_session(&mut self) -> Task<Message> {
        let Some(session) = self.sessions.get(self.session).cloned() else {
            self.phase = Phase::Idle;
            self.error = Some(strings::NO_SESSIONS.into());
            return Task::none();
        };
        let (cmd, env) = greetd::session_command(&session);
        log::info!("starting session {} ({})", session.id, session.exec);
        let client = self.client.clone();
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || {
                    let mut guard = client.lock().map_err(|_| "greetd client poisoned")?;
                    guard
                        .as_mut()
                        .ok_or_else(|| "greetd unavailable".to_string())?
                        .start(cmd, env)
                })
                .await
                .unwrap_or_else(|e| Err(e.to_string()))
            },
            Message::Started,
        )
    }
}

impl koon_m3::App for Greeter {
    type Message = Message;
    type Window = GreeterWindow;

    fn update(&mut self, message: Message) -> Task<Message> {
        self.handle(message)
    }

    fn sync(&self, ui: &GreeterWindow) {
        apply_look(ui, &self.look);
        apply_screen(ui, &self.screen);

        let scale = ui.window().scale_factor();
        let person = |i: usize, size: f32| {
            let (user, avatar) = (self.users.get(i)?, self.avatars.get(i)?.as_ref());
            Some(Person {
                name: truncate(&user.real_name, 32).into(),
                initial: user.initial().to_string().into(),
                picture: avatar.map(|a| a.at(size, scale)).unwrap_or_default(),
            })
        };
        let people = (0..MAX_USERS).map_while(|i| person(i, SMALL_AVATAR));
        ui.set_people(refreshed(ui.get_people(), people.collect()));
        let unknown = || Person {
            initial: "?".into(),
            ..Person::default()
        };
        ui.set_account(person(self.user, AVATAR as f32).unwrap_or_else(unknown));
        ui.set_person(self.user as i32);
        ui.set_user_name(self.manual_user.as_str().into());

        let desktops = self.sessions.iter().map(|session| Desktop {
            name: session.name.as_str().into(),
            detail: session.comment.as_ref().unwrap_or(&session.exec).into(),
        });
        ui.set_desktops(refreshed(ui.get_desktops(), desktops.collect()));
        ui.set_desktop(self.session as i32);
        ui.set_desktops_open(self.sessions_open);

        // An extra question of PAM (a one-time code, a new password) is
        // shown on the status line below the field.
        let (question, secret) = match &self.phase {
            Phase::Prompt { message, secret } => (Some(message.as_str()), *secret),
            Phase::Busy | Phase::Idle => (None, true),
        };
        let placeholder = match &self.phase {
            Phase::Busy => strings::CHECKING,
            Phase::Prompt { secret: false, .. } => strings::ANSWER,
            _ => strings::PASSWORD,
        };
        ui.set_placeholder(placeholder.into());
        ui.set_secret(secret);
        ui.set_answer(self.input.as_str().into());
        ui.set_checking(self.busy());
        ui.set_error(self.error.as_deref().unwrap_or_default().into());
        // Caps Lock doesn't hide a question that waits for an answer.
        let caps = self.caps && secret && question.is_none();
        ui.set_caps_lock(if caps { strings::CAPS_LOCK } else { "" }.into());
        let info = question.or(self.notes.last().map(String::as_str));
        ui.set_info(info.unwrap_or_default().into());
        ui.set_failures(self.failures);
        ui.set_prompts(self.prompts);
    }
}

impl Overlay for Greeter {
    fn is_open(&self) -> bool {
        true
    }

    fn closed() -> Message {
        Message::Closed
    }

    fn opening(ui: &GreeterWindow) {
        ui.invoke_enter();
    }
}

fn new_window(
    greeter: &Greeter,
    dispatch: Dispatch<Message>,
) -> Result<GreeterWindow, PlatformError> {
    let ui = GreeterWindow::new()?;
    apply_look(&ui, &greeter.look);
    let text = ui.global::<Strings>();
    text.set_user_name(strings::USERNAME.into());
    text.set_log_in(strings::LOG_IN.into());
    text.set_show_password(strings::SHOW_PASSWORD.into());
    text.set_hide_password(strings::HIDE_PASSWORD.into());
    text.set_session(strings::SESSION.into());
    text.set_no_sessions(strings::NO_SESSIONS.into());
    text.set_suspend(SessionAction::Suspend.label().into());
    text.set_restart(SessionAction::Reboot.label().into());
    text.set_power_off(SessionAction::PowerOff.label().into());

    let index = |i: i32| usize::try_from(i).unwrap_or(usize::MAX);
    let send = dispatch.clone();
    ui.on_select_person(move |i| send.send(Message::SelectUser(index(i))));
    let send = dispatch.clone();
    ui.on_user_name_edited(move |name| send.send(Message::Username(name.into())));
    let send = dispatch.clone();
    ui.on_edited(move |text| send.send(Message::Input(text.into())));
    let send = dispatch.clone();
    ui.on_submit(move || send.send(Message::Submit));
    let send = dispatch.clone();
    ui.on_toggle_desktops(move || send.send(Message::ToggleSessions));
    let send = dispatch.clone();
    ui.on_select_desktop(move |i| send.send(Message::SelectSession(index(i))));
    let send = dispatch.clone();
    ui.on_suspend(move || send.send(Message::Power(SessionAction::Suspend)));
    let send = dispatch.clone();
    ui.on_restart(move || send.send(Message::Power(SessionAction::Reboot)));
    let send = dispatch.clone();
    ui.on_power_off(move || send.send(Message::Power(SessionAction::PowerOff)));
    let send = dispatch.clone();
    ui.on_escape(move || send.send(Message::Escape));
    let send = dispatch.clone();
    ui.on_typed(move |text, shift| send.send(Message::Typed(Some(text.into()), shift)));
    let send = dispatch.clone();
    ui.on_caps_lock_pressed(move || send.send(Message::CapsLock));
    let window = ui.as_weak();
    ui.on_resized(move || {
        if let Some(ui) = window.upgrade() {
            let size = ui.window().size();
            dispatch.send(Message::Resized(size.width, size.height));
        }
    });
    Ok(ui)
}

/// Last user and session, remembered between logins (best effort: the
/// greeter account may have no writable home).
mod state {
    use std::path::PathBuf;

    #[derive(Default)]
    pub struct Remembered {
        pub user: Option<String>,
        pub session: Option<String>,
    }

    fn path() -> Option<PathBuf> {
        let base = std::env::var_os("XDG_CACHE_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))?;
        Some(base.join("koon-greeter/state"))
    }

    pub fn load() -> Remembered {
        let content = path()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .unwrap_or_default();
        parse(&content)
    }

    pub fn parse(content: &str) -> Remembered {
        let mut r = Remembered::default();
        for line in content.lines() {
            match line.split_once('=') {
                Some(("user", v)) if !v.is_empty() => r.user = Some(v.to_string()),
                Some(("session", v)) if !v.is_empty() => r.session = Some(v.to_string()),
                _ => {}
            }
        }
        r
    }

    pub fn save(user: &str, session: Option<&str>) {
        let Some(path) = path() else {
            return;
        };
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let content = format!("user={user}\nsession={}\n", session.unwrap_or(""));
        if let Err(err) = std::fs::write(&path, content) {
            log::debug!("cannot remember last login in {}: {err}", path.display());
        }
    }
}

#[cfg(test)]
mod tests {
    use koon_core::dbus::battery::Battery;
    use koon_m3::testing::Ui;
    use std::path::PathBuf;

    use super::*;

    fn user(name: &str) -> UserAccount {
        UserAccount {
            name: name.to_lowercase(),
            real_name: name.into(),
            uid: 1000,
            home: PathBuf::new(),
            avatar: None,
        }
    }

    fn desktop(id: &str, name: &str) -> DesktopSession {
        DesktopSession {
            id: id.into(),
            name: name.into(),
            comment: Some(format!("The {name} session")),
            exec: id.into(),
            desktop_names: None,
        }
    }

    fn ui(users: &[&str]) -> Ui<Greeter> {
        let users = users.iter().map(|name| user(name)).collect();
        let mut greeter = Greeter::new(Config::default(), users).0;
        greeter.demo = false;
        greeter.user = 0;
        greeter.session = 0;
        greeter.sessions = vec![
            desktop("koon-shell", "Kōon Desktop"),
            desktop("other", "Other"),
        ];
        Ui::new(greeter, new_window)
    }

    /// As if it had been typed.
    fn type_password(ui: &mut Ui<Greeter>, text: &str) {
        ui.send(Message::Input(text.into()));
        koon_theme::testing::settle();
    }

    #[test]
    fn a_wrong_password_can_be_typed_again() {
        let mut ui = ui(&["Someone"]);
        assert!(!ui.can_click(strings::LOG_IN), "nothing typed");
        type_password(&mut ui, "secret");
        ui.send(Message::Typed(Some("T".into()), false));
        ui.assert_shows(strings::CAPS_LOCK);
        ui.click(strings::LOG_IN);
        assert!(ui.app.busy() && ui.app.input.is_empty());
        koon_theme::testing::settle();
        assert!(!ui.can_click(strings::LOG_IN));
        ui.send(Message::Step(Err("Incorrect password".into())));
        ui.assert_shows("Incorrect password");
        assert_eq!(ui.window.get_failures(), 1);
        type_password(&mut ui, "s");
        assert!(!ui.shows("Incorrect password") && ui.can_click(strings::LOG_IN));
    }

    #[test]
    fn a_question_of_pam_is_answered_in_the_same_field() {
        let mut ui = ui(&["Someone"]);
        ui.send(Message::Step(Ok(Step::Prompt {
            message: "One-time code".into(),
            secret: false,
            notes: Vec::new(),
        })));
        ui.assert_shows("One-time code");
        assert_eq!(ui.window.get_placeholder(), strings::ANSWER);
        assert!(!ui.shows(strings::SHOW_PASSWORD), "it is no secret");
        ui.send(Message::Escape);
        assert!(matches!(ui.app.phase, Phase::Idle));
        ui.assert_shows(strings::SHOW_PASSWORD);
    }

    #[test]
    fn users_and_sessions_are_chosen() {
        let mut ui = ui(&["Someone", "Another"]);
        ui.click("Another");
        assert_eq!(ui.window.get_account().name, "Another");
        ui.click("Session: Kōon Desktop");
        ui.click("Other");
        assert!(!ui.app.sessions_open);
        ui.assert_shows("Session: Other");
        // Escape closes the list before it empties the field.
        type_password(&mut ui, "secret");
        ui.click("Session: Other");
        ui.send(Message::Escape);
        assert!(!ui.app.sessions_open && ui.app.input == "secret");
        ui.send(Message::Escape);
        assert!(ui.app.input.is_empty());
    }

    #[test]
    fn without_accounts_the_name_is_typed() {
        let mut ui = ui(&[]);
        type_password(&mut ui, "secret");
        ui.click(strings::LOG_IN);
        ui.assert_shows(strings::NO_USERNAME);
        ui.send(Message::Username("someone".into()));
        ui.click(strings::LOG_IN);
        assert!(ui.app.busy());
        ui.shot("greeter-no-accounts", 1000.0, 700.0);
    }

    #[test]
    fn pictures_of_the_login_screen() {
        let mut ui = ui(&["Someone", "Another", "Third"]);
        let battery = Battery {
            percent: 24,
            charging: false,
        };
        let battery = session_screen::Event::Battery(Some(battery));
        ui.send(Message::Screen(battery));
        ui.shot("greeter", 1600.0, 900.0);
        ui.send(Message::ToggleSessions);
        ui.send(Message::Step(Err("Incorrect password".into())));
        ui.shot("greeter-error", 1000.0, 700.0);
    }

    #[test]
    fn parses_remembered_state() {
        let r = state::parse("user=egehan\nsession=koon-shell\n");
        assert_eq!(r.user.as_deref(), Some("egehan"));
        assert_eq!(r.session.as_deref(), Some("koon-shell"));
        assert!(state::parse("user=\n").user.is_none());
    }
}
