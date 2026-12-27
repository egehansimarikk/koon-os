//! The application menu entry of a Kōon app installed in the home folder.
//!
//! Each install gets `$XDG_DATA_HOME/applications/<name>.desktop` and an icon
//! under `$XDG_DATA_HOME/icons/hicolor/`. The `.desktop` file the release
//! bundles is used when it is valid, with `Exec=` and `Icon=` rewritten to
//! absolute paths; otherwise one is written from what the store knows.
//!
//! The files the store wrote carry [`MARKER`]; only those are updated and
//! removed. A working launcher somebody else made is never touched.

use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::builtin;
use crate::install::Dirs;
use crate::koon_manifest::{is_safe_id, safe_relative};
use crate::models::AppEntry;
use crate::{install, net};

/// The key naming the app an entry of the store belongs to.
const MARKER: &str = "X-KoonStore-Id";
/// Always there, for an app without any icon of its own.
const GENERIC_ICON: &str = "application-x-executable";
const MAX_ICON: u64 = 4 * 1024 * 1024;
const MAX_DESKTOP: u64 = 64 * 1024;
const REFRESH_TIMEOUT: Duration = Duration::from_secs(60);

/// What the menu says about an app when its release does not.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Meta {
    pub id: String,
    pub name: String,
    pub comment: String,
    pub categories: Vec<String>,
    pub icon_url: Option<String>,
}

impl Meta {
    pub fn of(app: &AppEntry) -> Self {
        Self {
            id: app.id.clone(),
            name: app.name.clone(),
            comment: app.summary.clone(),
            categories: app.categories.clone(),
            icon_url: app.icon_url.clone(),
        }
    }
}

/// The window class (Wayland app id) of a Kōon app, as the desktop file in its
/// release declares it; for a download that brings none, such as an AppImage.
fn window_class(id: &str) -> Option<&'static str> {
    match id {
        "prism" => Some("prism"),
        "neiro" => Some("io.github.egehansimarikk.Neiro"),
        "nocturne" => Some("nocturne-deezer"),
        "koon-notes" => Some("koon-notes"),
        "koon-apps" => Some("org.koon.Hub"),
        _ => None,
    }
}

// --- the file format ---

/// One `[group]` with its `key=value` lines, values as written.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Group {
    name: String,
    entries: Vec<(String, String)>,
}

impl Group {
    fn get(&self, key: &str) -> Option<&str> {
        self.entries.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
    }

    fn is_true(&self, key: &str) -> bool {
        self.get(key) == Some("true")
    }
}

fn groups(text: &str) -> Option<Vec<Group>> {
    let mut groups: Vec<Group> = Vec::new();
    for line in text.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.chars().any(|c| c.is_control() && c != '\t') {
            return None;
        }
        if let Some(name) = line.strip_prefix('[') {
            groups.push(Group { name: name.strip_suffix(']')?.to_owned(), entries: Vec::new() });
        } else {
            let (key, value) = line.split_once('=')?;
            groups.last_mut()?.entries.push((key.trim_end().to_owned(), value.trim_start().to_owned()));
        }
    }
    Some(groups)
}

/// The arguments of an `Exec=` value; `None` when its quoting is broken.
fn split_exec(value: &str) -> Option<Vec<String>> {
    // First the escapes every string value has, then the quoting of `Exec`.
    let mut plain = String::new();
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            plain.push(c);
            continue;
        }
        match chars.next()? {
            's' => plain.push(' '),
            'n' => plain.push('\n'),
            't' => plain.push('\t'),
            'r' => plain.push('\r'),
            other => plain.push(other),
        }
    }
    let (mut args, mut current, mut started, mut quoted) = (Vec::new(), String::new(), false, false);
    let mut chars = plain.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => (quoted, started) = (!quoted, true),
            '\\' if quoted => current.push(chars.next()?),
            ' ' | '\t' | '\n' if !quoted => {
                if started {
                    args.push(std::mem::take(&mut current));
                    started = false;
                }
            }
            other => {
                current.push(other);
                started = true;
            }
        }
    }
    if quoted {
        return None;
    }
    if started {
        args.push(current);
    }
    Some(args)
}

/// One argument as it is written in an `Exec=` value.
fn quote_arg(arg: &str) -> String {
    const RESERVED: &str = " \t\n\"'\\><~|&;$*?#()`";
    if !arg.is_empty() && !arg.chars().any(|c| RESERVED.contains(c)) {
        return arg.to_owned();
    }
    let mut quoted = String::from('"');
    for c in arg.chars() {
        if matches!(c, '"' | '`' | '$' | '\\') {
            quoted.push('\\');
        }
        quoted.push(c);
    }
    quoted.push('"');
    // The string escaping applies on top of the quoting.
    escape(&quoted)
}

/// A string value: one line, with backslashes escaped.
fn escape(value: &str) -> String {
    value.replace('\\', "\\\\").replace(|c: char| c.is_control(), " ")
}

fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// The `Exec=` value starting `program`, keeping the arguments of `bundled`.
fn exec_line(program: &str, bundled: Option<&str>) -> String {
    let mut line = quote_arg(&program.replace('%', "%%"));
    let args = bundled.and_then(split_exec).unwrap_or_default();
    // Arguments of some other program (a wrapper, `env`, …) mean nothing to ours.
    let same = args.first().is_some_and(|first| file_name(first) == file_name(program));
    for arg in args.iter().skip(1) {
        let field_code = matches!(arg.as_str(), "%f" | "%F" | "%u" | "%U");
        if same || field_code {
            line.push(' ');
            line.push_str(&quote_arg(arg));
        }
    }
    line
}

/// A `.desktop` file found in a release, checked to be usable.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Bundled {
    groups: Vec<Group>,
}

impl Bundled {
    fn parse(text: &str) -> Option<Self> {
        let groups = groups(text)?;
        let main = groups.first().filter(|g| g.name == "Desktop Entry")?;
        let usable = main.get("Type") == Some("Application")
            && main.get("Name").is_some_and(|n| !n.is_empty())
            && main.get("Exec").and_then(split_exec).is_some_and(|args| !args.is_empty());
        usable.then_some(Self { groups })
    }

    fn main(&self) -> &Group {
        &self.groups[0]
    }

    /// The arguments of the main `Exec=` line.
    fn args(&self) -> Vec<String> {
        self.main().get("Exec").and_then(split_exec).unwrap_or_default()
    }
}

/// Categories the menu knows, with at least one of the main ones.
fn categories(wanted: &[String]) -> String {
    const MAIN: [&str; 13] = [
        "AudioVideo",
        "Audio",
        "Video",
        "Development",
        "Education",
        "Game",
        "Graphics",
        "Network",
        "Office",
        "Science",
        "Settings",
        "System",
        "Utility",
    ];
    const MORE: [&str; 7] = ["WebBrowser", "Music", "Player", "Mixer", "TextEditor", "Monitor", "PackageManager"];
    let mut known: Vec<&str> =
        wanted.iter().filter_map(|w| MAIN.iter().chain(&MORE).find(|k| k.eq_ignore_ascii_case(w)).copied()).collect();
    if !known.iter().any(|k| MAIN.contains(k)) {
        known.push("Utility");
    }
    known.iter().map(|k| format!("{k};")).collect()
}

/// The text of the menu entry that starts `program`.
fn render(meta: &Meta, bundled: Option<&Bundled>, program: &str, icon: &str, wm_class: Option<&str>) -> String {
    // Written by the store, or keys that would hide the entry or bypass `Exec=`.
    const REPLACED: [&str; 12] = [
        "Type",
        "Exec",
        "TryExec",
        "Icon",
        "Terminal",
        "Path",
        "DBusActivatable",
        "NoDisplay",
        "Hidden",
        "OnlyShowIn",
        "NotShowIn",
        "Actions",
    ];
    let main = bundled.map(Bundled::main);
    let has = |key: &str| main.and_then(|m| m.get(key)).is_some_and(|v| !v.is_empty());
    let mut out = String::from("[Desktop Entry]\nType=Application\n");
    for (key, value) in main.iter().flat_map(|m| &m.entries) {
        let replaced = REPLACED.contains(&key.as_str()) || key.starts_with("Icon[") || key == MARKER;
        if !replaced && !value.is_empty() {
            out.push_str(&format!("{key}={value}\n"));
        }
    }
    let name = escape(&meta.name);
    if !has("Name") {
        out.push_str(&format!("Name={name}\n"));
    }
    if !has("Comment") {
        let comment = escape(meta.comment.lines().next().unwrap_or_default());
        out.push_str(&format!("Comment={}\n", if comment.is_empty() { &name } else { &comment }));
    }
    if !has("Categories") {
        out.push_str(&format!("Categories={}\n", categories(&meta.categories)));
    }
    if !has("StartupWMClass")
        && let Some(class) = wm_class
    {
        out.push_str(&format!("StartupWMClass={class}\n"));
    }
    let exec = main.and_then(|m| m.get("Exec"));
    out.push_str(&format!("Exec={}\nIcon={}\nTerminal=false\n", exec_line(program, exec), escape(icon)));
    out.push_str(&format!("{MARKER}={}\n", meta.id));

    // Extra actions, only those that start this very program.
    let mut actions = String::new();
    let mut action_groups = String::new();
    for group in bundled.iter().flat_map(|b| b.groups.iter().skip(1)) {
        let Some(action) = group.name.strip_prefix("Desktop Action ") else { continue };
        let Some(exec) = group.get("Exec") else { continue };
        if !split_exec(exec).and_then(|a| a.first().map(|f| file_name(f) == file_name(program))).unwrap_or(false) {
            continue;
        }
        actions.push_str(&format!("{action};"));
        action_groups.push_str(&format!("\n[{}]\n", group.name));
        for (key, value) in group.entries.iter().filter(|(k, _)| k == "Name" || k.starts_with("Name[")) {
            action_groups.push_str(&format!("{key}={value}\n"));
        }
        action_groups.push_str(&format!("Exec={}\n", exec_line(program, Some(exec))));
    }
    if !actions.is_empty() {
        out.push_str(&format!("Actions={actions}\n"));
    }
    out + &action_groups
}

// --- what a release brings ---

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum IconKind {
    Svg,
    /// With its width in pixels.
    Png(u32),
}

impl IconKind {
    fn of(bytes: &[u8]) -> Option<Self> {
        if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            let width = bytes.get(16..20)?;
            return Some(Self::Png(u32::from_be_bytes(width.try_into().ok()?)));
        }
        let head = String::from_utf8_lossy(&bytes[..bytes.len().min(4096)]);
        head.contains("<svg").then_some(Self::Svg)
    }

    /// Where in `hicolor` it goes, and its extension.
    fn place(self) -> (String, &'static str) {
        const SIZES: [u32; 10] = [16, 22, 24, 32, 48, 64, 96, 128, 256, 512];
        match self {
            Self::Svg => ("scalable".to_owned(), "svg"),
            Self::Png(width) => {
                let size = SIZES.iter().rev().find(|s| **s <= width).unwrap_or(&SIZES[0]);
                (format!("{size}x{size}"), "png")
            }
        }
    }

    fn rank(self) -> u32 {
        match self {
            Self::Svg => u32::MAX,
            Self::Png(width) => width,
        }
    }
}

/// The files of an unpacked release, sorted; links out of it are left out.
fn files_in(root: &Path) -> Vec<PathBuf> {
    let Ok(real_root) = root.canonicalize() else { return Vec::new() };
    let (mut files, mut folders) = (Vec::new(), vec![(root.to_owned(), 0_u8)]);
    while let Some((folder, depth)) = folders.pop() {
        let Ok(entries) = std::fs::read_dir(folder) else { continue };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(kind) = entry.file_type() else { continue };
            if kind.is_dir() {
                if depth < 6 {
                    folders.push((path, depth + 1));
                }
            } else if path.canonicalize().is_ok_and(|real| real.starts_with(&real_root) && real.is_file()) {
                files.push(path);
            }
        }
    }
    files.sort();
    files
}

fn read_limited(path: &Path, limit: u64) -> Option<Vec<u8>> {
    path.metadata().ok().filter(|m| m.len() <= limit)?;
    std::fs::read(path).ok()
}

/// The `.desktop` file of the release that belongs to `program`, and its name.
fn bundled_entry(files: &[PathBuf], program: &str) -> Option<(PathBuf, Bundled)> {
    let mut usable: Vec<(PathBuf, Bundled)> = files
        .iter()
        .filter(|p| p.extension().is_some_and(|e| e == "desktop"))
        .filter(|p| !p.components().any(|c| c.as_os_str() == "autostart"))
        .filter_map(|p| {
            let text = String::from_utf8(read_limited(p, MAX_DESKTOP)?).ok()?;
            let entry = Bundled::parse(&text)?;
            let hidden = entry.main().is_true("NoDisplay") || entry.main().is_true("Hidden");
            (!hidden).then(|| (p.clone(), entry))
        })
        .collect();
    let starts_it = |b: &Bundled| b.args().first().is_some_and(|a| file_name(a) == file_name(program));
    let best = (0..usable.len()).filter(|i| starts_it(&usable[*i].1)).min_by_key(|i| (usable[*i].1.args().len(), *i));
    match best {
        Some(index) => Some(usable.swap_remove(index)),
        // A lone entry that starts something else (a wrapper) still describes the app.
        None => (usable.len() == 1).then(|| usable.remove(0)),
    }
}

/// The best icon of the release called one of `names`.
fn bundled_icon(files: &[PathBuf], names: &[&str]) -> Option<(IconKind, Vec<u8>)> {
    names.iter().find_map(|name| {
        files
            .iter()
            .filter(|p| p.file_stem().is_some_and(|s| s == *name))
            .filter_map(|p| {
                let bytes = read_limited(p, MAX_ICON)?;
                Some((IconKind::of(&bytes)?, bytes))
            })
            .max_by_key(|(kind, _)| kind.rank())
    })
}

/// What an unpacked release has for the menu.
#[derive(Debug, Default)]
struct Found {
    /// The bundled entry, and its file name without `.desktop`.
    entry: Option<(Option<String>, Bundled)>,
    icon: Option<(IconKind, Vec<u8>)>,
}

/// `root`: the unpacked archive; `None` for an AppImage, which is not opened.
fn look_in(root: Option<&Path>, program: &Path, id: &str) -> Found {
    let Some(root) = root else { return Found::default() };
    let files = files_in(root);
    let program_name = program.file_name().and_then(|n| n.to_str()).unwrap_or_default();
    let entry = bundled_entry(&files, program_name);
    let stem = entry.as_ref().and_then(|(p, _)| p.file_stem()?.to_str()).filter(|s| is_safe_id(s)).map(str::to_owned);
    let named = entry.as_ref().and_then(|(_, e)| e.main().get("Icon"));
    // `Icon=` may be a path inside the release.
    let by_path = named.filter(|n| n.contains('/') && safe_relative(n)).and_then(|n| {
        let beside = entry.as_ref().and_then(|(p, _)| p.parent()).map(|dir| dir.join(n));
        let path = beside.into_iter().chain([root.join(n)]).find(|p| files.contains(p))?;
        let bytes = read_limited(&path, MAX_ICON)?;
        Some((IconKind::of(&bytes)?, bytes))
    });
    let names: Vec<&str> = named.into_iter().chain([program_name, id]).chain(stem.as_deref()).collect();
    let icon = by_path.or_else(|| bundled_icon(&files, &names));
    Found { entry: entry.map(|(_, e)| (stem, e)), icon }
}

// --- the menu ---

fn applications(dirs: &Dirs) -> PathBuf {
    dirs.share.join("applications")
}

fn hicolor(dirs: &Dirs) -> PathBuf {
    dirs.share.join("icons/hicolor")
}

fn is_ours(text: &str, id: &str) -> bool {
    text.lines().any(|l| l.split_once('=') == Some((MARKER, id)))
}

/// The entries the store wrote for `id`.
fn entries_of(dirs: &Dirs, id: &str) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(applications(dirs)) else { return Vec::new() };
    entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "desktop"))
        .filter(|p| std::fs::read_to_string(p).is_ok_and(|text| is_ours(&text, id)))
        .collect()
}

/// Whether the menu has an entry of the store for `id`.
pub fn has_entry(dirs: &Dirs, id: &str) -> bool {
    !entries_of(dirs, id).is_empty()
}

/// Whether the program an existing launcher starts is there.
fn launcher_works(text: &str) -> bool {
    let exec = groups(text).and_then(|g| g.first().and_then(|m| m.get("Exec").and_then(split_exec)));
    exec.and_then(|args| args.first().and_then(|program| koon_sys::which(program))).is_some()
}

/// Where the entry goes: `<stem>.desktop`, unless that would replace or hide
/// somebody else's working launcher. An app that goes over the system's copy
/// (`over_system`) does hide the system's launcher: under the same name, dock
/// pins and the default browser start the newer copy, and the system's again
/// once it is removed.
fn entry_path(dirs: &Dirs, stem: &str, id: &str) -> PathBuf {
    let file = format!("{stem}.desktop");
    let preferred = applications(dirs).join(&file);
    let over = builtin::find(id).is_some_and(|spec| spec.over_system);
    let system = !over && dirs.system_share.iter().any(|d| d.join("applications").join(&file).exists());
    let taken = std::fs::read_to_string(&preferred).is_ok_and(|text| !is_ours(&text, id) && launcher_works(&text));
    if system || taken { applications(dirs).join(format!("koon-store-{id}.desktop")) } else { preferred }
}

fn icon_name(id: &str, extension: &str) -> String {
    format!("koon-store-{id}.{extension}")
}

/// Removes a file; one that is already gone (or whose folder is not one, as
/// `hicolor/index.theme/apps`) is nothing to remove.
fn remove_file(path: &Path) -> Result<(), String> {
    use std::io::ErrorKind::{NotADirectory, NotFound};
    match std::fs::remove_file(path) {
        Err(e) if !matches!(e.kind(), NotFound | NotADirectory) => Err(format!("{}: {e}", path.display())),
        _ => Ok(()),
    }
}

/// Removes the icons of `id` from every size folder of `hicolor`, whatever
/// else lies there (`index.theme`, `icon-theme.cache`, …). Every file is tried;
/// the first real error is returned after.
fn remove_icons(dirs: &Dirs, id: &str) -> Result<(), String> {
    let Ok(sizes) = std::fs::read_dir(hicolor(dirs)) else { return Ok(()) };
    let mut first = Ok(());
    for size in sizes.flatten().map(|e| e.path()).filter(|p| p.is_dir()) {
        for extension in ["svg", "png"] {
            let result = remove_file(&size.join("apps").join(icon_name(id, extension)));
            if first.is_ok() {
                first = result;
            }
        }
    }
    first
}

fn write(path: &Path, contents: &[u8]) -> Result<(), String> {
    let folder = path.parent().ok_or("no folder")?;
    std::fs::create_dir_all(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    let part = path.with_extension("part");
    std::fs::write(&part, contents)
        .and_then(|()| std::fs::rename(&part, path))
        .map_err(|e| format!("{}: {e}", path.display()))
}

/// Writes the icon and the entry, replacing what the store wrote before.
fn write_entry(dirs: &Dirs, meta: &Meta, program: &Path, found: Found) -> Result<(), String> {
    let id = meta.id.as_str();
    if !is_safe_id(id) {
        return Err(format!("{id:?} is not a safe app id"));
    }
    let program = program.to_str().ok_or("the program's path is not UTF-8")?;
    let spec = builtin::find(id);

    remove_icons(dirs, id)?;
    let fallback = spec.and_then(|s| Some((IconKind::of(s.icon)?, s.icon.to_vec())));
    let icon = match found.icon.or(fallback) {
        Some((kind, bytes)) => {
            let (size, extension) = kind.place();
            let path = hicolor(dirs).join(size).join("apps").join(icon_name(id, extension));
            write(&path, &bytes)?;
            path.to_str().ok_or("the icon's path is not UTF-8")?.to_owned()
        }
        None => GENERIC_ICON.to_owned(),
    };

    for old in entries_of(dirs, id) {
        remove_file(&old)?;
    }
    // A bundled entry says its own class, or has none.
    let class = if found.entry.is_none() { window_class(id) } else { None };
    let (stem, bundled) = match found.entry {
        Some((stem, bundled)) => (stem, Some(bundled)),
        None => (None, None),
    };
    // Named after the class, so that the desktop matches windows to the entry.
    let command = spec.and_then(|s| s.commands.first().copied());
    let stem = stem.unwrap_or_else(|| class.or(command).unwrap_or(id).to_owned());
    let path = entry_path(dirs, &stem, id);
    // A broken launcher of somebody else is replaced, but kept beside it.
    if path.exists() {
        let backup = path.with_extension("desktop.orig");
        std::fs::rename(&path, &backup).map_err(|e| format!("{}: {e}", backup.display()))?;
    }
    write(&path, render(meta, bundled.as_ref(), program, &icon, class).as_bytes())
}

/// The icon at `url`, for an app that brings none.
async fn fetch_icon(url: &str, part: &Path) -> Option<(IconKind, Vec<u8>)> {
    if !net::is_https(url) {
        return None;
    }
    let fetched = install::download_with(url, part, None, |_, _| {}).await;
    let bytes = fetched.ok().and_then(|()| read_limited(part, MAX_ICON));
    let _ = std::fs::remove_file(part);
    let bytes = bytes?;
    Some((IconKind::of(&bytes)?, bytes))
}

/// Adds or updates the menu entry that starts `program`. `root` is the
/// unpacked archive, if the app came as one. [`refresh`] afterwards.
pub async fn add(dirs: &Dirs, meta: &Meta, program: &Path, root: Option<&Path>) -> Result<(), String> {
    let (root, owned, id) = (root.map(Path::to_owned), program.to_owned(), meta.id.clone());
    let mut found =
        tokio::task::spawn_blocking(move || look_in(root.as_deref(), &owned, &id)).await.map_err(|e| e.to_string())?;
    if found.icon.is_none()
        && builtin::find(&meta.id).is_none()
        && let Some(url) = &meta.icon_url
    {
        found.icon = fetch_icon(url, &dirs.apps().join(&meta.id).join(".icon.part")).await;
    }
    write_entry(dirs, meta, program, found)
}

/// Removes the entry and icon the store wrote for `id`. [`refresh`] afterwards.
pub fn remove(dirs: &Dirs, id: &str) -> Result<(), String> {
    if !is_safe_id(id) {
        return Err(format!("{id:?} is not a safe app id"));
    }
    // Both are tried, so that a stale entry never keeps the icon, or the reverse.
    let entries = entries_of(dirs, id).iter().map(|entry| remove_file(entry)).find(Result::is_err);
    let icons = remove_icons(dirs, id);
    entries.unwrap_or(Ok(())).and(icons)
}

/// Tells the desktop the menu changed. All of it is optional.
pub async fn refresh(dirs: &Dirs) {
    if !dirs.refresh_menu {
        return;
    }
    let applications = applications(dirs).to_string_lossy().into_owned();
    let icons = hicolor(dirs);
    let mut commands = vec![("update-desktop-database", vec![applications])];
    // Only an existing cache: a new one would hide icons other programs add later.
    if icons.join("icon-theme.cache").exists() {
        let icons = icons.to_string_lossy().into_owned();
        commands.push(("gtk-update-icon-cache", vec!["-f".into(), "-t".into(), icons]));
    }
    commands.push(("kbuildsycoca6", vec!["--noincremental".into()]));
    for (program, args) in commands {
        if koon_sys::which(program).is_none() {
            continue;
        }
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        if let Err(why) = koon_sys::run_ok(program, &args, REFRESH_TIMEOUT).await {
            tracing::warn!("{program}: {why}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cache::testutil::TempDir;

    fn meta(id: &str) -> Meta {
        Meta {
            id: id.into(),
            name: "Prism".into(),
            comment: "Browse the web".into(),
            categories: vec!["Network".into(), "WebBrowser".into()],
            icon_url: None,
        }
    }

    /// The store's folders under a data folder with a space in its name, as
    /// `XDG_DATA_HOME` may have.
    fn dirs(tmp: &TempDir) -> Dirs {
        let share = tmp.path().join("my data");
        Dirs {
            data: share.join("koon-store"),
            downloads: tmp.path().join("dl"),
            system_share: vec![tmp.path().join("system")],
            share,
            refresh_menu: false,
        }
    }

    fn put(path: &Path, contents: &[u8]) {
        std::fs::create_dir_all(path.parent().expect("a folder")).expect("mkdir");
        std::fs::write(path, contents).expect("write");
    }

    fn png(width: u32) -> Vec<u8> {
        let mut bytes = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        bytes.extend(width.to_be_bytes());
        bytes
    }

    fn line<'a>(text: &'a str, key: &str) -> Option<&'a str> {
        text.lines().find_map(|l| l.strip_prefix(key)?.strip_prefix('='))
    }

    #[test]
    fn program_paths_are_quoted_and_read_back() {
        assert_eq!(quote_arg("/opt/prism"), "/opt/prism");
        assert_eq!(quote_arg("/my apps/prism"), "\"/my apps/prism\"");
        assert_eq!(quote_arg("/a$b/x"), r#""/a\\$b/x""#);
        for path in ["/my apps/p", r#"/q"uote/p"#, r"/back\slash/p", "/a$b`c/p", "/semi;(x)/p"] {
            assert_eq!(split_exec(&exec_line(path, None)), Some(vec![path.to_owned()]), "{path}");
        }
        assert_eq!(exec_line("/100%/p", None), "/100%%/p");
        assert_eq!(split_exec("\"unterminated"), None);
    }

    #[test]
    fn arguments_are_kept_only_for_the_same_program() {
        assert_eq!(exec_line("/a b/prism", Some("prism --new %u")), "\"/a b/prism\" --new %u");
        assert_eq!(exec_line("/x/prism", Some("env A=1 prism %F")), "/x/prism %F");
    }

    #[test]
    fn a_bundled_entry_is_validated_and_rewritten() {
        let text = "[Desktop Entry]\nType=Application\nName=Kōon Capture\nName[tr]=Yakala\n\
                    Exec=koon-capture %f\nTryExec=koon-capture\nIcon=org.koon.Capture\nPath=rel\n\
                    Terminal=true\nNoDisplay=false\nActions=region;other;\n\n\
                    [Desktop Action region]\nName=Region\nExec=koon-capture --region\n\n\
                    [Desktop Action other]\nName=Other\nExec=rm -rf x\n";
        let bundled = Bundled::parse(text).expect("valid");
        let out = render(&meta("koon-apps"), Some(&bundled), "/d x/koon-capture", "/d x/i.svg", None);
        assert_eq!(line(&out, "Exec"), Some("\"/d x/koon-capture\" %f"));
        assert_eq!(line(&out, "Icon"), Some("/d x/i.svg"));
        assert_eq!(line(&out, "Terminal"), Some("false"));
        assert_eq!(line(&out, "Name[tr]"), Some("Yakala"));
        assert_eq!(line(&out, "Comment"), Some("Browse the web"), "a missing comment is added");
        assert_eq!(line(&out, "Actions"), Some("region;"));
        assert!(out.contains("Exec=\"/d x/koon-capture\" --region"), "{out}");
        assert!(!out.contains("rm -rf") && !out.contains("TryExec") && !out.contains("Path="), "{out}");

        for bad in [
            "",
            "Name=x",
            "[Desktop Entry]\nType=Link\nName=x\nExec=x",
            "[Desktop Entry]\nType=Application\nExec=x",
            "[Desktop Entry]\nType=Application\nName=x",
            "[Desktop Entry]\nType=Application\nName=x\nExec=\"x",
            "[Desktop Entry]\nType=Application\nName=x\nExec=x\ngarbage",
        ] {
            assert_eq!(Bundled::parse(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn categories_always_have_a_main_one() {
        assert_eq!(categories(&["network".into(), "WebBrowser".into()]), "Network;WebBrowser;");
        assert_eq!(categories(&["Cool;Tools".into()]), "Utility;");
    }

    #[tokio::test]
    async fn a_release_without_a_desktop_file_gets_one_with_the_built_in_icon() {
        let tmp = TempDir::new();
        let dirs = dirs(&tmp);
        let root = dirs.apps().join("prism/1.0");
        let program = root.join("prism-1.0/prism");
        put(&program, b"#!/bin/sh\n");

        add(&dirs, &meta("prism"), &program, Some(&root)).await.expect("added");
        let text = std::fs::read_to_string(dirs.share.join("applications/prism.desktop")).expect("entry");
        let icon = dirs.share.join("icons/hicolor/256x256/apps/koon-store-prism.png");
        assert!(icon.is_file());
        assert_eq!(line(&text, "Type"), Some("Application"));
        assert_eq!(line(&text, "Name"), Some("Prism"));
        assert_eq!(line(&text, "Categories"), Some("Network;WebBrowser;"));
        assert_eq!(line(&text, "StartupWMClass"), Some("prism"));
        assert_eq!(line(&text, "Terminal"), Some("false"));
        assert_eq!(line(&text, "Icon"), icon.to_str());
        assert_eq!(line(&text, "Exec"), Some(format!("\"{}\"", program.display()).as_str()));

        remove(&dirs, "prism").expect("removed");
        assert!(!has_entry(&dirs, "prism"));
        assert!(!icon.exists());
        assert_eq!(remove(&dirs, "prism"), Ok(()), "removing twice is fine");
    }

    #[test]
    fn removing_ignores_files_in_hicolor_and_what_is_already_gone() {
        let tmp = TempDir::new();
        let dirs = dirs(&tmp);
        let hicolor = dirs.share.join("icons/hicolor");
        put(&hicolor.join("index.theme"), b"[Icon Theme]\n");
        put(&hicolor.join("icon-theme.cache"), b"x");
        let icon = hicolor.join("scalable/apps/koon-store-koon-notes.svg");
        put(&icon, b"<svg/>");
        let entry = dirs.share.join("applications/koon-notes.desktop");
        put(&entry, format!("[Desktop Entry]\n{MARKER}=koon-notes\n").as_bytes());

        assert_eq!(remove(&dirs, "koon-notes"), Ok(()));
        assert!(!icon.exists() && !entry.exists());
        assert!(hicolor.join("index.theme").is_file(), "other files stay");

        // Done by hand before: the icon gone, the entry gone.
        assert_eq!(remove(&dirs, "koon-notes"), Ok(()));
        std::fs::remove_dir_all(&hicolor).expect("rm");
        assert_eq!(remove(&dirs, "koon-notes"), Ok(()));
    }

    #[test]
    fn an_entry_removed_by_hand_does_not_keep_the_icon() {
        let tmp = TempDir::new();
        let dirs = dirs(&tmp);
        let icon = dirs.share.join("icons/hicolor/256x256/apps/koon-store-prism.png");
        put(&icon, b"x");
        assert_eq!(remove(&dirs, "prism"), Ok(()));
        assert!(!icon.exists());
    }

    #[tokio::test]
    async fn the_bundled_entry_and_icon_are_used() {
        let tmp = TempDir::new();
        let dirs = dirs(&tmp);
        let root = dirs.apps().join("koon-apps/1.0");
        let program = root.join("suite/bin/koon-hub");
        put(&program, b"#!/bin/sh\n");
        let entry = |exec: &str, extra: &str| {
            format!("[Desktop Entry]\nType=Application\nName=Hub\nExec={exec}\nIcon=org.koon.Hub\n{extra}")
        };
        put(&root.join("suite/etc/xdg/autostart/a.desktop"), entry("koon-hub", "").as_bytes());
        put(&root.join("suite/share/applications/org.koon.Capture.desktop"), entry("koon-capture", "").as_bytes());
        put(
            &root.join("suite/share/applications/org.koon.Hub.desktop"),
            entry("koon-hub", "StartupWMClass=org.koon.Hub\n").as_bytes(),
        );
        put(&root.join("suite/share/icons/hicolor/512x512/apps/org.koon.Hub.png"), &png(512));
        put(&root.join("suite/share/icons/hicolor/scalable/apps/org.koon.Hub.svg"), b"<svg/>");

        add(&dirs, &meta("koon-apps"), &program, Some(&root)).await.expect("added");
        let text = std::fs::read_to_string(dirs.share.join("applications/org.koon.Hub.desktop")).expect("entry");
        let icon = dirs.share.join("icons/hicolor/scalable/apps/koon-store-koon-apps.svg");
        assert_eq!(line(&text, "Icon"), icon.to_str());
        assert_eq!(line(&text, "StartupWMClass"), Some("org.koon.Hub"));
        assert_eq!(std::fs::read(icon).expect("icon"), b"<svg/>");
    }

    #[tokio::test]
    async fn other_peoples_working_launchers_are_left_alone() {
        let tmp = TempDir::new();
        let dirs = dirs(&tmp);
        let program = dirs.apps().join("prism/1.0-Prism.AppImage");
        put(&program, b"x");
        let theirs = dirs.share.join("applications/prism.desktop");
        let working = "[Desktop Entry]\nType=Application\nName=Mine\nExec=/bin/sh\n";
        put(&theirs, working.as_bytes());

        add(&dirs, &meta("prism"), &program, None).await.expect("added");
        assert_eq!(std::fs::read_to_string(&theirs).expect("theirs"), working);
        assert!(dirs.share.join("applications/koon-store-prism.desktop").is_file());
        remove(&dirs, "prism").expect("removed");
        assert!(theirs.is_file());

        // One whose program is gone is replaced, and kept beside it.
        let broken = "[Desktop Entry]\nType=Application\nName=Old\nExec=/not/there\n";
        put(&theirs, broken.as_bytes());
        add(&dirs, &meta("prism"), &program, None).await.expect("added");
        assert!(is_ours(&std::fs::read_to_string(&theirs).expect("new"), "prism"));
        let backup = theirs.with_extension("desktop.orig");
        assert_eq!(std::fs::read_to_string(backup).expect("backup"), broken);
    }

    #[tokio::test]
    async fn a_system_launcher_of_the_same_name_is_not_hidden() {
        let tmp = TempDir::new();
        let dirs = dirs(&tmp);
        put(&tmp.path().join("system/applications/koon-notes.desktop"), b"[Desktop Entry]\n");
        let program = dirs.apps().join("koon-notes/1.0-Notes.AppImage");
        put(&program, b"x");
        add(&dirs, &meta("koon-notes"), &program, None).await.expect("added");
        assert!(!dirs.share.join("applications/koon-notes.desktop").exists());
        assert!(has_entry(&dirs, "koon-notes"));
    }

    /// The dock pin and `mimeapps.list` name `prism.desktop`: the store's copy
    /// must answer to it, as a browser, and give it back when it is removed.
    #[tokio::test]
    async fn a_newer_prism_takes_over_the_systems_launcher() {
        let tmp = TempDir::new();
        let dirs = dirs(&tmp);
        let entry = "[Desktop Entry]\nType=Application\nName=Prism\nExec=prism %u\nTryExec=prism\nIcon=prism\n\
                     StartupWMClass=prism\nMimeType=text/html;x-scheme-handler/http;x-scheme-handler/https;\n";
        let system = tmp.path().join("system/applications/prism.desktop");
        put(&system, entry.as_bytes());
        let root = dirs.apps().join("prism/0.1.10");
        let program = root.join("prism-0.1.10-linux-x86_64/prism");
        put(&program, b"#!/bin/sh\n");
        put(&root.join("prism-0.1.10-linux-x86_64/share/applications/prism.desktop"), entry.as_bytes());

        add(&dirs, &meta("prism"), &program, Some(&root)).await.expect("added");
        let ours = dirs.share.join("applications/prism.desktop");
        let text = std::fs::read_to_string(&ours).expect("the same name");
        assert_eq!(line(&text, "Exec"), Some(format!("\"{}\" %u", program.display()).as_str()));
        assert_eq!(line(&text, "StartupWMClass"), Some("prism"));
        assert!(line(&text, "MimeType").is_some_and(|m| m.contains("x-scheme-handler/https;")), "{text}");

        remove(&dirs, "prism").expect("removed");
        assert!(!ours.exists() && system.is_file());
    }
}
