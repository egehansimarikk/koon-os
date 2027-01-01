//! Slint windows on the Wayland surfaces a desktop shell needs.
//!
//! Slint's own backends open ordinary windows only. This crate is a Slint
//! platform of its own that puts components on
//!
//! * **layer surfaces** (`wlr-layer-shell`): panels, docks, launchers,
//!   notifications and prompts, see [`Shell::layer`];
//! * **lock surfaces** (`ext-session-lock-v1`): the lock screen, see
//!   [`Shell::lock`].
//!
//! Slint's software renderer draws into shared memory. That needs no graphics
//! context, so a program that is always running stays small and also works in
//! virtual machines. Only changed areas are drawn and sent to the compositor.
//!
//! A program that shows nothing, or nothing that moves, sleeps: the event loop
//! wakes for Wayland events, Slint timers, and calls through
//! `slint::invoke_from_event_loop`. Animations follow the compositor's frame
//! callbacks, so they pause while a surface is not on screen.
//!
//! ```no_run
//! # slint::slint! { export component Bar inherits Window {} }
//! use koon_wayland::{Anchor, LayerOptions, Length, Shell};
//!
//! let shell = Shell::connect().expect("a Wayland compositor");
//! let options = LayerOptions {
//!     anchor: Anchor::TOP | Anchor::LEFT | Anchor::RIGHT,
//!     height: Length::Px(34),
//!     exclusive_zone: 34,
//!     ..LayerOptions::new("bar")
//! };
//! let bar = shell.layer(options, Bar::new).unwrap();
//! bar.show().unwrap();
//! shell.run().unwrap();
//! ```
//!
//! Not supported: input methods (`text-input-v3`; dead keys and compose
//! sequences work), drag and drop, and the primary selection.

mod clipboard;
mod frames;
mod keys;
mod lock;
mod options;
mod shell;
mod state;
mod window;

pub use lock::{LockSurface, LockUpdate, SessionLock};
pub use options::{InputRegion, LayerOptions, Length, Margin, OutputChoice, Rect};
pub use shell::{Error, Output, Shell};
pub use smithay_client_toolkit::shell::wlr_layer::{Anchor, KeyboardInteractivity, Layer};
pub use state::{Scrolling, set_scrolling};
pub use window::LayerWindow;
