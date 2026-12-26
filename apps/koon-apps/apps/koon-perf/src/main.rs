//! Kōon Performance — system monitor, power profiles and GPU mode switcher.

mod app;
mod backend;
mod parsers;
mod telemetry;

use std::process::ExitCode;

use koon_i18n::Lang;
use koon_m3::appearance::Shared;
use tracing_subscriber::EnvFilter;

slint::include_modules!();
koon_m3::ui_bindings!();

/// Desktop file and Wayland app ID.
const APP_ID: &str = "org.koon.Perf";

fn main() -> ExitCode {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info,winit=warn,zbus=warn")),
        )
        .init();

    // The window has no translations.
    let (app, boot) = app::App::new(Shared::load_in(Lang::En), backend::Tools::detect());
    match koon_m3::run(APP_ID, app, boot, app::window) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("koon-perf: {err}");
            ExitCode::FAILURE
        }
    }
}
