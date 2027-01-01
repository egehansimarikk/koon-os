//! Shared building blocks for the Kōon desktop shell.
//!
//! Every shell component (`koon-panel`, `koon-dock`, `koon-notify`, `koon-lock`, `koon-greeter`, `koon-polkit-agent`,
//! `koon-settings`) depends on this crate so that colours, window parts,
//! desktop-entry handling and system integration behave identically
//! everywhere.
//!
//! | Module         | Responsibility                                              |
//! |----------------|-------------------------------------------------------------|
//! | [`autostart`]  | Apps started at login (the session's `autostart` script)  |
//! | [`look`]       | Palette, opacity and speed of the Slint windows             |
//! | [`ui`]         | Runs Slint programs on layer surfaces; `ui/shell.slint`     |
//! | [`pictures`]   | Pictures scaled and rounded for the software renderer       |
//! | [`session_screen`] | Clock, wallpaper and status of login and lock screen; `ui/session.slint` |
//! | [`media`]      | What plays, for the media card of `ui/media.slint`         |
//! | [`stream`]     | Streams made by a function that sends items                 |
//! | [`icons`]      | Built-in symbolic SVG icons + freedesktop icon-theme lookup |
//! | [`desktop`]    | `.desktop` file discovery, parsing and fuzzy search scoring |
//! | [`history`]    | Launcher frecency history (`~/.local/state/koon-shell`)     |
//! | [`calc`]       | Expression evaluator for the search                         |
//! | [`clips`]      | The history of `koon-clip`                                  |
//! | [`finder`]     | What the search finds: apps, actions, clipboard, emoji, sums |
//! | [`sessions`]   | Wayland session discovery for the greeter                   |
//! | [`launch`]     | Detached process spawning (desktop entries, shell commands) |
//! | [`config`]     | `~/.config/koon/shell.toml` loading and comment-preserving edits |
//! | [`ipc`]        | Unix-socket IPC between shell components                    |
//! | [`dbus`]       | NetworkManager, UPower, logind, BlueZ, power profiles, MPRIS2, notification centre, system tray (SNI), live config reload, koon-apps services |
//! | [`audio`]      | Volume and output devices via PipeWire (`wpctl`) / `pactl`  |
//! | [`brightness`] | Backlight via sysfs + logind (`brightnessctl` fallback)     |
//! | [`pam`]        | Password checks through runtime-loaded Linux-PAM            |
//! | [`users`]      | Local accounts and avatars                                  |
//! | [`night_light`] | Colour temperature via `wlsunset`                        |
//! | [`keyboard`]   | Caps Lock detection and keyboard layout name                |
//! | [`locale`]     | System locale for localised dates                           |
//! | [`toplevel`]   | Open windows via `wlr-foreign-toplevel-management`          |
//! | [`workspace`]  | Workspaces via `ext-workspace-v1`                           |
//! | [`setup`]      | Session language/keyboard, wallpaper, pointer               |
//! | [`state`]      | Runtime state kept across logins (Do Not Disturb)           |
//! | [`display`]    | Monitors: modes and scale via `wlr-randr`                   |
//! | [`sysinfo`]    | OS / CPU / GPU / memory summary for the About page          |

pub mod ai;
pub mod art;
pub mod atomic;
pub mod audio;
pub mod autostart;
pub mod boards;
pub mod brightness;
pub mod calc;
pub mod clips;
pub mod clock;
pub mod clock_face;
pub mod config;
pub mod crosshair;
pub mod dbus;
pub mod desktop;
pub mod display;
pub mod dock_pins;
pub mod finder;
pub mod folders;
pub mod history;
pub mod hyprland;
pub mod icons;
pub mod impulse;
pub mod ipc;
pub mod keybinds;
pub mod keyboard;
pub mod launch;
pub mod locale;
pub mod look;
pub mod mangohud;
pub mod media;
pub mod night_light;
pub mod notes;
pub mod outline;
pub mod outputs;
pub mod pam;
pub mod perf;
pub mod pictures;
pub mod placement;
pub mod previews;
pub mod services;
pub mod session_screen;
pub mod sessions;
pub mod setup;
pub mod shapes;
pub mod shelf;
pub mod state;
pub mod stream;
pub mod sysinfo;
pub mod theme_sync;
pub mod toplevel;
pub mod ui;
pub mod usage;
pub mod users;
pub mod virtual_keys;
pub mod wave;
pub mod weather;
pub mod workspace;

/// Initialise logging for a shell component. Honours `RUST_LOG`
/// (defaults to `info` for Kōon crates, `warn` for everything else).
pub fn init_logging() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or(
        "warn,koon_core=info,koon_panel=info,koon_dock=info,koon_launcher=info,\
         koon_notify=info,koon_lock=info,koon_greeter=info,koon_settings=info,\
         koon_polkit_agent=info",
    ))
    .init();
}
