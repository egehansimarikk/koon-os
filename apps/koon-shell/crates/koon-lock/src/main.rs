//! koon-lock: the Kōon lock screen.
//!
//! Locks the session with the Wayland `ext-session-lock-v1` protocol
//! ([`screens`]): the compositor hides every window, routes all input to us
//! and keeps the screen locked even if this process dies. One lock surface is
//! shown per screen, also on those that are plugged in later.
//!
//! Layout ([`lock`], `ui/main.slint`), after the panel family: the wallpaper
//! out of focus with the clock of the desktop in its middle, and three islands
//! at the lower edge (who and which keyboard layout, the password, battery and
//! power); or, as in Waffle, a large clock that makes room for the password
//! once somebody is there. What it shares with `koon-greeter` is in
//! `koon_core::session_screen`.
//!
//! The password is verified through Linux-PAM (`koon_core::pam`, service
//! `[lock].pam_service`, default `koon-lock`) in a process of its own
//! (`--check`), which also opens the login keyring with it. Beside it, a
//! finger on the reader is waited for (service `koon-lock-fingerprint`). A
//! wrong password shakes the field and shows PAM's message; the right one
//! unlocks, or does what it was asked for. What was typed is forgotten after
//! ten seconds.
//! Clock, battery, network and keyboard layout are followed as events; nothing
//! polls while the screen is locked.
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
use std::time::{Duration, Instant};

use koon_core::dbus::{keyring, session};
use koon_core::hyprland::ipc;
use koon_core::impulse::Options;
use koon_core::{launch, pam};

mod lock;
mod readiness;
mod screens;
mod supervise;

slint::include_modules!();
koon_core::ui_bindings!();
koon_core::session_bindings!();
koon_core::clock_bindings!();

const ALERT_TIME: Duration = Duration::from_millis(500);
const KEYRING_TIME: Duration = Duration::from_secs(1);

mod strings {
    koon_core::texts! {
        password = "Enter password", "Parolayı girin";
        unlock = "Unlock", "Kilidi aç";
        confirm = "Confirm", "Onayla";
        show_password = "Show password", "Parolayı göster";
        caps_lock = "Caps Lock is on", "Caps Lock açık";
        checking = "Checking…", "Denetleniyor…";
        wrong = "Incorrect password", "Parola yanlış";
        to_power_off = "Password to shut down", "Kapatmak için parola";
        to_reboot = "Password to restart", "Yeniden başlatmak için parola";
        slow = "Still checking. Press Esc to try again",
            "Hâlâ denetleniyor. Yeniden denemek için Esc'ye basın";
        no_pam = "PAM is unavailable; cannot verify the password",
            "PAM kullanılamıyor; parola doğrulanamaz";
        unknown_user = "Unknown user", "Bilinmeyen kullanıcı";
    }
}

/// The locker of Hyprland, for who prefers it (`lock.useHyprlock`).
const HYPRLOCK: &str = "hyprlock";
/// How long it may take to lock.
const HYPRLOCK_TIME: Duration = Duration::from_secs(4);

fn main() -> Result<(), Box<dyn std::error::Error>> {
    koon_core::init_logging();
    let mut args = std::env::args().skip(1);
    let option = args.next().unwrap_or_default();
    match option.as_str() {
        "--locker" => return show(),
        "--check" => {
            let (service, user) = args.next().zip(args.next()).ok_or("no user given")?;
            return check_password(&service, &user, args.any(|arg| arg == "--keyring"));
        }
        _ => {}
    }
    let options = Options::load();
    if option == "--startup" && !options.enabled("lock.launchOnStartup") {
        return Ok(());
    }
    if options.enabled("lock.useHyprlock") {
        match hyprlock() {
            Ok(()) => return Ok(()),
            Err(err) => log::warn!("{HYPRLOCK}: {err}; locking without it"),
        }
    }
    let own = compositor();
    let running = || own.is_some() && compositor() == own;
    let result = match option.as_str() {
        "--wait-locked" | "--startup" => readiness::wait_locked(),
        _ => supervise::run(locker, running, std::thread::sleep),
    };
    result.map_err(|err| {
        if option != "--quiet" && running() {
            alert(&err.to_string());
        }
        format!("koon-lock: {err}").into()
    })
}

/// Lock with [`HYPRLOCK`], and return once it has.
fn hyprlock() -> io::Result<()> {
    let program = launch::find_in_path(HYPRLOCK).ok_or(io::ErrorKind::NotFound)?;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let locked = async || {
        let answer = ipc::request("locked").await;
        answer.is_ok_and(|answer| answer.trim() == "true")
    };
    runtime.block_on(async {
        if locked().await {
            return Ok(());
        }
        let mut process = tokio::process::Command::new(program)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .spawn()?;
        let started = Instant::now();
        while started.elapsed() < HYPRLOCK_TIME {
            if locked().await {
                return Ok(());
            }
            if let Some(status) = process.try_wait()? {
                return Err(io::Error::other(status.to_string()));
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let _ = process.kill().await;
        Err(io::ErrorKind::TimedOut.into())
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

/// Check a password for a lock screen ([`pam::check`]), and open the login
/// keyring with the right one.
fn check_password(
    service: &str,
    user: &str,
    keyring: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    let input = File::from(io::stdin().as_fd().try_clone_to_owned()?);
    rustix::stdio::dup2_stdin(File::open("/dev/null")?)?;
    pam::serve(service, user, input, take_stdout()?, |password| {
        if keyring {
            open_keyring(password);
        }
    })?;
    Ok(())
}

/// It never keeps anybody waiting for long, nor from unlocking.
fn open_keyring(password: &pam::Secret) {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build();
    let Ok(runtime) = runtime else {
        return;
    };
    let opened = keyring::unlock(password.expose());
    match runtime.block_on(async { tokio::time::timeout(KEYRING_TIME, opened).await }) {
        Ok(Ok(opened)) => log::debug!("keyring opened: {opened}"),
        Ok(Err(err)) => log::debug!("no keyring to open: {err}"),
        Err(_) => log::warn!("the keyring does not answer"),
    }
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
