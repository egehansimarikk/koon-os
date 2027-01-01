//! The apps pinned to the dock: `dock.pinnedApps` of `impulse.json`, by their
//! desktop ids without `.desktop`.
//!
//! Until version 0.1.13 the dock kept them in
//! `$XDG_CONFIG_HOME/koon-shell/dock-pins.json`. That list counts until the
//! first change, which puts it aside.

use std::io;
use std::path::PathBuf;

use serde::Deserialize;

use crate::impulse::{DEFAULTS, Options};

const KEY: &str = "dock.pinnedApps";

fn old_path() -> PathBuf {
    crate::config::config_home().join("koon-shell/dock-pins.json")
}

fn old() -> Option<Vec<String>> {
    parse(&std::fs::read_to_string(old_path()).ok()?)
}

fn parse(data: &str) -> Option<Vec<String>> {
    #[derive(Deserialize)]
    struct PinsFile {
        pinned: Vec<String>,
    }
    serde_json::from_str::<PinsFile>(data)
        .ok()
        .map(|f| f.pinned)
}

/// The desktop ids to pin, in order. Reads a file: call it where that is no
/// harm.
pub fn load(options: &Options, installed: impl Fn(&str) -> bool) -> Vec<String> {
    let own = || options.strings(KEY).map(String::from).collect();
    let saved = match old().filter(|_| !options.changed(KEY)) {
        Some(old) => old,
        None => own(),
    };
    choose(&saved, installed)
}

/// Blocking: call it from `tokio::task::spawn_blocking`, and
/// [`crate::dbus::shell::emit_reload`] after it.
pub fn save(pins: &[String]) -> io::Result<()> {
    let ids: Vec<&str> = pins.iter().map(|id| stem(id)).collect();
    Options::save(KEY, ids.into())?;
    let old = old_path();
    match std::fs::rename(&old, old.with_extension("json.old")) {
        Err(err) if err.kind() != io::ErrorKind::NotFound => Err(err),
        _ => Ok(()),
    }
}

fn stem(id: &str) -> &str {
    id.strip_suffix(".desktop").unwrap_or(id)
}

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

/// An app that Kōon has replaced becomes its successor once it is gone. If
/// none of the apps is installed, the list is out of date and the built-in
/// one is used; an empty list is a choice and stays. One app that is not
/// installed right now keeps its place.
fn choose(saved: &[String], installed: impl Fn(&str) -> bool) -> Vec<String> {
    let resolve = |list: &mut dyn Iterator<Item = &str>| {
        let mut pins: Vec<String> = Vec::new();
        for id in list.map(str::trim).filter(|id| !id.is_empty()) {
            let mut id = format!("{}.desktop", stem(id));
            let successor = REPLACED.iter().find(|(old, _)| *old == id);
            if let Some((_, new)) = successor
                && !installed(&id)
                && installed(new)
            {
                id = (*new).to_string();
            }
            if !pins.contains(&id) {
                pins.push(id);
            }
        }
        pins
    };
    let pins = resolve(&mut saved.iter().map(String::as_str));
    if pins.is_empty() || pins.iter().any(|id| installed(id)) {
        return pins;
    }
    let default = DEFAULTS[KEY].as_array().into_iter().flatten();
    resolve(&mut default.filter_map(|id| id.as_str()))
}

#[cfg(test)]
mod tests {
    use super::*;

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
        // What a pin saved in December 2026's first images left behind.
        let old = [
            "pcmanfm-qt.desktop",
            "org.mozilla.firefox",
            "foot.desktop",
            "code",
        ];
        let new = [
            "org.gnome.Nautilus.desktop",
            "org.mozilla.firefox.desktop",
            "kitty.desktop",
            "code.desktop",
        ];
        assert_eq!(choose(&strings(&old), installed), new);
        // Nothing of it is there any more.
        let default = choose(&strings(&["gone.desktop"]), installed);
        assert_eq!(default[0], "org.gnome.Nautilus.desktop");
        // Everything was unpinned on purpose.
        assert!(choose(&[], installed).is_empty());
    }

    #[test]
    fn replaced_apps_stay_while_they_are_installed() {
        let pins = strings(&["foot.desktop", "kitty.desktop"]);
        assert_eq!(choose(&pins, |_| true), pins);
        // The successor is not pinned twice.
        let installed = |id: &str| id == "kitty.desktop";
        assert_eq!(choose(&pins, installed), ["kitty.desktop"]);
    }

    #[test]
    fn reads_the_list_of_old_versions() {
        let old = r#"{"pinned": ["firefox.desktop"]}"#;
        assert_eq!(parse(old), Some(strings(&["firefox.desktop"])));
        assert_eq!(parse("not json"), None);
        assert_eq!(parse("{}"), None);
    }
}
