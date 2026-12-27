//! Kōon Store (Kōon Mağazası): a software center for Kōon OS, for the Kōon
//! ecosystem's apps and for Flathub.
//!
//! * `koon-store` opens the store.
//! * `koon-store APP_ID` opens the page of one app: a Flatpak id such as
//!   `org.mozilla.firefox`, a Kōon app id such as `prism`, or `koon:ID` /
//!   `flathub:ID`.
//! * `koon-store --tidy` opens nothing: it removes the copies in the home folder
//!   that the system's own have caught up with. Kōon OS runs it at login.
//! * `--help` and `--version` do what they say.
//!
//! The Kōon apps load by themselves (see `builtin.rs`). `KOON_STORE_MANIFEST_URL`
//! overrides the optional manifest address of the settings.

mod app;
#[cfg(test)]
mod app_tests;
mod builtin;
mod cache;
mod desktop;
mod flathub;
mod flatpak;
mod images;
mod install;
mod koon_manifest;
mod models;
mod net;
mod self_update;
mod settings;
mod strings;
mod system_apps;
mod view;
mod worker;

use std::process::ExitCode;

use settings::Settings;
use tracing_subscriber::EnvFilter;

slint::include_modules!();
koon_m3::ui_bindings!();

/// Desktop file name and Wayland app ID; `StartupWMClass` in the desktop file.
pub const APP_ID: &str = "koon-store";

const USAGE: &str = "Usage: koon-store [APP_ID | --tidy | --help | --version]";

#[derive(Debug, PartialEq, Eq)]
enum Cli {
    Window(Option<String>),
    Tidy,
    Help,
    Version,
}

fn parse_args(args: impl IntoIterator<Item = String>) -> Result<Cli, String> {
    let args: Vec<String> = args.into_iter().collect();
    match args.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        [] => Ok(Cli::Window(None)),
        ["-h" | "--help"] => Ok(Cli::Help),
        ["--tidy"] => Ok(Cli::Tidy),
        ["-V" | "--version"] => Ok(Cli::Version),
        [flag] if flag.starts_with('-') => Err(format!("unknown option {flag}")),
        [id] if id.len() <= 255 && !id.chars().any(|c| c.is_whitespace() || c.is_control()) => {
            Ok(Cli::Window(Some((*id).to_owned())))
        }
        [_] => Err("that is not an app id".to_owned()),
        _ => Err(format!("expected at most one app id, got {}", args.len())),
    }
}

fn main() -> ExitCode {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("warn,koon_store=info")))
        .with_writer(std::io::stderr)
        .init();

    let cli = match parse_args(std::env::args().skip(1)) {
        Ok(cli) => cli,
        Err(err) => {
            eprintln!("koon-store: {err}\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    let result = match cli {
        Cli::Help => {
            println!("{USAGE}");
            Ok(())
        }
        Cli::Version => {
            println!("koon-store {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        Cli::Tidy => tidy(),
        Cli::Window(open) => run_window(open),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("koon-store: {err}");
            ExitCode::FAILURE
        }
    }
}

fn tidy() -> Result<(), String> {
    let dirs = install::Dirs::standard();
    // Nothing installed by the store: do not even ask rpm.
    if !dirs.registry_file().exists() {
        return Ok(());
    }
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|e| e.to_string())?;
    runtime.block_on(async {
        let system = system_apps::identify(system_apps::Lookup::standard(&dirs.data).find()).await;
        for id in install::tidy(&dirs, &system).await? {
            println!("koon-store: the system's {id} is as new, so the copy in the home folder was removed");
        }
        Ok(())
    })
}

fn run_window(open: Option<String>) -> Result<(), String> {
    let env = app::Env::standard();
    let (settings, settings_problem) = Settings::load(&env.settings_file);
    let launch = app::Launch { env, settings, settings_problem, open };
    let (app, boot) = app::App::new(launch);
    koon_m3::run(APP_ID, app, boot, view::window)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Result<Cli, String> {
        parse_args(args.iter().map(|a| (*a).to_owned()))
    }

    #[test]
    fn command_line() {
        assert_eq!(parse(&[]), Ok(Cli::Window(None)));
        assert_eq!(parse(&["org.mozilla.firefox"]), Ok(Cli::Window(Some("org.mozilla.firefox".into()))));
        assert_eq!(parse(&["koon:prism"]), Ok(Cli::Window(Some("koon:prism".into()))));
        assert_eq!(parse(&["--version"]), Ok(Cli::Version));
        assert_eq!(parse(&["--tidy"]), Ok(Cli::Tidy));
        assert_eq!(parse(&["-h"]), Ok(Cli::Help));
        assert!(parse(&["--nope"]).is_err());
        assert!(parse(&["a", "b"]).is_err());
        assert!(parse(&["has space"]).is_err());
    }
}
