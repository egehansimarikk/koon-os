//! Runs the shipped session files with stand-ins for the programs they start:
//! whatever protects or opens the session has to come back after a crash.

use std::os::unix::fs::{PermissionsExt, symlink};
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const TOOLS: [&str; 13] = [
    "bash", "sh", "env", "dirname", "readlink", "cat", "wc", "true", "sed", "mkdir", "cp", "rm",
    "grep",
];

/// A directory with a compositor socket and a `PATH` of its own.
struct Session {
    dir: PathBuf,
    socket: Option<UnixListener>,
    compositor: Child,
}

impl Session {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("koon-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("bin")).unwrap();
        let path = std::env::var_os("PATH").unwrap();
        for tool in TOOLS {
            let program = std::env::split_paths(&path)
                .map(|d| d.join(tool))
                .find(|p| p.exists())
                .unwrap();
            symlink(program, dir.join("bin").join(tool)).unwrap();
        }
        let session = Session {
            socket: Some(UnixListener::bind(dir.join("wayland-t")).unwrap()),
            compositor: Command::new("sleep").arg("60").spawn().unwrap(),
            dir,
        };
        // Restarts are not waited for, only noted.
        session.program("sleep", r#"echo "$1" >>"$DIR/pauses""#);
        session
    }

    /// A program that notes its arguments and then runs `body`, which knows
    /// how often it was started from `$n`.
    fn program(&self, name: &str, body: &str) {
        let path = self.dir.join("bin").join(name);
        let script = format!(
            "#!/bin/sh\necho \"$*\" >>\"$DIR/{name}.log\"\nn=$(wc -l <\"$DIR/{name}.log\")\n{body}\n"
        );
        std::fs::write(&path, script).unwrap();
        std::fs::set_permissions(&path, PermissionsExt::from_mode(0o755)).unwrap();
    }

    fn command(&self, shell_command: &str) -> Command {
        let mut command = Command::new("/bin/sh");
        command
            .args(["-c", shell_command])
            .env_clear()
            .env("DIR", &self.dir)
            .env("HOME", &self.dir)
            .env("PATH", self.dir.join("bin"))
            .env("XDG_RUNTIME_DIR", &self.dir)
            .env("WAYLAND_DISPLAY", "wayland-t")
            .env("KOON_WAYFIRE_PID", self.compositor.id().to_string())
            .env("KOON_SESSION_SCRIPT", asset("session/start-koon-desktop"))
            .env("KOON_SUPERVISOR", asset("session/start-koon-desktop"))
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        command
    }

    /// Run to the end; the run fails if that takes too long.
    fn run(&mut self, mut command: Command) {
        let mut child = command.spawn().unwrap();
        let start = Instant::now();
        while child.try_wait().unwrap().is_none() {
            // Reap the compositor when it was ended, as greetd does.
            let _ = self.compositor.try_wait();
            if start.elapsed() > Duration::from_secs(20) {
                child.kill().unwrap();
                panic!("still running");
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// Log in with this wayfire.ini in the home directory, in Turkish where
    /// that locale is installed: its `[a-z]` has no `i`. Returns the file.
    fn login(&mut self, ini: &str) -> String {
        self.program("wayfire", "");
        // Outside a checkout the script uses the config in the home directory.
        let script = self.dir.join("bin/start-koon-desktop");
        std::fs::copy(asset("session/start-koon-desktop"), &script).unwrap();
        let config = self.dir.join(".config/koon/wayfire");
        std::fs::create_dir_all(&config).unwrap();
        let path = config.join("wayfire.ini");
        std::fs::write(&path, ini).unwrap();
        let mut command = self.command("exec start-koon-desktop");
        command
            .env("KOON_SHARE", asset(""))
            .env("WLR_DRM_DEVICES", "none")
            .env("LC_ALL", "tr_TR.UTF-8");
        self.run(command);
        std::fs::read_to_string(&path).unwrap()
    }

    fn lines(&self, file: &str) -> Vec<String> {
        std::fs::read_to_string(self.dir.join(file))
            .unwrap_or_default()
            .lines()
            .map(String::from)
            .collect()
    }

    fn starts(&self, name: &str) -> Vec<String> {
        self.lines(&format!("{name}.log"))
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.compositor.kill();
        let _ = self.compositor.wait();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn asset(path: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../assets")
        .join(path)
}

/// The command of an `[autostart]` entry.
fn autostart(file: &str, key: &str) -> String {
    let ini = std::fs::read_to_string(asset(file)).unwrap();
    koon_core::wayfire::get(&ini, "autostart", key).unwrap()
}

const SUPERVISE: &str = r#""$KOON_SESSION_SCRIPT" --supervise "#;

#[test]
fn supervised_program_is_restarted_until_it_ends_cleanly() {
    let mut session = Session::new("restart");
    session.program("guard", r#"[ "$n" -ge 9 ]"#);
    session.run(session.command(&format!("{SUPERVISE} guard -w 'two words'")));
    assert_eq!(session.starts("guard"), vec!["-w two words"; 9]);
    // It never gives up, but slows down.
    let pauses = session.lines("pauses");
    assert_eq!(pauses, ["1", "2", "4", "8", "16", "30", "30", "30"]);
}

#[test]
fn supervision_ends_with_the_compositor() {
    let mut session = Session::new("ended");
    session.program("guard", "exit 1");
    // A crashed compositor leaves its socket behind.
    session.compositor.kill().unwrap();
    session.compositor.wait().unwrap();
    session.run(session.command(&format!("{SUPERVISE} guard")));
    assert_eq!(session.starts("guard").len(), 1);

    session.socket = None;
    std::fs::remove_file(session.dir.join("wayland-t")).unwrap();
    let mut command = session.command(&format!("{SUPERVISE} guard"));
    command.env_remove("KOON_WAYFIRE_PID");
    session.run(command);
    assert_eq!(session.starts("guard").len(), 2);
}

/// Another session may use the same socket name by then.
#[test]
fn nothing_is_started_after_a_pause_the_compositor_did_not_outlive() {
    let mut session = Session::new("pause");
    session.program("guard", "exit 1");
    session.program(
        "sleep",
        r#"kill "$KOON_WAYFIRE_PID"; while kill -0 "$KOON_WAYFIRE_PID" 2>/dev/null; do :; done"#,
    );
    session.run(session.command(&format!("{SUPERVISE} guard")));
    assert_eq!(session.starts("guard").len(), 1);
}

#[test]
fn polkit_agent_comes_back_after_a_crash() {
    let mut session = Session::new("polkit");
    session.program("agent", r#"[ "$n" -ge 2 ]"#);
    let mut command = session.command(&autostart("wayfire/wayfire.ini", "polkit"));
    command.env("KOON_POLKIT_AGENT", "agent");
    session.run(command);
    assert_eq!(session.starts("agent").len(), 2);
}

#[test]
fn idle_locking_comes_back_after_a_crash() {
    let mut session = Session::new("idle");
    session.program("koon-lock", "");
    session.program("swayidle", r#"[ "$n" -ge 2 ]"#);
    let script = asset("wayfire/autostart");
    // `wait` for the background job the script leaves.
    session.run(session.command(&format!(". '{}'; wait", script.display())));
    let starts = session.starts("swayidle");
    assert_eq!(starts.len(), 2);
    assert!(
        starts[1].contains("before-sleep koon-lock --wait-locked"),
        "{starts:?}"
    );
}

/// The user's copies of these files outlive an image rollback. A session
/// script that doesn't know `--supervise` starts a whole session instead.
#[test]
fn an_older_session_script_is_not_asked_to_supervise() {
    let mut session = Session::new("rollback");
    for name in ["old-script", "agent", "swayidle", "koon-lock"] {
        session.program(name, "exit 1");
    }
    let polkit = autostart("wayfire/wayfire.ini", "polkit");
    let idle = format!(". '{}'; wait", asset("wayfire/autostart").display());
    for entry in [polkit, idle] {
        let mut command = session.command(&entry);
        command
            .env("KOON_SESSION_SCRIPT", "old-script")
            .env("KOON_POLKIT_AGENT", "agent")
            .env_remove("KOON_SUPERVISOR");
        session.run(command);
    }
    assert!(session.starts("old-script").is_empty());
    assert_eq!(session.starts("agent"), [""]);
    assert_eq!(session.starts("swayidle").len(), 1);
}

#[test]
fn an_unknown_option_starts_no_session() {
    let mut session = Session::new("option");
    session.program("wayfire", "");
    for (option, starts) in [("", 1), ("--from-the-future x", 1)] {
        let mut command = session.command(&format!("\"$KOON_SESSION_SCRIPT\" {option}"));
        command
            .env("KOON_WAYFIRE_DIR", &session.dir)
            .env("WLR_DRM_DEVICES", "none");
        session.run(command);
        assert_eq!(session.starts("wayfire").len(), starts, "{option}");
    }
}

/// Accounts from before the night light shipped switched off have it on
/// without having asked for it.
#[test]
fn an_untouched_night_light_is_switched_off_at_login() {
    let mut session = Session::new("nightlight");
    session.program("wayfire", "");
    // Outside a checkout the script uses the config in the home directory.
    let script = session.dir.join("bin/start-koon-desktop");
    std::fs::copy(asset("session/start-koon-desktop"), &script).unwrap();
    let config = session.dir.join(".config/koon/wayfire");
    std::fs::create_dir_all(&config).unwrap();
    let ini = config.join("wayfire.ini");

    let place = r#"wlsunset -l "${KOON_LATITUDE:-37.7}" -L "${KOON_LONGITUDE:-29.1}""#;
    let on = format!("command -v wlsunset >/dev/null 2>&1 && exec {place}");
    let off = autostart("wayfire/wayfire.ini", "nightlight");
    let chosen = format!("{on} -t 4000 -T 6500");
    let own = "wlsunset -l 41 -L 29".to_string();
    for (before, after) in [(&on, &off), (&off, &off), (&chosen, &chosen), (&own, &own)] {
        let text = |line: &str| format!("[autostart]\nnightlight = {line}\nmine = true\n");
        std::fs::write(&ini, text(before)).unwrap();
        let mut command = session.command("exec start-koon-desktop");
        command
            .env("KOON_SHARE", asset(""))
            .env("WLR_DRM_DEVICES", "none");
        session.run(command);
        assert_eq!(std::fs::read_to_string(&ini).unwrap(), text(after));
    }
    assert_eq!(session.starts("wayfire").len(), 4);
}

/// Defaults that were improved later: an account that still has the old one
/// gets the new one, and nothing that was changed is touched.
#[test]
fn untouched_defaults_are_updated_at_login() {
    const OLD: [(&str, &str); 6] = [
        ("input", "cursor_theme = default"),
        ("input", "cursor_theme = breeze_cursors"),
        ("animate", "minimize_animation = squeezimize"),
        ("animate", "duration = 200ms circle"),
        ("decoration", "title_height = 30"),
        ("decoration", "font = sans bold 10"),
    ];

    let mut session = Session::new("defaults");
    let mut login = |text: &str| session.login(text);

    let shipped = std::fs::read_to_string(asset("wayfire/wayfire.ini")).unwrap();
    assert_eq!(login(&shipped), shipped);
    for (section, old) in OLD {
        let key = old.split_once(" = ").unwrap().0;
        let new = shipped
            .lines()
            .skip_while(|line| *line != format!("[{section}]"))
            .find(|line| line.starts_with(&format!("{key} = ")))
            .unwrap();
        assert_ne!(new, old);
        let around = |line: &str| format!("[other]\n{old}\n[{section}]\n{line}\n[last]\n{old}\n");
        assert_eq!(login(&around(old)), around(new));
        let own = format!("{key} = 7");
        assert_eq!(login(&around(&own)), around(&own));
    }
}

#[test]
fn only_the_shipped_breeze_environment_is_migrated() {
    let mut session = Session::new("cursor");
    let config = session.dir.join(".config/koon/wayfire");
    std::fs::create_dir_all(&config).unwrap();
    let env = config.join("environment");
    for (before, after) in [
        ("breeze_cursors", "Bibata-Modern-Classic"),
        ("Custom", "Custom"),
    ] {
        let text = |theme| format!("XCURSOR_THEME={theme}\nXCURSOR_SIZE=36\n");
        std::fs::write(&env, text(before)).unwrap();
        let ini = "[input]\ncursor_theme = Custom\n";
        assert_eq!(session.login(ini), ini);
        assert_eq!(std::fs::read_to_string(&env).unwrap(), text(after));
    }
}

#[test]
fn only_the_shipped_plugin_list_gets_window_positions() {
    let mut session = Session::new("geometry");
    let shipped = std::fs::read_to_string(asset("wayfire/wayfire.ini")).unwrap();
    let old = shipped.replace("  ipc \\\n  ipc-rules \\\n", "");
    assert_ne!(old, shipped);
    assert_eq!(session.login(&old), shipped);
    assert_eq!(session.login(&shipped), shipped);
    let custom = old.replace("  cube \\", "  custom \\");
    assert_eq!(session.login(&custom), custom);
}

/// In light mode the animation is off, and its value is in a file of
/// koon-panel's until light mode ends.
#[test]
fn the_animation_saved_by_light_mode_is_updated_at_login() {
    let mut session = Session::new("light");
    let folder = session.dir.join(".local/state/koon-shell");
    std::fs::create_dir_all(&folder).unwrap();
    let saved = folder.join("wayfire-light.ini");
    let off = "[animate]\nminimize_animation = none\n";
    for (before, after) in [("squeezimize", "zoom"), ("none", "none"), ("fade", "fade")] {
        let text = |value| format!("[animate]\nminimize_animation = {value}\n");
        std::fs::write(&saved, text(before)).unwrap();
        assert_eq!(session.login(off), off);
        assert_eq!(std::fs::read_to_string(&saved).unwrap(), text(after));
    }
}

/// Shortcuts that came later: accounts get them once, unless they would be in
/// the way.
#[test]
fn an_account_without_the_newer_shortcuts_gets_them_at_login() {
    let mut session = Session::new("shortcuts");
    let mut login = |text: &str| session.login(text);

    let shipped = std::fs::read_to_string(asset("wayfire/wayfire.ini")).unwrap();
    for (name, count, first, key) in [
        (
            "_screenshot_copy = ",
            2,
            "screenshot_copy",
            "<ctrl> KEY_PRINT",
        ),
        ("_media_", 10, "media_play", "KEY_PLAYPAUSE"),
    ] {
        let new = |line: &&str| line.contains(name) && !line.starts_with('#');
        assert_eq!(shipped.lines().filter(new).count(), count);
        let old: String = shipped
            .lines()
            .filter(|line| !new(line))
            .flat_map(|line| [line, "\n"])
            .collect();
        assert_eq!(login(&old), shipped);

        let elsewhere = format!("{old}\n[expo]\ntoggle = {key}\n");
        let off = format!("[command]\nbinding_{first} = none\n");
        let off = old.replacen("[command]\n", &off, 1);
        let removed = "[command]\nbinding_terminal = <super> KEY_ENTER\n".to_string();
        for kept in [elsewhere, off, removed] {
            assert_eq!(login(&kept), kept);
        }
    }
}

/// In Turkish, logins used to add every playback key but the previous one.
#[test]
fn an_account_without_the_previous_key_gets_it_at_login() {
    let mut session = Session::new("previous");
    let shipped = std::fs::read_to_string(asset("wayfire/wayfire.ini")).unwrap();
    let previous = |line: &&str| line.contains("_media_previous = ");
    assert_eq!(shipped.lines().filter(previous).count(), 2);
    let without: String = shipped
        .lines()
        .filter(|line| !previous(line))
        .flat_map(|line| [line, "\n"])
        .collect();
    assert!(without.contains("\ncommand_media_next = "));
    let updated = session.login(&without);
    assert_eq!(updated, shipped, "below command_media_next");
    assert_eq!(session.login(&updated), shipped, "only once");

    // Switched off, changed, or its key used for something else.
    for own in [
        "binding_media_previous = none",
        "binding_media_previous = <super> KEY_COMMA\ncommand_media_previous = mine",
        "binding_mine = KEY_PREVIOUSSONG\ncommand_mine = mine",
    ] {
        let kept = without.replacen("[command]\n", &format!("[command]\n{own}\n"), 1);
        assert_eq!(session.login(&kept), kept);
    }
}

/// The playback keys control the player that is playing, not the first one.
#[test]
fn playback_keys_choose_the_playing_player() {
    let mut session = Session::new("playback");
    session.program("head", "read -r line && echo \"$line\"");
    let ini = std::fs::read_to_string(asset("wayfire/wayfire.ini")).unwrap();
    let command = |key: &str| koon_core::wayfire::get(&ini, "command", key).unwrap();
    for (players, chosen) in [
        ("Paused firefox.instance1\\nPlaying mpv", "-p mpv "),
        ("Paused firefox.instance1\\nStopped mpv", ""),
        ("", ""),
    ] {
        let body = format!("case \"$*\" in *status) printf '{players}\\n';; esac");
        session.program("playerctl", &body);
        for (key, action) in [("play", "play-pause"), ("next", "next"), ("stop", "stop")] {
            session.run(session.command(&command(&format!("command_media_{key}"))));
            let last = session.starts("playerctl").pop().unwrap();
            assert_eq!(last, format!("{chosen}{action}"));
        }
    }
}

/// The equalizer that koon-audio left in PipeWire's configuration goes, but
/// only when Kōon DSP is there and the file is koon-audio's own.
#[test]
fn the_equalizer_of_koon_audio_is_removed_at_login() {
    let mut session = Session::new("koon-audio");
    session.program("wayfire", "");
    session.program("systemctl", "");
    let script = session.dir.join("bin/start-koon-desktop");
    std::fs::copy(asset("session/start-koon-desktop"), &script).unwrap();
    let folder = session.dir.join(".config/pipewire/pipewire.conf.d");
    std::fs::create_dir_all(&folder).unwrap();
    let drop_in = folder.join("90-koon-eq.conf");
    let mut login = |text: &str, dsp: bool| {
        if dsp {
            session.program("koondsp-ui", "");
        }
        std::fs::write(&drop_in, text).unwrap();
        let mut command = session.command("exec start-koon-desktop");
        command
            .env("KOON_SHARE", asset(""))
            .env("WLR_DRM_DEVICES", "none");
        session.run(command);
        (drop_in.exists(), session.starts("systemctl").len())
    };
    let ours = "# Managed by koon-audio. Changes made here are overwritten.\n";
    assert_eq!(login(ours, false), (true, 0), "nothing replaces it");
    assert_eq!(login("# my own\n", true), (true, 0));
    assert_eq!(login("", true), (true, 0));
    assert_eq!(login(ours, true), (false, 1));
}

/// The portals start only in a graphical session that systemd knows of. One in
/// a window of another desktop must not end that desktop's.
#[test]
fn systemd_learns_of_the_session_unless_it_is_nested() {
    let mut session = Session::new("target");
    for name in ["systemctl", "koon-notify", "koon-panel", "koon-dock"] {
        session.program(name, "");
    }
    session.program(
        "wayfire",
        r#"WAYLAND_DISPLAY=wayland-t exec "$KOON_SESSION_SCRIPT" --components"#,
    );
    // A checkout would start its own programs.
    let script = session.dir.join("bin/start-koon-desktop");
    std::fs::copy(asset("session/start-koon-desktop"), &script).unwrap();
    std::fs::write(
        session.dir.join("environment"),
        "XCURSOR_THEME=Custom\nXCURSOR_SIZE=36\n",
    )
    .unwrap();
    let mut login = |outer: Option<&str>| {
        let mut command = session.command("exec start-koon-desktop");
        command
            .env("KOON_SHARE", asset(""))
            .env("KOON_WAYFIRE_DIR", &session.dir)
            .env("WLR_DRM_DEVICES", "none")
            // As in a terminal of a Kōon session.
            .env("KOON_OWNS_SESSION", "1")
            .env_remove("WAYLAND_DISPLAY");
        if let Some(display) = outer {
            command.env("WAYLAND_DISPLAY", display);
        }
        session.run(command);
        session.starts("systemctl")
    };
    assert!(login(Some("wayland-0")).is_empty());
    assert_eq!(
        login(None),
        [
            "--user stop koon-session.target graphical-session.target",
            "--user import-environment WAYLAND_DISPLAY XDG_CURRENT_DESKTOP XDG_SESSION_TYPE XDG_SESSION_DESKTOP XCURSOR_THEME XCURSOR_SIZE",
            "--user start koon-session.target",
        ]
    );
}

#[test]
fn login_screen_comes_back_until_the_compositor_ends() {
    let mut session = Session::new("greeter");
    // Even a clean exit leaves a blank screen; a login ends the compositor.
    session.program(
        "koon-greeter",
        r#"case "$n" in 1) exit 1;; 2) exit 0;; esac; kill "$KOON_WAYFIRE_PID"; while kill -0 "$KOON_WAYFIRE_PID" 2>/dev/null; do :; done"#,
    );
    session.run(session.command(&autostart("greeter/wayfire-greeter.ini", "greeter")));
    assert_eq!(session.starts("koon-greeter").len(), 3);
}

#[test]
fn login_screen_starts_without_a_compositor_pid() {
    let mut session = Session::new("nopid");
    session.program("koon-greeter", "");
    let mut command = session.command(&autostart("greeter/wayfire-greeter.ini", "greeter"));
    command.env_remove("KOON_WAYFIRE_PID");
    session.run(command);
    assert_eq!(session.starts("koon-greeter").len(), 1);
}
