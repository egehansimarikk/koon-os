//! Dock pins changed from the dock itself (right click → Pin / Unpin),
//! stored in `$XDG_CONFIG_HOME/koon-shell/dock-pins.json`.
//!
//! When the file exists it replaces `[dock].pinned` from `shell.toml`; the
//! config value stays the default for users who never pin from the dock.
//!
//! ```json
//! { "pinned": ["firefox.desktop", "foot.desktop"] }
//! ```
//!
//! A `shell.toml` pin may list alternatives separated by `|`
//! (`"org.gnome.Nautilus.desktop|org.kde.dolphin.desktop"`): [`resolve`]
//! keeps the first one that is installed, so the default list pins one file
//! manager, one browser and one terminal whichever of them a system has.
//! The pins file only ever holds plain ids, so it keeps those of apps that
//! Kōon has replaced since: [`choose`] pins their successors.

use std::io;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
struct PinsFile {
    pinned: Vec<String>,
}

/// Location of the pins file.
pub fn path() -> PathBuf {
    crate::config::config_home().join("koon-shell/dock-pins.json")
}

/// Pinned desktop ids from the pins file; `None` when there is no file
/// (or it cannot be read), so the caller falls back to `shell.toml`.
pub fn load() -> Option<Vec<String>> {
    let path = path();
    let data = std::fs::read_to_string(&path).ok()?;
    match parse(&data) {
        Some(pins) => Some(pins),
        None => {
            log::warn!("ignoring malformed {}", path.display());
            None
        }
    }
}

/// Write `pins` atomically (temp file + rename). Blocking: call it from
/// `tokio::task::spawn_blocking`.
pub fn save(pins: &[String]) -> io::Result<()> {
    let path = path();
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, serialize(pins))?;
    std::fs::rename(&tmp, &path)
}

/// Separator between alternatives inside one pin.
pub const ALTERNATIVES: char = '|';

/// Apps that Kōon pinned once and has replaced, with their successors.
const REPLACED: [(&str, &str); 6] = [
    ("pcmanfm-qt.desktop", "org.gnome.Nautilus.desktop"),
    ("foot.desktop", "kitty.desktop"),
    ("org.koon.Browser.desktop", "prism.desktop"),
    (
        "com.github.wwmm.easyeffects.desktop",
        "io.github.egehansimarikk.koondsp.desktop",
    ),
    (
        "me.timschneeberger.jdsp4linux.desktop",
        "io.github.egehansimarikk.koondsp.desktop",
    ),
    (
        "org.koon.Audio.desktop",
        "io.github.egehansimarikk.koondsp.desktop",
    ),
];

/// The desktop ids to pin: the `saved` ones, else the `configured` ones. An
/// app that Kōon has replaced becomes its successor once it is gone. If
/// none of the apps is installed, the list is out of date and the next one is
/// used, in the end the built-in one; an empty list is a choice and stays.
pub fn choose(
    saved: Option<Vec<String>>,
    configured: &[String],
    installed: impl Fn(&str) -> bool,
) -> Vec<String> {
    let default = crate::config::Config::default().dock.pinned;
    let lists = [saved, Some(configured.to_vec()), Some(default)];
    let mut first = None;
    for list in lists.into_iter().flatten() {
        let current = |pin: String| {
            let successor = REPLACED.iter().find(|(old, _)| *old == pin);
            match successor {
                Some((_, new)) if !installed(&pin) && installed(new) => (*new).to_string(),
                _ => pin,
            }
        };
        let list: Vec<String> = list.into_iter().map(current).collect();
        let pins = resolve(&list, &installed);
        if list.is_empty() || pins.iter().any(|id| installed(id)) {
            return pins;
        }
        first.get_or_insert(pins);
    }
    first.unwrap_or_default()
}

/// Turn configured pins into plain desktop ids, in order and without
/// duplicates. A pin with alternatives becomes its first installed id (or
/// nothing when none is installed); a plain pin stays even if it is not
/// installed right now, so an uninstalled app keeps its place.
pub fn resolve(pins: &[String], installed: impl Fn(&str) -> bool) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for pin in pins {
        let id = if pin.contains(ALTERNATIVES) {
            pin.split(ALTERNATIVES)
                .map(str::trim)
                .find(|alt| !alt.is_empty() && installed(alt))
        } else {
            Some(pin.trim()).filter(|id| !id.is_empty())
        };
        if let Some(id) = id
            && !out.iter().any(|o| o == id)
        {
            out.push(id.to_string());
        }
    }
    out
}

fn parse(data: &str) -> Option<Vec<String>> {
    serde_json::from_str::<PinsFile>(data)
        .ok()
        .map(|f| f.pinned)
}

fn serialize(pins: &[String]) -> String {
    let file = PinsFile {
        pinned: pins.to_vec(),
    };
    let mut json = serde_json::to_string_pretty(&file).unwrap_or_else(|_| "{}".into());
    json.push('\n');
    json
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip() {
        let pins = vec!["firefox.desktop".to_string(), "foot.desktop".to_string()];
        assert_eq!(parse(&serialize(&pins)), Some(pins));
    }

    #[test]
    fn resolves_alternatives_to_the_first_installed_id() {
        let installed = |id: &str| ["org.mozilla.firefox.desktop", "kitty.desktop"].contains(&id);
        let pins: Vec<String> = [
            "firefox.desktop|org.mozilla.firefox.desktop|chromium.desktop",
            "org.gnome.Nautilus.desktop|org.kde.dolphin.desktop",
            "kitty.desktop | foot.desktop",
            "kitty.desktop",
            "code.desktop",
        ]
        .map(String::from)
        .to_vec();
        assert_eq!(
            resolve(&pins, installed),
            [
                "org.mozilla.firefox.desktop",
                "kitty.desktop",
                "code.desktop"
            ]
        );
    }

    fn strings(ids: &[&str]) -> Vec<String> {
        ids.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn outdated_pins_do_not_empty_the_dock() {
        let installed = |id: &str| {
            [
                "org.gnome.Nautilus.desktop",
                "org.mozilla.firefox.desktop",
                "kitty.desktop",
                "prism.desktop",
            ]
            .contains(&id)
        };
        let configured = strings(&["org.gnome.Nautilus.desktop", "prism.desktop"]);
        let choose = |saved: Option<&[&str]>, configured: &[String]| {
            choose(saved.map(strings), configured, installed)
        };
        assert_eq!(choose(None, &configured), configured);
        // What a pin saved in December 2026's first images left behind.
        let old = [
            "pcmanfm-qt.desktop",
            "org.mozilla.firefox.desktop",
            "foot.desktop",
            "code.desktop",
        ];
        let new = [
            "org.gnome.Nautilus.desktop",
            "org.mozilla.firefox.desktop",
            "kitty.desktop",
            "code.desktop",
        ];
        assert_eq!(choose(Some(&old), &configured), new);
        // Nothing of it is there any more.
        assert_eq!(choose(Some(&["gone.desktop"]), &configured), configured);
        let stale = strings(&["gone.desktop"]);
        let default = choose(Some(&["gone.desktop"]), &stale);
        assert!(default.contains(&"kitty.desktop".to_string()));
        // Everything was unpinned on purpose.
        assert!(choose(Some(&[]), &configured).is_empty());
    }

    #[test]
    fn replaced_apps_stay_while_they_are_installed() {
        let pins = strings(&["foot.desktop", "kitty.desktop"]);
        assert_eq!(choose(Some(pins.clone()), &[], |_| true), pins);
        // The successor is not pinned twice.
        let installed = |id: &str| id == "kitty.desktop";
        assert_eq!(choose(Some(pins), &[], installed), ["kitty.desktop"]);
    }

    #[test]
    fn rejects_garbage() {
        assert_eq!(parse("not json"), None);
        assert_eq!(parse("{\"pinned\": 3}"), None);
        assert_eq!(parse("{}"), None);
    }
}
