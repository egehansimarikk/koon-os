//! Icons: a handful of built-in symbolic SVGs for shell chrome, plus a small
//! freedesktop icon-theme resolver for application icons.
//!
//! Themes are searched in order: `$KOON_ICON_THEME`, the GTK icon theme
//! (`gtk-icon-theme-name` in `~/.config/gtk-{4,3}.0/settings.ini`), the
//! themes they inherit from (`Inherits=` in `index.theme`), a few popular
//! themes and `hicolor`, then `/usr/share/pixmaps`. Inside a theme the
//! directories come from its `index.theme` (so layouts like WhiteSur's
//! `apps/scalable` are found); themes without one are probed with the common
//! layouts. Results are cached per process.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

/// Built-in monochrome icons (24×24, white strokes, drawn in any colour). The
/// files are in `ui/icons`; `.slint` files take theirs from there directly.
pub mod symbolic {
    macro_rules! icon {
        ($name:literal) => {
            include_bytes!(concat!("../ui/icons/", $name, ".svg"))
        };
    }

    /// The Kōon OS logo.
    pub const LOGO: &[u8] = include_bytes!("../../../assets/icons/koon-logo.svg");

    pub const VOLUME: &[u8] = icon!("volume");
    pub const VOLUME_MUTED: &[u8] = icon!("volume-muted");
    pub const WIFI: &[u8] = icon!("wifi");
    /// Wi-Fi with a fair and a weak signal: the missing arcs are faint.
    const WIFI_FAIR: &[u8] = icon!("wifi-fair");
    const WIFI_WEAK: &[u8] = icon!("wifi-weak");
    /// Wi-Fi icon for a signal strength in percent.
    pub fn wifi(strength: u8) -> &'static [u8] {
        match crate::dbus::network::signal_level(strength) {
            1 => WIFI_WEAK,
            2 => WIFI_FAIR,
            _ => WIFI,
        }
    }
    pub const ETHERNET: &[u8] = icon!("ethernet");
    pub const OFFLINE: &[u8] = icon!("offline");
    pub const BATTERY: &[u8] = icon!("battery");
    pub const BATTERY_CHARGING: &[u8] = icon!("battery-charging");
    /// Battery filled to a quarter, half, three quarters and completely.
    const BATTERY_LEVELS: [&[u8]; 4] = [
        icon!("battery-25"),
        icon!("battery-50"),
        icon!("battery-75"),
        icon!("battery-100"),
    ];
    /// Battery icon for a charge in percent.
    pub fn battery(percent: u8, charging: bool) -> &'static [u8] {
        match percent {
            _ if charging => BATTERY_CHARGING,
            0..=9 => BATTERY,
            10..=37 => BATTERY_LEVELS[0],
            38..=62 => BATTERY_LEVELS[1],
            63..=87 => BATTERY_LEVELS[2],
            _ => BATTERY_LEVELS[3],
        }
    }
    pub const POWER: &[u8] = icon!("power");
    pub const LOCK: &[u8] = icon!("lock");
    pub const SUSPEND: &[u8] = icon!("suspend");
    pub const LOGOUT: &[u8] = icon!("logout");
    pub const RESTART: &[u8] = icon!("restart");
    pub const CLOSE: &[u8] = icon!("close");
    pub const SEARCH: &[u8] = icon!("search");
    pub const APPS: &[u8] = icon!("apps");
    pub const BELL: &[u8] = icon!("bell");
    /// Muted bell (Do Not Disturb on).
    pub const BELL_OFF: &[u8] = icon!("bell-off");
    /// Do Not Disturb (crescent moon).
    pub const CLOCK: &[u8] = icon!("clock");
    pub const MOON: &[u8] = icon!("moon");
    pub const BLUETOOTH: &[u8] = icon!("bluetooth");
    pub const BLUETOOTH_CONNECTED: &[u8] = icon!("bluetooth-connected");
    pub const BLUETOOTH_OFF: &[u8] = icon!("bluetooth-off");
    pub const LOCATION: &[u8] = icon!("location");
    /// Brightness (sun).
    pub const SUN: &[u8] = icon!("sun");
    /// Power profile (gauge).
    pub const GAUGE: &[u8] = icon!("gauge");
    pub const LEAF: &[u8] = icon!("leaf");
    pub const MUSIC: &[u8] = icon!("music");
    pub const PLAY: &[u8] = icon!("play");
    pub const PAUSE: &[u8] = icon!("pause");
    pub const NEXT: &[u8] = icon!("next");
    pub const PREVIOUS: &[u8] = icon!("previous");
    pub const CHEVRON_RIGHT: &[u8] = icon!("chevron-right");
    pub const CHEVRON_LEFT: &[u8] = icon!("chevron-left");
    pub const CHEVRON_DOWN: &[u8] = icon!("chevron-down");
    pub const CHEVRON_UP: &[u8] = icon!("chevron-up");
    /// Appearance (painter's palette).
    pub const PALETTE: &[u8] = icon!("palette");
    /// Monitor.
    pub const DISPLAY: &[u8] = icon!("display");
    /// Information (About).
    pub const INFO: &[u8] = icon!("info");
    pub const FOLDER: &[u8] = icon!("folder");
    /// Source code (`</>`).
    pub const CODE: &[u8] = icon!("code");
    /// Support / donate.
    pub const HEART: &[u8] = icon!("heart");
    pub const CHECK: &[u8] = icon!("check");
    pub const ARROW_RIGHT: &[u8] = icon!("arrow-right");
    pub const HEADPHONES: &[u8] = icon!("headphones");
    pub const SPEAKER: &[u8] = icon!("speaker");
    pub const KEYBOARD: &[u8] = icon!("keyboard");
    pub const USER: &[u8] = icon!("user");
    pub const FINGERPRINT: &[u8] = icon!("fingerprint");
    /// Warning triangle (Caps Lock on, errors).
    pub const ALERT: &[u8] = icon!("alert");
    pub const TRASH: &[u8] = icon!("trash");
    pub const SETTINGS: &[u8] = icon!("settings");
    /// Cog wheel: opens Kōon Settings.
    pub const GEAR: &[u8] = icon!("gear");
    /// Show password.
    pub const EYE: &[u8] = icon!("eye");
    /// Hide password.
    pub const EYE_OFF: &[u8] = icon!("eye-off");
    /// Headset (headphones with a boom microphone).
    pub const HEADSET: &[u8] = icon!("headset");
    pub const MOUSE: &[u8] = icon!("mouse");
    pub const GAMEPAD: &[u8] = icon!("gamepad");
    pub const PHONE: &[u8] = icon!("phone");
    /// Administrator access (polkit dialog).
    pub const SHIELD: &[u8] = icon!("shield");
    /// Software installation and updates.
    pub const PACKAGE: &[u8] = icon!("package");
    /// A command run in a shell.
    pub const TERMINAL: &[u8] = icon!("terminal");
    pub const EQUALS: &[u8] = icon!("equals");
    /// Disks and storage.
    pub const DISK: &[u8] = icon!("disk");
    // The rest of what the sidebars, the overlay and the bar show.
    pub const SPARK: &[u8] = icon!("spark");
    pub const EDIT: &[u8] = icon!("edit");
    pub const CALENDAR: &[u8] = icon!("calendar");
    pub const TODO: &[u8] = icon!("todo");
    pub const TIMER: &[u8] = icon!("timer");
    pub const MIC: &[u8] = icon!("mic");
    pub const MIC_OFF: &[u8] = icon!("mic-off");
    pub const SNIP: &[u8] = icon!("snip");
    pub const TRANSLATE: &[u8] = icon!("translate");
    pub const IMAGE: &[u8] = icon!("image");
    pub const COFFEE: &[u8] = icon!("coffee");
    pub const EQUALIZER: &[u8] = icon!("equalizer");
    pub const BOLT: &[u8] = icon!("bolt");
    pub const CHIP: &[u8] = icon!("chip");
    pub const MEMORY: &[u8] = icon!("memory");
    pub const SWAP: &[u8] = icon!("swap");
    pub const TASKS: &[u8] = icon!("tasks");
    pub const CLEAR_ALL: &[u8] = icon!("clear-all");
    pub const COPY: &[u8] = icon!("copy");
    pub const PIN: &[u8] = icon!("pin");
    pub const PLUS: &[u8] = icon!("plus");
    pub const MINUS: &[u8] = icon!("minus");
    pub const CLOUD: &[u8] = icon!("cloud");
    pub const PARTLY_CLOUDY: &[u8] = icon!("partly-cloudy");
    pub const RAIN: &[u8] = icon!("rain");
    pub const SNOW: &[u8] = icon!("snow");
    pub const FOG: &[u8] = icon!("fog");
    pub const STORM: &[u8] = icon!("storm");
    pub const CAMERA: &[u8] = icon!("camera");
    pub const HOME: &[u8] = icon!("home");
    pub const DOWNLOAD: &[u8] = icon!("download");
    pub const MOVIE: &[u8] = icon!("movie");
    pub const WALLPAPER: &[u8] = icon!("wallpaper");
    pub const DICE: &[u8] = icon!("dice");
    pub const OPEN: &[u8] = icon!("open");
    pub const DROP: &[u8] = icon!("drop");
    pub const WIND: &[u8] = icon!("wind");
    pub const COLORIZE: &[u8] = icon!("colorize");
    pub const CROSSHAIR: &[u8] = icon!("crosshair");
    pub const NOTE: &[u8] = icon!("note");
    pub const RECORD: &[u8] = icon!("record");
    pub const SEND: &[u8] = icon!("send");
    pub const SHUFFLE: &[u8] = icon!("shuffle");
    pub const UPDATE: &[u8] = icon!("update");
    pub const GRID: &[u8] = icon!("grid");
    pub const TASK_VIEW: &[u8] = icon!("task-view");
    pub const FLASK: &[u8] = icon!("flask");
    pub const FLAG: &[u8] = icon!("flag");
    pub const BACK: &[u8] = icon!("back");
    pub const STOP: &[u8] = icon!("stop");
    pub const BRUSH: &[u8] = icon!("brush");
    pub const KEYBOARD_HIDE: &[u8] = icon!("keyboard-hide");
    pub const BACKSPACE: &[u8] = icon!("backspace");
    pub const ENTER: &[u8] = icon!("enter");
    pub const CURSOR: &[u8] = icon!("cursor");
    pub const MAGNET: &[u8] = icon!("magnet");
    /// Fallback for applications without a resolvable icon.
    pub const APP_FALLBACK: &[u8] = icon!("app-fallback");
}

/// A built-in icon for a Slint `Icon`, which gives it its colour. Every call
/// returns the same picture, so setting it again changes nothing.
pub fn glyph(bytes: &'static [u8]) -> slint::Image {
    thread_local! {
        static LOADED: RefCell<HashMap<*const u8, slint::Image>> = RefCell::default();
    }
    let load = || {
        slint::Image::load_from_svg_data(bytes).unwrap_or_else(|err| {
            log::error!("a built-in icon is broken: {err}");
            slint::Image::default()
        })
    };
    LOADED.with_borrow_mut(|loaded| loaded.entry(bytes.as_ptr()).or_insert_with(load).clone())
}

/// Themes probed in order after `$KOON_ICON_THEME`.
const FALLBACK_THEMES: &[&str] = &[
    "Papirus-Dark",
    "Papirus",
    "breeze-dark",
    "breeze",
    "Adwaita",
    "hicolor",
];

fn icon_base_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
        dirs.push(home.join(".icons"));
    }
    dirs.push(crate::desktop::data_home().join("icons"));
    for d in crate::desktop::data_dirs() {
        dirs.push(d.join("icons"));
    }
    dirs
}

/// Theme names in search order (computed once per process).
fn themes() -> &'static [String] {
    static THEMES: OnceLock<Vec<String>> = OnceLock::new();
    THEMES.get_or_init(|| {
        let mut wanted = Vec::new();
        if let Ok(t) = std::env::var("KOON_ICON_THEME")
            && !t.is_empty()
        {
            wanted.push(t);
        }
        wanted.extend(gtk_icon_theme());
        wanted.extend(FALLBACK_THEMES.iter().map(|s| s.to_string()));
        let bases = icon_base_dirs();
        theme_chain(wanted, |name| {
            bases
                .iter()
                .find_map(|b| std::fs::read_to_string(b.join(name).join("index.theme")).ok())
                .map(|data| parse_index(&data).inherits)
                .unwrap_or_default()
        })
    })
}

/// `wanted` with each theme followed by what it inherits (breadth-first,
/// no duplicates); `hicolor` always comes last, as the spec requires.
fn theme_chain(wanted: Vec<String>, inherits: impl Fn(&str) -> Vec<String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut queue: std::collections::VecDeque<String> = wanted.into();
    while let Some(name) = queue.pop_front() {
        if name == "hicolor" || out.contains(&name) {
            continue;
        }
        queue.extend(inherits(&name));
        out.push(name);
    }
    out.push("hicolor".into());
    out
}

/// The icon theme chosen in the GTK settings, if any.
fn gtk_icon_theme() -> Option<String> {
    let config = crate::config::config_home();
    ["gtk-4.0", "gtk-3.0"].iter().find_map(|dir| {
        let data = std::fs::read_to_string(config.join(dir).join("settings.ini")).ok()?;
        data.lines().find_map(|line| {
            let (key, value) = line.split_once('=')?;
            let value = value.trim().trim_matches('"');
            (key.trim() == "gtk-icon-theme-name" && !value.is_empty()).then(|| value.to_string())
        })
    })
}

/// The parts of an `index.theme` the resolver uses.
#[derive(Debug, Default, Clone, PartialEq)]
struct ThemeIndex {
    inherits: Vec<String>,
    /// `Directories=` (and `ScaledDirectories=`) with their nominal size;
    /// `None` for scalable ones.
    dirs: Vec<(String, Option<u16>)>,
}

fn parse_index(data: &str) -> ThemeIndex {
    let mut index = ThemeIndex::default();
    let mut listed: Vec<String> = Vec::new();
    let mut sizes: HashMap<String, (Option<u16>, bool)> = HashMap::new();
    let mut section = String::new();
    for line in data.lines().map(str::trim) {
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            section = name.to_string();
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let (key, value) = (key.trim(), value.trim());
        let list = || {
            value
                .split(',')
                .map(str::trim)
                .filter(|v| !v.is_empty())
                .map(String::from)
        };
        if section == "Icon Theme" {
            match key {
                "Inherits" => index.inherits = list().collect(),
                "Directories" | "ScaledDirectories" => listed.extend(list()),
                _ => {}
            }
        } else {
            let entry = sizes.entry(section.clone()).or_insert((None, false));
            match key {
                "Size" => entry.0 = value.parse().ok(),
                "Type" => entry.1 = value.eq_ignore_ascii_case("Scalable"),
                _ => {}
            }
        }
    }
    for dir in listed {
        let (size, scalable) = sizes.get(&dir).copied().unwrap_or_default();
        let scalable = scalable || dir.split('/').any(|c| c == "scalable");
        if !index.dirs.iter().any(|(d, _)| *d == dir) {
            index.dirs.push((dir, if scalable { None } else { size }));
        }
    }
    index
}

/// Sub-directories of a theme with this `index` to probe for `contexts`,
/// best first: per context scalable, then the closest size that is not
/// smaller, then smaller ones, symbolic last.
fn index_subdirs(index: &ThemeIndex, size: u16, contexts: &[&str]) -> Vec<String> {
    let rank = |dir: &str, s: Option<u16>| match s {
        _ if dir.split('/').any(|c| c == "symbolic") => (3, 0),
        None => (0, 0),
        Some(s) if s >= size => (1, s - size),
        Some(s) => (2, size - s),
    };
    let mut out = Vec::new();
    for ctx in contexts {
        let mut dirs: Vec<(&str, (u8, u16))> = index
            .dirs
            .iter()
            .filter(|(d, _)| {
                d.split('/')
                    .any(|c| c == *ctx || c.strip_suffix("@2x") == Some(ctx))
            })
            .map(|(d, s)| (d.as_str(), rank(d, *s)))
            .collect();
        dirs.sort_by_key(|(_, r)| *r);
        out.extend(dirs.into_iter().map(|(d, _)| d.to_string()));
    }
    out
}

/// The directories to probe inside `theme_dir`, from its `index.theme`
/// (cached) or, without one, the common layouts.
fn subdirs_for(theme_dir: &Path, size: u16, contexts: &[&str]) -> Vec<String> {
    type Cache = Mutex<HashMap<PathBuf, Option<ThemeIndex>>>;
    static INDEXES: OnceLock<Cache> = OnceLock::new();
    let cache = INDEXES.get_or_init(Default::default);
    let index = cache.lock().ok().and_then(|mut c| {
        c.entry(theme_dir.to_path_buf())
            .or_insert_with(|| {
                std::fs::read_to_string(theme_dir.join("index.theme"))
                    .ok()
                    .map(|d| parse_index(&d))
                    .filter(|i| !i.dirs.is_empty())
            })
            .clone()
    });
    match index {
        Some(index) => index_subdirs(&index, size, contexts),
        None => theme_subdirs(size, contexts),
    }
}

/// Icon-theme contexts probed by [`lookup`] (application icons).
const APP_CONTEXTS: &[&str] = &["apps"];
/// Contexts probed by [`lookup_status`]: tray icons live in `status` or
/// `panel` (Papirus) as often as in `apps`.
const STATUS_CONTEXTS: &[&str] = &["status", "panel", "apps", "devices"];

/// Find the best file for application icon `name` at roughly `size` pixels.
pub fn lookup(name: &str, size: u16) -> Option<PathBuf> {
    lookup_cached(name, size, APP_CONTEXTS)
}

/// Like [`lookup`], but for status/tray icons (`status`, `panel`, `apps`
/// and `devices` contexts).
pub fn lookup_status(name: &str, size: u16) -> Option<PathBuf> {
    lookup_cached(name, size, STATUS_CONTEXTS)
}

fn lookup_cached(name: &str, size: u16, contexts: &'static [&'static str]) -> Option<PathBuf> {
    type Cache = Mutex<HashMap<(String, u16, usize), Option<PathBuf>>>;
    static CACHE: OnceLock<Cache> = OnceLock::new();
    let cache = CACHE.get_or_init(Default::default);
    // The context list is a static, so its address identifies it.
    let key = (name.to_string(), size, contexts.as_ptr() as usize);
    if let Some(hit) = cache.lock().ok().and_then(|c| c.get(&key).cloned()) {
        return hit;
    }
    let found = lookup_uncached(name, size, contexts);
    if found.is_some()
        && let Ok(mut c) = cache.lock()
    {
        c.insert(key, found.clone());
    }
    found
}

fn lookup_uncached(name: &str, size: u16, contexts: &[&str]) -> Option<PathBuf> {
    let as_path = Path::new(name);
    if as_path.is_absolute() {
        if as_path.is_file() {
            return Some(as_path.to_path_buf());
        }
        return ["png", "svg"]
            .into_iter()
            .map(|ext| PathBuf::from(format!("{name}.{ext}")))
            .find(|p| p.is_file());
    }
    // Some entries wrongly include an extension in `Icon=`.
    let stem = name
        .strip_suffix(".png")
        .or_else(|| name.strip_suffix(".svg"))
        .or_else(|| name.strip_suffix(".xpm"))
        .unwrap_or(name);

    let bases = icon_base_dirs();
    for theme in themes() {
        for base in &bases {
            let theme_dir = base.join(theme);
            if !theme_dir.is_dir() {
                continue;
            }
            let mut dirs = subdirs_for(&theme_dir, size, contexts);
            if theme == "hicolor" {
                dirs.push(String::new());
                // Steam also installs non-standard sizes without index.theme.
                if let Ok(entries) = std::fs::read_dir(&theme_dir) {
                    let mut extra: Vec<_> = entries
                        .flatten()
                        .filter_map(|entry| {
                            let name = entry.file_name().into_string().ok()?;
                            let (w, h) = name.split_once('x')?;
                            let dir = format!("{name}/apps");
                            (w == h && w.parse::<u16>().is_ok() && !dirs.contains(&dir))
                                .then_some(dir)
                        })
                        .collect();
                    extra.sort();
                    dirs.extend(extra);
                }
            }
            for sub in &dirs {
                for ext in ["svg", "png"] {
                    let candidate = theme_dir.join(sub).join(format!("{stem}.{ext}"));
                    if candidate.is_file() {
                        return Some(candidate);
                    }
                }
            }
        }
    }
    for dir in crate::desktop::data_dirs() {
        for ext in ["svg", "png"] {
            let candidate = dir.join("pixmaps").join(format!("{stem}.{ext}"));
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

/// Find icon `name` inside one directory: directly in it, or in an
/// icon-theme layout below it (`22x22/apps/…`, `hicolor/22x22/status/…`).
/// Used for a tray item's private `IconThemePath`; not cached.
pub fn lookup_in_dir(dir: &Path, name: &str, size: u16) -> Option<PathBuf> {
    let name = name
        .strip_suffix(".png")
        .or_else(|| name.strip_suffix(".svg"))
        .unwrap_or(name);
    let mut candidates = vec![dir.to_path_buf()];
    for sub in theme_subdirs(size, STATUS_CONTEXTS) {
        candidates.push(dir.join(&sub));
        candidates.push(dir.join("hicolor").join(&sub));
    }
    candidates.into_iter().find_map(|base| {
        ["svg", "png"]
            .into_iter()
            .map(|ext| base.join(format!("{name}.{ext}")))
            .find(|c| c.is_file())
    })
}

/// Sub-directories of an icon theme to probe for `contexts`, best size first.
fn theme_subdirs(size: u16, contexts: &[&str]) -> Vec<String> {
    let sizes = preferred_sizes(size);
    let mut subdirs = Vec::new();
    for ctx in contexts {
        subdirs.push(format!("scalable/{ctx}"));
        for s in &sizes {
            subdirs.push(format!("{s}x{s}/{ctx}")); // hicolor, Papirus, Adwaita
            subdirs.push(format!("{ctx}/{s}")); // breeze
        }
        subdirs.push(format!("{ctx}/scalable")); // WhiteSur, Tela
        subdirs.push(format!("symbolic/{ctx}"));
    }
    subdirs
}

/// Sizes to probe, closest-but-not-smaller first, then larger, then smaller.
fn preferred_sizes(size: u16) -> Vec<u16> {
    const KNOWN: &[u16] = &[16, 22, 24, 32, 48, 64, 96, 128, 256, 512];
    let mut bigger: Vec<u16> = KNOWN.iter().copied().filter(|s| *s >= size).collect();
    let mut smaller: Vec<u16> = KNOWN.iter().copied().filter(|s| *s < size).collect();
    smaller.reverse();
    bigger.append(&mut smaller);
    bigger
}

#[cfg(test)]
mod tests {
    use super::*;

    const INDEX: &str = "[Icon Theme]\nName=WhiteSur-dark\nInherits=WhiteSur,hicolor\n\
        Directories=apps/22,apps/scalable,apps/symbolic,status/16,48x48/apps\n\n\
        [apps/22]\nSize=22\nContext=Applications\n\n\
        [apps/scalable]\nSize=48\nType=Scalable\nMinSize=16\nMaxSize=512\n\n\
        [apps/symbolic]\nSize=16\nType=Scalable\n\n\
        [48x48/apps]\nSize=48\n\n[status/16]\nSize=16\n";

    #[test]
    fn index_theme_directories_and_inherits() {
        let index = parse_index(INDEX);
        assert_eq!(index.inherits, ["WhiteSur", "hicolor"]);
        assert_eq!(
            index_subdirs(&index, 44, &["apps"]),
            ["apps/scalable", "48x48/apps", "apps/22", "apps/symbolic"]
        );
        assert_eq!(index_subdirs(&index, 16, &["status"]), ["status/16"]);
    }

    #[test]
    fn theme_chain_follows_inherits_with_hicolor_last() {
        let chain = theme_chain(
            vec!["WhiteSur-dark".into(), "Papirus".into()],
            |name| match name {
                "WhiteSur-dark" => vec!["hicolor".into(), "breeze".into()],
                "breeze" => vec!["hicolor".into()],
                _ => Vec::new(),
            },
        );
        assert_eq!(chain, ["WhiteSur-dark", "Papirus", "breeze", "hicolor"]);
    }

    #[test]
    fn size_preference_prefers_exact_then_larger() {
        assert_eq!(&preferred_sizes(48)[..3], &[48, 64, 96]);
        assert_eq!(*preferred_sizes(48).last().unwrap(), 16);
    }
}
