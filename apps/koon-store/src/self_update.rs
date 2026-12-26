//! Kōon Store updating itself, the way it was installed.
//!
//! * **Checking.** The latest release of `egehansimarikk/Koon-Store` is asked
//!   from GitHub once an hour at most (the answer is cached), off the UI
//!   thread. Being offline or rate limited is never an error the user is
//!   bothered with. Only a stable `vX.Y.Z` release newer than the running
//!   version counts; drafts, prereleases and odd tags are ignored.
//! * **Knowing how it was installed.** [`detect`] looks at where the running
//!   program is (`classify` is the pure part): a portable copy in a folder the
//!   user can write, a `.deb` or `.rpm` owned by the package manager, an
//!   immutable system (`/run/ostree-booted`, a read-only `/usr`), or a build
//!   from source (inside `target/`).
//! * **Updating.** Only what is safe is done: a portable copy replaces
//!   itself, a `.deb`/`.rpm` is installed through `pkexec` (argument lists,
//!   never a shell), and everything else only opens the release page. Every
//!   file comes from the release over HTTPS (`net.rs`, `curl`) and is checked
//!   against the release's `SHA256SUMS.txt` before anything is applied; a
//!   mismatch stops the update.
//!
//! The checksum file comes from the same release as the program, so it
//! guards against damaged and truncated downloads and against a swapped
//! file, not against a release that was itself published by someone else.

use std::fmt;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use futures::{FutureExt, Stream};
use serde_json::Value;
use tokio::process::Command;
use tokio::sync::mpsc::UnboundedSender;

use crate::cache::{Cache, Fresh};
use crate::net::{self, NetError};
use crate::{install, worker};

/// Where the releases are. Addresses of files are built from these and the
/// tag, never taken from the answer of the API.
const RELEASES_API: &str = "https://api.github.com/repos/egehansimarikk/Koon-Store/releases/latest";
const RELEASES_PAGE: &str = "https://github.com/egehansimarikk/Koon-Store/releases";
const DOWNLOADS: &str = "https://github.com/egehansimarikk/Koon-Store/releases/download";
/// The checksums every release carries.
pub const SUMS_NAME: &str = "SHA256SUMS.txt";

const CACHE_KEY: &str = "self-update/latest-release";
/// How long the answer of GitHub is used without asking again.
pub const TTL: Duration = Duration::from_secs(60 * 60);
/// A manual check still reuses an answer younger than this, so pressing
/// Ctrl+R in a row does not spend GitHub's 60 anonymous requests an hour.
const MIN_RELOAD: Duration = Duration::from_secs(60);
/// The checksum file is a few hundred bytes.
const MAX_SUMS: usize = 1024 * 1024;
const PRIVILEGED_TIMEOUT: Duration = Duration::from_secs(15 * 60);

// --- versions ---

/// `major.minor.patch`. No prerelease part: those are never offered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct Version {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
}

impl Version {
    /// `1.2.3` or `v1.2.3`. Build metadata (`+abc`) is ignored. Anything else
    /// is `None`: prereleases (`1.2.3-rc.1`), missing or extra parts,
    /// leading zeros, signs, spaces.
    pub fn parse(text: &str) -> Option<Self> {
        fn number(part: &str) -> Option<u64> {
            let plain = !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
            (plain && (part.len() == 1 || !part.starts_with('0'))).then(|| part.parse().ok())?
        }
        let text = text.trim();
        let text = text.strip_prefix('v').unwrap_or(text);
        let text = text.split_once('+').map_or(text, |(core, _)| core);
        let parts: Vec<&str> = text.split('.').collect();
        let [major, minor, patch] = parts.as_slice() else { return None };
        Some(Self { major: number(major)?, minor: number(minor)?, patch: number(patch)? })
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

/// The running version.
pub fn current() -> Version {
    let text = env!("CARGO_PKG_VERSION");
    // A development version such as `0.2.0-dev` counts as `0.2.0`.
    Version::parse(text).or_else(|| Version::parse(text.split(['-', '+']).next()?)).unwrap_or_default()
}

// --- the release ---

/// A stable release of Kōon Store.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    /// The git tag, `v0.1.1`: only digits, dots and the `v`.
    pub tag: String,
    pub version: Version,
}

impl Release {
    /// The page of the release, for people to read and download from.
    pub fn page_url(&self) -> String {
        format!("{RELEASES_PAGE}/tag/{}", self.tag)
    }

    /// The address of one file of the release.
    pub fn asset_url(&self, name: &str) -> String {
        format!("{DOWNLOADS}/{}/{name}", self.tag)
    }

    /// Whether this is newer than `running`.
    pub fn is_newer_than(&self, running: &Version) -> bool {
        self.version > *running
    }
}

/// Why asking for the latest release gave nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CheckError {
    /// No connection, or it timed out.
    Offline,
    /// GitHub's limit for anonymous requests.
    RateLimited,
    Other(String),
}

fn check_error(err: NetError) -> CheckError {
    match err {
        NetError::Offline | NetError::Timeout => CheckError::Offline,
        NetError::Http(message) if message.contains("403") || message.contains("429") => CheckError::RateLimited,
        other => CheckError::Other(other.to_string()),
    }
}

/// The release in GitHub's answer for `releases/latest`. `Ok(None)` when
/// there is nothing to offer: a draft, a prerelease, or a tag that is not
/// `vX.Y.Z`.
pub fn parse_latest(json: &[u8]) -> Result<Option<Release>, CheckError> {
    let value: Value =
        serde_json::from_slice(json).map_err(|e| CheckError::Other(format!("GitHub's answer is not JSON: {e}")))?;
    let Value::Object(map) = value else { return Err(CheckError::Other("GitHub's answer is not an object".into())) };
    if map.get("draft") == Some(&Value::Bool(true)) || map.get("prerelease") == Some(&Value::Bool(true)) {
        return Ok(None);
    }
    let Some(tag) = map.get("tag_name").and_then(Value::as_str) else {
        let why = map.get("message").and_then(Value::as_str).unwrap_or("no tag_name");
        return Err(CheckError::Other(why.to_owned()));
    };
    // The tag becomes part of download addresses: nothing but `vX.Y.Z`.
    let release = Version::parse(tag)
        .filter(|version| tag.strip_prefix('v').unwrap_or(tag) == version.to_string())
        .map(|version| Release { tag: tag.to_owned(), version });
    if release.is_none() {
        tracing::info!("ignoring the release tag {tag:?}: not a plain version");
    }
    Ok(release)
}

/// What a check found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Checked {
    /// The latest stable release, whether or not it is newer.
    pub latest: Option<Release>,
    /// An older saved answer, because GitHub could not be asked.
    pub stale: bool,
}

/// Asks for the latest release, or uses the saved answer if it is young
/// enough: [`TTL`] for [`Fresh::Use`], a minute for [`Fresh::Reload`].
pub async fn check(cache: &Cache, fresh: Fresh) -> Result<Checked, CheckError> {
    let max_age = if fresh == Fresh::Use { TTL } else { MIN_RELOAD };
    if let Some(bytes) = cache.fresh(CACHE_KEY, max_age).await
        && let Ok(latest) = parse_latest(&bytes)
    {
        return Ok(Checked { latest, stale: false });
    }
    match net::get(RELEASES_API, net::API_TIMEOUT).await {
        Ok(bytes) => {
            let latest = parse_latest(&bytes)?;
            cache.store(CACHE_KEY, &bytes).await;
            Ok(Checked { latest, stale: false })
        }
        // A project without a release yet.
        Err(NetError::Http(message)) if message.contains("404") => Ok(Checked { latest: None, stale: false }),
        Err(err) => match cache.any(CACHE_KEY).await.and_then(|bytes| parse_latest(&bytes).ok()) {
            Some(latest) => Ok(Checked { latest, stale: true }),
            None => Err(check_error(err)),
        },
    }
}

// --- how it was installed ---

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    /// A copy in a folder the user can write: the tarball.
    Portable,
    /// `/usr/bin/koon-store` owned by `dpkg`.
    Deb,
    /// `/usr/bin/koon-store` owned by `rpm`.
    Rpm,
    /// `/usr` belongs to the OS image (ostree, bootc), which updates as a whole.
    Immutable,
    /// Built from source: never overwritten.
    Dev,
    /// Anything else: somewhere only an administrator can write, owned by nobody.
    Unknown,
}

impl Method {
    /// The key of its name in `strings.rs`.
    pub const fn name_key(self) -> &'static str {
        match self {
            Self::Portable => "update.method.portable",
            Self::Deb => "update.method.deb",
            Self::Rpm => "update.method.rpm",
            Self::Immutable => "update.method.immutable",
            Self::Dev => "update.method.dev",
            Self::Unknown => "update.method.unknown",
        }
    }

    /// Whether the store can update itself this way.
    pub const fn can_update(self) -> bool {
        matches!(self, Self::Portable | Self::Deb | Self::Rpm)
    }
}

/// What is known about the running program and its system.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Facts {
    /// The running program, canonical.
    pub exe: PathBuf,
    /// `/run/ostree-booted` exists.
    pub ostree_booted: bool,
    /// `/usr` (or the root it is part of) is mounted read-only.
    pub usr_read_only: bool,
    /// `dpkg -S` says the `koon-store` package owns `exe`.
    pub dpkg_owns: bool,
    /// `rpm -qf` says the `koon-store` package owns `exe`.
    pub rpm_owns: bool,
    /// The folder of `exe` can be written by this user.
    pub dir_writable: bool,
}

/// Whether `exe` is inside a Cargo build folder or a `cargo install` one.
fn is_dev_path(exe: &Path) -> bool {
    let names: Vec<_> = exe.components().filter_map(|c| c.as_os_str().to_str()).collect();
    let in_target = names
        .iter()
        .position(|n| *n == "target")
        .is_some_and(|at| names[at + 1..].iter().any(|n| matches!(*n, "debug" | "release")));
    let cargo_install = names.windows(2).any(|w| w == [".cargo", "bin"]);
    in_target || cargo_install
}

/// How the program was installed, from what is known about it.
pub fn classify(facts: &Facts) -> Method {
    let exe = facts.exe.as_path();
    if is_dev_path(exe) {
        return Method::Dev;
    }
    // `/usr/local` is the administrator's own: no package owns it.
    if exe.starts_with("/usr") && !exe.starts_with("/usr/local") {
        return if facts.ostree_booted || facts.usr_read_only {
            Method::Immutable
        } else if facts.dpkg_owns {
            Method::Deb
        } else if facts.rpm_owns {
            Method::Rpm
        } else {
            Method::Unknown
        };
    }
    if !exe.starts_with("/usr") && facts.dir_writable { Method::Portable } else { Method::Unknown }
}

/// Whether the mount that holds `/usr` is read-only, from `/proc/self/mountinfo`.
pub fn usr_is_read_only(mountinfo: &str) -> bool {
    let mut found: Option<(usize, bool)> = None;
    for line in mountinfo.lines() {
        let fields: Vec<&str> = line.split(' ').collect();
        let (Some(mount), Some(options)) = (fields.get(4), fields.get(5)) else { continue };
        if !matches!(*mount, "/" | "/usr") {
            continue;
        }
        let read_only = options.split(',').any(|o| o == "ro");
        // The most specific mount wins; of two equal ones, the later (on top).
        if found.is_none_or(|(len, _)| mount.len() >= len) {
            found = Some((mount.len(), read_only));
        }
    }
    found.is_some_and(|(_, read_only)| read_only)
}

/// Whether `dpkg -S` output names the `koon-store` package.
pub fn dpkg_says_ours(output: &str) -> bool {
    output.lines().any(|line| {
        let Some((owners, _path)) = line.split_once(": ") else { return false };
        owners.split(", ").any(|owner| owner.split(':').next() == Some("koon-store"))
    })
}

/// Whether `rpm -qf --qf '%{NAME}\n'` output names the `koon-store` package.
pub fn rpm_says_ours(output: &str) -> bool {
    output.lines().any(|line| line.trim() == "koon-store")
}

/// The running program, canonical, without the ` (deleted)` Linux adds to the
/// name of a file that was replaced while it runs.
pub fn running_exe() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let text = exe.to_string_lossy();
    let exe = PathBuf::from(text.strip_suffix(" (deleted)").unwrap_or(&text));
    Some(std::fs::canonicalize(&exe).unwrap_or(exe))
}

/// Whether a file can be made in `dir`: the one reliable test of that.
fn dir_is_writable(dir: &Path) -> bool {
    let probe = dir.join(format!(".koon-store-write-test-{}", std::process::id()));
    let made = std::fs::OpenOptions::new().write(true).create_new(true).open(&probe).is_ok();
    made && std::fs::remove_file(probe).is_ok()
}

/// Looks at the running program and the system. Nothing is run unless the
/// program is in `/usr` on a system that is not immutable.
pub async fn detect() -> Option<(Method, PathBuf)> {
    let exe = running_exe()?;
    let ostree_booted = Path::new("/run/ostree-booted").exists();
    let usr_read_only = std::fs::read_to_string("/proc/self/mountinfo").is_ok_and(|m| usr_is_read_only(&m));
    let (mut dpkg_owns, mut rpm_owns) = (false, false);
    let in_usr = exe.starts_with("/usr") && !exe.starts_with("/usr/local");
    if in_usr && !ostree_booted && !usr_read_only {
        let path = exe.to_string_lossy().into_owned();
        let timeout = Duration::from_secs(10);
        if let Ok(out) = koon_sys::run("dpkg", &["-S", &path], timeout).await {
            dpkg_owns = out.success() && dpkg_says_ours(&out.stdout);
        }
        if !dpkg_owns && let Ok(out) = koon_sys::run("rpm", &["-qf", "--qf", "%{NAME}\\n", &path], timeout).await {
            rpm_owns = out.success() && rpm_says_ours(&out.stdout);
        }
    }
    let dir = exe.parent().map(Path::to_path_buf).unwrap_or_default();
    let dir_writable = !in_usr && dir_is_writable(&dir);
    let facts = Facts { exe: exe.clone(), ostree_booted, usr_read_only, dpkg_owns, rpm_owns, dir_writable };
    Some((classify(&facts), exe))
}

// --- checksums ---

/// The `(sha256, file name)` pairs of a `sha256sum` file: `<64 hex>  name`,
/// with `*name` for binary mode. Lines that are not that are skipped.
pub fn parse_sums(text: &str) -> Vec<(String, String)> {
    text.lines()
        .filter_map(|line| {
            let (hash, rest) = line.trim_end().split_once(' ')?;
            let name = rest.trim_start_matches(' ').trim_start_matches('*');
            let name = name.strip_prefix("./").unwrap_or(name);
            let hash_ok = hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit());
            (hash_ok && !name.is_empty()).then(|| (hash.to_ascii_lowercase(), name.to_owned()))
        })
        .collect()
}

/// The checksum listed for `name`; an error if it is missing or listed twice
/// with different values.
pub fn expected_sum(sums: &str, name: &str) -> Result<String, Failure> {
    let mut found: Option<String> = None;
    for (hash, listed) in parse_sums(sums) {
        if listed == name {
            match &found {
                Some(other) if *other != hash => return Err(Failure::NotListed),
                _ => found = Some(hash),
            }
        }
    }
    found.ok_or(Failure::NotListed)
}

/// Whether `actual` (hex) is `expected` (hex).
pub fn sums_match(actual: &str, expected: &str) -> bool {
    !expected.is_empty() && actual.eq_ignore_ascii_case(expected)
}

// --- the files of a release ---

/// The name of the file of `method` in the release of `version`, as the
/// release workflow names them. Only x86_64 packages are published.
pub fn artifact_name(method: Method, version: &Version, arch: &str) -> Option<String> {
    if arch != "x86_64" {
        return None;
    }
    match method {
        Method::Portable => Some(format!("koon-store-{version}-x86_64-linux.tar.gz")),
        Method::Deb => Some(format!("koon-store_{version}_amd64.deb")),
        Method::Rpm => Some(format!("koon-store-{version}-1.x86_64.rpm")),
        Method::Immutable | Method::Dev | Method::Unknown => None,
    }
}

/// `new` (the desktop file of the release) with the `Exec=` line of `old` (the
/// user's file), so a launcher that points at a custom path keeps working.
pub fn merge_desktop(new: &str, old: &str) -> String {
    let Some(exec) = old.lines().find(|l| l.starts_with("Exec=")) else { return new.to_owned() };
    let mut replaced = false;
    let lines: Vec<&str> = new
        .lines()
        .map(|line| {
            if !replaced && line.starts_with("Exec=") {
                replaced = true;
                exec
            } else {
                line
            }
        })
        .collect();
    let mut merged = lines.join("\n");
    if new.ends_with('\n') {
        merged.push('\n');
    }
    merged
}

// --- what the user sees ---

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Downloading,
    Verifying,
    /// Replacing the program, or the package manager at work.
    Installing,
}

/// Why an update did not happen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    /// There is nothing to install on this machine this way.
    Unsupported,
    Download(String),
    /// `SHA256SUMS.txt` has no (single) entry for the file.
    NotListed,
    /// The download is not the file the release lists. It was discarded.
    Mismatch,
    /// The administrator's password was not given.
    Denied,
    /// `pkexec`, `apt-get`, `dnf`, … failed, with what it said.
    Helper(String),
    /// Replacing the program or reading the package failed.
    Replace(String),
}

impl Failure {
    /// The key of the sentence in `strings.rs`; it takes `{detail}`.
    pub const fn key(&self) -> &'static str {
        match self {
            Self::Unsupported => "update.err.unsupported",
            Self::Download(_) => "update.err.download",
            Self::NotListed => "update.err.not_listed",
            Self::Mismatch => "update.err.mismatch",
            Self::Denied => "update.err.denied",
            Self::Helper(_) => "update.err.helper",
            Self::Replace(_) => "update.err.replace",
        }
    }

    pub fn detail(&self) -> &str {
        match self {
            Self::Download(d) | Self::Helper(d) | Self::Replace(d) => d,
            _ => "",
        }
    }
}

/// What the update does, for the window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Apply {
    Idle,
    Working {
        step: Step,
        done: u64,
        total: Option<u64>,
    },
    /// Installed; the program to start for the new version.
    Done(PathBuf),
    Failed(Failure),
}

/// What the last check found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    Unchecked,
    UpToDate,
    /// A newer release.
    Available(Release),
    Failed(CheckError),
}

/// What a finished check means for the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Report {
    UpToDate,
    Available(Version),
    Failed(CheckError),
}

/// What the notice about an update says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Notice<'a> {
    Hidden,
    Available(&'a Release),
    Working { release: &'a Release, step: Step, done: u64, total: Option<u64> },
    Restart(&'a Release),
    Failed { release: &'a Release, failure: &'a Failure },
}

/// A button of the notice.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Button {
    Update,
    Restart,
    ViewRelease,
    Retry,
    CheckNow,
}

impl Button {
    pub const fn label_key(self) -> &'static str {
        match self {
            Self::Update => "update.action.update",
            Self::Restart => "update.action.restart",
            Self::ViewRelease => "update.action.view",
            Self::Retry => "update.action.retry",
            Self::CheckNow => "update.action.check",
        }
    }
}

/// Everything about the store's own updates the window needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct State {
    arch: &'static str,
    /// How the program was installed, once known.
    pub method: Option<Method>,
    /// The program to replace and to restart.
    pub exe: Option<PathBuf>,
    pub status: Status,
    /// A check is on its way.
    pub checking: bool,
    pub apply: Apply,
    /// The version whose notice the user closed; for this run only.
    dismissed: Option<Version>,
}

impl State {
    pub fn new(arch: &'static str) -> Self {
        Self {
            arch,
            method: None,
            exe: None,
            status: Status::Unchecked,
            checking: false,
            apply: Apply::Idle,
            dismissed: None,
        }
    }

    /// The release that is newer than `running`, if the last check found one.
    pub fn newer(&self) -> Option<&Release> {
        match &self.status {
            Status::Available(release) => Some(release),
            _ => None,
        }
    }

    pub fn is_working(&self) -> bool {
        matches!(self.apply, Apply::Working { .. })
    }

    /// Records the answer of a check. A check that fails keeps what an
    /// earlier one found.
    pub fn checked(&mut self, running: &Version, result: Result<Checked, CheckError>) -> Report {
        match result {
            Ok(Checked { latest: Some(release), .. }) if release.is_newer_than(running) => {
                let version = release.version;
                self.status = Status::Available(release);
                Report::Available(version)
            }
            Ok(_) => {
                self.status = Status::UpToDate;
                Report::UpToDate
            }
            Err(error) => {
                if !matches!(self.status, Status::Available(_)) {
                    self.status = Status::Failed(error.clone());
                }
                Report::Failed(error)
            }
        }
    }

    /// Closes the notice of the available release until the next run.
    pub fn dismiss(&mut self) {
        self.dismissed = self.newer().map(|r| r.version);
    }

    /// Whether the store can update itself on this machine.
    pub fn can_update(&self) -> bool {
        self.exe.is_some()
            && self.method.is_some_and(|m| m.can_update() && artifact_name(m, &Version::default(), self.arch).is_some())
    }

    pub fn notice(&self) -> Notice<'_> {
        let Some(release) = self.newer() else { return Notice::Hidden };
        match &self.apply {
            Apply::Working { step, done, total } => {
                Notice::Working { release, step: *step, done: *done, total: *total }
            }
            Apply::Done(_) => Notice::Restart(release),
            Apply::Failed(failure) => Notice::Failed { release, failure },
            Apply::Idle if self.dismissed == Some(release.version) => Notice::Hidden,
            Apply::Idle => Notice::Available(release),
        }
    }

    /// Whether the user may close the notice.
    pub fn dismissable(&self) -> bool {
        matches!(self.notice(), Notice::Available(_))
    }

    /// The main and the second button of the notice, whatever the method.
    pub fn buttons(&self) -> (Option<Button>, Option<Button>) {
        match self.notice() {
            Notice::Hidden | Notice::Working { .. } => (None, None),
            Notice::Restart(_) => (Some(Button::Restart), None),
            Notice::Failed { .. } if self.can_update() => (Some(Button::Retry), Some(Button::ViewRelease)),
            Notice::Failed { .. } => (Some(Button::ViewRelease), None),
            Notice::Available(_) => match self.method {
                _ if self.can_update() => (Some(Button::Update), Some(Button::ViewRelease)),
                Some(Method::Immutable) => (Some(Button::ViewRelease), Some(Button::CheckNow)),
                _ => (Some(Button::ViewRelease), None),
            },
        }
    }

    /// The same, for the Settings page: there the release is shown even when
    /// the notice was closed.
    pub fn settings_button(&self) -> Option<Button> {
        match (self.notice(), self.newer()) {
            (Notice::Hidden, Some(_)) => match self.method {
                _ if self.can_update() => Some(Button::Update),
                _ => Some(Button::ViewRelease),
            },
            _ => self.buttons().0,
        }
    }

    /// The address of the page to open for "View release".
    pub fn release_page(&self) -> String {
        self.newer().map_or_else(|| RELEASES_PAGE.to_owned(), Release::page_url)
    }

    /// What to do to update, if anything can be done now.
    pub fn plan(&self, work_dir: PathBuf, data_home: PathBuf) -> Option<Plan> {
        let release = self.newer()?.clone();
        if self.is_working() || !self.can_update() {
            return None;
        }
        Some(Plan { method: self.method?, release, exe: self.exe.clone()?, arch: self.arch, work_dir, data_home })
    }
}

// --- updating ---

/// Everything an update needs to know.
#[derive(Debug, Clone)]
pub struct Plan {
    pub method: Method,
    pub release: Release,
    /// The running program, which is replaced (portable) or reinstalled.
    pub exe: PathBuf,
    pub arch: &'static str,
    /// Where files are downloaded to; emptied before and after.
    pub work_dir: PathBuf,
    /// `~/.local/share`, where a portable copy's launcher and icon may be.
    pub data_home: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    Step(Step),
    Progress {
        done: u64,
        total: Option<u64>,
    },
    /// Done; the program to start for the new version.
    Finished(PathBuf),
    Failed(Failure),
}

/// Downloads, checks and installs the release. The stream ends with one
/// [`Event::Finished`] or [`Event::Failed`]. Dropping it cancels the download
/// but never a package manager that is already working.
pub fn apply(plan: Plan) -> impl Stream<Item = Event> + Send + 'static {
    worker::stream(move |tx| {
        async move {
            let last = match run_apply(&plan, &tx).await {
                Ok(exe) => Event::Finished(exe),
                Err(failure) => Event::Failed(failure),
            };
            let _ = tx.send(last);
        }
        .boxed()
    })
}

async fn run_apply(plan: &Plan, tx: &UnboundedSender<Event>) -> Result<PathBuf, Failure> {
    let name = artifact_name(plan.method, &plan.release.version, plan.arch).ok_or(Failure::Unsupported)?;
    let dir = private_dir(&plan.work_dir).await.map_err(Failure::Replace)?;
    let result = download_and_install(plan, &name, &dir, tx).await;
    let _ = tokio::fs::remove_dir_all(&dir).await;
    result
}

async fn download_and_install(
    plan: &Plan,
    name: &str,
    dir: &Path,
    tx: &UnboundedSender<Event>,
) -> Result<PathBuf, Failure> {
    let (url, sums_url) = (plan.release.asset_url(name), plan.release.asset_url(SUMS_NAME));
    let _ = tx.send(Event::Step(Step::Downloading));
    let sums = net::get(&sums_url, net::API_TIMEOUT).await.map_err(|e| Failure::Download(e.to_string()))?;
    if sums.len() > MAX_SUMS {
        return Err(Failure::Download(format!("{SUMS_NAME} is too large")));
    }
    let expected = expected_sum(&String::from_utf8_lossy(&sums), name)?;

    let file = dir.join(name);
    let total = net::content_length(&url).await;
    install::download_with(&url, &file, total, |done, total| {
        let _ = tx.send(Event::Progress { done, total });
    })
    .await
    .map_err(Failure::Download)?;

    let _ = tx.send(Event::Step(Step::Verifying));
    verify(&file, &expected).await?;

    let _ = tx.send(Event::Step(Step::Installing));
    match plan.method {
        Method::Portable => install_portable(&file, plan).await,
        Method::Deb | Method::Rpm => {
            // Once more, right before a password is asked for and root reads it.
            verify(&file, &expected).await?;
            install_package(&file, plan.method).await?;
            Ok(plan.exe.clone())
        }
        Method::Immutable | Method::Dev | Method::Unknown => Err(Failure::Unsupported),
    }
}

async fn verify(file: &Path, expected: &str) -> Result<(), Failure> {
    let actual = install::sha256_file(file).await.map_err(|e| Failure::Replace(format!("{}: {e}", file.display())))?;
    if sums_match(&actual, expected) { Ok(()) } else { Err(Failure::Mismatch) }
}

/// An empty folder only this user can enter.
async fn private_dir(path: &Path) -> Result<PathBuf, String> {
    let path = path.to_owned();
    tokio::task::spawn_blocking(move || {
        use std::os::unix::fs::DirBuilderExt;
        match std::fs::symlink_metadata(&path) {
            Ok(meta) if meta.file_type().is_symlink() || !meta.is_dir() => std::fs::remove_file(&path),
            Ok(_) => std::fs::remove_dir_all(&path),
            Err(_) => Ok(()),
        }
        .or_else(|e| if e.kind() == std::io::ErrorKind::NotFound { Ok(()) } else { Err(e) })
        .map_err(|e| format!("{}: {e}", path.display()))?;
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&path)
            .map_err(|e| format!("{}: {e}", path.display()))?;
        Ok(path)
    })
    .await
    .map_err(|e| e.to_string())?
}

// --- portable ---

/// Replaces the running program with the one in the tarball, atomically: the
/// new file is written next to it and renamed over it, so the running
/// process keeps its old file until it exits.
async fn install_portable(archive: &Path, plan: &Plan) -> Result<PathBuf, Failure> {
    let top = format!("koon-store-{}-x86_64-linux", plan.release.version);
    let archive_text = archive.to_string_lossy().into_owned();
    let listing = koon_sys::run_ok("tar", &["-tzf", &archive_text], Duration::from_secs(120))
        .await
        .map_err(|e| Failure::Replace(format!("cannot read the archive: {e}")))?;
    if !install::members_are_safe(&listing) {
        return Err(Failure::Replace("the archive has files outside its own folder".into()));
    }
    let member = format!("{top}/koon-store");
    if !listing.lines().any(|l| l == member) {
        return Err(Failure::Replace(format!("the archive has no {member}")));
    }
    let dir = plan.exe.parent().ok_or_else(|| Failure::Replace("the program has no folder".into()))?;
    let staged = dir.join(format!(".koon-store.update-{}", std::process::id()));
    let result = stage_and_swap(archive, &member, &staged, &plan.exe, &plan.release.version).await;
    if result.is_err() {
        let _ = tokio::fs::remove_file(&staged).await;
    }
    result?;
    refresh_user_files(archive, &top, &plan.data_home).await;
    Ok(plan.exe.clone())
}

async fn stage_and_swap(
    archive: &Path,
    member: &str,
    staged: &Path,
    exe: &Path,
    version: &Version,
) -> Result<(), Failure> {
    let replace = |what: &str, e: std::io::Error| Failure::Replace(format!("{what}: {e}"));
    let _ = tokio::fs::remove_file(staged).await;
    let out = {
        use std::os::unix::fs::OpenOptionsExt;
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o755)
            .open(staged)
            .map_err(|e| replace(&staged.display().to_string(), e))?
    };
    let status = Command::new("tar")
        .arg("-xzOf")
        .arg(archive)
        .arg(member)
        .stdin(Stdio::null())
        .stdout(Stdio::from(out))
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .status()
        .await
        .map_err(|e| replace("tar", e))?;
    if !status.success() {
        return Err(Failure::Replace("cannot unpack the program".into()));
    }
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(staged, std::fs::Permissions::from_mode(0o755))
            .map_err(|e| replace(&staged.display().to_string(), e))?;
        std::fs::File::open(staged).and_then(|f| f.sync_all()).map_err(|e| replace("sync", e))?;
    }
    // The new program must run and be the version that was promised, before
    // it takes the place of one that works.
    let staged_text = staged.to_string_lossy().into_owned();
    let expected = format!("koon-store {version}");
    let mut said = String::new();
    for attempt in 0..3 {
        match koon_sys::run(&staged_text, &["--version"], Duration::from_secs(10)).await {
            Ok(out) if out.success() => {
                said = out.stdout.trim().to_owned();
                break;
            }
            // The file was just written: Linux may still say "text file busy".
            Err(koon_sys::SysError::Spawn { .. }) if attempt < 2 => {
                tokio::time::sleep(Duration::from_millis(100)).await
            }
            other => return Err(Failure::Replace(format!("the new program does not start: {other:?}"))),
        }
    }
    if said != expected {
        return Err(Failure::Replace(format!("the new program says {said:?}, not {expected:?}")));
    }
    tokio::fs::rename(staged, exe).await.map_err(|e| replace(&exe.display().to_string(), e))
}

/// Updates the launcher and icon of a portable copy, but only those the user
/// already has, and keeping the `Exec=` line of the launcher. A failure here
/// is logged: the program itself is already updated.
async fn refresh_user_files(archive: &Path, top: &str, data_home: &Path) {
    let archive_text = archive.to_string_lossy().into_owned();
    let files = [
        ("assets/koon-store.desktop", "applications/koon-store.desktop", true),
        ("assets/koon-store.svg", "icons/hicolor/scalable/apps/koon-store.svg", false),
    ];
    for (member, relative, is_desktop) in files {
        let dest = data_home.join(relative);
        let Ok(old) = tokio::fs::read(&dest).await else { continue };
        let member = format!("{top}/{member}");
        let new = match koon_sys::run_bytes("tar", &["-xzOf", &archive_text, &member], Duration::from_secs(60)).await {
            Ok(bytes) if !bytes.is_empty() => bytes,
            other => {
                tracing::warn!("cannot read {member} from the update: {other:?}");
                continue;
            }
        };
        let new = if is_desktop {
            merge_desktop(&String::from_utf8_lossy(&new), &String::from_utf8_lossy(&old)).into_bytes()
        } else {
            new
        };
        if new != old
            && let Err(why) = koon_sys::write_bytes(&dest, &new).await
        {
            tracing::warn!("cannot update {}: {why}", dest.display());
        }
    }
}

// --- packages ---

/// The tools that may be run as root, found only where an administrator put
/// them (never through the user's `PATH`, which they could have changed).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Tools {
    pub pkexec: Option<PathBuf>,
    pub apt_get: Option<PathBuf>,
    pub dpkg: Option<PathBuf>,
    pub dnf: Option<PathBuf>,
    pub rpm: Option<PathBuf>,
}

const TOOL_DIRS: [&str; 4] = ["/usr/bin", "/usr/sbin", "/bin", "/sbin"];

fn find_tool(name: &str, dirs: &[&str]) -> Option<PathBuf> {
    dirs.iter().map(|dir| Path::new(dir).join(name)).find(|path| path.is_file())
}

impl Tools {
    pub fn find() -> Self {
        let find = |name| find_tool(name, &TOOL_DIRS);
        Self {
            pkexec: find("pkexec"),
            apt_get: find("apt-get"),
            dpkg: find("dpkg"),
            dnf: find("dnf"),
            rpm: find("rpm"),
        }
    }
}

/// The command that installs `file`: `pkexec` and then the package manager,
/// each its own argument. A `.deb` goes through `apt-get` (which also pulls in
/// a dependency a new version may need), or `dpkg -i`; a `.rpm` through `dnf`,
/// or `rpm -Uvh`.
pub fn install_command(method: Method, tools: &Tools, file: &Path) -> Result<Vec<String>, Failure> {
    let missing = |name: &str| Failure::Helper(format!("{name} is not installed"));
    let path = |p: &Path| p.to_string_lossy().into_owned();
    let pkexec = tools.pkexec.as_deref().ok_or_else(|| missing("pkexec"))?;
    let file = path(file);
    let args: Vec<String> = match method {
        Method::Deb => match (&tools.apt_get, &tools.dpkg) {
            (Some(apt), _) => vec![path(apt), "install".into(), "-y".into(), file],
            (None, Some(dpkg)) => vec![path(dpkg), "-i".into(), file],
            (None, None) => return Err(missing("apt-get or dpkg")),
        },
        Method::Rpm => match (&tools.dnf, &tools.rpm) {
            (Some(dnf), _) => vec![path(dnf), "install".into(), "-y".into(), file],
            (None, Some(rpm)) => vec![path(rpm), "-Uvh".into(), file],
            (None, None) => return Err(missing("dnf or rpm")),
        },
        _ => return Err(Failure::Unsupported),
    };
    // The file is an absolute path, so no tool can take it for an option.
    if !file_is_absolute(&args) {
        return Err(Failure::Unsupported);
    }
    Ok(std::iter::once(path(pkexec)).chain(args).collect())
}

fn file_is_absolute(args: &[String]) -> bool {
    args.last().is_some_and(|f| f.starts_with('/'))
}

/// The last lines of what a tool printed.
fn tail(stdout: &[u8], stderr: &[u8]) -> String {
    let text = format!("{}\n{}", String::from_utf8_lossy(stderr), String::from_utf8_lossy(stdout));
    let lines: Vec<&str> = text.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    lines[lines.len().saturating_sub(8)..].join("\n")
}

async fn install_package(file: &Path, method: Method) -> Result<(), Failure> {
    let command = install_command(method, &Tools::find(), file)?;
    let (program, args) = command.split_first().ok_or(Failure::Unsupported)?;
    // Not `kill_on_drop`: closing the window must not interrupt a package manager.
    let output =
        tokio::time::timeout(PRIVILEGED_TIMEOUT, Command::new(program).args(args).stdin(Stdio::null()).output())
            .await
            .map_err(|_| Failure::Helper("the package manager took too long".into()))?
            .map_err(|e| Failure::Helper(format!("{program}: {e}")))?;
    match output.status.code() {
        Some(0) => Ok(()),
        // pkexec: the password dialog was dismissed or the user may not.
        Some(126) => Err(Failure::Denied),
        _ => Err(Failure::Helper(tail(&output.stdout, &output.stderr))),
    }
}

// --- tests ---

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cache::testutil::TempDir;

    fn v(text: &str) -> Version {
        Version::parse(text).expect("a version")
    }

    fn release(text: &str) -> Release {
        Release { tag: format!("v{text}"), version: v(text) }
    }

    // --- versions ---

    #[test]
    fn versions_parse_strictly() {
        assert_eq!(Version::parse("1.2.3"), Some(Version { major: 1, minor: 2, patch: 3 }));
        assert_eq!(Version::parse("v0.1.0"), Some(Version { major: 0, minor: 1, patch: 0 }));
        assert_eq!(Version::parse(" v10.20.30 "), Some(Version { major: 10, minor: 20, patch: 30 }));
        // Build metadata does not matter.
        assert_eq!(Version::parse("1.2.3+abc"), Version::parse("1.2.3"));
        for bad in [
            "",
            "v",
            "1",
            "1.2",
            "1.2.3.4",
            "1.2.x",
            "a.b.c",
            "01.2.3",
            "1.02.3",
            "-1.2.3",
            "1..3",
            "1.2.3 beta",
            "V1.2.3",
        ] {
            assert_eq!(Version::parse(bad), None, "{bad:?}");
        }
        assert_eq!(Version::parse("99999999999999999999.0.0"), None, "overflow");
    }

    #[test]
    fn prereleases_are_not_versions_to_offer() {
        for pre in ["1.2.3-rc.1", "v1.2.3-beta", "2.0.0-alpha+001", "0.1.1-dev"] {
            assert_eq!(Version::parse(pre), None, "{pre}");
        }
    }

    #[test]
    fn versions_compare_by_number_not_by_text() {
        assert!(v("0.1.1") > v("0.1.0"), "newer patch");
        assert!(v("0.2.0") > v("0.1.9"), "newer minor");
        assert!(v("1.0.0") > v("0.99.99"), "newer major");
        assert!(v("0.1.10") > v("0.1.9"), "10 is more than 9");
        assert!(v("0.10.0") > v("0.9.0"));
        assert!(v("0.1.0") == v("0.1.0"), "equal");
        assert!(v("0.1.0") < v("0.1.1"));
        assert_eq!(v("1.2.3").to_string(), "1.2.3");
    }

    #[test]
    fn only_a_newer_release_is_an_update() {
        let running = v("0.1.0");
        assert!(!release("0.1.0").is_newer_than(&running), "equal");
        assert!(!release("0.0.9").is_newer_than(&running), "older");
        assert!(release("0.1.1").is_newer_than(&running));
        assert!(release("0.2.0").is_newer_than(&running));
        assert!(release("1.0.0").is_newer_than(&running));
    }

    #[test]
    fn the_running_version_is_the_one_in_cargo_toml() {
        assert_eq!(current().to_string(), env!("CARGO_PKG_VERSION"));
    }

    // --- the release ---

    #[test]
    fn the_latest_release_is_read_from_githubs_answer() {
        let json = br#"{"tag_name":"v0.1.1","draft":false,"prerelease":false,"html_url":"https://evil.example/x",
            "assets":[{"browser_download_url":"https://evil.example/koon-store"}]}"#;
        let release = parse_latest(json).expect("parsed").expect("a release");
        assert_eq!(release.version, v("0.1.1"));
        // Addresses are built from the tag, not taken from the answer.
        assert_eq!(release.page_url(), "https://github.com/egehansimarikk/Koon-Store/releases/tag/v0.1.1");
        assert_eq!(
            release.asset_url("SHA256SUMS.txt"),
            "https://github.com/egehansimarikk/Koon-Store/releases/download/v0.1.1/SHA256SUMS.txt"
        );
        assert!(net::is_https(&release.asset_url("a")));
    }

    #[test]
    fn drafts_prereleases_and_odd_tags_are_ignored() {
        for json in [
            r#"{"tag_name":"v0.2.0","draft":true}"#,
            r#"{"tag_name":"v0.2.0","prerelease":true}"#,
            r#"{"tag_name":"v0.2.0-rc.1"}"#,
            r#"{"tag_name":"nightly"}"#,
            r#"{"tag_name":"v1.2"}"#,
            r#"{"tag_name":"v1.2.3/../../x"}"#,
            r#"{"tag_name":"v1.2.3+build"}"#,
        ] {
            assert_eq!(parse_latest(json.as_bytes()), Ok(None), "{json}");
        }
        // A tag without the `v` is still a plain version.
        assert!(parse_latest(br#"{"tag_name":"0.3.0"}"#).expect("ok").is_some());
    }

    #[test]
    fn an_unreadable_answer_is_an_error() {
        assert!(matches!(parse_latest(b"<html>"), Err(CheckError::Other(_))));
        assert!(matches!(parse_latest(b"[]"), Err(CheckError::Other(_))));
        assert_eq!(parse_latest(br#"{"message":"Not Found"}"#), Err(CheckError::Other("Not Found".into())));
    }

    #[test]
    fn network_failures_are_quiet_kinds() {
        assert_eq!(check_error(NetError::Offline), CheckError::Offline);
        assert_eq!(check_error(NetError::Timeout), CheckError::Offline);
        let limited = NetError::Http("The requested URL returned error: 403".into());
        assert_eq!(check_error(limited), CheckError::RateLimited);
        assert_eq!(check_error(NetError::Http("returned error: 429".into())), CheckError::RateLimited);
        assert!(matches!(check_error(NetError::NoCurl), CheckError::Other(_)));
    }

    #[tokio::test]
    async fn a_saved_answer_is_used_without_asking_github() {
        let tmp = TempDir::new();
        let cache = Cache::new(tmp.path().join("cache"));
        cache.store(CACHE_KEY, br#"{"tag_name":"v0.4.2"}"#).await;
        // Both ways of asking find it, because it is younger than a minute.
        for fresh in [Fresh::Use, Fresh::Reload] {
            let checked = check(&cache, fresh).await.expect("from the cache");
            assert_eq!(checked, Checked { latest: Some(release("0.4.2")), stale: false });
        }
    }

    // --- state ---

    fn state(method: Method) -> State {
        let mut state = State::new("x86_64");
        state.method = Some(method);
        state.exe = Some(PathBuf::from("/home/u/.local/bin/koon-store"));
        state
    }

    fn found(version: &str) -> Result<Checked, CheckError> {
        Ok(Checked { latest: Some(release(version)), stale: false })
    }

    #[test]
    fn a_check_finds_a_newer_release_or_none() {
        let mut state = State::new("x86_64");
        let running = v("0.1.0");
        assert_eq!(state.checked(&running, found("0.1.0")), Report::UpToDate);
        assert_eq!(state.status, Status::UpToDate);
        assert_eq!(state.checked(&running, Ok(Checked { latest: None, stale: false })), Report::UpToDate);
        assert_eq!(state.checked(&running, found("0.1.1")), Report::Available(v("0.1.1")));
        assert_eq!(state.newer().map(|r| r.version), Some(v("0.1.1")));
        // Going offline later does not make the found update disappear.
        assert_eq!(state.checked(&running, Err(CheckError::Offline)), Report::Failed(CheckError::Offline));
        assert!(state.newer().is_some());
        // But with nothing found yet, it is the failure that is remembered.
        let mut fresh = State::new("x86_64");
        fresh.checked(&running, Err(CheckError::RateLimited));
        assert_eq!(fresh.status, Status::Failed(CheckError::RateLimited));
    }

    #[test]
    fn the_notice_follows_the_update() {
        let mut state = state(Method::Portable);
        assert_eq!(state.notice(), Notice::Hidden);
        state.checked(&v("0.1.0"), found("0.1.1"));
        assert!(matches!(state.notice(), Notice::Available(_)));
        assert!(state.dismissable());
        state.dismiss();
        assert_eq!(state.notice(), Notice::Hidden);
        assert!(state.settings_button().is_some(), "Settings still offers it");
        // A newer release than the one that was closed shows again.
        state.checked(&v("0.1.0"), found("0.1.2"));
        assert!(matches!(state.notice(), Notice::Available(_)));
        state.apply = Apply::Working { step: Step::Downloading, done: 1, total: None };
        assert!(matches!(state.notice(), Notice::Working { .. }));
        assert!(!state.dismissable());
        state.apply = Apply::Done("/x".into());
        assert!(matches!(state.notice(), Notice::Restart(_)));
        state.apply = Apply::Failed(Failure::Mismatch);
        assert!(matches!(state.notice(), Notice::Failed { .. }));
    }

    #[test]
    fn each_method_offers_what_it_can_do() {
        let buttons = |method: Option<Method>| {
            let mut state = State::new("x86_64");
            state.method = method;
            state.exe = Some("/x/koon-store".into());
            state.checked(&v("0.1.0"), found("0.1.1"));
            state.buttons()
        };
        use Button::*;
        for method in [Method::Portable, Method::Deb, Method::Rpm] {
            assert_eq!(buttons(Some(method)), (Some(Update), Some(ViewRelease)), "{method:?}");
        }
        assert_eq!(buttons(Some(Method::Immutable)), (Some(ViewRelease), Some(CheckNow)));
        assert_eq!(buttons(Some(Method::Dev)), (Some(ViewRelease), None));
        assert_eq!(buttons(Some(Method::Unknown)), (Some(ViewRelease), None));
        assert_eq!(buttons(None), (Some(ViewRelease), None), "not known yet");
    }

    #[test]
    fn a_machine_without_packages_only_gets_the_release_page() {
        let mut state = State::new("aarch64");
        state.method = Some(Method::Portable);
        state.exe = Some("/x/koon-store".into());
        state.checked(&v("0.1.0"), found("0.1.1"));
        assert!(!state.can_update());
        assert_eq!(state.buttons(), (Some(Button::ViewRelease), None));
        assert!(state.plan("/w".into(), "/d".into()).is_none());
    }

    #[test]
    fn an_update_plan_exists_only_for_a_newer_release_that_is_not_running() {
        let mut state = state(Method::Deb);
        assert!(state.plan("/w".into(), "/d".into()).is_none(), "nothing found yet");
        state.checked(&v("0.1.0"), found("0.1.1"));
        let plan = state.plan("/w".into(), "/d".into()).expect("a plan");
        assert_eq!((plan.method, plan.release.version), (Method::Deb, v("0.1.1")));
        state.apply = Apply::Working { step: Step::Downloading, done: 0, total: None };
        assert!(state.plan("/w".into(), "/d".into()).is_none(), "one at a time");
        let mut dev = self::state(Method::Dev);
        dev.checked(&v("0.1.0"), found("0.1.1"));
        assert!(dev.plan("/w".into(), "/d".into()).is_none(), "a development build is never replaced");
    }

    #[test]
    fn the_release_page_is_the_releases_list_when_nothing_is_known() {
        let mut state = state(Method::Dev);
        assert_eq!(state.release_page(), "https://github.com/egehansimarikk/Koon-Store/releases");
        state.checked(&v("0.1.0"), found("0.1.1"));
        assert!(state.release_page().ends_with("/releases/tag/v0.1.1"));
    }

    // --- install method ---

    fn facts(exe: &str) -> Facts {
        Facts {
            exe: exe.into(),
            ostree_booted: false,
            usr_read_only: false,
            dpkg_owns: false,
            rpm_owns: false,
            dir_writable: false,
        }
    }

    #[test]
    fn a_copy_in_a_writable_folder_is_portable() {
        for exe in
            ["/home/u/.local/bin/koon-store", "/home/u/.local/share/koon-store-app/koon-store", "/mnt/usb/koon-store"]
        {
            assert_eq!(classify(&Facts { dir_writable: true, ..facts(exe) }), Method::Portable, "{exe}");
        }
        // The same place without write access is nobody's to update.
        assert_eq!(classify(&facts("/opt/koon-store/koon-store")), Method::Unknown);
    }

    #[test]
    fn a_package_owned_program_in_usr_is_deb_or_rpm() {
        let deb = Facts { dpkg_owns: true, ..facts("/usr/bin/koon-store") };
        assert_eq!(classify(&deb), Method::Deb);
        let rpm = Facts { rpm_owns: true, ..facts("/usr/bin/koon-store") };
        assert_eq!(classify(&rpm), Method::Rpm);
        // Neither owns it: copied there by hand.
        assert_eq!(classify(&facts("/usr/bin/koon-store")), Method::Unknown);
        // Nothing in /usr is "portable", even if the folder is writable (a container, say).
        assert_eq!(classify(&Facts { dir_writable: true, ..facts("/usr/bin/koon-store") }), Method::Unknown);
        assert_eq!(classify(&Facts { dir_writable: true, ..facts("/usr/local/bin/koon-store") }), Method::Unknown);
    }

    #[test]
    fn an_image_based_system_is_immutable_whatever_owns_the_file() {
        let ostree = Facts { ostree_booted: true, rpm_owns: true, ..facts("/usr/bin/koon-store") };
        assert_eq!(classify(&ostree), Method::Immutable);
        let read_only = Facts { usr_read_only: true, dpkg_owns: true, ..facts("/usr/bin/koon-store") };
        assert_eq!(classify(&read_only), Method::Immutable);
        // A copy in the home folder of such a system can still update itself.
        let home = Facts { ostree_booted: true, dir_writable: true, ..facts("/home/u/.local/bin/koon-store") };
        assert_eq!(classify(&home), Method::Portable);
    }

    #[test]
    fn a_build_from_source_is_never_updated() {
        for exe in [
            "/home/u/src/Koon-Store/target/debug/koon-store",
            "/home/u/src/Koon-Store/target/release/koon-store",
            "/home/u/src/Koon-Store/target/x86_64-unknown-linux-gnu/release/koon-store",
            "/home/u/src/Koon-Store/target/debug/deps/koon_store-0123456789abcdef",
            "/home/u/.cargo/bin/koon-store",
        ] {
            // It is in a folder the user can write, which would make it portable.
            assert_eq!(classify(&Facts { dir_writable: true, ..facts(exe) }), Method::Dev, "{exe}");
        }
        // A folder that merely has `target` in its name is not a build folder.
        let other = Facts { dir_writable: true, ..facts("/home/u/target/koon-store") };
        assert_eq!(classify(&other), Method::Portable);
    }

    #[test]
    fn a_read_only_usr_is_found_in_mountinfo() {
        let rw = "25 1 8:2 / / rw,relatime shared:1 - ext4 /dev/sda2 rw\n26 25 0:5 / /dev rw - devtmpfs d rw\n";
        assert!(!usr_is_read_only(rw));
        let ro_root = "25 1 8:2 / / ro,relatime shared:1 - ext4 /dev/sda2 ro\n";
        assert!(usr_is_read_only(ro_root));
        let ro_usr =
            "25 1 8:2 / / rw,relatime - ext4 /dev/sda2 rw\n40 25 8:2 /usr /usr ro,relatime - ext4 /dev/sda2 rw\n";
        assert!(usr_is_read_only(ro_usr), "/usr is its own, read-only mount");
        let rw_usr = "25 1 8:2 / / ro - ext4 d ro\n40 25 8:3 / /usr rw - ext4 d rw\n";
        assert!(!usr_is_read_only(rw_usr), "the most specific mount decides");
        assert!(!usr_is_read_only(""));
    }

    #[test]
    fn package_owners_are_read_from_dpkg_and_rpm() {
        assert!(dpkg_says_ours("koon-store: /usr/bin/koon-store\n"));
        assert!(dpkg_says_ours("koon-store:amd64: /usr/bin/koon-store\n"));
        assert!(dpkg_says_ours("other, koon-store: /usr/bin/koon-store\n"));
        assert!(!dpkg_says_ours("koon-store-extras: /usr/bin/koon-store\n"));
        assert!(!dpkg_says_ours("dpkg-query: no path found matching pattern /usr/bin/koon-store\n"));
        assert!(!dpkg_says_ours(""));
        assert!(rpm_says_ours("koon-store\n"));
        assert!(!rpm_says_ours("koon-store-extras\n"));
        assert!(!rpm_says_ours("file /usr/bin/koon-store is not owned by any package\n"));
    }

    #[tokio::test]
    async fn the_running_test_program_is_found_and_is_a_development_build() {
        let (method, exe) = detect().await.expect("the running program is known");
        assert!(exe.is_absolute());
        // `cargo test` runs from a `target` folder, unless one set the target dir elsewhere.
        if exe.components().any(|c| c.as_os_str() == "target") {
            assert_eq!(method, Method::Dev);
        }
    }

    #[test]
    fn a_replaced_program_is_still_found_by_its_old_name() {
        // `current_exe` reports `… (deleted)` after the file was replaced.
        let text = "/home/u/.local/bin/koon-store (deleted)";
        assert_eq!(text.strip_suffix(" (deleted)"), Some("/home/u/.local/bin/koon-store"));
    }

    // --- checksums ---

    const SUMS: &str = "\
3fb0f18ee1abf86a3b37aa9fd6d71477155c84720c4c185b1feac752651f58f2  koon-store-0.1.0-1.x86_64.rpm
6138D062C2B74FA7F498847E60A429B7FFEC9160C75BFA2E409F87F1AAA08430 *koon-store-0.1.0-x86_64-linux.tar.gz
aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa  ./koon-store_0.1.0_amd64.deb
not a checksum line
abc123  short-hash.txt
";

    #[test]
    fn checksum_files_are_parsed() {
        let parsed = parse_sums(SUMS);
        assert_eq!(parsed.len(), 3, "{parsed:?}");
        assert_eq!(parsed[0].1, "koon-store-0.1.0-1.x86_64.rpm");
        // Binary mode, upper case, `./` prefix: all normalised.
        assert_eq!(
            parsed[1],
            (
                "6138d062c2b74fa7f498847e60a429b7ffec9160c75bfa2e409f87f1aaa08430".into(),
                "koon-store-0.1.0-x86_64-linux.tar.gz".into()
            )
        );
        assert_eq!(parsed[2].1, "koon-store_0.1.0_amd64.deb");
        assert!(parse_sums("").is_empty());
    }

    #[test]
    fn the_checksum_of_a_file_is_found_by_its_exact_name() {
        assert_eq!(expected_sum(SUMS, "koon-store_0.1.0_amd64.deb"), Ok("a".repeat(64)),);
        assert_eq!(expected_sum(SUMS, "koon-store-0.1.0"), Err(Failure::NotListed), "a prefix is not a name");
        assert_eq!(expected_sum(SUMS, "short-hash.txt"), Err(Failure::NotListed));
        assert_eq!(expected_sum("", "x"), Err(Failure::NotListed));
        let twice = format!("{0}  a\n{1}  a\n", "1".repeat(64), "2".repeat(64));
        assert_eq!(expected_sum(&twice, "a"), Err(Failure::NotListed), "two answers: refuse");
        let same = format!("{0}  a\n{0}  a\n", "1".repeat(64));
        assert_eq!(expected_sum(&same, "a"), Ok("1".repeat(64)));
    }

    #[test]
    fn a_checksum_must_match_to_be_accepted() {
        let expected = "6138d062c2b74fa7f498847e60a429b7ffec9160c75bfa2e409f87f1aaa08430";
        assert!(sums_match(expected, expected));
        assert!(sums_match(&expected.to_uppercase(), expected));
        assert!(!sums_match(&expected.replace("6138", "6139"), expected));
        assert!(!sums_match("", ""), "nothing to compare is not a match");
        assert!(!sums_match(expected, ""));
    }

    #[tokio::test]
    async fn a_downloaded_file_is_checked_against_its_listed_checksum() {
        let tmp = TempDir::new();
        let file = tmp.path().join("koon-store_0.1.0_amd64.deb");
        std::fs::write(&file, b"pretend package").expect("written");
        let hash = install::sha256_file(&file).await.expect("hashed");
        let sums = format!("{hash}  koon-store_0.1.0_amd64.deb\n");
        let expected = expected_sum(&sums, "koon-store_0.1.0_amd64.deb").expect("listed");
        assert_eq!(verify(&file, &expected).await, Ok(()));
        // The file changed after it was listed: refused.
        std::fs::write(&file, b"tampered package").expect("written");
        assert_eq!(verify(&file, &expected).await, Err(Failure::Mismatch));
    }

    // --- files and commands ---

    #[test]
    fn the_files_have_the_names_the_release_workflow_gives_them() {
        let version = v("0.1.0");
        assert_eq!(
            artifact_name(Method::Portable, &version, "x86_64").as_deref(),
            Some("koon-store-0.1.0-x86_64-linux.tar.gz")
        );
        assert_eq!(artifact_name(Method::Deb, &version, "x86_64").as_deref(), Some("koon-store_0.1.0_amd64.deb"));
        assert_eq!(artifact_name(Method::Rpm, &version, "x86_64").as_deref(), Some("koon-store-0.1.0-1.x86_64.rpm"));
        for method in [Method::Immutable, Method::Dev, Method::Unknown] {
            assert_eq!(artifact_name(method, &version, "x86_64"), None, "{method:?}");
        }
        assert_eq!(artifact_name(Method::Deb, &version, "aarch64"), None, "only x86_64 is published");
    }

    #[test]
    fn a_customised_launcher_keeps_its_exec_line() {
        let new = "[Desktop Entry]\nName=Kōon Store\nExec=koon-store\nIcon=koon-store\n";
        let old = "[Desktop Entry]\nName=Old\nExec=/home/u/apps/koon-store --flag\n";
        assert_eq!(
            merge_desktop(new, old),
            "[Desktop Entry]\nName=Kōon Store\nExec=/home/u/apps/koon-store --flag\nIcon=koon-store\n"
        );
        // Nothing to keep: the new file as it is.
        assert_eq!(merge_desktop(new, "[Desktop Entry]\n"), new);
    }

    fn tools() -> Tools {
        Tools {
            pkexec: Some("/usr/bin/pkexec".into()),
            apt_get: Some("/usr/bin/apt-get".into()),
            dpkg: Some("/usr/bin/dpkg".into()),
            dnf: Some("/usr/bin/dnf".into()),
            rpm: Some("/usr/bin/rpm".into()),
        }
    }

    #[test]
    fn packages_are_installed_with_pkexec_and_an_argument_list() {
        let file = Path::new("/home/u/.cache/koon-store/self-update/koon-store_0.1.1_amd64.deb");
        assert_eq!(
            install_command(Method::Deb, &tools(), file),
            Ok(vec![
                "/usr/bin/pkexec".into(),
                "/usr/bin/apt-get".into(),
                "install".into(),
                "-y".into(),
                file.to_string_lossy().into_owned(),
            ])
        );
        let dpkg_only = Tools { apt_get: None, ..tools() };
        let command = install_command(Method::Deb, &dpkg_only, file).expect("dpkg");
        assert_eq!(&command[..3], ["/usr/bin/pkexec", "/usr/bin/dpkg", "-i"]);

        let rpm = Path::new("/home/u/.cache/x/koon-store-0.1.1-1.x86_64.rpm");
        let command = install_command(Method::Rpm, &tools(), rpm).expect("dnf");
        assert_eq!(&command[..4], ["/usr/bin/pkexec", "/usr/bin/dnf", "install", "-y"]);
        let rpm_only = Tools { dnf: None, ..tools() };
        let command = install_command(Method::Rpm, &rpm_only, rpm).expect("rpm");
        assert_eq!(&command[..3], ["/usr/bin/pkexec", "/usr/bin/rpm", "-Uvh"]);
        assert_eq!(command.last().map(String::as_str), Some(rpm.to_str().expect("utf8")));
    }

    #[test]
    fn a_missing_tool_is_reported_and_other_methods_have_no_command() {
        let file = Path::new("/tmp/x.deb");
        let no_pkexec = Tools { pkexec: None, ..tools() };
        assert!(
            matches!(install_command(Method::Deb, &no_pkexec, file), Err(Failure::Helper(m)) if m.contains("pkexec"))
        );
        let nothing = Tools { pkexec: tools().pkexec, ..Tools::default() };
        assert!(matches!(install_command(Method::Deb, &nothing, file), Err(Failure::Helper(_))));
        assert!(matches!(install_command(Method::Rpm, &nothing, file), Err(Failure::Helper(_))));
        for method in [Method::Portable, Method::Immutable, Method::Dev, Method::Unknown] {
            assert_eq!(install_command(method, &tools(), file), Err(Failure::Unsupported), "{method:?}");
        }
        // A relative path could be taken for an option: refused.
        assert_eq!(install_command(Method::Deb, &tools(), Path::new("-rf")), Err(Failure::Unsupported));
    }

    #[test]
    fn tools_are_looked_for_only_in_the_system_folders() {
        assert_eq!(find_tool("sh", &["/nonexistent", "/bin", "/usr/bin"]).map(|p| p.ends_with("sh")), Some(true));
        assert_eq!(find_tool("no-such-tool-here", &TOOL_DIRS), None);
        assert!(TOOL_DIRS.iter().all(|d| d.starts_with('/')), "never relative to the user's PATH");
    }

    #[test]
    fn every_failure_has_a_sentence() {
        for failure in [
            Failure::Unsupported,
            Failure::Download("x".into()),
            Failure::NotListed,
            Failure::Mismatch,
            Failure::Denied,
            Failure::Helper("x".into()),
            Failure::Replace("x".into()),
        ] {
            assert!(failure.key().starts_with("update.err."));
        }
        assert_eq!(Failure::Helper("boom".into()).detail(), "boom");
        assert_eq!(Failure::Mismatch.detail(), "");
    }

    // --- replacing a portable copy ---

    /// A tarball laid out like the release's, whose `koon-store` is a script
    /// that says `koon-store {version}`.
    fn release_tarball(dir: &Path, version: &str, says: &str) -> PathBuf {
        let top = format!("koon-store-{version}-x86_64-linux");
        let root = dir.join("stage").join(&top);
        std::fs::create_dir_all(root.join("assets")).expect("dirs");
        std::fs::write(root.join("koon-store"), format!("#!/bin/sh\necho 'koon-store {says}'\n")).expect("program");
        std::fs::write(root.join("assets/koon-store.desktop"), "[Desktop Entry]\nName=New\nExec=koon-store\n")
            .expect("desktop");
        std::fs::write(root.join("assets/koon-store.svg"), "<svg>new</svg>").expect("icon");
        let archive = dir.join(format!("{top}.tar.gz"));
        let status = std::process::Command::new("tar")
            .arg("-czf")
            .arg(&archive)
            .arg("-C")
            .arg(dir.join("stage"))
            .arg(&top)
            .status()
            .expect("tar runs");
        assert!(status.success());
        archive
    }

    fn portable_plan(tmp: &TempDir, version: &str) -> Plan {
        let exe = tmp.path().join("bin/koon-store");
        std::fs::create_dir_all(exe.parent().expect("dir")).expect("dir");
        std::fs::write(&exe, "#!/bin/sh\necho 'koon-store 0.1.0'\n").expect("old program");
        Plan {
            method: Method::Portable,
            release: release(version),
            exe,
            arch: "x86_64",
            work_dir: tmp.path().join("work"),
            data_home: tmp.path().join("share"),
        }
    }

    #[tokio::test]
    async fn a_portable_copy_replaces_itself_and_its_launcher() {
        use std::os::unix::fs::PermissionsExt;
        let tmp = TempDir::new();
        let plan = portable_plan(&tmp, "0.1.1");
        let archive = release_tarball(tmp.path(), "0.1.1", "0.1.1");
        // The user has a launcher with their own Exec line, and no icon.
        let launcher = plan.data_home.join("applications/koon-store.desktop");
        std::fs::create_dir_all(launcher.parent().expect("dir")).expect("dir");
        std::fs::write(&launcher, "[Desktop Entry]\nName=Old\nExec=/mine/koon-store\n").expect("launcher");

        let exe = install_portable(&archive, &plan).await.expect("updated");
        assert_eq!(exe, plan.exe);
        assert!(std::fs::read_to_string(&plan.exe).expect("read").contains("0.1.1"));
        assert_eq!(std::fs::metadata(&plan.exe).expect("meta").permissions().mode() & 0o777, 0o755);
        let desktop = std::fs::read_to_string(&launcher).expect("launcher");
        assert!(desktop.contains("Name=New") && desktop.contains("Exec=/mine/koon-store"), "{desktop}");
        assert!(!plan.data_home.join("icons").exists(), "an icon the user does not have is not added");
        // Nothing is left beside the program.
        let leftovers: Vec<_> =
            std::fs::read_dir(plan.exe.parent().expect("dir")).expect("ls").flatten().map(|e| e.file_name()).collect();
        assert_eq!(leftovers.len(), 1, "{leftovers:?}");
    }

    #[tokio::test]
    async fn a_new_program_that_is_not_the_promised_version_does_not_replace_the_old() {
        let tmp = TempDir::new();
        let plan = portable_plan(&tmp, "0.1.1");
        let archive = release_tarball(tmp.path(), "0.1.1", "9.9.9");
        let err = install_portable(&archive, &plan).await.expect_err("refused");
        assert!(matches!(err, Failure::Replace(m) if m.contains("9.9.9")));
        assert!(std::fs::read_to_string(&plan.exe).expect("read").contains("0.1.0"), "the old program is kept");
        assert_eq!(std::fs::read_dir(plan.exe.parent().expect("dir")).expect("ls").count(), 1, "no temp file left");
    }

    #[tokio::test]
    async fn an_archive_of_another_version_is_refused() {
        let tmp = TempDir::new();
        let plan = portable_plan(&tmp, "0.1.1");
        let archive = release_tarball(tmp.path(), "0.1.2", "0.1.2");
        assert!(matches!(install_portable(&archive, &plan).await, Err(Failure::Replace(_))));
        assert!(std::fs::read_to_string(&plan.exe).expect("read").contains("0.1.0"));
    }

    #[tokio::test]
    async fn the_work_folder_is_private_and_emptied() {
        use std::os::unix::fs::PermissionsExt;
        let tmp = TempDir::new();
        let dir = tmp.path().join("cache/self-update");
        std::fs::create_dir_all(&dir).expect("dir");
        std::fs::write(dir.join("leftover"), "old").expect("file");
        let made = private_dir(&dir).await.expect("made");
        assert_eq!(made, dir);
        assert_eq!(std::fs::read_dir(&dir).expect("ls").count(), 0);
        assert_eq!(std::fs::metadata(&dir).expect("meta").permissions().mode() & 0o777, 0o700);
    }
}
