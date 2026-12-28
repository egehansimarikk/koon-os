//! Wayfire, the compositor of the Kōon session.
//!
//! * The session's config directory ([`config_dir`]): `wayfire.ini`, the
//!   `environment` file and `autostart` script. It is
//!   `$KOON_WAYFIRE_CONFIG_DIR` (exported by `start-koon-desktop`, so a
//!   source-checkout test session edits its own throwaway copy), else
//!   `~/.config/koon/wayfire`.
//! * A small textual editor for `wayfire.ini` ([`get`], [`set`],
//!   [`update`]): comments, ordering and every line it does not touch stay
//!   verbatim. Wayfire watches the file and applies changes by itself, so
//!   there is no reload command.
//! * Ending the session ([`exit_session`]): SIGTERM to the compositor.
//! * The compositor effects switch ([`set_effects`]): blur
//!   (`[appearance].blur`) and, under software rendering, the power-saver
//!   profile and the performance mode, every animation.
//! * The colours of the title bars ([`set_title_bars`]), which follow the
//!   palette of the shell.
//!
//! Several processes write the file (Kōon Settings, koon-panel), so every write
//! goes through [`edit`], which locks it.

use std::fs::File;
use std::io::{self, Read, Seek, Write};
use std::os::fd::AsRawFd;
use std::path::PathBuf;

use crate::config::config_home;

pub mod overlap;

/// Wayfire configuration directory of the running Kōon session.
pub fn config_dir() -> PathBuf {
    std::env::var_os("KOON_WAYFIRE_CONFIG_DIR")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| config_home().join("koon/wayfire"))
}

/// The `wayfire.ini` of the running Kōon session.
pub fn ini_path() -> PathBuf {
    config_dir().join("wayfire.ini")
}

// ---------------------------------------------------------------------------
// wayfire.ini editing
// ---------------------------------------------------------------------------

/// One `key = value` option: its line range (a value continued with a
/// trailing `\` spans several lines) and the joined value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub section: String,
    pub key: String,
    pub value: String,
    /// First line (index into `ini.lines()`).
    pub line: usize,
    /// Number of lines, continuations included.
    pub lines: usize,
}

/// Every option of `ini`, in file order. Comment lines (`#`) and blank
/// lines are skipped; continued values are joined with single spaces.
pub fn entries(ini: &str) -> Vec<Entry> {
    let lines: Vec<&str> = ini.lines().collect();
    let mut out = Vec::new();
    let mut section = String::new();
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i].trim();
        let start = i;
        i += 1;
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            section = name.trim().to_string();
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let mut value = value.trim().to_string();
        while value.ends_with('\\') && i < lines.len() {
            value.pop();
            let next = lines[i].trim();
            i += 1;
            value = format!("{} {}", value.trim_end(), next).trim().to_string();
        }
        out.push(Entry {
            section: section.clone(),
            key: key.trim().to_string(),
            value,
            line: start,
            lines: i - start,
        });
    }
    out
}

/// The value of `key` in `[section]` (the last one wins, as in Wayfire).
pub fn get(ini: &str, section: &str, key: &str) -> Option<String> {
    entries(ini)
        .into_iter()
        .rev()
        .find(|e| e.section == section && e.key == key)
        .map(|e| e.value)
}

/// `ini` with `key = value` in `[section]`: the first occurrence is
/// rewritten (later duplicates dropped), otherwise the line is added after
/// the section's last option, otherwise a new section is appended.
pub fn set(ini: &str, section: &str, key: &str, value: &str) -> String {
    let mut lines: Vec<Option<String>> = ini.lines().map(|l| Some(l.to_string())).collect();
    let new_line = format!("{key} = {value}");
    let all = entries(ini);
    let hits: Vec<&Entry> = all
        .iter()
        .filter(|e| e.section == section && e.key == key)
        .collect();
    if let Some((first, rest)) = hits.split_first() {
        lines[first.line] = Some(new_line);
        for l in &mut lines[first.line + 1..first.line + first.lines] {
            *l = None;
        }
        for e in rest {
            for l in &mut lines[e.line..e.line + e.lines] {
                *l = None;
            }
        }
    } else if let Some(last) = all.iter().rev().find(|e| e.section == section) {
        lines.insert(last.line + last.lines, Some(new_line));
    } else if let Some(header) = section_header(ini, section) {
        lines.insert(header + 1, Some(new_line));
    } else {
        if lines.last().is_some_and(|l| l.as_deref() != Some("")) {
            lines.push(Some(String::new()));
        }
        lines.push(Some(format!("[{section}]")));
        lines.push(Some(new_line));
    }
    let mut out = lines.into_iter().flatten().collect::<Vec<_>>().join("\n");
    out.push('\n');
    out
}

/// Line index of an (empty) `[section]` header.
fn section_header(ini: &str, section: &str) -> Option<usize> {
    ini.lines().position(|l| {
        l.trim()
            .strip_prefix('[')
            .and_then(|l| l.strip_suffix(']'))
            .is_some_and(|name| name.trim() == section)
    })
}

/// Apply `(section, key, value)` edits to the session's `wayfire.ini`
/// (creating it if needed) and write it only if something changed.
/// Blocking: call it from `spawn_blocking`.
pub fn update(edits: &[(&str, &str, &str)]) -> io::Result<()> {
    let path = ini_path();
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let file = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)?;
    edit_file(file, |ini| {
        Ok(edits
            .iter()
            .fold(ini.to_string(), |ini, (s, k, v)| set(&ini, s, k, v)))
    })
}

/// Read, change and write the session's `wayfire.ini` under an exclusive
/// lock, so two components never overwrite each other's change or read a
/// half-written file. Nothing is written if `change` fails or changes
/// nothing. Blocking.
pub fn edit(change: impl FnOnce(&str) -> io::Result<String>) -> io::Result<()> {
    edit_file(
        File::options().read(true).write(true).open(ini_path())?,
        change,
    )
}

fn edit_file(mut file: File, change: impl FnOnce(&str) -> io::Result<String>) -> io::Result<()> {
    // SAFETY: flock(2) on a descriptor `file` keeps open; the lock goes away
    // when it is closed.
    if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX) } != 0 {
        return Err(io::Error::last_os_error());
    }
    let mut old = String::new();
    file.read_to_string(&mut old)?;
    let new = change(&old)?;
    if new == old {
        return Ok(());
    }
    // Written in place (not renamed over), so Wayfire's file watch keeps
    // following it.
    file.rewind()?;
    file.write_all(new.as_bytes())?;
    file.set_len(new.len() as u64)
}

// ---------------------------------------------------------------------------
// Session
// ---------------------------------------------------------------------------

/// SIGTERM to `$KOON_WAYFIRE_PID`, the compositor of this session
/// (exported by `start-koon-desktop` and by the greeter's greetd command;
/// Wayfire shuts down cleanly on it). `Ok(false)` when it is not set, e.g.
/// the greeter's demo mode inside someone's desktop.
pub fn terminate_compositor() -> Result<bool, String> {
    let Some(pid) = std::env::var("KOON_WAYFIRE_PID")
        .ok()
        .and_then(|p| p.trim().parse::<libc::pid_t>().ok())
        .filter(|&p| p > 1)
    else {
        return Ok(false);
    };
    // SAFETY: kill(2) with a positive PID and a valid signal number has no
    // memory-safety preconditions.
    if unsafe { libc::kill(pid, libc::SIGTERM) } == 0 {
        Ok(true)
    } else {
        Err(io::Error::last_os_error().to_string())
    }
}

/// End the Wayfire session (Log Out): [`terminate_compositor`], or, in a
/// session started some other way, our user's `wayfire` processes.
pub fn exit_session() -> Result<(), String> {
    if terminate_compositor()? {
        return Ok(());
    }
    if !running_under_wayfire() {
        return Err("not running in a Wayfire session".into());
    }
    crate::launch::spawn_shell("pkill -TERM -x -u \"$(id -u)\" wayfire", None)
        .map_err(|e| e.to_string())
}

/// Whether `XDG_CURRENT_DESKTOP` or the compositor socket suggests Wayfire.
fn running_under_wayfire() -> bool {
    std::env::var_os("WAYFIRE_SOCKET").is_some()
        || std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|d| {
            d.split(':')
                .any(|s| s.eq_ignore_ascii_case("koon") || s.eq_ignore_ascii_case("wayfire"))
        })
}

// ---------------------------------------------------------------------------
// Effects
// ---------------------------------------------------------------------------

/// The compositor effects that are on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Effects {
    pub blur: bool,
    pub animations: bool,
}

/// Options that switch an effect off, and their value then. The `blur`
/// section belongs to [`Effects::blur`], the rest to
/// [`Effects::animations`].
pub const LIGHT_OVERRIDES: [(&str, &str, &str); 10] = [
    ("blur", "blur_by_default", "none"),
    ("animate", "open_animation", "none"),
    ("animate", "close_animation", "none"),
    ("animate", "minimize_animation", "none"),
    // What still fades (session start, plugins that animate by themselves)
    // does so in the shortest time Wayfire accepts.
    ("animate", "fade_duration", "1ms linear"),
    ("animate", "startup_duration", "1ms linear"),
    // Full-screen transitions redraw everything per frame: keep them short.
    ("vswitch", "duration", "80ms linear"),
    ("expo", "duration", "80ms linear"),
    ("scale", "duration", "80ms linear"),
    ("grid", "duration", "1ms linear"),
];

/// Where the user's own values are kept while an effect is off.
pub fn light_state_path() -> PathBuf {
    crate::history::state_home().join("koon-shell/wayfire-light.ini")
}

/// Switch the compositor's blur and animations off, or back to what they
/// were. The user's values are saved to [`light_state_path`] on the way out
/// and restored on the way back; a value the user changed in the meantime
/// (no longer the "off" one) is kept. Does not touch the file when nothing
/// changes. Blocking: call it from `spawn_blocking`.
pub fn set_effects(effects: Effects) -> io::Result<()> {
    let state_path = light_state_path();
    let result = edit(|ini| {
        let saved = std::fs::read_to_string(&state_path).ok();
        let (new, state) = effects_patch(ini, saved.as_deref(), effects);
        match state {
            Some(state) => {
                if let Some(dir) = state_path.parent() {
                    std::fs::create_dir_all(dir)?;
                }
                std::fs::write(&state_path, state)?;
            }
            None => match std::fs::remove_file(&state_path) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
                _ => {}
            },
        }
        Ok(new)
    });
    match result {
        // No wayfire.ini: not a Kōon session.
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        other => other,
    }
}

/// Pure part of [`set_effects`]: the new ini and the new state file (`None`
/// = delete it). The state file is itself ini-formatted.
pub fn effects_patch(ini: &str, saved: Option<&str>, effects: Effects) -> (String, Option<String>) {
    let mut out = ini.to_string();
    let mut state = saved.map(str::to_string).unwrap_or_default();
    for (section, key, off_value) in LIGHT_OVERRIDES {
        let on = if section == "blur" {
            effects.blur
        } else {
            effects.animations
        };
        let current = get(&out, section, key);
        let is_off = current.as_deref() == Some(off_value);
        match (on, get(&state, section, key)) {
            (false, saved) => {
                // Already off: keep the value saved the first time. Absent
                // options are saved as empty and removed again later.
                if !is_off && saved.is_none() {
                    state = set(&state, section, key, current.as_deref().unwrap_or(""));
                }
                out = set(&out, section, key, off_value);
            }
            (true, Some(saved)) => {
                if is_off {
                    out = if saved.is_empty() {
                        remove(&out, section, key)
                    } else {
                        set(&out, section, key, &saved)
                    };
                }
                state = remove(&state, section, key);
            }
            (true, None) => {}
        }
    }
    let state = (!entries(&state).is_empty()).then_some(state);
    (out, state)
}

// ---------------------------------------------------------------------------
// Title bars
// ---------------------------------------------------------------------------

/// The colours of the title bars that Wayfire's `decoration` plugin draws, as
/// they are written in `wayfire.ini`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TitleBars {
    pub active: String,
    pub inactive: String,
    pub text: String,
}

/// What Kōon shipped so far.
const SHIPPED_TITLE_BARS: [(&str, &str, &str); 2] = [
    (
        "0.133 0.122 0.114 1.0",
        "0.082 0.075 0.067 1.0",
        "0.910 0.882 0.867 1.0",
    ),
    (
        "0.173 0.161 0.153 1.0",
        "0.118 0.106 0.098 1.0",
        "0.910 0.882 0.867 1.0",
    ),
];

impl TitleBars {
    pub fn new(scheme: &koon_theme::Scheme) -> Self {
        let rgba = |color: slint::Color| {
            let part = |v: u8| f32::from(v) / 255.0;
            let (r, g, b) = (color.red(), color.green(), color.blue());
            format!("{:.3} {:.3} {:.3} 1.0", part(r), part(g), part(b))
        };
        Self {
            active: rgba(scheme.surface_container_high),
            inactive: rgba(scheme.surface_container_low),
            text: rgba(scheme.on_surface),
        }
    }

    fn options(&self) -> [(&str, &str); 3] {
        [
            ("active_color", &self.active),
            ("inactive_color", &self.inactive),
            ("font_color", &self.text),
        ]
    }

    /// Are these the colours in `ini`?
    fn in_use(&self, ini: &str) -> bool {
        self.options()
            .iter()
            .all(|(key, value)| get(ini, "decoration", key).as_deref() == Some(value))
    }
}

/// Where the colours are kept that [`set_title_bars`] wrote last.
fn title_bars_state_path() -> PathBuf {
    crate::history::state_home().join("koon-shell/wayfire-title-bars.ini")
}

/// Paint the title bars in the shell's palette. Colours that someone chose in
/// `wayfire.ini` are kept: only the ones Kōon shipped or wrote are replaced.
/// Does not touch the file when nothing changes. Blocking.
pub fn set_title_bars(new: &TitleBars) -> io::Result<()> {
    let state_path = title_bars_state_path();
    let result = edit(|ini| {
        let written = std::fs::read_to_string(&state_path).unwrap_or_default();
        let patched = title_bars_patch(ini, &written, new);
        if patched != ini {
            if let Some(dir) = state_path.parent() {
                std::fs::create_dir_all(dir)?;
            }
            let state = (new.options().iter()).fold(String::new(), |state, (key, value)| {
                set(&state, "decoration", key, value)
            });
            std::fs::write(&state_path, state)?;
        }
        Ok(patched)
    });
    match result {
        // No wayfire.ini: not a Kōon session.
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        other => other,
    }
}

/// Pure part of [`set_title_bars`]. `written` is an ini with the colours
/// written last.
fn title_bars_patch(ini: &str, written: &str, new: &TitleBars) -> String {
    let shipped = SHIPPED_TITLE_BARS.map(|(active, inactive, text)| TitleBars {
        active: active.into(),
        inactive: inactive.into(),
        text: text.into(),
    });
    let last = |key| get(written, "decoration", key).unwrap_or_default();
    let last = TitleBars {
        active: last("active_color"),
        inactive: last("inactive_color"),
        text: last("font_color"),
    };
    if !shipped.iter().chain([&last]).any(|own| own.in_use(ini)) {
        return ini.to_string();
    }
    new.options()
        .iter()
        .filter(|(key, value)| get(ini, "decoration", key).as_deref() != Some(value))
        .fold(ini.to_string(), |ini, (key, value)| {
            set(&ini, "decoration", key, value)
        })
}

/// `ini` without any `key` line in `[section]`, and without the section if
/// nothing is left in it.
fn remove(ini: &str, section: &str, key: &str) -> String {
    let mut lines: Vec<&str> = ini.lines().collect();
    for e in entries(ini).iter().rev() {
        if e.section == section && e.key == key {
            lines.drain(e.line..e.line + e.lines);
        }
    }
    if let Some(header) = section_header(&lines.join("\n"), section) {
        let end = lines[header + 1..]
            .iter()
            .position(|l| !l.trim().is_empty())
            .map_or(lines.len(), |n| header + 1 + n);
        if lines.get(end).is_none_or(|l| l.trim().starts_with('[')) {
            let blank_before = header > 0 && lines[header - 1].trim().is_empty();
            // Keep one blank line between the neighbours.
            let end = if blank_before { end } else { header + 1 };
            lines.drain(header - usize::from(blank_before)..end);
            if blank_before && header - 1 < lines.len() {
                lines.insert(header - 1, "");
            }
        }
    }
    let mut out = lines.join("\n");
    out.push('\n');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const INI: &str = "# Kōon\n[core]\nplugins = \\\n  alpha \\\n  blur\nvwidth = 4\n\n\
                       [blur]\n# behind panels\nblur_by_default = type is \"toplevel\"\n\
                       method = kawase\n\n[command]\nbinding_terminal = <super> KEY_ENTER\n";
    const ON: Effects = Effects {
        blur: true,
        animations: true,
    };
    const OFF: Effects = Effects {
        blur: false,
        animations: false,
    };
    const ANIMATE: &str = "[animate]\nopen_animation = zoom\nclose_animation = zoom\n\
                           minimize_animation = zoom\n";

    #[test]
    fn joins_continued_values() {
        assert_eq!(get(INI, "core", "plugins").as_deref(), Some("alpha blur"));
        assert_eq!(get(INI, "core", "vwidth").as_deref(), Some("4"));
        assert_eq!(get(INI, "blur", "method").as_deref(), Some("kawase"));
        assert_eq!(get(INI, "blur", "vwidth"), None);
    }

    #[test]
    fn set_rewrites_in_place_and_keeps_comments() {
        let out = set(INI, "core", "plugins", "alpha");
        assert!(out.contains("plugins = alpha\nvwidth = 4\n"));
        assert!(out.contains("# behind panels\n"));
        let out = set(INI, "blur", "method", "box");
        assert_eq!(out.len(), INI.len() - 3);
        assert_eq!(get(&out, "blur", "method").as_deref(), Some("box"));
    }

    #[test]
    fn set_adds_keys_and_sections() {
        let out = set(INI, "blur", "kawase_offset", "4");
        assert!(out.contains("method = kawase\nkawase_offset = 4\n\n[command]"));
        let out = set(INI, "input", "xkb_layout", "tr");
        assert!(out.ends_with("KEY_ENTER\n\n[input]\nxkb_layout = tr\n"));
        let out = set("[input]\n", "input", "natural_scroll", "true");
        assert_eq!(out, "[input]\nnatural_scroll = true\n");
    }

    #[test]
    fn light_effects_round_trip() {
        let ini = format!("{INI}\n{ANIMATE}");
        let ini = ini.as_str();
        let (light, state) = effects_patch(ini, None, OFF);
        assert_eq!(
            get(&light, "blur", "blur_by_default").as_deref(),
            Some("none")
        );
        assert_eq!(
            get(&light, "animate", "open_animation").as_deref(),
            Some("none")
        );
        let state = state.unwrap();
        // Switching on twice keeps the first saved values.
        let (again, state2) = effects_patch(&light, Some(&state), OFF);
        assert_eq!(again, light);
        assert_eq!(state2.as_deref(), Some(state.as_str()));
        let (back, gone) = effects_patch(&light, Some(&state), ON);
        assert_eq!(back, ini);
        assert!(gone.is_none());
    }

    #[test]
    fn blur_and_animations_are_independent() {
        let ini = format!("{INI}\n{ANIMATE}");
        let no_blur = Effects { blur: false, ..ON };
        let (out, state) = effects_patch(&ini, None, no_blur);
        assert_eq!(
            get(&out, "blur", "blur_by_default").as_deref(),
            Some("none")
        );
        assert_eq!(
            get(&out, "animate", "open_animation").as_deref(),
            Some("zoom")
        );
        // Light mode comes and goes on top of a switched-off blur.
        let (light, state) = effects_patch(&out, state.as_deref(), OFF);
        let (after, state) = effects_patch(&light, state.as_deref(), no_blur);
        assert_eq!(after, out);
        let (back, gone) = effects_patch(&after, state.as_deref(), ON);
        assert_eq!(back, ini);
        assert!(gone.is_none());
        // Nothing to do, nothing changed.
        assert_eq!(effects_patch(&ini, None, ON), (ini, None));
    }

    #[test]
    fn light_state_of_an_older_version_is_extended() {
        let ini = "[blur]\nblur_by_default = none\n[vswitch]\nduration = 250ms circle\n";
        let saved = "[blur]\nblur_by_default = all\n";
        let (light, state) = effects_patch(ini, Some(saved), OFF);
        assert_eq!(
            get(&light, "vswitch", "duration").as_deref(),
            Some("80ms linear")
        );
        let (back, _) = effects_patch(&light, state.as_deref(), ON);
        assert_eq!(
            get(&back, "blur", "blur_by_default").as_deref(),
            Some("all")
        );
        assert_eq!(
            get(&back, "vswitch", "duration").as_deref(),
            Some("250ms circle")
        );
    }

    #[test]
    fn shipped_config_survives_light_mode() {
        let ini = include_str!("../../../assets/wayfire/wayfire.ini");
        let (light, state) = effects_patch(ini, None, OFF);
        for (section, key, value) in LIGHT_OVERRIDES {
            assert_eq!(get(&light, section, key).as_deref(), Some(value));
        }
        let (back, _) = effects_patch(&light, state.as_deref(), ON);
        assert_eq!(back, ini);
    }

    #[test]
    fn edit_shrinks_and_grows_in_place() {
        let path = std::env::temp_dir().join(format!("koon-ini-{}", std::process::id()));
        std::fs::write(&path, "[a]\nkey = long value\n").unwrap();
        let open = || File::options().read(true).write(true).open(&path).unwrap();
        edit_file(open(), |ini| Ok(set(ini, "a", "key", "v"))).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "[a]\nkey = v\n");
        assert!(edit_file(open(), |_| Err(io::Error::other("no"))).is_err());
        edit_file(open(), |ini| Ok(set(ini, "a", "b", "2"))).unwrap();
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "[a]\nkey = v\nb = 2\n"
        );
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn light_off_keeps_user_changes() {
        let (light, state) = effects_patch(INI, None, OFF);
        let edited = set(&light, "blur", "blur_by_default", "app_id is \"kitty\"");
        let (back, _) = effects_patch(&edited, state.as_deref(), ON);
        assert_eq!(
            get(&back, "blur", "blur_by_default").as_deref(),
            Some("app_id is \"kitty\"")
        );
        assert_eq!(get(&back, "animate", "open_animation"), None);
    }

    #[test]
    fn title_bars_follow_the_palette_unless_they_were_changed() {
        let shipped = include_str!("../../../assets/wayfire/wayfire.ini");
        let palette = koon_theme::Palette::default();
        let (dark, light) = (
            TitleBars::new(&palette.dark),
            TitleBars::new(&palette.light),
        );
        assert_ne!(dark, light);
        // The file ships with the look without a wallpaper.
        assert!(dark.in_use(shipped), "should be {dark:?}");
        assert_eq!(title_bars_patch(shipped, "", &dark), shipped);

        let written = |bars: &TitleBars| {
            (bars.options().iter()).fold(String::new(), |ini, (k, v)| set(&ini, "decoration", k, v))
        };
        let day = title_bars_patch(shipped, "", &light);
        assert!(light.in_use(&day));
        // Back again, by what was written.
        assert_eq!(title_bars_patch(&day, &written(&light), &dark), shipped);
        // The defaults of before.
        let (active, inactive, text) = SHIPPED_TITLE_BARS[0];
        let old = ["active_color", "inactive_color", "font_color"]
            .iter()
            .zip([active, inactive, text])
            .fold(shipped.to_string(), |ini, (k, v)| {
                set(&ini, "decoration", k, v)
            });
        assert!(light.in_use(&title_bars_patch(&old, "", &light)));
        // One colour of the user's own: hands off.
        let own = set(&day, "decoration", "active_color", "0.5 0.0 0.0 1.0");
        assert_eq!(title_bars_patch(&own, &written(&light), &dark), own);
    }
}
