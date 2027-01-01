//! Kōon Capture — Wayland screenshots and an instant-replay clip buffer.
//!
//! Hotkey-friendly CLI modes (`--region`, `--fullscreen`, `--window`,
//! `--save-replay`, …) run on a bare tokio runtime without opening a window;
//! only `--region` shows one, over the whole screen.

mod app;
mod cli;
mod daemon;
mod options;
mod record;
mod replay;
mod select;
mod selection;
mod shot;
mod targets;

use std::process::ExitCode;
use std::time::Duration;

use cli::{Mode, ShotKind};
use koon_i18n::Lang;
use koon_ipc::{CaptureRequest, SaveReplayError};
use koon_m3::appearance::Shared;
use tracing_subscriber::EnvFilter;

slint::include_modules!();
koon_m3::ui_bindings!();

/// Desktop file and Wayland app ID.
const APP_ID: &str = "org.koon.Capture";
const EXIT_FAILURE: u8 = 1;
const EXIT_USAGE: u8 = 2;
const EXIT_CANCELLED: u8 = 130;

fn main() -> ExitCode {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info,winit=warn,zbus=warn")),
        )
        .with_writer(std::io::stderr)
        .init();

    let mode = match cli::parse_args(std::env::args().skip(1)) {
        Ok(mode) => mode,
        Err(err) => {
            eprintln!("koon-capture: {err}\n\n{}", cli::USAGE);
            return ExitCode::from(EXIT_USAGE);
        }
    };

    match mode {
        Mode::Gui => run_gui(),
        Mode::Help => {
            println!("{}", cli::USAGE);
            ExitCode::SUCCESS
        }
        Mode::Version => {
            println!("koon-capture {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        headless => {
            let runtime = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
                Ok(rt) => rt,
                Err(err) => {
                    eprintln!("koon-capture: cannot start runtime: {err}");
                    return ExitCode::from(EXIT_FAILURE);
                }
            };
            ExitCode::from(match headless {
                // Slint's event loop needs this thread to itself for a while.
                Mode::Shot { kind: ShotKind::Region, target } => {
                    let tools = shot::Tools::detect();
                    let result = select::take(&runtime, target, tools);
                    runtime.block_on(report(result, tools))
                }
                Mode::Cut { output, circle } => {
                    match select::cut(&runtime, &output, circle, shot::Tools::detect()) {
                        Ok(()) => 0,
                        Err(shot::ShotError::Cancelled) => EXIT_CANCELLED,
                        Err(err) => fail(err),
                    }
                }
                Mode::Color => pick_color(&runtime),
                Mode::Record { screen, sound } => record::toggle(&runtime, screen, sound),
                other => runtime.block_on(run_headless(other)),
            })
        }
    }
}

fn run_gui() -> ExitCode {
    // The window has no translations.
    let (app, boot) = app::App::new(Shared::load_in(Lang::En), app::System::detect());
    match koon_m3::run(APP_ID, app, boot, app::window) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("koon-capture: {err}");
            ExitCode::from(EXIT_FAILURE)
        }
    }
}

fn pick_color(runtime: &tokio::runtime::Runtime) -> u8 {
    let tools = shot::Tools::detect();
    let color = match select::choose(runtime, select::Want::Color, tools) {
        Ok(select::Chosen::Color(color)) => select::hex(color),
        Ok(_) | Err(shot::ShotError::Cancelled) => return EXIT_CANCELLED,
        Err(err) => return fail(err),
    };
    println!("{color}");
    if tools.wl_copy {
        let copied = runtime.block_on(shot::copy_text(&color));
        if let Err(err) = copied {
            eprintln!("{}{err}", shot::NOT_COPIED);
        }
    }
    0
}

fn fail(msg: impl std::fmt::Display) -> u8 {
    eprintln!("koon-capture: {msg}");
    EXIT_FAILURE
}

/// Tells the terminal and the desktop what became of a screenshot.
async fn report(result: Result<shot::Shot, shot::ShotError>, tools: shot::Tools) -> u8 {
    match result {
        Ok(shot) => {
            if let Some(path) = &shot.path {
                println!("{}", path.display());
            }
            if let Some(err) = &shot.clipboard_error {
                eprintln!("{}{err}", shot::NOT_COPIED);
            } else if shot.copied {
                eprintln!("{}", shot::COPIED);
            }
            let (summary, body) = match &shot.path {
                None => ("Screenshot copied", "It is on the clipboard, ready to paste.".into()),
                Some(path) if shot.copied => ("Screenshot saved", format!("{} (copied)", path.display())),
                Some(path) => ("Screenshot saved", path.display().to_string()),
            };
            shot::notify_with(tools, summary, &body, shot.path.as_deref()).await;
            0
        }
        Err(shot::ShotError::Cancelled) => EXIT_CANCELLED,
        Err(err) => {
            shot::notify(tools, "Screenshot failed", &err.to_string()).await;
            fail(err)
        }
    }
}

async fn run_headless(mode: Mode) -> u8 {
    match mode {
        Mode::Shot { kind, target } => {
            let tools = shot::Tools::detect();
            report(shot::take(kind, target, tools, shot::Compositor::detect()).await, tools).await
        }
        Mode::SaveReplay => match koon_ipc::request_save_replay().await {
            Ok(()) => {
                println!("Replay save requested");
                0
            }
            Err(SaveReplayError::Failed(msg)) => fail(msg),
            Err(SaveReplayError::Unavailable) => save_replay_by_signal().await,
        },
        Mode::ReplayStart(seconds) => match replay::ensure_started(seconds).await {
            Ok(status) => {
                println!("Replay buffer running ({} s, {})", status.seconds, status.backend);
                0
            }
            Err(err) => fail(err),
        },
        Mode::ReplayStop => match replay::status().await {
            None => {
                println!("Replay buffer is not running");
                0
            }
            Some(_) => match replay::control(CaptureRequest::StopReplay).await {
                Ok(()) => 0,
                Err(err) => fail(err),
            },
        },
        Mode::Daemon(seconds) => daemon::run(seconds).await as u8,
        Mode::Gui | Mode::Help | Mode::Version | Mode::Cut { .. } | Mode::Color | Mode::Record { .. } => {
            unreachable!("handled before starting the runtime")
        }
    }
}

/// Fallback without D-Bus: signal a daemon or a bare gpu-screen-recorder.
async fn save_replay_by_signal() -> u8 {
    let t = Duration::from_secs(5);
    for (pattern, exact) in [("^[^ ]*koon-capture --daemon", false), ("gpu-screen-recorder", true)] {
        let args: &[&str] = if exact { &["-USR1", "-x", pattern] } else { &["-USR1", "-f", pattern] };
        if koon_sys::run("pkill", args, t).await.is_ok_and(|o| o.success()) {
            println!("Replay save requested (signal)");
            return 0;
        }
    }
    fail("the replay buffer is not running (start it with `koon-capture --replay-start`)")
}
