//! The window of koon-files. A library, so that koon-shell can embed it and
//! the tests can drive it without a display.

mod app;
mod config;
mod devices;
mod keymap;
mod model;
mod selection;
mod theme;

// Generated code is not held to the workspace's lints.
#[allow(clippy::all, clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod ui {
    slint::include_modules!();
    koon_theme::theme_bindings!();
}

pub use app::{App, Message, Post};
pub use config::{Config, ViewConfig, load_config};
pub use devices::{DeviceBackend, SystemDevices};
pub use theme::{Radii, ThemeConfig};
pub use ui::*;
