//! koon-polkit-agent: the Kōon administrator prompt.
//!
//! Registers with polkit as the session's authentication agent, so every
//! privileged action (updates, `pkexec`, services, disks…) asks through one
//! Kōon dialog. No surface exists until polkit asks.
//!
//! The dialog is modal: a dimmed overlay that takes the keyboard, with a
//! centred 420 px card that says what is about to happen (the kind of task,
//! polkit's message, the command or unit, the program that asked), who
//! authorises it, and a password field with a show/hide eye. Enter submits,
//! Esc cancels. A wrong password shakes the card and explains itself; PAM
//! messages and extra prompts (one-time codes, fingerprint hints) are shown
//! as they come. Requests that arrive meanwhile wait their turn.
//!
//! The password goes to polkit's own helper ([`helper`]) and nowhere else.
//!
//! `--demo` shows a sample request without polkit (the password is `koon`);
//! `--process PID` serves a single process, like `pkttyagent --process`.

mod agent;
mod helper;
mod request;

use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::Duration;

use futures::StreamExt;
use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use koon_core::icons;
use koon_core::keyboard as kb;
use koon_core::look::{self, Look as ShellLook};
use koon_core::pam::Secret;
use koon_core::pictures::{self, Pixels};
use koon_core::ui::{Overlay, run_overlay};
use koon_core::users::{self, UserAccount};
use koon_m3::{Dispatch, Job, Task};
use koon_wayland::LayerOptions;
use slint::{ComponentHandle, ModelRc, PlatformError, StyledText, VecModel};

use agent::{AgentEvent, Subject};
use helper::HelperEvent;
use request::{Category, Outcome, Reply, Request, elide_middle};

slint::include_modules!();
koon_core::ui_bindings!();

/// Size of the account's picture, as in `ui/main.slint`.
const AVATAR: u32 = 40;
/// Commands longer than this lose their middle.
const TARGET_CHARS: usize = 132;

/// UI strings.
mod strings {
    use super::Category;
    use koon_core::locale::text;

    koon_core::texts! {
        password = "Password", "Parola";
        checking = "Checking…", "Denetleniyor…";
        wrong = "Incorrect password, please try again", "Parola yanlış, yeniden deneyin";
        unavailable = "The authentication service is not available", "Kimlik doğrulama hizmeti kullanılamıyor";
        caps_lock = "Caps Lock is on", "Caps Lock açık";
        cancel = "Cancel", "İptal";
        authenticate = "Authenticate", "Doğrula";
        target = "Target", "Hedef";
        command = "Command", "Komut";
        requested_by = "Requested by", "İsteyen";
        action = "Action", "Eylem";
        change = "Change", "Değiştir";
        administrator = "Administrator", "Yönetici";
        show_password = "Show password", "Parolayı göster";
        hide_password = "Hide password", "Parolayı gizle";
        // The Waffle family asks.
        question = "Do you want to allow this app to make changes to your device?",
            "Bu uygulamanın cihazınızda değişiklik yapmasına izin veriyor musunuz?";
        yes = "Yes", "Evet";
        no = "No", "Hayır";
    }

    pub fn title(category: Category) -> &'static str {
        match category {
            Category::Updates => text("Install or update software", "Yazılım kur veya güncelle"),
            Category::Command => text(
                "Run a command as administrator",
                "Yönetici olarak komut çalıştır",
            ),
            Category::Services => text("Manage system services", "Sistem hizmetlerini yönet"),
            Category::Network => text("Change network settings", "Ağ ayarlarını değiştir"),
            Category::Storage => text("Manage disks", "Diskleri yönet"),
            Category::Power => text("Change the power state", "Güç durumunu değiştir"),
            Category::Accounts => text("Manage user accounts", "Kullanıcı hesaplarını yönet"),
            Category::Admin => text("Administrator access", "Yönetici erişimi"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Mode {
    Agent(Subject),
    Demo,
}

static MODE: OnceLock<Mode> = OnceLock::new();
/// Why the agent stopped, if it had to.
static FAILURE: OnceLock<String> = OnceLock::new();

fn parse_args(args: impl Iterator<Item = String>) -> Result<Mode, String> {
    let mut mode = Mode::Agent(Subject::Session);
    let mut args = args;
    while let Some(arg) = args.next() {
        mode = match arg.as_str() {
            "--demo" => Mode::Demo,
            "--process" => {
                let pid = args.next().and_then(|v| v.parse().ok());
                Mode::Agent(Subject::Process(pid.ok_or("--process needs a PID")?))
            }
            other => return Err(format!("unknown option: {other}")),
        };
    }
    Ok(mode)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    koon_core::init_logging();
    let mode = parse_args(std::env::args().skip(1))?;
    let _ = MODE.set(mode);
    let options = LayerOptions::overlay("koon-polkit-agent");
    run_overlay(
        options,
        |shell| {
            // The password must never reach the clipboard.
            shell.refuse_clipboard();
            App::new()
        },
        new_window,
    )?;
    match FAILURE.get() {
        Some(err) => Err(format!("no polkit authentication agent: {err}").into()),
        None => Ok(()),
    }
}

#[derive(Debug, Clone)]
enum Message {
    Agent(AgentEvent),
    /// From the helper conversation with this number.
    Helper(u64, HelperEvent),
    /// The password or another answer.
    Submit(Secret),
    /// Something was typed into the field.
    Edited,
    Cancel,
    /// Authenticate as the next account in the list.
    NextAccount,
    Typed(String, bool),
    CapsLock,
    Caps(Option<bool>),
    Picture(PathBuf, Option<Pixels>),
    Look(Box<ShellLook>),
}

/// What PAM is waiting for.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Prompt {
    text: String,
    echo: bool,
}

impl Prompt {
    /// Anything but the plain password prompt is worth showing.
    fn placeholder(&self) -> &str {
        let text = self.text.trim_end_matches([':', ' ']);
        if text.is_empty() || (!self.echo && is_password_prompt(text)) {
            strings::password()
        } else {
            text
        }
    }
}

fn is_password_prompt(text: &str) -> bool {
    let lower = text.to_lowercase();
    ["password", "parola", "passwort", "mot de passe"]
        .iter()
        .any(|word| lower.contains(word))
}

/// A running helper conversation; dropping it ends the helper.
struct Conversation {
    answers: UnboundedSender<Secret>,
    _helper: Job,
    /// An answer was sent, so a failure means "wrong password".
    answered: bool,
}

/// The request on screen.
struct Dialog {
    request: Request,
    account: usize,
    conversation: Option<Conversation>,
    prompt: Option<Prompt>,
    /// Submitted before PAM asked for it.
    pending: Option<Secret>,
    checking: bool,
    error: Option<String>,
    info: Option<String>,
    /// PAM's own explanation of the failure that is about to follow.
    pam_error: Option<String>,
}

impl Dialog {
    fn new(request: Request) -> Self {
        Dialog {
            request,
            account: 0,
            conversation: None,
            prompt: None,
            pending: None,
            checking: false,
            error: None,
            info: None,
            pam_error: None,
        }
    }

    fn account(&self) -> &UserAccount {
        &self.request.accounts[self.account]
    }

    fn placeholder(&self) -> &str {
        if self.checking {
            strings::checking()
        } else {
            self.prompt
                .as_ref()
                .map_or(strings::password(), Prompt::placeholder)
        }
    }

    /// One-time codes are typed in the clear.
    fn echo(&self) -> bool {
        self.prompt.as_ref().is_some_and(|p| p.echo)
    }

    /// Forget everything typed or learnt for the previous conversation.
    fn reset(&mut self) {
        self.conversation = None;
        self.prompt = None;
        self.pending = None;
        self.checking = false;
        self.info = None;
        self.pam_error = None;
    }
}

struct App {
    look: ShellLook,
    dialog: Option<Dialog>,
    queue: VecDeque<Request>,
    /// Goes up when another request (or none) is shown.
    dialogs: i32,
    /// Number of the newest helper conversation; events of older ones are
    /// ignored.
    attempt: u64,
    /// Wrong passwords so far; the card shakes with each.
    failures: i32,
    caps: bool,
    /// Pictures of accounts; `None` for one that cannot be read.
    pictures: HashMap<PathBuf, Option<Pixels>>,
}

impl App {
    fn new() -> (Self, Task<Message>) {
        let app = App {
            look: ShellLook::load(),
            dialog: None,
            queue: VecDeque::new(),
            dialogs: 0,
            attempt: 0,
            failures: 0,
            caps: false,
            pictures: HashMap::new(),
        };
        let requests = match MODE.get() {
            Some(Mode::Demo) => match demo_request() {
                Some(request) => Task::done(Message::Agent(AgentEvent::Begin(Box::new(request)))),
                None => Task::exit(),
            },
            Some(Mode::Agent(subject)) => Task::run(agent::stream(subject.clone()), Message::Agent),
            None => Task::none(),
        };
        let look = Task::run(look::stream(), |look| Message::Look(Box::new(look)));
        (app, Task::batch([requests, look]))
    }

    fn handle(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Agent(AgentEvent::Begin(request)) => {
                self.queue.push_back(*request);
                if self.dialog.is_some() {
                    Task::none()
                } else {
                    self.next()
                }
            }
            Message::Agent(AgentEvent::Cancel(cookie)) => {
                self.queue.retain(|r| r.cookie != cookie);
                match &self.dialog {
                    Some(d) if d.request.cookie == cookie => self.finish(Outcome::Cancelled),
                    _ => Task::none(),
                }
            }
            Message::Agent(AgentEvent::AlreadyServed) => {
                log::warn!(
                    "another polkit agent already serves this session; leaving it to that one"
                );
                Task::exit()
            }
            Message::Agent(AgentEvent::Failed(err)) => {
                // The session script starts a new agent.
                let _ = FAILURE.set(err);
                Task::exit()
            }
            Message::Helper(attempt, event) if attempt == self.attempt => self.on_helper(event),
            Message::Helper(..) => Task::none(),
            Message::Edited => {
                if let Some(d) = &mut self.dialog {
                    d.error = None;
                }
                Task::none()
            }
            Message::Submit(answer) => self.submit(answer),
            Message::Cancel => self.finish(Outcome::Cancelled),
            Message::NextAccount => {
                let Some(d) = &mut self.dialog else {
                    return Task::none();
                };
                if d.checking || d.request.accounts.len() < 2 {
                    return Task::none();
                }
                d.account = (d.account + 1) % d.request.accounts.len();
                d.error = None;
                Task::batch([self.start_conversation(), self.load_picture()])
            }
            Message::Typed(text, shift) => {
                if let Some(caps) = kb::caps_from_typed(&text, shift) {
                    self.caps = caps;
                }
                Task::none()
            }
            Message::CapsLock => read_caps(kb::CAPS_LED_DELAY),
            Message::Caps(caps) => {
                if let Some(caps) = caps {
                    self.caps = caps;
                }
                Task::none()
            }
            Message::Picture(path, picture) => {
                self.pictures.insert(path, picture);
                Task::none()
            }
            Message::Look(look) => {
                self.look = *look;
                Task::none()
            }
        }
    }

    /// Show the next queued request, or close the surface when none is left.
    fn next(&mut self) -> Task<Message> {
        self.dialog = self.queue.pop_front().map(Dialog::new);
        self.dialogs = self.dialogs.wrapping_add(1);
        if self.dialog.is_none() {
            return Task::none();
        }
        Task::batch([
            self.start_conversation(),
            self.load_picture(),
            read_caps(Duration::ZERO),
        ])
    }

    /// Read the picture of the account on show, unless that was done.
    fn load_picture(&self) -> Task<Message> {
        let path = self
            .dialog
            .as_ref()
            .and_then(|d| d.account().avatar.clone());
        match path.filter(|path| !self.pictures.contains_key(path)) {
            Some(path) => Task::perform(pictures::avatar(path.clone(), AVATAR), move |picture| {
                Message::Picture(path.clone(), picture)
            }),
            None => Task::none(),
        }
    }

    /// Answer polkit and move on.
    fn finish(&mut self, outcome: Outcome) -> Task<Message> {
        if let Some(d) = self.dialog.take() {
            log::info!("{}: {outcome:?}", d.request.action_id);
            d.request.reply.send(outcome);
        }
        let next = self.next();
        if self.dialog.is_none() && MODE.get() == Some(&Mode::Demo) {
            return Task::exit();
        }
        next
    }

    /// Open a fresh helper conversation for the selected account, replacing
    /// the running one.
    fn start_conversation(&mut self) -> Task<Message> {
        let Some(d) = &mut self.dialog else {
            return Task::none();
        };
        self.attempt += 1;
        let attempt = self.attempt;
        d.reset();
        let (answers, rx) = unbounded();
        let (user, cookie) = (d.account().name.clone(), d.request.cookie.clone());
        let events = if MODE.get() == Some(&Mode::Demo) {
            demo_helper(rx).boxed()
        } else {
            helper::run(user, cookie, rx).boxed()
        };
        let (task, helper) = Task::job(events, move |event| Message::Helper(attempt, event));
        d.conversation = Some(Conversation {
            answers,
            _helper: helper,
            answered: false,
        });
        task
    }

    fn submit(&mut self, secret: Secret) -> Task<Message> {
        let Some(d) = &mut self.dialog else {
            return Task::none();
        };
        if d.checking || secret.expose().is_empty() {
            return Task::none();
        }
        // The helper stopped (not reachable earlier): try again.
        let restart = if d.conversation.is_none() {
            self.start_conversation()
        } else {
            Task::none()
        };
        if let Some(d) = &mut self.dialog {
            d.checking = true;
            d.error = None;
            if d.prompt.take().is_some() {
                d.answer(secret);
            } else {
                d.pending = Some(secret);
            }
        }
        restart
    }

    fn on_helper(&mut self, event: HelperEvent) -> Task<Message> {
        let Some(d) = &mut self.dialog else {
            return Task::none();
        };
        match event {
            HelperEvent::Prompt { text, echo } => {
                match d.pending.take() {
                    // Typed ahead: only a hidden prompt can want the password.
                    Some(secret) if !echo => d.answer(secret),
                    _ => {
                        d.prompt = Some(Prompt { text, echo });
                        d.checking = false;
                    }
                }
                Task::none()
            }
            HelperEvent::Info(text) => {
                d.info = Some(text);
                Task::none()
            }
            HelperEvent::Error(text) => {
                d.pam_error = Some(text);
                Task::none()
            }
            HelperEvent::Finished(true) => self.finish(Outcome::Authorized),
            HelperEvent::Finished(false) => {
                let answered = d.conversation.as_ref().is_some_and(|c| c.answered);
                let reason = d.pam_error.take();
                if !answered {
                    // It gave up before asking: retrying at once would loop.
                    d.reset();
                    d.error = Some(reason.unwrap_or_else(|| strings::unavailable().into()));
                    return Task::none();
                }
                d.error = Some(reason.unwrap_or_else(|| strings::wrong().into()));
                self.failures = self.failures.wrapping_add(1);
                self.start_conversation()
            }
            HelperEvent::Unavailable(err) => {
                log::error!("{err}");
                d.reset();
                d.error = Some(strings::unavailable().into());
                Task::none()
            }
        }
    }

    fn show(&self, d: &Dialog, ui: &PromptWindow) {
        let category = Category::of(&d.request.action_id);
        ui.set_heading(strings::title(category).into());
        ui.set_symbol(icons::glyph(category.icon()));
        ui.set_message(message_text(&d.request.message));
        ui.set_facts(ModelRc::new(VecModel::from(facts(&d.request, category))));

        let account = d.account();
        ui.set_account(account.real_name.as_str().into());
        ui.set_account_note(if account.uid == 0 {
            strings::administrator().into()
        } else {
            account.name.as_str().into()
        });
        ui.set_account_initial(account.initial().to_string().into());
        let picture = account.avatar.as_ref().and_then(|p| self.pictures.get(p));
        let picture = picture.cloned().flatten();
        ui.set_account_picture(picture.map(pictures::image).unwrap_or_default());
        ui.set_several_accounts(d.request.accounts.len() > 1);

        ui.set_placeholder(d.placeholder().into());
        ui.set_action(if d.checking {
            strings::checking().into()
        } else {
            strings::authenticate().into()
        });
        ui.set_echo(d.echo());
        ui.set_checking(d.checking);
        ui.set_error(d.error.as_deref().unwrap_or_default().into());
        ui.set_info(d.info.as_deref().unwrap_or_default().into());
        ui.set_caps_lock(self.caps);
    }
}

impl koon_m3::App for App {
    type Message = Message;
    type Window = PromptWindow;

    fn update(&mut self, message: Message) -> Task<Message> {
        self.handle(message)
    }

    fn sync(&self, ui: &PromptWindow) {
        apply_look(ui, &self.look);
        ui.set_dialog(self.dialogs);
        ui.set_failures(self.failures);
        if let Some(d) = &self.dialog {
            self.show(d, ui);
        }
    }
}

impl Overlay for App {
    fn is_open(&self) -> bool {
        self.dialog.is_some()
    }

    fn closed() -> Message {
        Message::Cancel
    }

    fn opening(ui: &PromptWindow) {
        ui.invoke_enter();
    }
}

fn new_window(app: &App, dispatch: Dispatch<Message>) -> Result<PromptWindow, PlatformError> {
    let ui = PromptWindow::new()?;
    apply_look(&ui, &app.look);
    let text = ui.global::<Strings>();
    text.set_cancel(strings::cancel().into());
    text.set_question(strings::question().into());
    text.set_yes(strings::yes().into());
    text.set_no(strings::no().into());
    text.set_change(strings::change().into());
    text.set_show_password(strings::show_password().into());
    text.set_hide_password(strings::hide_password().into());
    text.set_caps_lock(strings::caps_lock().into());

    let send = dispatch.clone();
    ui.on_submit(move |answer| send.send(Message::Submit(Secret::new(&answer))));
    let send = dispatch.clone();
    ui.on_edited(move || send.send(Message::Edited));
    let send = dispatch.clone();
    ui.on_cancel(move || send.send(Message::Cancel));
    let send = dispatch.clone();
    ui.on_next_account(move || send.send(Message::NextAccount));
    let send = dispatch.clone();
    ui.on_typed(move |text, shift| send.send(Message::Typed(text.into(), shift)));
    ui.on_caps_lock_pressed(move || dispatch.send(Message::CapsLock));
    Ok(ui)
}

impl Dialog {
    fn answer(&mut self, secret: Secret) {
        if let Some(c) = &mut self.conversation {
            c.answered = true;
            let _ = c.answers.unbounded_send(secret);
        }
    }
}

/// polkit's message with the program it quotes in monospace, without the
/// quotes themselves.
fn message_text(message: &str) -> StyledText {
    let mut markdown = String::new();
    for (part, quoted) in quoted_parts(message) {
        if quoted {
            markdown.extend(["`", part, "`"]);
            continue;
        }
        for c in part.chars() {
            // Whatever the program wrote is text, not formatting.
            if c.is_ascii_punctuation() {
                markdown.push('\\');
            }
            markdown.push(c);
        }
    }
    StyledText::from_markdown(&markdown).unwrap_or_else(|_| StyledText::from_plain_text(message))
}

/// Split `message` at the quotes polkit puts around programs (`` `prog' ``
/// or `` `prog` ``) into parts and whether each was quoted. A backtick that
/// is never closed stays as it is.
fn quoted_parts(message: &str) -> Vec<(&str, bool)> {
    let mut parts = Vec::new();
    let mut rest = message;
    while let Some((before, after)) = rest.split_once('`')
        && let Some((quoted, tail)) = after.split_once(['\'', '`'])
    {
        parts.push((before, false));
        parts.push((quoted, true));
        rest = tail;
    }
    parts.push((rest, false));
    parts.retain(|(part, _)| !part.is_empty());
    parts
}

/// What exactly is being authorised: command or target, requester, action.
fn facts(request: &Request, category: Category) -> Vec<Fact> {
    let fact = |label: &str, value: String, code: bool| Fact {
        label: label.into(),
        value: value.into(),
        code,
    };
    let target_label = if category == Category::Command {
        strings::command()
    } else {
        strings::target()
    };
    let target = request.target.as_deref();
    let target = target.map(|t| fact(target_label, elide_middle(t, TARGET_CHARS), true));
    let requester = request.requester.clone();
    let requester = requester.map(|r| fact(strings::requested_by(), r, false));
    let action = fact(
        strings::action(),
        elide_middle(&request.action_id, 64),
        false,
    );
    [target, requester, Some(action)]
        .into_iter()
        .flatten()
        .collect()
}

fn read_caps(delay: Duration) -> Task<Message> {
    Task::perform(kb::caps_lock(delay), Message::Caps)
}

// ---------------------------------------------------------------------------
// Demo mode
// ---------------------------------------------------------------------------

fn demo_request() -> Option<Request> {
    let mut accounts = vec![users::current_user()?];
    accounts.extend(users::by_uid(0));
    let (reply, _) = Reply::new();
    Some(Request {
        cookie: "demo".into(),
        action_id: "org.freedesktop.policykit.exec".into(),
        message: "Authentication is needed to run `/usr/bin/bootc' as the super user".into(),
        target: Some("/usr/bin/bootc upgrade --apply".into()),
        requester: Some("koon-settings".into()),
        accounts,
        reply,
    })
}

/// Stands in for polkit's helper: accepts `koon`.
fn demo_helper(mut answers: UnboundedReceiver<Secret>) -> impl futures::Stream<Item = HelperEvent> {
    koon_core::stream::channel(4, async move |mut output| {
        use futures::SinkExt;
        let prompt = HelperEvent::Prompt {
            text: "Password: ".into(),
            echo: false,
        };
        let _ = output.send(prompt).await;
        if let Some(answer) = answers.next().await {
            tokio::time::sleep(Duration::from_millis(900)).await;
            let ok = answer.expose() == b"koon";
            let _ = output.send(HelperEvent::Finished(ok)).await;
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use koon_m3::App as _;
    use koon_m3::testing::Ui;

    #[test]
    fn parses_arguments() {
        let parse = |args: &[&str]| parse_args(args.iter().map(|s| s.to_string()));
        assert_eq!(parse(&[]), Ok(Mode::Agent(Subject::Session)));
        assert_eq!(parse(&["--demo"]), Ok(Mode::Demo));
        assert_eq!(
            parse(&["--process", "42"]),
            Ok(Mode::Agent(Subject::Process(42)))
        );
        assert!(parse(&["--process"]).is_err());
        assert!(parse(&["--nope"]).is_err());
    }

    #[test]
    fn quoted_programs_lose_their_quotes() {
        assert_eq!(
            quoted_parts("run `/usr/bin/bootc' as root"),
            [
                ("run ", false),
                ("/usr/bin/bootc", true),
                (" as root", false)
            ]
        );
        assert_eq!(quoted_parts("`a` `b'").len(), 3);
        // Nothing else is touched.
        assert_eq!(quoted_parts("don't `run"), [("don't `run", false)]);
        assert_eq!(quoted_parts(""), []);
    }

    #[test]
    fn only_unusual_prompts_replace_the_placeholder() {
        let p = |text: &str, echo| Prompt {
            text: text.into(),
            echo,
        };
        assert_eq!(p("Password: ", false).placeholder(), strings::password());
        assert_eq!(p("Parola:", false).placeholder(), strings::password());
        assert_eq!(p("", false).placeholder(), strings::password());
        assert_eq!(
            p("Verification code: ", true).placeholder(),
            "Verification code"
        );
    }

    fn request(cookie: &str) -> (Request, tokio::sync::oneshot::Receiver<Outcome>) {
        let (reply, rx) = Reply::new();
        let request = Request {
            cookie: cookie.into(),
            action_id: "org.example.test".into(),
            message: "Test".into(),
            target: None,
            requester: None,
            accounts: vec![users::by_uid(0).expect("root exists")],
            reply,
        };
        (request, rx)
    }

    fn begin(app: &mut App, cookie: &str) -> tokio::sync::oneshot::Receiver<Outcome> {
        let (request, rx) = request(cookie);
        let _ = app.update(Message::Agent(AgentEvent::Begin(Box::new(request))));
        rx
    }

    fn type_and_submit(app: &mut App, password: &str) {
        let _ = app.update(Message::Submit(Secret::new(password)));
    }

    fn event(app: &mut App, event: HelperEvent) {
        let attempt = app.attempt;
        let _ = app.update(Message::Helper(attempt, event));
    }

    fn password_prompt() -> HelperEvent {
        HelperEvent::Prompt {
            text: "Password: ".into(),
            echo: false,
        }
    }

    #[test]
    fn requests_queue_and_cancel_individually() {
        let (mut app, _) = App::new();
        let mut first = begin(&mut app, "a");
        let mut second = begin(&mut app, "b");
        let mut third = begin(&mut app, "c");
        assert!(app.is_open());
        // polkit withdraws a waiting one: the visible one stays.
        let _ = app.update(Message::Agent(AgentEvent::Cancel("b".into())));
        assert!(second.try_recv().is_err());
        assert_eq!(app.dialog.as_ref().unwrap().request.cookie, "a");
        let _ = app.update(Message::Cancel);
        assert_eq!(first.try_recv(), Ok(Outcome::Cancelled));
        assert_eq!(app.dialog.as_ref().unwrap().request.cookie, "c");
        event(&mut app, HelperEvent::Finished(true));
        assert_eq!(third.try_recv(), Ok(Outcome::Authorized));
        assert!(!app.is_open());
    }

    #[test]
    fn a_wrong_password_starts_a_new_conversation() {
        let (mut app, _) = App::new();
        let mut rx = begin(&mut app, "a");
        event(&mut app, password_prompt());
        type_and_submit(&mut app, "nope");
        assert!(app.dialog.as_ref().unwrap().checking);
        let old = app.attempt;
        event(&mut app, HelperEvent::Finished(false));
        assert_eq!(app.attempt, old + 1);
        let d = app.dialog.as_ref().unwrap();
        assert_eq!(d.error.as_deref(), Some(strings::wrong()));
        assert_eq!(app.failures, 1);
        assert!(!d.checking);
        // A late event of the old conversation must not authorise anything.
        let _ = app.update(Message::Helper(old, HelperEvent::Finished(true)));
        assert!(app.dialog.is_some());
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn a_helper_that_never_asks_does_not_loop() {
        let (mut app, _) = App::new();
        let _rx = begin(&mut app, "a");
        let attempt = app.attempt;
        event(&mut app, HelperEvent::Error("Account locked".into()));
        event(&mut app, HelperEvent::Finished(false));
        assert_eq!(app.attempt, attempt);
        let d = app.dialog.as_ref().unwrap();
        assert_eq!(d.error.as_deref(), Some("Account locked"));
        assert!(d.conversation.is_none());
        // Submitting again retries.
        type_and_submit(&mut app, "pw");
        assert_eq!(app.attempt, attempt + 1);
        assert!(app.dialog.as_ref().unwrap().pending.is_some());
    }

    #[test]
    fn typing_ahead_never_answers_a_visible_prompt() {
        let (mut app, _) = App::new();
        let _rx = begin(&mut app, "a");
        type_and_submit(&mut app, "secret");
        assert!(app.dialog.as_ref().unwrap().pending.is_some());
        event(
            &mut app,
            HelperEvent::Prompt {
                text: "Code: ".into(),
                echo: true,
            },
        );
        let d = app.dialog.as_ref().unwrap();
        assert!(d.pending.is_none() && !d.checking && d.echo());
    }

    #[test]
    fn messages_are_never_formatting() {
        let text =
            |message| i_slint_core::styled_text::get_raw_text(&message_text(message)).into_owned();
        assert_eq!(
            text("run `a_b_c' as *root* <b>1. now"),
            "run a_b_c as *root* <b>1. now"
        );
        assert_eq!(text("don't `run"), "don't `run");
    }

    /// The window with a request like the one of `--demo`.
    fn demo() -> (Ui<App>, tokio::sync::oneshot::Receiver<Outcome>) {
        koon_core::locale::set_language("en");
        let mut ui = Ui::new(App::new().0, new_window);
        let (mut request, rx) = request("a");
        request.action_id = "org.freedesktop.policykit.exec".into();
        request.message =
            "Authentication is needed to run `/usr/bin/bootc' as the super user".into();
        request.target = Some("/usr/bin/bootc upgrade --apply".into());
        request.requester = Some("koon-settings".into());
        let someone = UserAccount {
            name: "deniz".into(),
            real_name: "Deniz Yılmaz".into(),
            uid: 1000,
            ..request.accounts[0].clone()
        };
        request.accounts.insert(0, someone);
        ui.send(Message::Agent(AgentEvent::Begin(Box::new(request))));
        (ui, rx)
    }

    fn type_text(ui: &Ui<App>, text: &str) {
        use i_slint_backend_testing::ElementHandle;
        koon_theme::testing::settle();
        let field = ElementHandle::find_by_accessible_label(&ui.window, strings::password()).next();
        for c in text.chars() {
            let text = slint::SharedString::from(c);
            let event = slint::platform::WindowEvent::KeyPressed { text };
            let _ = ui.window.window().dispatch_event_with_result(event);
        }
        assert!(field.is_some());
    }

    #[test]
    fn the_window_answers_and_cancels() {
        let (mut ui, mut rx) = demo();
        ui.assert_shows("Run a command as administrator");
        ui.assert_shows("/usr/bin/bootc upgrade --apply");
        ui.assert_shows("Deniz Yılmaz");
        assert!(!ui.can_click(strings::authenticate()));
        ui.shot("polkit-empty", 760.0, 620.0);

        ui.send(Message::Helper(1, password_prompt()));
        type_text(&ui, "Koon");
        ui.apply_sent();
        ui.shot("polkit-typed", 760.0, 620.0);
        ui.click(strings::show_password());
        ui.shot("polkit-shown", 760.0, 620.0);
        ui.click(strings::authenticate());
        assert!(ui.app.dialog.as_ref().unwrap().checking);
        ui.shot("polkit-checking", 760.0, 620.0);
        assert!(!ui.can_click(strings::checking()));

        ui.send(Message::Helper(1, HelperEvent::Finished(false)));
        ui.send(Message::Caps(Some(true)));
        ui.assert_shows(strings::wrong());
        assert!(
            !ui.can_click(strings::authenticate()),
            "the field is empty again"
        );
        ui.shot("polkit-wrong", 760.0, 620.0);

        ui.click(strings::change());
        ui.assert_shows(strings::administrator());
        ui.click(strings::cancel());
        assert_eq!(rx.try_recv(), Ok(Outcome::Cancelled));
        assert!(!ui.app.is_open());
    }

    #[test]
    fn the_card_slides_in_every_time() {
        use i_slint_backend_testing::{ElementHandle, mock_elapsed_time};
        let (ui, _rx) = demo();
        let top = || {
            let title = strings::title(Category::Command);
            let title = ElementHandle::find_by_accessible_label(&ui.window, title).next();
            title.expect("the title is shown").absolute_position().y
        };
        koon_theme::testing::settle();
        let place = top();
        for _ in 0..2 {
            App::opening(&ui.window);
            assert_eq!(top() - place, 12.0);
            mock_elapsed_time(Duration::from_millis(60));
            assert!((0.1..11.9).contains(&(top() - place)));
            koon_theme::testing::settle();
            assert_eq!(top(), place);
        }
    }

    #[test]
    fn escape_cancels() {
        let (mut ui, mut rx) = demo();
        type_text(&ui, "x");
        let text = slint::SharedString::from(slint::platform::Key::Escape);
        let event = slint::platform::WindowEvent::KeyPressed { text };
        let _ = ui.window.window().dispatch_event_with_result(event);
        ui.apply_sent();
        assert_eq!(rx.try_recv(), Ok(Outcome::Cancelled));
    }

    #[test]
    fn the_other_family_asks() {
        let (mut ui, mut rx) = demo();
        let mut config = koon_core::config::Config::default();
        config.impulse = config.impulse.with("panelFamily", "waffle".into());
        let look = ShellLook::new(&config, &koon_theme::ThemeFile::default(), false);
        ui.send(Message::Look(Box::new(look)));
        ui.send(Message::Helper(1, password_prompt()));
        ui.shot("polkit-waffle-empty", 760.0, 680.0);
        assert!(!ui.can_click(strings::yes()));
        type_text(&ui, "Koon");
        ui.apply_sent();
        ui.shot("polkit-waffle", 760.0, 680.0);
        ui.click(strings::yes());
        assert!(ui.app.dialog.as_ref().unwrap().checking);
        ui.click(strings::no());
        assert_eq!(rx.try_recv(), Ok(Outcome::Cancelled));
    }
}
