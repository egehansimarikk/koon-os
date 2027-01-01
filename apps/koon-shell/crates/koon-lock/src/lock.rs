//! What the lock screen shows and does: the password and its check, the finger
//! on the reader, the power buttons, and the look. All screens show the same
//! [`Lock`].

use std::time::{Duration, Instant};

use koon_core::clock_face::{self, ClockFace as Face, Fonts, Formats};
use koon_core::config::Config;
use koon_core::connect;
use koon_core::dbus::fingerprint;
use koon_core::dbus::session::{self, SessionAction};
use koon_core::hyprland::keys;
use koon_core::icons::{glyph, symbolic};
use koon_core::impulse::Options;
use koon_core::keyboard as kb;
use koon_core::look::{self, Look as ShellLook};
use koon_core::pam::{self, Progress, Secret};
use koon_core::pictures::{self, Pixels, Scalable};
use koon_core::placement::Place;
use koon_core::session_screen::{self, Backdrop, Screen, Status, Tone};
use koon_core::shapes::Shape;
use koon_core::ui::refreshed;
use koon_core::users::{self, UserAccount};
use koon_core::{locale, services};
use koon_m3::{App, Dispatch, Job, Task};
use koon_wayland::LockUpdate;
use slint::{ComponentHandle, Global, PlatformError};

use crate::{
    Action, Kind, LockWindow, Sign, Strings, Theme, apply_look, apply_screen, clock_face, strings,
    this_program,
};

koon_core::texts! {
    locked = "Locked", "Kilitli";
}

/// A password check that takes this long can be given up with Escape. Must be
/// longer than PAM's delay after a wrong password (2 to 3 s), which Escape
/// would skip otherwise.
const SLOW: Duration = Duration::from_secs(5);
/// What was typed is forgotten when nothing happens for this long.
const FORGET: Duration = Duration::from_secs(10);
/// A reader that gives up sooner is not asked again: it has seen wrong
/// fingers, or does not work.
const FINGER_PATIENCE: Duration = Duration::from_secs(30);
/// Asks for a finger only.
const FINGER_SERVICE: &str = "koon-lock-fingerprint";
const CLOCK: &str = "background.widgets.clock";
/// Size of the picture of the user.
const AVATAR: u32 = 192;
/// The power buttons. Lock and log out make no sense here.
const ACTIONS: [SessionAction; 3] = [
    SessionAction::Suspend,
    SessionAction::PowerOff,
    SessionAction::Reboot,
];

#[derive(Clone)]
pub enum Message {
    /// The compositor's answer to the lock request.
    Session(LockUpdate),
    /// A screen was added, removed or changed.
    Outputs,
    Screen(session_screen::Event),
    /// A window has another size, in pixels, of which so many make a logical
    /// one.
    Resized(u32, u32, f32),
    Look(Box<ShellLook>),
    Fonts(Box<Fonts>),
    Avatar(Option<Pixels>),
    Password(String),
    /// Check the password, and keep the screen on afterwards or not.
    Submit(bool),
    /// From the password check with this number.
    Auth(u64, Progress),
    /// That check has been running for [`SLOW`].
    Slow(u64),
    /// Whether the reader knows a finger of the user.
    FingerKnown(bool),
    Finger(Progress),
    Typed(String, bool),
    /// Somebody is there.
    Wake,
    /// Nothing was typed since the key with this number.
    Forget(u64),
    /// The Caps Lock key was pressed.
    CapsLock,
    Caps(Option<bool>),
    Control(bool),
    Escape,
    /// Click on a power button.
    Power(usize),
    Done(Result<(), String>),
}

struct Check {
    /// Running for longer than [`SLOW`].
    slow: bool,
    /// Dropping it ends the check.
    _job: Job,
}

/// The reader waits for a finger.
struct Finger {
    since: Instant,
    /// It has said that it waits; what it says next is news.
    asked: bool,
    _job: Job,
}

pub struct Lock {
    options: Options,
    look: ShellLook,
    screen: Screen,
    formats: (String, String),
    fonts: Option<Box<Fonts>>,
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
    finger_known: bool,
    finger: Option<Finger>,
    /// What PAM says while it is checking.
    info: Option<String>,
    error: Option<String>,
    caps: bool,
    control: bool,
    /// Keep the screen on once it is unlocked.
    stay_awake: bool,
    /// Counts the keys, for [`FORGET`].
    keys: u64,
    /// Waffle: the password is asked for.
    asking: bool,
    /// The power button that the password is for.
    target: Option<usize>,
    /// Drawn for the characters of a password, one after the other.
    shapes: Vec<String>,
    /// How often a password was wrong; each time shakes the field.
    failures: i32,
    /// How often the password field was given the keyboard back.
    prompts: i32,
}

impl Lock {
    pub fn new() -> (Self, Task<Message>) {
        let lock = Self::with(&Config::load(), users::current_user());
        let options = lock.options.clone();
        let fonts = async move { tokio::task::spawn_blocking(move || Fonts::load(&options)).await };
        let mut boot = vec![
            Task::run(lock.screen.events(), Message::Screen),
            Task::run(look::stream(), |look| Message::Look(Box::new(look))),
            Task::run(keys::layouts(), |layout| {
                Message::Screen(session_screen::Event::Layout(layout))
            }),
            Task::perform(kb::caps_lock(Duration::ZERO), Message::Caps),
            Task::perform(fonts, |fonts| match fonts {
                Ok(fonts) => Message::Fonts(Box::new(fonts)),
                Err(err) => Message::Done(Err(err.to_string())),
            }),
        ];
        if let Some(user) = &lock.user {
            if let Some(path) = user.avatar.clone().filter(|_| lock.options.waffle()) {
                let picture = pictures::avatar(path, AVATAR);
                boot.push(Task::perform(picture, Message::Avatar));
            }
            if pam::has_service(FINGER_SERVICE) {
                let name = user.name.clone();
                let known = async move { fingerprint::is_enrolled(&name).await };
                boot.push(Task::perform(known, Message::FingerKnown));
            }
        }
        (lock, Task::batch(boot))
    }

    fn with(config: &Config, user: Option<UserAccount>) -> Self {
        let o = &config.impulse;
        let blur = o.enabled("lock.blur.enable") || o.waffle();
        let number = |key: &str| o.number(&format!("lock.blur.{key}")) as f32;
        let backdrop = Backdrop {
            sharp: o.waffle() || !blur,
            blur: blur.then(|| (number("radius"), number("extraZoom"))),
            // In the middle it is looked at for the colour of the digits.
            place: Some(Place::of(o, CLOCK)),
        };
        let formats = (
            config.panel.clock_format.clone(),
            if o.waffle() {
                "%A, %-d %B".into()
            } else {
                config.panel.date_format.clone()
            },
        );
        let screen = Screen::new(&config.lock.wallpaper, &formats.0, &formats.1)
            .with_backdrop(backdrop)
            .with_seconds(!o.waffle() && clock_face::needs_seconds(o, true));
        // Those of the reference, in its order.
        let shapes = [
            Shape::clover(),
            Shape::arrow(),
            Shape::pill(),
            Shape::soft_burst(),
            Shape::diamond(),
            Shape::clam_shell(),
            Shape::pentagon(),
        ];
        Self {
            look: ShellLook::load(),
            screen,
            formats,
            fonts: None,
            user,
            avatar: None,
            service: pam::resolve_service(&config.lock.pam_service),
            password: String::new(),
            check: None,
            attempt: 0,
            accepted: false,
            finger_known: false,
            finger: None,
            info: None,
            error: (!pam::available()).then(|| strings::no_pam().to_string()),
            caps: false,
            control: false,
            stay_awake: false,
            keys: 0,
            asking: false,
            target: None,
            shapes: shapes.iter().map(|shape| shape.path(18.)).collect(),
            failures: 0,
            prompts: 0,
            options: config.impulse.clone(),
        }
    }

    /// Whether the right password has been given since the last call.
    pub fn take_accepted(&mut self) -> bool {
        std::mem::take(&mut self.accepted)
    }

    fn checking(&self) -> bool {
        self.check.is_some()
    }

    /// `program --check` for the user, with what comes after the name.
    fn helper(&self, service: &str) -> Option<std::process::Command> {
        let user = self.user.as_ref()?;
        let mut helper = this_program("--check");
        helper.args([service, &user.name]);
        Some(helper)
    }

    fn submit(&mut self, stay_awake: bool) -> Task<Message> {
        if self.checking() || self.password.is_empty() {
            return Task::none();
        }
        let Some(mut helper) = self.helper(&self.service) else {
            self.error = Some(strings::unknown_user().into());
            return Task::none();
        };
        if self.options.enabled("lock.security.unlockKeyring") {
            helper.arg("--keyring");
        }
        self.error = None;
        self.stay_awake = stay_awake;
        let secret = Secret::new(&std::mem::take(&mut self.password));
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

    /// Lets the reader wait for a finger.
    fn ask_for_finger(&mut self) -> Task<Message> {
        let Some(helper) = self.helper(FINGER_SERVICE) else {
            return Task::none();
        };
        let (check, job) = Task::job(pam::check(helper.into(), Secret::new("")), Message::Finger);
        self.finger = Some(Finger {
            since: Instant::now(),
            asked: false,
            _job: job,
        });
        check
    }

    /// It is the user: unlock, or do what the password was for.
    fn accept(&mut self) -> Task<Message> {
        let Some(action) = self.target.take() else {
            self.accepted = true;
            if self.stay_awake
                && let Err(err) = services::keep_awake(true)
            {
                log::warn!("cannot keep the screen on: {err}");
            }
            return Task::none();
        };
        self.prompts += 1;
        perform(ACTIONS[action])
    }

    fn power(&mut self, index: usize) -> Task<Message> {
        let Some(&action) = ACTIONS.get(index) else {
            return Task::none();
        };
        self.prompts += 1;
        let guarded = action != SessionAction::Suspend
            && self.options.enabled("lock.security.requirePasswordToPower");
        if guarded {
            self.target = (self.target != Some(index)).then_some(index);
            return Task::none();
        }
        perform(action)
    }

    /// Something was typed: it is forgotten if nothing follows.
    fn touch(&mut self) -> Task<Message> {
        self.keys += 1;
        Task::after(FORGET, Message::Forget(self.keys))
    }

    fn forget(&mut self) {
        self.password.clear();
        self.target = None;
        self.asking = false;
    }

    fn clock(&self) -> Face {
        let formats = Formats {
            time: &self.formats.0,
            date: &self.formats.1,
        };
        let (now, locale) = (self.screen.now(), self.screen.locale());
        Face::new(
            &self.options,
            self.fonts.as_deref(),
            now,
            formats,
            locale,
            true,
        )
    }
}

fn perform(action: SessionAction) -> Task<Message> {
    // `lock_command` is for the lock action only.
    let perform = async move { session::perform(action, "").await };
    Task::perform(perform, Message::Done)
}

impl App for Lock {
    type Message = Message;
    type Window = LockWindow;

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            // For whoever holds the lock.
            Message::Session(_) | Message::Outputs => {}
            Message::Screen(event) => self.screen.update(event),
            Message::Resized(width, height, scale) => {
                if let Some(read) = self.screen.fit((width, height), scale) {
                    return Task::perform(read, Message::Screen);
                }
            }
            Message::Look(look) => self.look = *look,
            Message::Fonts(fonts) => self.fonts = Some(fonts),
            Message::Avatar(picture) => self.avatar = picture.as_ref().map(Scalable::new),
            Message::CapsLock => {
                return Task::perform(kb::caps_lock(kb::CAPS_LED_DELAY), Message::Caps);
            }
            Message::Caps(caps) => self.caps = caps.unwrap_or(self.caps),
            Message::Control(held) => self.control = held,
            Message::Typed(text, shift) => {
                self.caps = kb::caps_from_typed(&text, shift).unwrap_or(self.caps);
                self.asking = true;
                return self.touch();
            }
            Message::Wake => {
                self.asking = true;
                return self.touch();
            }
            Message::Forget(key) => {
                if key == self.keys && !self.checking() {
                    self.forget();
                }
            }
            Message::Password(password) => {
                self.password = password;
                if self.error.as_deref() != Some(strings::no_pam()) {
                    self.error = None;
                }
                return self.touch();
            }
            Message::Escape => {
                if self.check.as_ref().is_none_or(|check| check.slow) {
                    self.check = None;
                    self.info = None;
                    self.forget();
                }
                self.prompts += 1;
            }
            Message::Submit(stay_awake) => return self.submit(stay_awake),
            Message::Slow(attempt) | Message::Auth(attempt, _)
                if attempt != self.attempt || self.check.is_none() => {}
            Message::Slow(_) => {
                if let Some(check) = &mut self.check {
                    check.slow = true;
                }
                self.info = Some(strings::slow().into());
            }
            Message::Auth(_, Progress::Message(text)) => self.info = Some(text),
            Message::Auth(_, Progress::Done(result)) => {
                self.check = None;
                self.info = None;
                match result.map_err(|e| e.0) {
                    Ok(()) => return self.accept(),
                    Err(err) => {
                        log::info!("authentication failed: {err}");
                        self.error = Some(friendly_error(&err));
                        self.failures += 1;
                        self.prompts += 1;
                        return self.touch();
                    }
                }
            }
            Message::FingerKnown(known) => {
                self.finger_known = known;
                if known {
                    return self.ask_for_finger();
                }
            }
            Message::Finger(progress) => {
                let Some(finger) = &mut self.finger else {
                    return Task::none();
                };
                match progress {
                    Progress::Message(text) => {
                        if std::mem::replace(&mut finger.asked, true) && !self.checking() {
                            self.info = Some(text);
                        }
                    }
                    Progress::Done(Ok(())) => {
                        self.finger = None;
                        return self.accept();
                    }
                    Progress::Done(Err(err)) => {
                        log::info!("no finger: {err}");
                        let again = finger.since.elapsed() >= FINGER_PATIENCE;
                        self.finger = None;
                        if again {
                            return self.ask_for_finger();
                        }
                        // The password is what is left.
                        self.finger_known = false;
                    }
                }
            }
            Message::Power(index) => return self.power(index),
            Message::Done(result) => {
                if let Err(err) = result {
                    log::warn!("{err}");
                }
            }
        }
        Task::none()
    }

    fn sync(&self, ui: &LockWindow) {
        apply_look(ui, &self.look);
        apply_screen(ui, &self.screen);
        let o = &self.options;
        let scale = ui.window().scale_factor();
        let user = self.user.as_ref();
        ui.set_user_name(user.map_or("", |u| &u.real_name).into());
        ui.set_initial(user.map_or('?', UserAccount::initial).into());
        let avatar = self.avatar.as_ref().map(|a| a.at(AVATAR as f32, scale));
        ui.set_picture(avatar.unwrap_or_default());

        let checking = self.checking();
        let count = self.password.chars().count();
        let shapes = self.shapes.iter().cycle().take(count);
        let shapes = shapes.map(|shape| shape.as_str().into()).collect();
        ui.set_shapes(refreshed(ui.get_shapes(), shapes));
        ui.set_shaped(o.enabled("lock.materialShapeChars"));
        ui.set_password(self.password.as_str().into());
        ui.set_checking(checking);
        let wrong = self.error.as_deref() == Some(strings::wrong());
        ui.set_placeholder(
            match self.target.map(|i| ACTIONS[i]) {
                _ if checking => strings::checking(),
                _ if wrong => strings::wrong(),
                Some(SessionAction::PowerOff) => strings::to_power_off(),
                Some(_) => strings::to_reboot(),
                None => strings::password(),
            }
            .into(),
        );
        // What the field says already needs no other place on a Kōon screen.
        let error = self.error.as_deref().filter(|_| !wrong || o.waffle());
        ui.set_error(error.unwrap_or_default().into());
        let info = self.info.as_deref();
        let caps = self.caps.then(strings::caps_lock);
        ui.set_warning(info.is_none() && caps.is_some());
        ui.set_info(info.or(caps).unwrap_or_default().into());
        ui.set_failures(self.failures);
        ui.set_prompts(self.prompts);
        ui.set_asking(self.asking);

        let (icon, label) = match self.target.map(|i| ACTIONS[i]) {
            Some(SessionAction::PowerOff) => (symbolic::POWER, strings::confirm()),
            Some(_) => (symbolic::RESTART, strings::confirm()),
            None if self.control => (symbolic::COFFEE, strings::unlock()),
            None => (symbolic::ARROW_RIGHT, strings::unlock()),
        };
        ui.set_go_icon(glyph(icon));
        ui.set_go_label(label.into());
        ui.set_target(self.target.map_or(-1, |index| index as i32));

        ui.set_finger(if self.finger_known {
            glyph(symbolic::FINGERPRINT)
        } else {
            slint::Image::default()
        });
        let sign = |status: Status| Sign {
            icon: glyph(status.icon),
            text: status.text.into(),
            kind: match status.tone {
                Tone::Danger => Kind::Err,
                _ => Kind::Idle,
            },
        };
        let battery = self.screen.battery();
        ui.set_has_battery(battery.is_some());
        ui.set_battery(battery.map(sign).unwrap_or_default());
        let network = self.screen.network();
        ui.set_has_network(network.is_some());
        ui.set_network(network.map(sign).unwrap_or_default());
        ui.set_layout(Sign {
            icon: glyph(symbolic::KEYBOARD),
            text: self.screen.layout().into(),
            kind: Kind::Idle,
        });

        ui.set_status(if o.enabled("lock.showLockedText") {
            locked().into()
        } else {
            Default::default()
        });
        let blur = o.enabled("lock.blur.enable");
        ui.set_blur(blur);
        let size = ui.window().size();
        let spot = self.screen.spot((size.width, size.height));
        ui.set_bright(spot.is_some_and(|spot| !spot.dark));
        let shown = o.enabled(&format!("{CLOCK}.enable")) && !o.waffle();
        ui.set_clock_shown(shown);
        if !shown {
            return;
        }
        ui.set_face(clock_face(&self.clock(), ui.get_face()));
        let theme = Theme::get(ui);
        ui.set_ink(if blur {
            theme.get_on_surface()
        } else {
            clock_face::on_wallpaper(theme.get_primary(), spot.is_none_or(|spot| spot.dark))
        });
        ui.set_centered(o.enabled("lock.centerClock"));
        let screen = (size.width as f32 / scale, size.height as f32 / scale);
        let area = (ui.get_clock_width(), ui.get_clock_height());
        let (x, y) = Place::of(o, CLOCK).corner(spot, screen, area);
        ui.set_clock_x(x);
        ui.set_clock_y(y);
    }
}

/// A window for one screen.
pub fn window(dispatch: &Dispatch<Message>) -> Result<LockWindow, PlatformError> {
    let ui = LockWindow::new()?;
    let text = ui.global::<Strings>();
    text.set_unlock(strings::unlock().into());
    text.set_password(strings::password().into());
    text.set_show_password(strings::show_password().into());
    text.set_power(locale::text("Power", "Güç").into());
    let action = |action: SessionAction| Action {
        icon: glyph(match action {
            SessionAction::Reboot => symbolic::RESTART,
            SessionAction::PowerOff => symbolic::POWER,
            _ => symbolic::SUSPEND,
        }),
        label: action.label().into(),
    };
    ui.set_actions(refreshed(ui.get_actions(), ACTIONS.map(action).into()));
    ui.set_user_icon(glyph(symbolic::USER));
    ui.set_status_icon(glyph(symbolic::LOCK));

    connect!(ui, dispatch, {
        on_edited(text) => Message::Password(text.into()),
        on_submit(stay_awake) => Message::Submit(stay_awake),
        on_act(index) => Message::Power(usize::try_from(index).unwrap_or(usize::MAX)),
        on_escape() => Message::Escape,
        on_typed(text, shift) => Message::Typed(text.into(), shift),
        on_caps_lock_pressed() => Message::CapsLock,
        on_control_held(held) => Message::Control(held),
        on_wake() => Message::Wake,
    });
    let (send, window) = (dispatch.clone(), ui.as_weak());
    ui.on_resized(move || {
        if let Some(ui) = window.upgrade() {
            let (size, scale) = (ui.window().size(), ui.window().scale_factor());
            send.send(Message::Resized(size.width, size.height, scale));
        }
    });
    Ok(ui)
}

/// PAM's generic strings are cryptic ("Authentication failure").
fn friendly_error(err: &str) -> String {
    let lower = err.to_lowercase();
    if lower.contains("authentication failure") || lower.contains("auth_err") {
        strings::wrong().to_string()
    } else {
        err.to_string()
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use koon_core::dbus::battery::Battery;
    use koon_core::dbus::network::NetworkStatus;
    use koon_m3::testing::Ui;
    use koon_theme::testing::settle;
    use serde_json::{Value, json};
    use slint::platform::{Key, WindowEvent};

    use super::*;

    fn done(attempt: u64, result: Result<(), &str>) -> Message {
        Message::Auth(attempt, ended(result))
    }

    fn ended(result: Result<(), &str>) -> Progress {
        Progress::Done(result.map_err(|e| pam::AuthError(e.into())))
    }

    /// The tasks are never run.
    fn with(options: &[(&'static str, Value)]) -> Lock {
        locale::set_language("en");
        let user = UserAccount {
            name: "someone".into(),
            real_name: "Someone".into(),
            uid: 1000,
            home: PathBuf::new(),
            avatar: None,
        };
        let mut config = Config::default();
        for (key, value) in options {
            config.impulse = config.impulse.with(key, value.clone());
        }
        config.lock.wallpaper = "../../../../files/system/usr/share/wallpapers/KoonDusk/contents/\
                                 images/3840x2160.png"
            .into();
        let mut lock = Lock::with(&config, Some(user));
        lock.look.waffle = config.impulse.waffle();
        lock.fonts = Some(Box::new(Fonts::load(&config.impulse)));
        lock.error = None;
        lock
    }

    fn lock() -> Lock {
        with(&[])
    }

    /// A lock screen checking a password.
    fn checking() -> Lock {
        let mut lock = lock();
        lock.password = "secret".into();
        let _ = lock.update(Message::Submit(false));
        assert!(lock.checking() && lock.password.is_empty());
        lock
    }

    fn ui(lock: Lock) -> Ui<Lock> {
        Ui::new(lock, |_, dispatch| window(&dispatch))
    }

    /// The wallpaper in the size of the window, as the runtime reads it.
    fn paint(ui: &mut Ui<Lock>, width: f32, height: f32) {
        ui.window
            .window()
            .set_size(slint::LogicalSize::new(width, height));
        let size = ui.window.window().size();
        let scale = ui.window.window().scale_factor();
        let read = ui.app.screen.fit((size.width, size.height), scale);
        let runtime = tokio::runtime::Builder::new_current_thread().build();
        let event = runtime.unwrap().block_on(read.expect("a wallpaper"));
        ui.send(Message::Screen(event));
        ui.window.invoke_enter();
        settle();
    }

    fn key(ui: &mut Ui<Lock>, text: impl Into<slint::SharedString>) {
        let text = text.into();
        let window = ui.window.window();
        window.dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
        window.dispatch_event(WindowEvent::KeyReleased { text });
        ui.apply_sent();
    }

    fn with_state(lock: Lock) -> Ui<Lock> {
        let mut ui = ui(lock);
        let battery = Battery {
            percent: 80,
            charging: false,
        };
        let network = NetworkStatus::Wifi {
            ssid: "Home".into(),
            strength: 80,
        };
        for event in [
            session_screen::Event::Battery(Some(battery)),
            session_screen::Event::Network(network),
            session_screen::Event::Layout(Some("tr".into())),
        ] {
            ui.send(Message::Screen(event));
        }
        ui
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
            Message::Submit(true),
            Message::Done(Ok(())),
            Message::Power(0),
            Message::Wake,
            Message::Forget(lock.keys),
            // No reader was asked.
            Message::Finger(ended(Ok(()))),
        ] {
            let _ = lock.update(message);
            assert!(!lock.accepted);
        }
        let mut lock = checking();
        let _ = lock.update(done(lock.attempt, Err("Authentication failure")));
        assert!(!lock.accepted && lock.failures == 1);
    }

    #[test]
    fn a_finger_unlocks_too() {
        let mut lock = lock();
        let _ = lock.update(Message::FingerKnown(true));
        assert!(lock.finger.is_some());
        let _ = lock.update(Message::Finger(Progress::Message("Swipe".into())));
        assert_eq!(lock.info, None, "the picture of a finger says it");
        let _ = lock.update(Message::Finger(Progress::Message("Not that one".into())));
        assert_eq!(lock.info.as_deref(), Some("Not that one"));
        let _ = lock.update(Message::Finger(ended(Ok(()))));
        assert!(lock.take_accepted());

        // A reader that gives up at once is not asked for ever.
        let _ = lock.update(Message::FingerKnown(true));
        let _ = lock.update(Message::Finger(ended(Err("no device"))));
        assert!(!lock.accepted && lock.finger.is_none() && !lock.finger_known);
        let _ = lock.update(Message::FingerKnown(true));
        lock.finger.as_mut().unwrap().since -= FINGER_PATIENCE;
        let _ = lock.update(Message::Finger(ended(Err("timeout"))));
        assert!(!lock.accepted && lock.finger.is_some());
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
        let _ = lock.update(Message::Submit(false));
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
        assert_eq!(lock.info.as_deref(), Some(strings::slow()));
        let _ = lock.update(done(attempt, Err("Authentication failure")));
        assert_eq!(lock.info, None);
        assert_eq!(lock.error.as_deref(), Some(strings::wrong()));
    }

    #[test]
    fn maps_pam_failure_to_friendly_text() {
        locale::set_language("en");
        assert_eq!(friendly_error("Authentication failure"), strings::wrong());
        let locked = "Account locked due to 3 failed logins";
        assert_eq!(friendly_error(locked), locked);
    }

    #[test]
    fn a_forgotten_password_is_forgotten() {
        let mut lock = lock();
        let _ = lock.update(Message::Password("sec".into()));
        let first = lock.keys;
        let _ = lock.update(Message::Password("secr".into()));
        let _ = lock.update(Message::Forget(first));
        assert_eq!(lock.password, "secr", "something was typed since");
        let _ = lock.update(Message::Forget(lock.keys));
        assert!(lock.password.is_empty());
    }

    #[test]
    fn a_wrong_password_can_be_typed_again() {
        let mut ui = ui(lock());
        ui.shot("lock-empty", 1600., 900.);
        assert!(!ui.can_click("Unlock"), "nothing typed");
        ui.send(Message::Password("secret".into()));
        ui.send(Message::Typed("T".into(), false));
        settle();
        ui.assert_shows(strings::caps_lock());
        ui.click("Unlock");
        settle();
        assert!(ui.app.checking() && ui.window.get_password().is_empty());
        assert!(!ui.can_click("Unlock"));
        ui.send(done(1, Err("Authentication failure")));
        assert_eq!(ui.window.get_placeholder(), strings::wrong());
        ui.send(Message::Password("s".into()));
        settle();
        assert_eq!(ui.window.get_placeholder(), strings::password());
        assert!(ui.can_click("Unlock"));
    }

    /// It would come back as soon as something is typed.
    #[test]
    fn a_missing_pam_stays_on_screen() {
        let mut lock = lock();
        lock.error = Some(strings::no_pam().into());
        let _ = lock.update(Message::Password("s".into()));
        assert_eq!(lock.error.as_deref(), Some(strings::no_pam()));
    }

    #[test]
    fn the_password_can_be_for_the_power_buttons() {
        let guarded = ("lock.security.requirePasswordToPower", json!(true));
        let mut ui = ui(with(&[guarded]));
        ui.shot("lock-guarded", 1600., 900.);
        ui.click("Restart");
        assert_eq!(ui.app.target, Some(2));
        assert_eq!(ui.window.get_placeholder(), strings::to_reboot());
        ui.click("Shut Down");
        assert_eq!(ui.app.target, Some(1));
        ui.send(Message::Password("secret".into()));
        ui.send(Message::Submit(false));
        ui.send(done(1, Ok(())));
        assert!(ui.app.target.is_none());
        assert!(!ui.app.accepted, "it was not for unlocking");
        // A second click changes one's mind, and so does Escape.
        ui.click("Restart");
        ui.click("Restart");
        assert_eq!(ui.app.target, None);
        ui.click("Restart");
        ui.send(Message::Escape);
        assert_eq!(ui.app.target, None);
    }

    #[test]
    fn keys_reach_the_field() {
        let mut ui = with_state(lock());
        ui.shot("lock-keys", 1600., 900.);
        ui.window.invoke_enter();
        key(&mut ui, "a");
        key(&mut ui, "b");
        assert_eq!(ui.app.password, "ab");
        key(&mut ui, Key::Return);
        assert!(ui.app.checking());
    }

    #[test]
    fn waffle_asks_once_somebody_is_there() {
        let mut ui = with_state(with(&[("panelFamily", json!("waffle"))]));
        paint(&mut ui, 1600., 900.);
        ui.shot("lock-waffle", 1600., 900.);
        assert!(!ui.app.asking);
        key(&mut ui, " ");
        assert!(
            ui.app.asking && ui.app.password.is_empty(),
            "only a sign of life"
        );
        key(&mut ui, "a");
        assert_eq!(ui.app.password, "a");
        settle();
        ui.shot("lock-waffle-asking", 1600., 900.);
        ui.click("Power");
        ui.shot("lock-waffle-menu", 1600., 900.);
        ui.assert_shows("Restart");
        key(&mut ui, Key::Escape);
        assert!(ui.app.asking, "it closed the menu");
        key(&mut ui, Key::Escape);
        assert!(!ui.app.asking);
    }

    #[test]
    fn pictures_of_the_lock_screen() {
        let mut ui = with_state(lock());
        paint(&mut ui, 1600., 900.);
        ui.shot("lock", 1600., 900.);
        ui.send(Message::FingerKnown(true));
        ui.send(Message::Password("geheimnis1".into()));
        ui.send(Message::Typed("T".into(), false));
        settle();
        ui.shot("lock-typed", 1600., 900.);
        ui.send(Message::Submit(false));
        let text = "Place your finger on the reader";
        ui.send(Message::Auth(1, Progress::Message(text.into())));
        settle();
        ui.shot("lock-checking", 1000., 700.);

        let options = [
            ("background.widgets.clock.styleLocked", json!("digital")),
            ("lock.blur.enable", json!(false)),
            ("lock.centerClock", json!(false)),
            ("lock.materialShapeChars", json!(false)),
        ];
        let mut ui = with_state(with(&options));
        paint(&mut ui, 1280., 800.);
        ui.send(Message::Password("geheimnis".into()));
        settle();
        ui.shot("lock-sharp", 1280., 800.);
    }
}
