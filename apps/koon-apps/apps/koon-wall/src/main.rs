//! Kōon Wall — the wallpaper, and the colours of the desktop with it.
//!
//! Applying a wallpaper takes its most fitting colour and saves it to
//! `~/.config/koon/theme.toml`. Every open Kōon app follows that file and
//! makes its Material You palette from it.

mod app;
mod cli;
mod config;
mod gallery;
mod setter;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use cli::Mode;
use koon_i18n::Lang;
use koon_m3::appearance::Shared;
use koon_theme::ThemeFile;
use tracing_subscriber::EnvFilter;

slint::include_modules!();
koon_m3::ui_bindings!();

/// Desktop file and Wayland app ID.
const APP_ID: &str = "org.koon.Wall";

const EXIT_FAILURE: u8 = 1;
const EXIT_USAGE: u8 = 2;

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
            eprintln!("koon-wall: {err}\n\n{}", cli::USAGE);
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
            println!("koon-wall {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        headless => {
            let runtime = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
                Ok(rt) => rt,
                Err(err) => {
                    eprintln!("koon-wall: cannot start runtime: {err}");
                    return ExitCode::from(EXIT_FAILURE);
                }
            };
            ExitCode::from(runtime.block_on(run_headless(headless)))
        }
    }
}

fn run_gui() -> ExitCode {
    let theme = ThemeFile::load();
    // The window has no translations.
    let (app, boot) = app::App::new(Shared::load_in(Lang::En), theme);
    match koon_m3::run(APP_ID, app, boot, app::window) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => ExitCode::from(fail(err)),
    }
}

fn fail(msg: impl std::fmt::Display) -> u8 {
    eprintln!("koon-wall: {msg}");
    EXIT_FAILURE
}

async fn set(path: &Path) -> u8 {
    match config::apply_wallpaper(path, setter::Backend::detect(), ThemeFile::load()).await {
        Ok(applied) => {
            if let Some(w) = &applied.warning {
                eprintln!("koon-wall: {w}");
            }
            let accent = config::shared_palette(&applied.theme).accent_hex;
            println!("Accent {accent} applied from {}", path.display());
            config::broadcast(&applied.theme).await;
            0
        }
        Err(err) => fail(err),
    }
}

async fn restore() -> u8 {
    let session = std::env::var_os("KOON_WALLPAPER").map(PathBuf::from);
    if let Some(theme) = config::first_theme(&koon_theme::file::folder(), session).await {
        return match config::save(&theme).await {
            Ok(()) => {
                config::broadcast(&theme).await;
                0
            }
            Err(err) => fail(err),
        };
    }
    let theme = ThemeFile::load();
    if theme.seed.is_none() && theme.wallpaper.is_none() {
        println!("Nothing to restore (no wallpaper in ~/.config/koon/theme.toml)");
        return 0;
    }
    if let Some(path) = theme.wallpaper.as_deref().filter(|p| p.is_file()) {
        match setter::Backend::detect() {
            Some(backend) => {
                if let Err(err) = setter::apply(backend, path).await {
                    eprintln!("koon-wall: {}: {err}", backend.name());
                }
            }
            None => eprintln!("koon-wall: {}", setter::MISSING),
        }
    }
    config::broadcast(&theme).await;
    0
}

async fn reset() -> u8 {
    let theme = config::without_seed(&ThemeFile::load());
    match config::save(&theme).await {
        Ok(()) => {
            println!("The colours are warm charcoal again");
            config::broadcast(&theme).await;
            0
        }
        Err(err) => fail(err),
    }
}

async fn run_headless(mode: Mode) -> u8 {
    match mode {
        Mode::Set(path) => set(&path).await,
        Mode::Restore => restore().await,
        Mode::Reset => reset().await,
        Mode::Palette(path) => match config::seed_of(path.clone()).await {
            Ok(seed) => {
                let theme = ThemeFile { seed, wallpaper: Some(path), ..ThemeFile::load() };
                print!("{}", config::to_json(&config::shared_palette(&theme)));
                0
            }
            Err(err) => fail(err),
        },
        Mode::Gui | Mode::Help | Mode::Version => unreachable!("handled before starting the runtime"),
    }
}
