use std::cell::RefCell;
use std::path::PathBuf;
use std::process::ExitCode;
use std::rc::Rc;
use std::sync::Arc;

use files_ui::{App, MainWindow, Message, load_config};
use slint::{CloseRequestResponse, ComponentHandle, PlatformError};

const HELP: &str = "\
Kōon Files, a file manager

Usage: koon-files [FOLDER]

Options:
  -h, --help     Show this help
  -V, --version  Show the version

Settings: ~/.config/koon/files.toml";

thread_local! {
    /// The app, for messages that arrive through the event loop.
    static APP: RefCell<Option<Rc<RefCell<App>>>> = const { RefCell::new(None) };
}

fn post(message: Message) {
    // Fails only after the event loop has ended.
    let _ = slint::invoke_from_event_loop(move || {
        let app = APP.with_borrow(Clone::clone);
        if let Some(app) = app {
            app.borrow_mut().update(message);
        }
    });
}

fn main() -> ExitCode {
    let mut start = files_core::home_dir();
    if let Some(argument) = std::env::args_os().nth(1) {
        match argument.to_str() {
            Some("-h" | "--help") => {
                println!("{HELP}");
                return ExitCode::SUCCESS;
            }
            Some("-V" | "--version") => {
                println!("koon-files {}", env!("CARGO_PKG_VERSION"));
                return ExitCode::SUCCESS;
            }
            Some(option) if option.starts_with('-') => {
                eprintln!("koon-files: unknown option {option}\n\n{HELP}");
                return ExitCode::from(2);
            }
            // Relative to where we were started; not resolved, so that a
            // folder reached through a link keeps its name.
            _ => match std::path::absolute(PathBuf::from(argument)) {
                Ok(path) => start = path,
                Err(error) => eprintln!("koon-files: {error}"),
            },
        }
    }
    match run(start) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("koon-files: cannot open the window: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run(start: PathBuf) -> Result<(), PlatformError> {
    let config_dir = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| files_core::home_dir().join(".config"))
        .join("koon");
    let (config, warnings) = load_config(&config_dir);
    for warning in warnings {
        eprintln!("koon-files: {warning}");
    }

    if !koon_theme::fonts::init(&config.theme.font) {
        eprintln!("koon-files: the font “{}” is not installed", config.theme.font);
    }
    let ui = MainWindow::new()?;
    config.theme.clone().follow(&ui);
    // Wayland takes the icon and name from the desktop file with this name,
    // and the blur rule for Wayfire in README.md matches it.
    slint::set_xdg_app_id("koon-files")?;
    let app = App::new(&ui, &config, start, Arc::new(post));
    APP.set(Some(app.clone()));
    app.borrow_mut().watch_devices();
    // Started in a folder on a USB drive, we would keep it from being
    // unmounted, and so would the programs that open files for us.
    if let Err(error) = std::env::set_current_dir("/") {
        eprintln!("koon-files: {error}");
    }

    let closing = app.clone();
    ui.window().on_close_requested(move || {
        if closing.borrow_mut().may_close() {
            CloseRequestResponse::HideWindow
        } else {
            CloseRequestResponse::KeepWindowShown
        }
    });

    let result = ui.run();
    app.borrow_mut().shut_down();
    result
}
