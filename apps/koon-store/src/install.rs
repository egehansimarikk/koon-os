//! Installing the Kōon apps of the manifest, with no privileges.
//!
//! * An **AppImage** is downloaded to
//!   `~/.local/share/koon-store/apps/<id>/`, made executable and recorded.
//! * A **`.tar.gz`** is unpacked next to it; the manifest names the program
//!   inside (`exec`).
//! * An **`.rpm`** is a system package. The store never installs one: it only
//!   downloads the file to the Downloads folder (after the user confirmed),
//!   and says how to install it.
//!
//! Every download is `https://` only, is checked against the manifest's
//! `sha256` when there is one, and goes through a `.part` file, so a
//! cancelled or failed download never leaves something that looks installed.
//! What is installed is listed in `installed.json` in the same folder.
//! An app with a program also gets a menu entry (`desktop.rs`).

use std::cmp::Ordering;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use futures::{FutureExt, Stream};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::process::Command;
use tokio::sync::mpsc::UnboundedSender;

use crate::desktop::{self, Meta};
use crate::koon_manifest::{is_safe_id, safe_relative};
use crate::models::{AppEntry, Asset, AssetKind, compare_versions};
use crate::system_apps::SystemApps;
use crate::{builtin, net, worker};

/// Where things live.
#[derive(Debug, Clone)]
pub struct Dirs {
    /// `~/.local/share/koon-store`
    pub data: PathBuf,
    /// Where `.rpm` files are saved.
    pub downloads: PathBuf,
    /// `~/.local/share`: menu entries and their icons go here.
    pub share: PathBuf,
    /// The system's data folders, whose menu entries must not be hidden.
    pub system_share: Vec<PathBuf>,
    /// Whether to run the desktop's menu refresh tools.
    pub refresh_menu: bool,
}

/// `$XDG_DATA_HOME` when it is an absolute path, else `~/.local/share`.
fn data_home(xdg: Option<OsString>, home: &Path) -> PathBuf {
    xdg.map(PathBuf::from).filter(|p| p.is_absolute()).unwrap_or_else(|| home.join(".local/share"))
}

impl Dirs {
    pub fn standard() -> Self {
        let home = koon_sys::home_dir();
        let downloads = std::env::var_os("XDG_DOWNLOAD_DIR")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .unwrap_or_else(|| home.join("Downloads"));
        let share = data_home(std::env::var_os("XDG_DATA_HOME"), &home);
        let system = std::env::var_os("XDG_DATA_DIRS").filter(|v| !v.is_empty());
        let system = system.unwrap_or_else(|| "/usr/local/share:/usr/share".into());
        let system_share = std::env::split_paths(&system).filter(|p| p.is_absolute() && *p != share).collect();
        Self { data: share.join("koon-store"), downloads, share, system_share, refresh_menu: true }
    }

    pub fn apps(&self) -> PathBuf {
        self.data.join("apps")
    }

    pub fn registry_file(&self) -> PathBuf {
        self.data.join("installed.json")
    }
}

// --- what is installed ---

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstalledKoon {
    pub id: String,
    #[serde(default)]
    pub version: Option<String>,
    /// The program to start, when there is one.
    #[serde(default)]
    pub exec: Option<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Registry {
    #[serde(default)]
    pub apps: Vec<InstalledKoon>,
}

impl Registry {
    /// Reads `installed.json`; a missing or damaged file is an empty registry
    /// (what is on disk stays; it is just not listed).
    pub fn parse(json: &str) -> Self {
        let mut registry: Self = serde_json::from_str(json).unwrap_or_default();
        registry.apps.retain(|a| is_safe_id(&a.id));
        registry
    }

    pub fn load(file: &Path) -> Self {
        std::fs::read_to_string(file).map(|t| Self::parse(&t)).unwrap_or_default()
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).map_or_else(|_| "{}".to_owned(), |j| j + "\n")
    }

    pub fn get(&self, id: &str) -> Option<&InstalledKoon> {
        self.apps.iter().find(|a| a.id == id)
    }

    pub fn upsert(&mut self, app: InstalledKoon) {
        match self.apps.iter_mut().find(|a| a.id == app.id) {
            Some(existing) => *existing = app,
            None => self.apps.push(app),
        }
    }

    pub fn remove(&mut self, id: &str) {
        self.apps.retain(|a| a.id != id);
    }

    pub async fn save(&self, file: &Path) -> Result<(), String> {
        koon_sys::write_file(file, &self.to_json()).await
    }
}

// --- installing ---

/// Where an install is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Downloading,
    Verifying,
    Unpacking,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Installed(InstalledKoon),
    /// A system package, saved here and not installed.
    Downloaded(PathBuf),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    Step(Step),
    /// Bytes received so far, and how many there will be if known.
    Progress {
        done: u64,
        total: Option<u64>,
    },
    Finished(Outcome),
    Failed(String),
}

/// Downloads and installs `asset` of `app`. The stream ends with one
/// [`Event::Finished`] or [`Event::Failed`]; dropping it cancels the install.
pub fn install(app: &AppEntry, asset: Asset, dirs: Dirs) -> impl Stream<Item = Event> + Send + 'static {
    let (meta, version) = (Meta::of(app), app.version.clone());
    worker::stream(move |tx| {
        async move {
            let last = match run_install(&meta, version.as_deref(), &asset, &dirs, &tx).await {
                Ok(outcome) => Event::Finished(outcome),
                Err(why) => Event::Failed(why),
            };
            let _ = tx.send(last);
        }
        .boxed()
    })
}

/// The last part of an address, cleaned to be a safe file name.
pub fn file_name_from_url(url: &str) -> String {
    let path = url.split(['?', '#']).next().unwrap_or("");
    let last = path.rsplit('/').next().unwrap_or("");
    let clean: String = last.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-')).collect();
    let clean = clean.trim_start_matches('.').to_owned();
    if clean.is_empty() { "download".to_owned() } else { clean }
}

/// A folder name for a version.
fn version_dir(version: Option<&str>) -> String {
    version.filter(|v| is_safe_id(v)).unwrap_or("current").to_owned()
}

async fn run_install(
    meta: &Meta,
    version: Option<&str>,
    asset: &Asset,
    dirs: &Dirs,
    tx: &UnboundedSender<Event>,
) -> Result<Outcome, String> {
    let id = meta.id.as_str();
    if !is_safe_id(id) {
        return Err(format!("{id:?} is not a safe app id"));
    }
    if !net::is_https(&asset.url) {
        return Err("downloads must use https".into());
    }
    let folder = if asset.kind == AssetKind::Rpm { dirs.downloads.clone() } else { dirs.apps().join(id) };
    tokio::fs::create_dir_all(&folder).await.map_err(|e| format!("{}: {e}", folder.display()))?;
    let name = file_name_from_url(&asset.url);
    let part = folder.join(format!(".{name}.part"));
    let _ = tokio::fs::remove_file(&part).await;

    let _ = tx.send(Event::Step(Step::Downloading));
    let total = match asset.size {
        Some(size) => Some(size),
        None => net::content_length(&asset.url).await,
    };
    if let Err(why) = download(&asset.url, &part, total, tx).await {
        let _ = tokio::fs::remove_file(&part).await;
        return Err(why);
    }
    let finished = async {
        if let Some(expected) = &asset.sha256 {
            let _ = tx.send(Event::Step(Step::Verifying));
            verify(&part, expected).await?;
        }
        if asset.kind == AssetKind::TarGz {
            let _ = tx.send(Event::Step(Step::Unpacking));
        }
        finish(id, version, asset, &folder, &name, &part, dirs).await
    }
    .await;
    // Whatever happened, the partial file is no longer needed.
    let _ = tokio::fs::remove_file(&part).await;
    if let Ok(Outcome::Installed(app)) = &finished {
        add_to_menu(meta, app, dirs).await;
        desktop::refresh(dirs).await;
    }
    finished
}

/// Puts an installed app in the application menu, or takes its old entry out
/// when it has no program. A failure here does not undo the install.
async fn add_to_menu(meta: &Meta, app: &InstalledKoon, dirs: &Dirs) {
    let folder = dirs.apps().join(&meta.id);
    let result = match &app.exec {
        Some(exec) => {
            // An AppImage is the program itself; an archive has its own folder.
            let unpacked = folder.join(version_dir(app.version.as_deref()));
            let root = exec.starts_with(&unpacked).then_some(unpacked.as_path());
            desktop::add(dirs, meta, exec, root).await
        }
        None => desktop::remove(dirs, &meta.id),
    };
    if let Err(why) = result {
        tracing::warn!("menu entry of {}: {why}", meta.id);
    }
}

/// Adds the menu entries that apps installed by an older store do not have.
pub async fn repair_menu(dirs: Dirs, apps: Vec<(Meta, InstalledKoon)>) {
    let mut added = false;
    for (meta, app) in apps {
        let ours = app.exec.as_deref().is_some_and(|e| e.starts_with(dirs.apps().join(&meta.id)) && e.is_file());
        if ours && is_safe_id(&meta.id) && !desktop::has_entry(&dirs, &meta.id) {
            add_to_menu(&meta, &app, &dirs).await;
            added = true;
        }
    }
    if added {
        desktop::refresh(&dirs).await;
    }
}

/// Runs `curl` into `part`, reporting how large the file has grown.
async fn download(url: &str, part: &Path, total: Option<u64>, tx: &UnboundedSender<Event>) -> Result<(), String> {
    download_with(url, part, total, |done, total| {
        let _ = tx.send(Event::Progress { done, total });
    })
    .await
}

/// [`download`] reporting to `progress(bytes so far, how many there will be if known)`.
/// Also used by the store's own updater (`self_update.rs`).
pub(crate) async fn download_with(
    url: &str,
    part: &Path,
    total: Option<u64>,
    mut progress: impl FnMut(u64, Option<u64>),
) -> Result<(), String> {
    let mut child = Command::new("curl")
        .args(net::download_args(url, part))
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound { net::NetError::NoCurl.to_string() } else { e.to_string() }
        })?;
    let mut stderr = child.stderr.take();
    let mut tick = tokio::time::interval(Duration::from_millis(200));
    let status = loop {
        tokio::select! {
            status = child.wait() => break status.map_err(|e| e.to_string())?,
            _ = tick.tick() => {
                let done = tokio::fs::metadata(part).await.map_or(0, |m| m.len());
                progress(done, total);
            }
        }
    };
    if status.success() {
        let done = tokio::fs::metadata(part).await.map_or(0, |m| m.len());
        progress(done, Some(done));
        return Ok(());
    }
    let mut message = String::new();
    if let Some(pipe) = stderr.as_mut() {
        use tokio::io::AsyncReadExt;
        let _ = pipe.read_to_string(&mut message).await;
    }
    Err(net::classify_exit(status.code().unwrap_or(-1), &message).to_string())
}

/// The SHA-256 of a file, as lower-case hex.
pub async fn sha256_file(path: &Path) -> std::io::Result<String> {
    let path = path.to_owned();
    tokio::task::spawn_blocking(move || {
        use std::io::Read;
        let mut file = std::fs::File::open(path)?;
        let mut hasher = Sha256::new();
        let mut buffer = vec![0_u8; 64 * 1024];
        loop {
            let n = file.read(&mut buffer)?;
            if n == 0 {
                break;
            }
            hasher.update(&buffer[..n]);
        }
        Ok(hasher.finalize().iter().map(|b| format!("{b:02x}")).collect())
    })
    .await
    .map_err(std::io::Error::other)?
}

async fn verify(path: &Path, expected: &str) -> Result<(), String> {
    let actual = sha256_file(path).await.map_err(|e| format!("cannot check the download: {e}"))?;
    if actual.eq_ignore_ascii_case(expected) {
        Ok(())
    } else {
        Err("the download does not match the checksum in the manifest, so it was discarded".into())
    }
}

/// Puts a finished download in its place.
async fn finish(
    id: &str,
    version: Option<&str>,
    asset: &Asset,
    folder: &Path,
    name: &str,
    part: &Path,
    dirs: &Dirs,
) -> Result<Outcome, String> {
    match asset.kind {
        AssetKind::Rpm => {
            let target = dirs.downloads.join(name);
            tokio::fs::rename(part, &target).await.map_err(|e| format!("{}: {e}", target.display()))?;
            Ok(Outcome::Downloaded(target))
        }
        AssetKind::AppImage => {
            let name = if name.to_ascii_lowercase().ends_with(".appimage") {
                name.to_owned()
            } else {
                format!("{name}.AppImage")
            };
            let target = folder.join(format!("{}-{name}", version_dir(version)));
            tokio::fs::rename(part, &target).await.map_err(|e| format!("{}: {e}", target.display()))?;
            make_executable(&target)?;
            prune(folder, &target).await;
            Ok(Outcome::Installed(InstalledKoon {
                id: id.to_owned(),
                version: version.map(str::to_owned),
                exec: Some(target),
            }))
        }
        AssetKind::TarGz => {
            let target = folder.join(version_dir(version));
            let _ = tokio::fs::remove_dir_all(&target).await;
            tokio::fs::create_dir_all(&target).await.map_err(|e| format!("{}: {e}", target.display()))?;
            if let Err(why) = unpack(part, &target).await {
                let _ = tokio::fs::remove_dir_all(&target).await;
                return Err(why);
            }
            let exec = asset.exec.as_deref().filter(|e| safe_relative(e)).map(|e| target.join(e));
            let exec = match exec {
                Some(path) if path.is_file() => {
                    make_executable(&path)?;
                    Some(path)
                }
                _ => None,
            };
            prune(folder, &target).await;
            Ok(Outcome::Installed(InstalledKoon { id: id.to_owned(), version: version.map(str::to_owned), exec }))
        }
    }
}

fn make_executable(path: &Path) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755))
        .map_err(|e| format!("{}: {e}", path.display()))
}

/// Removes everything in `folder` but `keep` (older versions).
async fn prune(folder: &Path, keep: &Path) {
    let Ok(mut entries) = tokio::fs::read_dir(folder).await else { return };
    while let Ok(Some(entry)) = entries.next_entry().await {
        let path = entry.path();
        if path == keep {
            continue;
        }
        let is_dir = entry.file_type().await.is_ok_and(|t| t.is_dir());
        let _ = if is_dir { tokio::fs::remove_dir_all(&path).await } else { tokio::fs::remove_file(&path).await };
    }
}

/// Whether every member of a `tar -t` listing stays inside the folder it is
/// unpacked to.
pub fn members_are_safe(listing: &str) -> bool {
    listing
        .lines()
        .filter(|l| !l.is_empty())
        .all(|member| !member.starts_with('/') && !member.contains('\0') && member.split('/').all(|part| part != ".."))
}

async fn unpack(archive: &Path, into: &Path) -> Result<(), String> {
    let archive = archive.to_string_lossy().into_owned();
    let listing = koon_sys::run_ok("tar", &["-tzf", &archive], Duration::from_secs(120))
        .await
        .map_err(|e| format!("cannot read the archive: {e}"))?;
    if !members_are_safe(&listing) {
        return Err("the archive has files outside its own folder, so it was not unpacked".into());
    }
    let into = into.to_string_lossy().into_owned();
    koon_sys::run_ok("tar", &["-xzf", &archive, "-C", &into, "--no-same-owner"], Duration::from_secs(300))
        .await
        .map(|_| ())
        .map_err(|e| format!("cannot unpack the archive: {e}"))
}

// --- removing and starting ---

/// Deletes the files and menu entry of an installed app (not its settings or data).
pub async fn uninstall(dirs: &Dirs, id: &str) -> Result<(), String> {
    if !is_safe_id(id) {
        return Err(format!("{id:?} is not a safe app id"));
    }
    let folder = dirs.apps().join(id);
    match tokio::fs::remove_dir_all(&folder).await {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(format!("{}: {e}", folder.display())),
    }
    let removed = desktop::remove(dirs, id);
    desktop::refresh(dirs).await;
    removed
}

/// Whether the system's copy has caught up with the one in the home folder.
fn caught_up(app: &InstalledKoon, system: &SystemApps) -> bool {
    let over = builtin::find(&app.id).filter(|spec| spec.over_system);
    let version = over.and_then(|spec| system.get(spec.id)).and_then(|s| s.version.as_deref());
    match (version, app.version.as_deref()) {
        (Some(system), Some(own)) => compare_versions(system, own) != Ordering::Less,
        _ => false,
    }
}

/// Removes the copies in the home folder that were newer than the system's
/// (`over_system`) and no longer are, so that an old one never hides the
/// system's updates. Settings and data stay. Returns what was removed.
pub async fn tidy(dirs: &Dirs, system: &SystemApps) -> Result<Vec<String>, String> {
    let file = dirs.registry_file();
    let mut registry = Registry::load(&file);
    let old: Vec<String> = registry.apps.iter().filter(|a| caught_up(a, system)).map(|a| a.id.clone()).collect();
    for id in &old {
        uninstall(dirs, id).await?;
        registry.remove(id);
        registry.save(&file).await?;
    }
    Ok(old)
}

/// Starts an installed app, detached from the store.
pub fn launch(app: &InstalledKoon) -> Result<(), String> {
    let Some(exec) = &app.exec else { return Err("this app has no program to start".into()) };
    if !exec.is_file() {
        return Err(format!("{} is missing", exec.display()));
    }
    koon_sys::spawn_detached(&exec.to_string_lossy(), &[]).map(|_| ()).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cache::testutil::TempDir;
    use crate::system_apps::SystemApp;

    #[test]
    fn the_registry_survives_a_round_trip_and_damage() {
        let mut registry = Registry::default();
        registry.upsert(InstalledKoon {
            id: "prism".into(),
            version: Some("1.0".into()),
            exec: Some("/x/prism".into()),
        });
        registry.upsert(InstalledKoon { id: "neiro".into(), version: None, exec: None });
        registry.upsert(InstalledKoon { id: "prism".into(), version: Some("1.1".into()), exec: None });
        assert_eq!(registry.apps.len(), 2);
        assert_eq!(registry.get("prism").and_then(|a| a.version.as_deref()), Some("1.1"));
        assert_eq!(Registry::parse(&registry.to_json()), registry);
        registry.remove("prism");
        assert!(registry.get("prism").is_none());

        assert_eq!(Registry::parse("not json"), Registry::default());
        assert_eq!(Registry::parse(""), Registry::default());
        // An entry whose id could escape the apps folder is ignored.
        let parsed = Registry::parse(r#"{"apps":[{"id":"../../etc"},{"id":"ok"}]}"#);
        assert_eq!(parsed.apps.len(), 1);
        assert_eq!(parsed.apps[0].id, "ok");
    }

    #[tokio::test]
    async fn copies_the_system_has_caught_up_with_are_removed() {
        let tmp = TempDir::new();
        let share = tmp.path().join("share");
        let dirs = Dirs {
            data: share.join("koon-store"),
            downloads: tmp.path().join("dl"),
            system_share: Vec::new(),
            share,
            refresh_menu: false,
        };
        let system = |version: Option<&str>| {
            let app = |exec: &str| SystemApp { exec: exec.into(), version: version.map(Into::into) };
            SystemApps::from([("prism", app("/usr/bin/prism")), ("koon-notes", app("/usr/bin/koon-notes"))])
        };
        let program = dirs.apps().join("prism/0.1.10/prism");
        std::fs::create_dir_all(program.parent().expect("a folder")).expect("mkdir");
        std::fs::write(&program, b"x").expect("write");
        let mut registry = Registry::default();
        for id in ["prism", "koon-notes"] {
            registry.upsert(InstalledKoon {
                id: id.into(),
                version: Some("0.1.10".into()),
                exec: Some(program.clone()),
            });
        }
        registry.save(&dirs.registry_file()).await.expect("saved");

        // Older, or not known: the copy in the home folder stays.
        for version in [Some("0.1.4"), None] {
            assert_eq!(tidy(&dirs, &system(version)).await, Ok(vec![]), "{version:?}");
        }
        assert_eq!(tidy(&dirs, &SystemApps::new()).await, Ok(vec![]));
        assert!(program.is_file());

        assert_eq!(tidy(&dirs, &system(Some("0.1.10"))).await, Ok(vec!["prism".to_owned()]));
        assert!(!program.exists());
        let left = Registry::load(&dirs.registry_file());
        assert!(left.get("prism").is_none() && left.get("koon-notes").is_some(), "only what goes over the system's");
    }

    #[test]
    fn file_names_come_from_the_address() {
        assert_eq!(file_name_from_url("https://x.org/dl/Prism-1.0-x86_64.AppImage"), "Prism-1.0-x86_64.AppImage");
        assert_eq!(file_name_from_url("https://x.org/a.tar.gz?token=abc#frag"), "a.tar.gz");
        assert_eq!(file_name_from_url("https://x.org/"), "download");
        // No slash survives, so whatever is left is only a name.
        assert_eq!(file_name_from_url("https://x.org/..%2f..%2fetc"), "2f..2fetc");
        assert_eq!(file_name_from_url("https://x.org/.hidden"), "hidden");
    }

    #[test]
    fn tar_listings_are_checked() {
        assert!(members_are_safe("prism/\nprism/bin/prism\nprism/lib/a.so\n"));
        assert!(!members_are_safe("prism/\n../outside\n"));
        assert!(!members_are_safe("/etc/passwd\n"));
        assert!(!members_are_safe("a/../../b\n"));
        assert!(members_are_safe(""));
        assert!(members_are_safe("a..b/c\n"));
    }

    #[tokio::test]
    async fn checksums_are_computed_and_compared() {
        let tmp = TempDir::new();
        let file = tmp.path().join("f");
        std::fs::write(&file, b"abc").expect("write");
        // SHA-256 of "abc".
        let abc = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        assert_eq!(sha256_file(&file).await.expect("hash"), abc);
        assert!(verify(&file, abc).await.is_ok());
        assert!(verify(&file, &abc.to_uppercase()).await.is_ok());
        let err = verify(&file, &"0".repeat(64)).await.unwrap_err();
        assert!(err.contains("checksum"), "{err}");
    }

    fn test_dirs(tmp: &TempDir) -> Dirs {
        Dirs {
            data: tmp.path().join("data"),
            downloads: tmp.path().join("dl"),
            share: tmp.path().join("share"),
            system_share: Vec::new(),
            refresh_menu: false,
        }
    }

    fn meta(id: &str) -> Meta {
        Meta { id: id.into(), name: id.into(), comment: String::new(), categories: Vec::new(), icon_url: None }
    }

    #[test]
    fn xdg_data_home_is_respected_when_absolute() {
        let home = Path::new("/home/u");
        assert_eq!(data_home(Some("/x y/share".into()), home), Path::new("/x y/share"));
        assert_eq!(data_home(Some("relative".into()), home), Path::new("/home/u/.local/share"));
        assert_eq!(data_home(None, home), Path::new("/home/u/.local/share"));
    }

    #[tokio::test]
    async fn a_missing_menu_entry_is_repaired_and_uninstalling_removes_it() {
        let tmp = TempDir::new();
        let dirs = test_dirs(&tmp);
        let exec = dirs.apps().join("prism/1.0/prism-1.0/prism");
        std::fs::create_dir_all(exec.parent().expect("a folder")).expect("mkdir");
        std::fs::write(&exec, b"x").expect("write");
        let app = InstalledKoon { id: "prism".into(), version: Some("1.0".into()), exec: Some(exec) };

        repair_menu(dirs.clone(), vec![(meta("prism"), app)]).await;
        assert!(desktop::has_entry(&dirs, "prism"));
        assert_eq!(uninstall(&dirs, "prism").await, Ok(()));
        assert!(!desktop::has_entry(&dirs, "prism"));
    }

    fn asset(kind: AssetKind) -> Asset {
        Asset { kind, arch: "x86_64".into(), url: "https://x.org/a".into(), size: None, sha256: None, exec: None }
    }

    #[tokio::test]
    async fn an_appimage_is_made_executable_and_older_versions_are_removed() {
        use std::os::unix::fs::PermissionsExt;
        let tmp = TempDir::new();
        let dirs = test_dirs(&tmp);
        let folder = dirs.apps().join("prism");
        std::fs::create_dir_all(&folder).expect("mkdir");
        std::fs::write(folder.join("1.0-Prism.AppImage"), b"old").expect("write");
        std::fs::write(folder.join(".Prism.AppImage.part"), b"new bytes").expect("write");

        let outcome = finish(
            "prism",
            Some("1.1"),
            &asset(AssetKind::AppImage),
            &folder,
            "Prism.AppImage",
            &folder.join(".Prism.AppImage.part"),
            &dirs,
        )
        .await
        .expect("installs");
        let Outcome::Installed(app) = outcome else { panic!("expected an install") };
        let exec = app.exec.expect("has a program");
        assert_eq!(exec, folder.join("1.1-Prism.AppImage"));
        assert_eq!(std::fs::metadata(&exec).expect("exists").permissions().mode() & 0o777, 0o755);
        assert!(!folder.join("1.0-Prism.AppImage").exists(), "the old version is pruned");
        assert_eq!(std::fs::read(&exec).expect("read"), b"new bytes");
    }

    #[tokio::test]
    async fn a_package_is_saved_but_never_installed() {
        let tmp = TempDir::new();
        let dirs = test_dirs(&tmp);
        std::fs::create_dir_all(&dirs.downloads).expect("mkdir");
        let part = dirs.downloads.join(".p.rpm.part");
        std::fs::write(&part, b"rpm").expect("write");
        let outcome = finish("prism", Some("1.0"), &asset(AssetKind::Rpm), &dirs.downloads, "p.rpm", &part, &dirs)
            .await
            .expect("saved");
        assert_eq!(outcome, Outcome::Downloaded(dirs.downloads.join("p.rpm")));
        assert!(!dirs.apps().exists());
    }

    #[tokio::test]
    async fn a_tarball_is_unpacked_and_its_program_found() {
        let tmp = TempDir::new();
        let dirs = test_dirs(&tmp);
        let folder = dirs.apps().join("prism");
        std::fs::create_dir_all(&folder).expect("mkdir");

        // Build a real archive with the system's `tar`.
        let src = tmp.path().join("src/prism/bin");
        std::fs::create_dir_all(&src).expect("mkdir");
        std::fs::write(src.join("prism"), b"#!/bin/sh\n").expect("write");
        let archive = folder.join(".a.tar.gz.part");
        let make_archive = || {
            let status = std::process::Command::new("tar")
                .args(["-czf"])
                .arg(&archive)
                .arg("-C")
                .arg(tmp.path().join("src"))
                .arg("prism")
                .status()
                .expect("tar runs");
            assert!(status.success());
        };
        make_archive();

        let mut with_exec = asset(AssetKind::TarGz);
        with_exec.exec = Some("prism/bin/prism".into());
        let outcome =
            finish("prism", Some("2.0"), &with_exec, &folder, "a.tar.gz", &archive, &dirs).await.expect("installs");
        let Outcome::Installed(app) = outcome else { panic!("expected an install") };
        assert_eq!(app.exec, Some(folder.join("2.0/prism/bin/prism")));
        assert!(app.exec.as_deref().is_some_and(Path::is_file));

        // Installing prunes the folder, the download included: make it again.
        make_archive();
        // Without a named program, it is installed but cannot be started.
        let none = finish("prism", Some("2.1"), &asset(AssetKind::TarGz), &folder, "b.tar.gz", &archive, &dirs).await;
        assert!(matches!(none, Ok(Outcome::Installed(InstalledKoon { exec: None, .. }))), "{none:?}");
    }

    #[tokio::test]
    async fn uninstall_removes_only_the_apps_folder() {
        let tmp = TempDir::new();
        let dirs = test_dirs(&tmp);
        let folder = dirs.apps().join("prism");
        std::fs::create_dir_all(&folder).expect("mkdir");
        std::fs::write(folder.join("x"), b"x").expect("write");
        let neighbour = dirs.apps().join("neiro");
        std::fs::create_dir_all(&neighbour).expect("mkdir");

        assert_eq!(uninstall(&dirs, "prism").await, Ok(()));
        assert!(!folder.exists());
        assert!(neighbour.exists());
        assert_eq!(uninstall(&dirs, "prism").await, Ok(()), "removing twice is fine");
        assert!(uninstall(&dirs, "../neiro").await.is_err());
        assert!(neighbour.exists());
    }

    #[test]
    fn an_app_without_a_program_cannot_be_started() {
        let app = InstalledKoon { id: "x".into(), version: None, exec: None };
        assert!(launch(&app).is_err());
        let missing = InstalledKoon { id: "x".into(), version: None, exec: Some("/definitely/not/here".into()) };
        assert!(launch(&missing).unwrap_err().contains("missing"));
    }

    #[tokio::test]
    async fn unsafe_requests_fail_before_anything_is_written() {
        let tmp = TempDir::new();
        let dirs = test_dirs(&tmp);
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        let mut insecure = asset(AssetKind::AppImage);
        insecure.url = "http://x.org/a.AppImage".into();
        assert!(run_install(&meta("prism"), None, &insecure, &dirs, &tx).await.is_err());
        assert!(run_install(&meta("../x"), None, &asset(AssetKind::AppImage), &dirs, &tx).await.is_err());
        assert!(!dirs.data.exists());
    }
}
