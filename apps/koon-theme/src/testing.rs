//! For tests: windows without a screen, and pictures of them.
//!
//! `KOON_SHOTS=folder cargo test -p koon-disk` saves a picture at every
//! [`shot`]. Without the variable the same tests draw nothing.

use std::path::PathBuf;
use std::time::Duration;

use i_slint_backend_testing::{TestingBackend, TestingBackendOptions, mock_elapsed_time};
use slint::{ComponentHandle, LogicalSize};

fn folder() -> Option<PathBuf> {
    std::env::var_os("KOON_SHOTS").map(PathBuf::from)
}

/// Starts Slint's testing backend on this thread, without an event loop. Time
/// stands still until `mock_elapsed_time`. Call it before the first window;
/// more often does no harm.
pub fn init() {
    thread_local!(static BACKEND: () = start());
    BACKEND.with(|()| ());
}

fn start() {
    let options = TestingBackendOptions {
        mock_time: true,
        threading: false,
        renderer_name: folder().map(|_| "software".into()),
    };
    slint::platform::set_platform(Box::new(TestingBackend::new(options))).expect("the only backend");
    crate::fonts::init("");
}

/// Lets time pass in steps, as a screen does: a timer may start an animation.
pub fn settle() {
    for _ in 0..60 {
        mock_elapsed_time(Duration::from_millis(16));
    }
}

/// Saves how the window looks at this size, once nothing moves any more, as
/// `name.png`. Without `KOON_SHOTS` it only does what the window can notice, so
/// that a test sees the same with and without pictures.
pub fn shot(ui: &impl ComponentHandle, name: &str, width: f32, height: f32) {
    let window = ui.window();
    let before = window.size().to_logical(window.scale_factor());
    window.set_size(LogicalSize::new(width, height));
    settle();
    let Some(folder) = folder() else {
        window.set_size(before);
        return;
    };
    let picture = window.take_snapshot().expect("the window can be drawn");
    window.set_size(before);
    std::fs::create_dir_all(&folder).expect("KOON_SHOTS can be written to");
    let file = folder.join(format!("{name}.png"));
    let (width, height) = (picture.width(), picture.height());
    image::save_buffer(&file, picture.as_bytes(), width, height, image::ExtendedColorType::Rgba8)
        .expect("KOON_SHOTS can be written to");
}
