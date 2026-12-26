//! The `flatpak` command line, wrapped safely.
//!
//! Every command is built as a list of arguments, never as a string for a
//! shell, and application ids are checked before they reach it. Output is
//! asked for in the `C` locale, so the parsers do not depend on the language
//! of the desktop. Installs, updates and removals stream what `flatpak` prints
//! while they run; dropping the stream stops the process.
//!
//! What `flatpak` prints on a pipe (it is not a terminal) is one line per
//! step, such as `Installing runtime/org.gtk.Gtk3theme.Adwaita-dark/x86_64/3.22`.
//! There are no percentages then, so [`Progress::fraction`] is `None` and the
//! window shows a bar of unknown length with the step beside it. If a
//! `flatpak` build does print `Installing 2/3… 45%`, the parser reads it.

use std::process::Stdio;
use std::time::Duration;

use futures::{FutureExt, Stream};
use koon_sys::SysError;
use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::process::Command;
use tokio::sync::mpsc::UnboundedSender;

use crate::worker;

/// Where apps are installed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Scope {
    /// The user's own installation: no password prompts.
    #[default]
    User,
    System,
}

impl Scope {
    pub const fn flag(self) -> &'static str {
        match self {
            Self::User => "--user",
            Self::System => "--system",
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::User => "user",
            Self::System => "system",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "user" => Some(Self::User),
            "system" => Some(Self::System),
            _ => None,
        }
    }
}

/// Whether `id` can be given to `flatpak` as an application id: dotted, made
/// of letters, digits, `_` and `-`, and not able to pass for an option.
pub fn is_valid_app_id(id: &str) -> bool {
    id.len() >= 3
        && id.len() <= 255
        && id.contains('.')
        && !id.starts_with(['.', '-'])
        && !id.ends_with('.')
        && !id.contains("..")
        && id.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Availability {
    /// `flatpak` is not installed.
    Missing,
    /// It is, but no `flathub` remote is set up for the scope.
    NoFlathub,
    Ready,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum FlatpakError {
    #[error("flatpak is not installed")]
    Missing,
    #[error("{0}")]
    Failed(String),
}

impl From<SysError> for FlatpakError {
    fn from(err: SysError) -> Self {
        match err {
            SysError::NotFound(_) => Self::Missing,
            other => Self::Failed(other.to_string()),
        }
    }
}

/// The command to add Flathub for `scope`, for the message that explains it.
pub fn add_flathub_command(scope: Scope) -> String {
    format!(
        "flatpak remote-add --if-not-exists {} flathub https://dl.flathub.org/repo/flathub.flatpakrepo",
        scope.flag()
    )
}

// --- parsing of listings ---

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Remote {
    pub name: String,
    pub options: Vec<String>,
}

/// `flatpak remotes --columns=name,options`: tab-separated, options by comma.
pub fn parse_remotes(output: &str) -> Vec<Remote> {
    output
        .lines()
        .filter_map(|line| {
            let mut columns = line.split('\t');
            let name = columns.next()?.trim();
            let options =
                columns.next().unwrap_or("").split(',').map(|o| o.trim().to_owned()).filter(|o| !o.is_empty());
            (!name.is_empty()).then(|| Remote { name: name.to_owned(), options: options.collect() })
        })
        .collect()
}

/// Whether an enabled remote named `flathub` exists for `scope`.
///
/// `options` of a remote lists the installation it belongs to (`user` or
/// `system`). If a version of `flatpak` lists none, any `flathub` counts.
pub fn flathub_enabled(remotes: &[Remote], scope: Scope) -> bool {
    let names_installations = remotes.iter().any(|r| r.options.iter().any(|o| o == "user" || o == "system"));
    remotes.iter().any(|r| {
        r.name == "flathub"
            && !r.options.iter().any(|o| o == "disabled")
            && (!names_installations || r.options.iter().any(|o| o == scope.as_str()))
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstalledApp {
    pub id: String,
    pub name: String,
    pub version: Option<String>,
    pub branch: String,
    pub origin: String,
}

fn column(columns: &[&str], index: usize) -> String {
    columns.get(index).map(|c| c.trim().to_owned()).unwrap_or_default()
}

/// `flatpak list --app --columns=application,name,version,branch,origin`.
pub fn parse_installed(output: &str) -> Vec<InstalledApp> {
    output
        .lines()
        .filter_map(|line| {
            let columns: Vec<&str> = line.split('\t').collect();
            let id = column(&columns, 0);
            if !is_valid_app_id(&id) {
                return None;
            }
            let name = Some(column(&columns, 1)).filter(|n| !n.is_empty()).unwrap_or_else(|| id.clone());
            Some(InstalledApp {
                id,
                name,
                version: Some(column(&columns, 2)).filter(|v| !v.is_empty()),
                branch: column(&columns, 3),
                origin: column(&columns, 4),
            })
        })
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Update {
    pub id: String,
    /// The version that would be installed, when the remote says.
    pub version: Option<String>,
    pub branch: String,
}

/// `flatpak remote-ls --updates --app --columns=application,version,branch,origin`.
pub fn parse_updates(output: &str) -> Vec<Update> {
    output
        .lines()
        .filter_map(|line| {
            let columns: Vec<&str> = line.split('\t').collect();
            let id = column(&columns, 0);
            is_valid_app_id(&id).then(|| Update {
                id,
                version: Some(column(&columns, 1)).filter(|v| !v.is_empty()),
                branch: column(&columns, 2),
            })
        })
        .collect()
}

// --- listings ---

const QUERY_TIMEOUT: Duration = Duration::from_secs(30);
/// Asking a remote what is new needs the network.
const REMOTE_TIMEOUT: Duration = Duration::from_secs(90);

async fn query(args: &[&str], timeout: Duration) -> Result<String, FlatpakError> {
    let out = koon_sys::run("flatpak", args, timeout).await?;
    if out.success() { Ok(out.stdout) } else { Err(FlatpakError::Failed(out.detail().to_owned())) }
}

/// Which installations Flathub is set up in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Flathub {
    /// `flatpak` is not installed.
    NoFlatpak,
    Remotes {
        user: bool,
        system: bool,
    },
}

impl Flathub {
    pub fn from_remotes(remotes: &[Remote]) -> Self {
        Self::Remotes { user: flathub_enabled(remotes, Scope::User), system: flathub_enabled(remotes, Scope::System) }
    }

    pub fn has(self, scope: Scope) -> bool {
        match self {
            Self::NoFlatpak => false,
            Self::Remotes { user, system } => match scope {
                Scope::User => user,
                Scope::System => system,
            },
        }
    }

    pub fn availability(self, scope: Scope) -> Availability {
        match self {
            Self::NoFlatpak => Availability::Missing,
            _ if self.has(scope) => Availability::Ready,
            _ => Availability::NoFlathub,
        }
    }

    /// The scope to use: what the user saved, else the system's when Flathub is
    /// set up only there, else the user's own (no password prompts).
    pub fn scope(self, saved: Option<Scope>) -> Scope {
        saved.unwrap_or(if self.has(Scope::System) && !self.has(Scope::User) { Scope::System } else { Scope::User })
    }
}

/// Looks at the remotes of both installations.
pub async fn probe() -> Flathub {
    let none = Flathub::Remotes { user: false, system: false };
    if koon_sys::which("flatpak").is_none() {
        return Flathub::NoFlatpak;
    }
    match query(&["remotes", "--columns=name,options"], QUERY_TIMEOUT).await {
        Ok(output) => Flathub::from_remotes(&parse_remotes(&output)),
        Err(FlatpakError::Missing) => Flathub::NoFlatpak,
        // It runs but fails: nothing is gained by pretending it works.
        Err(FlatpakError::Failed(why)) => {
            tracing::warn!("flatpak remotes failed: {why}");
            none
        }
    }
}

pub async fn list_installed(scope: Scope) -> Result<Vec<InstalledApp>, FlatpakError> {
    let args = ["list", scope.flag(), "--app", "--columns=application,name,version,branch,origin"];
    Ok(parse_installed(&query(&args, QUERY_TIMEOUT).await?))
}

pub async fn list_updates(scope: Scope) -> Result<Vec<Update>, FlatpakError> {
    let args = ["remote-ls", scope.flag(), "--updates", "--app", "--columns=application,version,branch,origin"];
    Ok(parse_updates(&query(&args, REMOTE_TIMEOUT).await?))
}

/// Starts an installed app, detached from the store.
pub fn launch(id: &str) -> Result<(), String> {
    if !is_valid_app_id(id) {
        return Err(format!("{id} is not an application id"));
    }
    koon_sys::spawn_detached("flatpak", &["run", id]).map(|_| ()).map_err(|e| e.to_string())
}

// --- operations ---

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Op {
    Install(String),
    /// One app, or everything that has an update.
    Update(Option<String>),
    Uninstall(String),
}

impl Op {
    /// The arguments to `flatpak`. Always non-interactive and answering yes,
    /// so it can never wait for a question nobody sees.
    pub fn args(&self, scope: Scope) -> Result<Vec<String>, String> {
        let base =
            |verb: &str| vec![verb.to_owned(), scope.flag().to_owned(), "--noninteractive".to_owned(), "-y".to_owned()];
        let checked = |id: &String| {
            if is_valid_app_id(id) { Ok(id.clone()) } else { Err(format!("{id} is not an application id")) }
        };
        match self {
            Self::Install(id) => Ok([base("install"), vec!["flathub".into(), checked(id)?]].concat()),
            Self::Update(Some(id)) => Ok([base("update"), vec![checked(id)?]].concat()),
            Self::Update(None) => Ok(base("update")),
            Self::Uninstall(id) => Ok([base("uninstall"), vec![checked(id)?]].concat()),
        }
    }
}

/// What a running operation reports.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    Progress(Progress),
    /// Any other line. `error` is whether it came from standard error.
    Line {
        text: String,
        error: bool,
    },
    /// It ended with this exit code (`-1` if killed by a signal).
    Done(i32),
    SpawnFailed(String),
}

/// Whether `flatpak` said the app it was asked to remove is not there.
pub fn says_not_installed<'a>(lines: impl IntoIterator<Item = &'a str>) -> bool {
    lines.into_iter().any(|l| {
        let l = l.to_ascii_lowercase();
        l.contains("not installed") || l.contains("no installed refs found")
    })
}

/// The installation `id` is in: `preferred` first, then the other one.
/// `None` when it is in neither (or `flatpak` cannot say).
pub async fn installed_scope(id: &str, preferred: Scope) -> Option<Scope> {
    if !is_valid_app_id(id) {
        return None;
    }
    let other = if preferred == Scope::User { Scope::System } else { Scope::User };
    for scope in [preferred, other] {
        if query(&["info", scope.flag(), "--show-commit", id], QUERY_TIMEOUT).await.is_ok() {
            return Some(scope);
        }
    }
    None
}

/// Starts `op`. The stream ends after one [`Event::Done`] or
/// [`Event::SpawnFailed`]; dropping it earlier stops `flatpak`.
///
/// A removal looks for the installation the app is really in, and one that is
/// no longer there at all counts as removed.
pub fn run(op: &Op, scope: Scope) -> impl Stream<Item = Event> + Send + 'static {
    let op = op.clone();
    worker::stream(move |tx| {
        async move {
            let mut scope = scope;
            if let Op::Uninstall(id) = &op {
                match installed_scope(id, scope).await {
                    Some(found) => scope = found,
                    None if koon_sys::which("flatpak").is_some() => {
                        let _ = tx.send(Event::Line { text: format!("{id} is not installed"), error: false });
                        let _ = tx.send(Event::Done(0));
                        return;
                    }
                    None => {}
                }
            }
            match op.args(scope) {
                Ok(args) => run_process(args, tx, matches!(op, Op::Uninstall(_))).await,
                Err(why) => {
                    let _ = tx.send(Event::SpawnFailed(why));
                }
            }
        }
        .boxed()
    })
}

async fn read_some<R: AsyncRead + Unpin>(pipe: &mut Option<R>, buffer: &mut [u8]) -> usize {
    match pipe {
        Some(pipe) => pipe.read(buffer).await.unwrap_or(0),
        None => 0,
    }
}

fn report(tx: &UnboundedSender<Event>, said: &mut Vec<String>, lines: Vec<String>, error: bool) {
    for text in lines {
        said.push(text.clone());
        let event = parse_progress(&text).map_or(Event::Line { text, error }, Event::Progress);
        let _ = tx.send(event);
    }
}

async fn run_process(args: Vec<String>, tx: UnboundedSender<Event>, removing: bool) {
    let spawned = Command::new("flatpak")
        .args(&args)
        // The C locale, so the output has one language; and no colours.
        .env("LC_ALL", "C")
        .env("TERM", "dumb")
        .env("NO_COLOR", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn();
    let mut child = match spawned {
        Ok(child) => child,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            let _ = tx.send(Event::SpawnFailed("flatpak is not installed".into()));
            return;
        }
        Err(err) => {
            let _ = tx.send(Event::SpawnFailed(format!("cannot start flatpak: {err}")));
            return;
        }
    };
    let mut said = Vec::new();
    let (mut out, mut err) = (child.stdout.take(), child.stderr.take());
    let (mut split_out, mut split_err) = (LineSplitter::default(), LineSplitter::default());
    let (mut buf_out, mut buf_err) = ([0_u8; 4096], [0_u8; 4096]);
    while out.is_some() || err.is_some() {
        tokio::select! {
            n = read_some(&mut out, &mut buf_out), if out.is_some() => {
                if n == 0 {
                    out = None;
                    report(&tx, &mut said, split_out.finish().into_iter().collect(), false);
                } else {
                    report(&tx, &mut said, split_out.push(&buf_out[..n]), false);
                }
            }
            n = read_some(&mut err, &mut buf_err), if err.is_some() => {
                if n == 0 {
                    err = None;
                    report(&tx, &mut said, split_err.finish().into_iter().collect(), true);
                } else {
                    report(&tx, &mut said, split_err.push(&buf_err[..n]), true);
                }
            }
        }
    }
    let mut code = child.wait().await.ok().and_then(|s| s.code()).unwrap_or(-1);
    // Gone already (removed by hand, or by another program in the meantime).
    if removing && code != 0 && says_not_installed(said.iter().map(String::as_str)) {
        code = 0;
    }
    let _ = tx.send(Event::Done(code));
}

// --- reading output ---

/// Cuts a stream of bytes into lines at `\n` and at `\r`, which is how
/// `flatpak` redraws a progress line. Empty lines are dropped.
#[derive(Debug, Default)]
pub struct LineSplitter {
    pending: Vec<u8>,
}

impl LineSplitter {
    pub fn push(&mut self, bytes: &[u8]) -> Vec<String> {
        let mut lines = Vec::new();
        for &byte in bytes {
            if byte == b'\n' || byte == b'\r' {
                lines.extend(self.take());
            } else {
                self.pending.push(byte);
            }
        }
        lines
    }

    /// What is left when the stream ends.
    pub fn finish(&mut self) -> Option<String> {
        self.take()
    }

    fn take(&mut self) -> Option<String> {
        let line = String::from_utf8_lossy(&self.pending).trim().to_owned();
        self.pending.clear();
        (!line.is_empty()).then_some(line)
    }
}

/// How far an operation is, as far as `flatpak` says.
#[derive(Debug, Clone, PartialEq)]
pub struct Progress {
    /// `Installing`, `Updating` or `Uninstalling`.
    pub verb: Option<String>,
    /// What it is working on: `runtime/org.gtk.Gtk3theme.Adwaita-dark/x86_64/3.22`.
    pub target: Option<String>,
    /// `(2, 3)` for `Installing 2/3…`.
    pub step: Option<(u32, u32)>,
    /// 0 to 100.
    pub percent: Option<f32>,
}

impl Progress {
    /// 0 to 1 over the whole operation, or `None` when `flatpak` gave no number.
    pub fn fraction(&self) -> Option<f32> {
        let part = self.percent.map(|p| (p / 100.0).clamp(0.0, 1.0));
        match (self.step, part) {
            (Some((n, total)), part) if total > 0 && n > 0 => {
                Some((((n - 1) as f32 + part.unwrap_or(0.0)) / total as f32).clamp(0.0, 1.0))
            }
            (None, Some(part)) => Some(part),
            _ => None,
        }
    }

    /// A short line for the task list: the verb and the target.
    pub fn describe(&self) -> String {
        let target = self.target.as_deref().map(display_ref).unwrap_or_default();
        match (&self.verb, target.is_empty()) {
            (Some(verb), false) => format!("{verb} {target}"),
            (Some(verb), true) => verb.clone(),
            (None, _) => target,
        }
    }
}

/// `runtime/org.gtk.Gtk3theme.Adwaita-dark/x86_64/3.22` -> `org.gtk.Gtk3theme.Adwaita-dark`.
fn display_ref(target: &str) -> String {
    let mut parts = target.split('/');
    match (parts.next(), parts.next()) {
        (Some("app" | "runtime"), Some(id)) => id.to_owned(),
        _ => target.to_owned(),
    }
}

const VERBS: [&str; 4] = ["Installing", "Updating", "Uninstalling", "Downloading"];

/// Removes escape sequences and other control characters.
fn plain(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            if chars.next_if_eq(&'[').is_some() {
                while chars.next_if(|c| !c.is_ascii_alphabetic()).is_some() {}
                chars.next();
            }
        } else if !c.is_control() {
            out.push(c);
        }
    }
    out
}

/// Reads a line of `flatpak` output as progress, or `None` if it is not one.
pub fn parse_progress(line: &str) -> Option<Progress> {
    let line = plain(line);
    let line = line.trim();
    let mut words = line.split_whitespace();
    let verb = words.next().filter(|w| VERBS.contains(w))?;
    let mut progress = Progress { verb: Some(verb.to_owned()), target: None, step: None, percent: None };
    for word in words {
        let word = word.trim_end_matches(['…', '.']);
        if let Some(step) = parse_step(word) {
            progress.step.get_or_insert(step);
        } else if let Some(percent) = word.strip_suffix('%').and_then(|n| n.parse::<f32>().ok()) {
            progress.percent = Some(percent.clamp(0.0, 100.0));
        } else if progress.target.is_none() && (word.starts_with("app/") || word.starts_with("runtime/")) {
            // A ref. (Not `MB/s`, which a terminal build prints beside the bar.)
            progress.target = Some(word.to_owned());
        }
    }
    Some(progress)
}

fn parse_step(word: &str) -> Option<(u32, u32)> {
    let (n, total) = word.split_once('/')?;
    Some((n.parse().ok()?, total.parse().ok()?))
}

/// The most useful line of a failed run: the last `error:` line without its
/// prefix, else the last line.
pub fn error_summary<'a>(lines: impl IntoIterator<Item = &'a str>) -> String {
    let lines: Vec<&str> = lines.into_iter().map(str::trim).filter(|l| !l.is_empty()).collect();
    let error = lines.iter().rev().find_map(|l| {
        let lower = l.to_ascii_lowercase();
        lower.starts_with("error:").then(|| l["error:".len()..].trim())
    });
    error.or_else(|| lines.last().copied()).unwrap_or("").to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures::StreamExt;

    #[test]
    fn an_app_that_is_already_gone_is_recognised() {
        assert!(says_not_installed(["error: org.mozilla.firefox/x86_64/master not installed"]));
        assert!(says_not_installed(["Nothing to do.", "error: No installed refs found for 'org.x.Y'"]));
        assert!(!says_not_installed(["error: Authorization required"]));
    }

    #[tokio::test]
    async fn removal_uses_the_scope_given_and_a_missing_app_has_none() {
        for scope in [Scope::User, Scope::System] {
            let args = Op::Uninstall("org.mozilla.firefox".into()).args(scope).expect("valid");
            assert_eq!(args[1], scope.flag());
        }
        // `flatpak` itself missing: nothing can be found, nothing is claimed.
        if koon_sys::which("flatpak").is_none() {
            let found = installed_scope("org.mozilla.firefox", Scope::System).await;
            assert_eq!(found, None);
        }
        assert_eq!(installed_scope("--user", Scope::User).await, None);
    }

    #[test]
    fn application_ids_are_checked() {
        assert!(is_valid_app_id("org.mozilla.firefox"));
        assert!(is_valid_app_id("io.github.egehansimarikk.Neiro"));
        assert!(is_valid_app_id("org.gtk.Gtk3theme.Adwaita-dark"));
        assert!(!is_valid_app_id(""));
        assert!(!is_valid_app_id("firefox"));
        assert!(!is_valid_app_id("--user"));
        assert!(!is_valid_app_id("-y.x"));
        assert!(!is_valid_app_id("org.a b.c"));
        assert!(!is_valid_app_id("org.a;rm -rf.c"));
        assert!(!is_valid_app_id("org..x"));
        assert!(!is_valid_app_id("org.x."));
        assert!(!is_valid_app_id("org/x/y.z"));
    }

    #[test]
    fn commands_are_argument_lists() {
        let id = "org.mozilla.firefox".to_owned();
        assert_eq!(
            Op::Install(id.clone()).args(Scope::User).expect("valid"),
            ["install", "--user", "--noninteractive", "-y", "flathub", "org.mozilla.firefox"]
        );
        assert_eq!(
            Op::Update(Some(id.clone())).args(Scope::System).expect("valid"),
            ["update", "--system", "--noninteractive", "-y", "org.mozilla.firefox"]
        );
        assert_eq!(Op::Update(None).args(Scope::User).expect("valid"), ["update", "--user", "--noninteractive", "-y"]);
        assert_eq!(
            Op::Uninstall(id).args(Scope::User).expect("valid"),
            ["uninstall", "--user", "--noninteractive", "-y", "org.mozilla.firefox"]
        );
    }

    #[test]
    fn an_id_that_could_be_an_option_never_reaches_flatpak() {
        for bad in ["--system", "-y", "a b", "x.y; reboot", ""] {
            assert!(Op::Install(bad.into()).args(Scope::User).is_err(), "{bad}");
            assert!(Op::Update(Some(bad.into())).args(Scope::User).is_err(), "{bad}");
            assert!(Op::Uninstall(bad.into()).args(Scope::User).is_err(), "{bad}");
        }
        assert!(launch("--help").is_err());
    }

    #[test]
    fn remotes_are_found_per_scope() {
        // As printed by `flatpak remotes --columns=name,options` on a machine with both.
        let both = parse_remotes("flathub\tsystem\nflathub\tuser\nfedora\tsystem,oci\n");
        assert_eq!(both.len(), 3);
        assert_eq!(both[2].options, ["system", "oci"]);
        assert!(flathub_enabled(&both, Scope::User));
        assert!(flathub_enabled(&both, Scope::System));

        let system_only = parse_remotes("flathub\tsystem\n");
        assert!(!flathub_enabled(&system_only, Scope::User));
        assert!(flathub_enabled(&system_only, Scope::System));

        let disabled = parse_remotes("flathub\tuser,disabled\n");
        assert!(!flathub_enabled(&disabled, Scope::User));

        // A flatpak that names no installation: any flathub will do.
        assert!(flathub_enabled(&parse_remotes("flathub\t\n"), Scope::User));
        assert!(!flathub_enabled(&parse_remotes("fedora\tsystem\n"), Scope::System));
        assert!(!flathub_enabled(&parse_remotes(""), Scope::User));
    }

    fn probed(remotes: &str) -> Flathub {
        Flathub::from_remotes(&parse_remotes(remotes))
    }

    #[test]
    fn flathub_only_for_the_user_keeps_the_users_scope() {
        let flathub = probed("flathub\tuser\nfedora\tsystem,oci\n");
        assert_eq!(flathub.scope(None), Scope::User);
        assert_eq!(flathub.availability(Scope::User), Availability::Ready);
    }

    #[test]
    fn flathub_only_system_wide_selects_the_system_scope() {
        let flathub = probed("flathub\tsystem\n");
        assert_eq!(flathub.scope(None), Scope::System);
        assert_eq!(flathub.availability(Scope::System), Availability::Ready);
    }

    #[test]
    fn flathub_in_both_or_neither_keeps_the_users_scope() {
        assert_eq!(probed("flathub\tsystem\nflathub\tuser\n").scope(None), Scope::User);
        assert_eq!(probed("").scope(None), Scope::User);
        assert_eq!(Flathub::NoFlatpak.scope(None), Scope::User);
        assert_eq!(Flathub::NoFlatpak.availability(Scope::User), Availability::Missing);
        // A disabled user remote does not count.
        assert_eq!(probed("flathub\tuser,disabled\nflathub\tsystem\n").scope(None), Scope::System);
    }

    #[test]
    fn a_saved_scope_is_never_overridden() {
        let system_only = probed("flathub\tsystem\n");
        assert_eq!(system_only.scope(Some(Scope::User)), Scope::User);
        assert_eq!(system_only.availability(Scope::User), Availability::NoFlathub);
        assert_eq!(probed("flathub\tuser\n").scope(Some(Scope::System)), Scope::System);
    }

    #[test]
    fn the_installed_list_is_parsed() {
        // Real output of `flatpak list --app --columns=application,name,version,branch,origin`.
        let output = "org.mozilla.firefox\tFirefox\t162.0.1\tstable\tflathub\n\
                      org.flatpak.Builder\tFlatpak Builder\tv0-Flathub\tstable\tflathub\n\
                      org.example.NoVersion\tNo Version\t\tstable\tflathub\n\
                      org.example.NoName\t\t\tstable\tflathub\n\
                      \n\
                      garbage line\n";
        let apps = parse_installed(output);
        assert_eq!(apps.len(), 4);
        assert_eq!(
            apps[0],
            InstalledApp {
                id: "org.mozilla.firefox".into(),
                name: "Firefox".into(),
                version: Some("162.0.1".into()),
                branch: "stable".into(),
                origin: "flathub".into(),
            }
        );
        assert_eq!(apps[2].version, None);
        assert_eq!(apps[3].name, "org.example.NoName");
        assert!(parse_installed("").is_empty());
    }

    #[test]
    fn the_update_list_is_parsed() {
        let updates = parse_updates("org.flatpak.Builder\tv0-Flathub\tstable\tflathub\norg.x.Y\t\tstable\tflathub\n");
        assert_eq!(
            updates,
            [
                Update {
                    id: "org.flatpak.Builder".into(),
                    version: Some("v0-Flathub".into()),
                    branch: "stable".into()
                },
                Update { id: "org.x.Y".into(), version: None, branch: "stable".into() },
            ]
        );
        assert!(parse_updates("").is_empty());
    }

    #[test]
    fn lines_are_cut_at_newlines_and_carriage_returns() {
        let mut splitter = LineSplitter::default();
        assert_eq!(splitter.push(b"Installing 1/2\xe2\x80"), Vec::<String>::new());
        // The `…` (e2 80 a6) is split across two reads.
        assert_eq!(
            splitter.push(b"\xa6 10%\rInstalling 1/2\xe2\x80\xa6 55%\r\nDone\n"),
            ["Installing 1/2… 10%", "Installing 1/2… 55%", "Done"]
        );
        assert_eq!(splitter.push(b"tail"), Vec::<String>::new());
        assert_eq!(splitter.finish(), Some("tail".into()));
        assert_eq!(splitter.finish(), None);
    }

    #[test]
    fn step_lines_of_a_pipe_are_progress_without_a_number() {
        // The real output of `flatpak install --noninteractive -y flathub …` on a pipe.
        let progress =
            parse_progress("Installing runtime/org.gtk.Gtk3theme.Adwaita-dark/x86_64/3.22").expect("progress");
        assert_eq!(progress.verb.as_deref(), Some("Installing"));
        assert_eq!(progress.target.as_deref(), Some("runtime/org.gtk.Gtk3theme.Adwaita-dark/x86_64/3.22"));
        assert_eq!(progress.fraction(), None);
        assert_eq!(progress.describe(), "Installing org.gtk.Gtk3theme.Adwaita-dark");

        let uninstall =
            parse_progress("Uninstalling runtime/org.gtk.Gtk3theme.Adwaita-dark/x86_64/3.22").expect("progress");
        assert_eq!(uninstall.verb.as_deref(), Some("Uninstalling"));
        assert_eq!(
            parse_progress("Updating app/org.x.Y/x86_64/stable").and_then(|p| p.target).as_deref(),
            Some("app/org.x.Y/x86_64/stable")
        );
    }

    #[test]
    fn terminal_style_progress_lines_are_read_too() {
        let progress = parse_progress("Installing 2/3… ████████░░░░░░░░ 45%  3.2 MB/s").expect("progress");
        assert_eq!(progress.step, Some((2, 3)));
        assert_eq!(progress.percent, Some(45.0));
        assert_eq!(progress.target, None, "`MB/s` is not a ref");
        // Second of three steps, 45% through it.
        let fraction = progress.fraction().expect("a number");
        assert!((fraction - (1.45 / 3.0)).abs() < 1e-5, "{fraction}");

        let with_escapes = parse_progress("\u{1b}[1mInstalling\u{1b}[0m 1/1… 100%").expect("progress");
        assert_eq!(with_escapes.fraction(), Some(1.0));

        assert_eq!(parse_progress("Installing 1/4…").and_then(|p| p.fraction()), Some(0.0));
        assert_eq!(parse_progress("Downloading 30%").and_then(|p| p.fraction()), Some(0.3));
    }

    #[test]
    fn other_lines_are_not_progress() {
        assert!(parse_progress("Looking for matches…").is_none());
        assert!(parse_progress("error: No remote refs found for ‘nonsense’").is_none());
        assert!(parse_progress("Warning: Not enough disk space").is_none());
        assert!(parse_progress("").is_none());
        assert!(parse_progress("Installation complete.").is_none());
    }

    #[test]
    fn a_failed_run_is_summarised() {
        let lines = ["Looking for matches…", "error: No remote refs found for ‘nonsense’", ""];
        assert_eq!(error_summary(lines), "No remote refs found for ‘nonsense’");
        assert_eq!(error_summary(["Installing…", "Something odd"]), "Something odd");
        assert_eq!(error_summary(["Error: First", "note", "ERROR: Second"]), "Second");
        assert_eq!(error_summary([]), "");
    }

    #[test]
    fn scopes_round_trip() {
        for scope in [Scope::User, Scope::System] {
            assert_eq!(Scope::parse(scope.as_str()), Some(scope));
        }
        assert_eq!(Scope::parse("both"), None);
        assert_eq!(Scope::default(), Scope::User);
    }

    #[tokio::test]
    async fn an_invalid_operation_reports_instead_of_running() {
        let events: Vec<Event> = run(&Op::Install("--evil".into()), Scope::User).collect().await;
        assert_eq!(events.len(), 1);
        assert!(matches!(&events[0], Event::SpawnFailed(why) if why.contains("not an application id")));
    }
}
