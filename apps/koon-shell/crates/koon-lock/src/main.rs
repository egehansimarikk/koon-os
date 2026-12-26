//! koon-lock: the Kōon lock screen.
//!
//! Locks the session with the Wayland `ext-session-lock-v1` protocol
//! ([`screens`]): the compositor hides every window, routes all input to us
//! and keeps the screen locked even if this process dies. One lock surface is
//! shown per screen, also on those that are plugged in later.
//!
//! Layout ([`lock`], `ui/main.slint`): the wallpaper under a veil; a large
//! clock and the date at the top; glass status pills (battery, keyboard
//! layout, network) in the top-right corner; a centred glass card with the
//! ringed avatar, the user's name and the password field (show/hide eye, dots
//! while PAM checks, Caps Lock warning); the now-playing card and a small
//! power bar (Suspend / Restart / Shut Down, each asking for a second
//! click) at the bottom. What it shares with `koon-greeter` is in
//! `koon_core::session_screen`.
//!
//! The password is verified through Linux-PAM (`koon_core::pam`, service
//! `[lock].pam_service`, default `koon-lock`) in a process of its own
//! (`--check`). A wrong password paints the field red, shakes the login card
//! briefly and shows PAM's message; the right one unlocks.
//! Clock, battery, network and media are followed as events; nothing polls
//! while the screen is locked.
//! Running `koon-lock` while already locked does nothing.
//!
//! PAM may wait for something else than the password (a finger on the reader,
//! a server that is down). Its messages are shown as they come, and after
//! five seconds Escape gives the check up, so the password can be tried again.
//!
//! The lock screen itself runs in a child process (`--locker`) that is
//! replaced if it crashes ([`supervise`]).

use std::fs::File;
use std::io;
use std::os::fd::AsFd;
use std::os::unix::fs::MetadataExt;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::Duration;

use koon_core::dbus::session;
use koon_core::pam;

mod lock;
mod readiness;
mod screens;
mod supervise;

slint::include_modules!();
koon_core::ui_bindings!();
koon_core::session_bindings!();
koon_core::media_bindings!();

const ALERT_TIME: Duration = Duration::from_millis(500);

/// UI strings.
mod strings {
    pub const PASSWORD: &str = "Password";
    pub const UNLOCK: &str = "Unlock";
    pub const SHOW_PASSWORD: &str = "Show password";
    pub const HIDE_PASSWORD: &str = "Hide password";
    pub const CAPS_LOCK: &str = "Caps Lock is on";
    pub const CHECKING: &str = "Checking…";
    pub const WRONG: &str = "Incorrect password";
    pub const SLOW: &str = "Still checking. Press Esc to try again";
    pub const NO_PAM: &str = "PAM is unavailable; cannot verify the password";
    pub const UNKNOWN_USER: &str = "Unknown user";
    pub const CONFIRM_SUSPEND: &str = "Click again to sleep";
    pub const CONFIRM_REBOOT: &str = "Click again to restart";
    pub const CONFIRM_POWER_OFF: &str = "Click again to power off";
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    koon_core::init_logging();
    let mut args = std::env::args().skip(1);
    let option = args.next().unwrap_or_default();
    match option.as_str() {
        "--locker" => return show(),
        "--check" => {
            let (service, user) = args.next().zip(args.next()).ok_or("no user given")?;
            return check_password(&service, &user);
        }
        _ => {}
    }
    let own = compositor();
    let running = || own.is_some() && compositor() == own;
    let result = match option.as_str() {
        "--wait-locked" => readiness::wait_locked(),
        _ => supervise::run(locker, running, std::thread::sleep),
    };
    result.map_err(|err| {
        if option != "--quiet" && running() {
            alert(&err.to_string());
        }
        format!("koon-lock: {err}").into()
    })
}

/// Say on screen that it isn't locked. Whoever waits for this process
/// (swayidle, before a suspend) isn't kept waiting for long.
fn alert(why: &str) {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build();
    if let Ok(runtime) = runtime {
        let alert = session::alert_not_locked(why);
        let _ = runtime.block_on(async { tokio::time::timeout(ALERT_TIME, alert).await });
    }
}

/// The lock screen itself.
fn show() -> Result<(), Box<dyn std::error::Error>> {
    match take_stdout() {
        Ok(pipe) => screens::report_to(pipe),
        Err(err) => log::warn!("cannot report the lock state: {err}"),
    }
    let _instance = match readiness::Instance::enter() {
        Ok(None) => return Ok(()),
        Ok(instance) => instance,
        Err(err) => {
            // Manual locking must still work if readiness IPC is unavailable.
            log::warn!("lock IPC unavailable: {err}");
            None
        }
    };
    Ok(screens::run()?)
}

/// Check a password for a lock screen ([`pam::check`]).
fn check_password(service: &str, user: &str) -> Result<(), Box<dyn std::error::Error>> {
    let input = File::from(io::stdin().as_fd().try_clone_to_owned()?);
    rustix::stdio::dup2_stdin(File::open("/dev/null")?)?;
    pam::serve(service, user, input, take_stdout()?)?;
    Ok(())
}

/// This program, started with `option`.
fn this_program(option: &str) -> Command {
    // The file may have been replaced by an update since we started.
    let program = std::env::current_exe()
        .ok()
        .filter(|path| path.exists())
        .unwrap_or_else(|| "/proc/self/exe".into());
    let mut command = Command::new(program);
    command.arg(option);
    command
}

/// The child that shows the lock screen.
fn locker() -> Command {
    let mut command = this_program("--locker");
    command.stdin(Stdio::null());
    command
}

/// The running compositor, told apart by its Wayland socket: the next session
/// can have another one of the same name.
fn compositor() -> Option<(u64, i64, i64)> {
    let display = std::env::var_os("WAYLAND_DISPLAY").unwrap_or_else(|| "wayland-0".into());
    let runtime = std::env::var_os("XDG_RUNTIME_DIR").unwrap_or_default();
    // An absolute WAYLAND_DISPLAY replaces the directory.
    let path = PathBuf::from(runtime).join(display);
    UnixStream::connect(&path).ok()?;
    let socket = path.metadata().ok()?;
    Some((socket.ino(), socket.ctime(), socket.ctime_nsec()))
}

/// Standard output for ourselves: what PAM modules print there, or programs
/// started from here, doesn't reach whoever reads it, nor keep it open.
fn take_stdout() -> io::Result<File> {
    let pipe = File::from(io::stdout().as_fd().try_clone_to_owned()?);
    rustix::stdio::dup2_stdout(File::options().write(true).open("/dev/null")?)?;
    Ok(pipe)
}
