//! Kōon Clip — Wayland clipboard history with a Super+V popup and a Quick
//! Notes scratchpad.
//!
//! * `koon-clip --daemon` records history and owns `org.koon.Clip`.
//! * `koon-clip --toggle` opens/closes the popup (single instance).
//! * `koon-clip` opens the popup (focusing an existing one).

mod app;
mod cli;
mod daemon;
mod recorder;
mod sensitive;
mod store;
mod watcher;

use std::process::ExitCode;

use cli::Mode;
use koon_i18n::Lang;
use koon_ipc::{CLIP_POPUP_BUS_NAME, ClipRequest, ServiceError};
use koon_m3::appearance::Shared;
use tracing_subscriber::EnvFilter;

slint::include_modules!();
koon_m3::ui_bindings!();

/// Desktop file and Wayland app ID.
const APP_ID: &str = "org.koon.Clip";
const EXIT_FAILURE: u8 = 1;
const EXIT_USAGE: u8 = 2;

fn main() -> ExitCode {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| EnvFilter::new("info,winit=warn,zbus=warn,sctk_adwaita=off")),
        )
        .with_writer(std::io::stderr)
        .init();

    let mode = match cli::parse_args(std::env::args().skip(1)) {
        Ok(mode) => mode,
        Err(err) => {
            eprintln!("koon-clip: {err}\n\n{}", cli::USAGE);
            return ExitCode::from(EXIT_USAGE);
        }
    };

    match mode {
        Mode::Help => {
            println!("{}", cli::USAGE);
            ExitCode::SUCCESS
        }
        Mode::Version => {
            println!("koon-clip {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        Mode::Gui => {
            // Single instance: focus an open popup instead of opening another.
            if block_on(focus_existing_popup()) {
                return ExitCode::SUCCESS;
            }
            run_gui()
        }
        headless => ExitCode::from(block_on(run_headless(headless))),
    }
}

fn block_on<F: Future>(future: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("cannot start the tokio runtime")
        .block_on(future)
}

async fn focus_existing_popup() -> bool {
    koon_ipc::name_has_owner(CLIP_POPUP_BUS_NAME).await
        && koon_ipc::request_clip_at(CLIP_POPUP_BUS_NAME, ClipRequest::Show).await.is_ok()
}

fn run_gui() -> ExitCode {
    // The window has no translations.
    let shared = Shared::load_in(Lang::En);
    let (app, boot) = app::App::new(shared, store::Store::open_default(), watcher::available());
    match koon_m3::run(APP_ID, app, boot, app::window) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("koon-clip: {err}");
            ExitCode::from(EXIT_FAILURE)
        }
    }
}

fn fail(msg: impl std::fmt::Display) -> u8 {
    eprintln!("koon-clip: {msg}");
    EXIT_FAILURE
}

async fn run_headless(mode: Mode) -> u8 {
    match mode {
        Mode::Daemon => daemon::run().await as u8,
        Mode::Toggle | Mode::Show => {
            let request = if mode == Mode::Toggle { ClipRequest::Toggle } else { ClipRequest::Show };
            match koon_ipc::request_clip(request).await {
                Ok(()) => 0,
                Err(ServiceError::Failed(msg)) => fail(msg),
                // No daemon: close an open popup or start one.
                Err(ServiceError::Unavailable) => {
                    if request == ClipRequest::Toggle && koon_ipc::name_has_owner(CLIP_POPUP_BUS_NAME).await {
                        let _ = koon_ipc::request_clip_at(CLIP_POPUP_BUS_NAME, ClipRequest::Hide).await;
                        0
                    } else {
                        match daemon::spawn_popup() {
                            Ok(()) => 0,
                            Err(err) => fail(err),
                        }
                    }
                }
            }
        }
        Mode::Hide => match koon_ipc::request_clip(ClipRequest::Hide).await {
            Ok(()) => 0,
            Err(ServiceError::Unavailable) => {
                let _ = koon_ipc::request_clip_at(CLIP_POPUP_BUS_NAME, ClipRequest::Hide).await;
                0
            }
            Err(ServiceError::Failed(msg)) => fail(msg),
        },
        Mode::Clear { keep_pinned } => match store::Store::open_default().clear(keep_pinned) {
            Ok(n) => {
                println!("Removed {n} entries");
                0
            }
            Err(err) => fail(err),
        },
        Mode::Gui | Mode::Help | Mode::Version => unreachable!("handled before starting the runtime"),
    }
}
