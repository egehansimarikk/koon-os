//! Runs the shipped session files with stand-ins for the programs they start:
//! whatever protects or opens the session has to come back after a crash.

use std::os::unix::fs::{PermissionsExt, symlink};
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const TOOLS: [&str; 14] = [
    "bash", "sh", "env", "dirname", "readlink", "cat", "wc", "true", "sed", "mkdir", "cp", "rm",
    "grep", "python3",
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
            .env("KOON_HYPRLAND_PID", self.compositor.id().to_string())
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
    command.env_remove("KOON_HYPRLAND_PID");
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
        r#"kill "$KOON_HYPRLAND_PID"; while kill -0 "$KOON_HYPRLAND_PID" 2>/dev/null; do :; done"#,
    );
    session.run(session.command(&format!("{SUPERVISE} guard")));
    assert_eq!(session.starts("guard").len(), 1);
}

#[test]
fn polkit_agent_comes_back_after_a_crash() {
    let mut session = Session::new("polkit");
    session.program("agent", r#"[ "$n" -ge 2 ]"#);
    let mut command = session.command(r#""$KOON_SESSION_SCRIPT" --components"#);
    command
        .env("KOON_POLKIT_AGENT", "agent")
        .env("KOON_HYPRLAND_CONFIG_DIR", &session.dir);
    session.run(command);
    assert_eq!(session.starts("agent").len(), 2);
}

#[test]
fn idle_locking_comes_back_after_a_crash() {
    let mut session = Session::new("idle");
    std::fs::write(session.dir.join("koon-keep-awake"), "").unwrap();
    session.program("koon-lock", "");
    session.program("swayidle", r#"[ "$n" -ge 2 ]"#);
    let mut command = session.command(r#""$KOON_SESSION_SCRIPT" --components"#);
    command.env("KOON_HYPRLAND_CONFIG_DIR", &session.dir);
    session.run(command);
    // It decides itself whether the account wants that.
    assert_eq!(session.starts("koon-lock"), ["--startup"]);
    let starts = session.starts("swayidle");
    assert_eq!(starts.len(), 2);
    assert!(
        starts[1].contains("before-sleep koon-lock --wait-locked"),
        "{starts:?}"
    );
    // Not while the screens are to stay on, which ends with the session.
    let awake = session.dir.join("koon-keep-awake");
    let lock = format!("timeout 600 [ -e '{}' ] || koon-lock", awake.display());
    assert!(starts[1].contains(&lock), "{starts:?}");
    assert!(!awake.exists());
}

#[test]
fn an_unknown_option_starts_no_session() {
    let mut session = Session::new("option");
    session.program("Hyprland", "");
    for (option, starts) in [("", 1), ("--from-the-future x", 1)] {
        let mut command = session.command(&format!("\"$KOON_SESSION_SCRIPT\" {option}"));
        command
            .env("KOON_HYPRLAND_DIR", &session.dir)
            .env("AQ_DRM_DEVICES", "none");
        session.run(command);
        assert_eq!(session.starts("Hyprland").len(), starts, "{option}");
    }
}

#[test]
fn login_migrates_custom_keys_only_once() {
    let mut session = Session::new("migrate");
    session.program("Hyprland", "");
    let script = session.dir.join("bin/start-koon-desktop");
    std::fs::copy(asset("session/start-koon-desktop"), &script).unwrap();
    let root = session.dir.join(".config/koon");
    let old = root.join("wayfire");
    std::fs::create_dir_all(&old).unwrap();
    let path = root.join("hyprland/settings.ini");
    for key in ["KEY_J", "KEY_K"] {
        std::fs::write(
            old.join("wayfire.ini"),
            format!(
                "[command]\nbinding_terminal = <super> {key}\n[autostart]\npolkit = old-agent\n"
            ),
        )
        .unwrap();
        let mut cmd = session.command("exec start-koon-desktop");
        cmd.env("KOON_SHARE", asset(""))
            .env("AQ_DRM_DEVICES", "none");
        session.run(cmd);
        let new = std::fs::read_to_string(&path).unwrap();
        assert!(new.contains("binding_terminal = <super> KEY_J"));
        assert!(!new.contains("old-agent"));
    }
}

/// The playback keys control the player that is playing, not the first one.
#[test]
fn playback_keys_choose_the_playing_player() {
    let mut session = Session::new("playback");
    session.program("head", "read -r line && echo \"$line\"");
    let ini = std::fs::read_to_string(asset("hyprland/settings.ini")).unwrap();
    let command = |key: &str| koon_core::hyprland::get(&ini, "command", key).unwrap();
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
    session.program("Hyprland", "");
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
            .env("AQ_DRM_DEVICES", "none");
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
    session.program(
        "busctl",
        r#"if [ "$n" -lt 3 ]; then echo 'b false'; else echo 'b true'; fi"#,
    );
    session.program(
        "koon-welcome",
        r#"wc -l < "$DIR/busctl.log" > "$DIR/ready""#,
    );
    for name in [
        "systemctl",
        "dbus-update-activation-environment",
        "koon-notify",
        "koon-panel",
        "koon-dock",
    ] {
        session.program(name, "");
    }
    session.program(
        "Hyprland",
        r#"WAYLAND_DISPLAY=wayland-t exec "$KOON_SESSION_SCRIPT" --components"#,
    );
    // A checkout would start its own programs.
    let script = session.dir.join("bin/start-koon-desktop");
    std::fs::copy(asset("session/start-koon-desktop"), &script).unwrap();
    std::fs::write(
        session.dir.join("environment"),
        "XCURSOR_THEME=Custom\nXCURSOR_SIZE=36\nGREETING=merhaba dünya\n",
    )
    .unwrap();
    let mut login = |outer: Option<&str>| {
        let mut command = session.command("exec start-koon-desktop");
        command
            .env("KOON_SHARE", asset(""))
            .env("KOON_HYPRLAND_DIR", &session.dir)
            .env("AQ_DRM_DEVICES", "none")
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
    // With what the user's environment file adds.
    let names = "WAYLAND_DISPLAY XDG_CURRENT_DESKTOP XDG_SESSION_TYPE XDG_SESSION_DESKTOP \
        DESKTOP_SESSION QT_QPA_PLATFORMTHEME XCURSOR_THEME XCURSOR_SIZE GREETING";
    assert_eq!(
        login(None),
        [
            "--user stop koon-session.target graphical-session.target",
            "--user unset-environment WAYLAND_DISPLAY DISPLAY HYPRLAND_INSTANCE_SIGNATURE",
            &format!("--user import-environment {names}"),
            "--user start koon-session.target",
            "--user start koon-dpms.service xdg-desktop-portal-hyprland.service xdg-desktop-portal-gtk.service xdg-desktop-portal.service",
        ]
    );
    assert_eq!(session.lines("ready"), ["3"]);
    assert_eq!(
        session.starts("dbus-update-activation-environment"),
        [format!("--systemd {names}")]
    );
}

#[test]
fn login_screen_comes_back_until_the_compositor_ends() {
    let mut session = Session::new("greeter");
    // Even a clean exit leaves a blank screen; a login ends the compositor.
    session.program(
        "koon-greeter",
        r#"case "$n" in 1) exit 1;; 2) exit 0;; esac; kill "$KOON_HYPRLAND_PID"; while kill -0 "$KOON_HYPRLAND_PID" 2>/dev/null; do :; done"#,
    );
    session.run(session.command(r#""$KOON_SESSION_SCRIPT" --greeter"#));
    assert_eq!(session.starts("koon-greeter").len(), 3);
}

#[test]
fn login_screen_starts_without_a_compositor_pid() {
    let mut session = Session::new("nopid");
    session.program("koon-greeter", "");
    let mut command = session.command(r#""$KOON_SESSION_SCRIPT" --greeter"#);
    command.env_remove("KOON_HYPRLAND_PID");
    session.run(command);
    assert_eq!(session.starts("koon-greeter").len(), 1);
}
