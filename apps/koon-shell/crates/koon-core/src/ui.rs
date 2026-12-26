//! Runs the Slint programs of the shell and connects them to `ui/shell.slint`,
//! which their `.slint` files import as `@koon-shell/shell.slint`.

use koon_m3::{App, Dispatch, Program, Task, run_program};
use koon_wayland::{LayerOptions, LayerWindow, Shell};
use slint::PlatformError;

use crate::config::Config;

/// Runs a program whose windows are surfaces of the desktop shell.
pub fn run<P: Program>(
    boot: impl FnOnce(&Shell, Dispatch<P::Message>) -> Result<(P, Task<P::Message>), PlatformError>,
) -> Result<(), String> {
    let shell = Shell::connect().map_err(|e| e.to_string())?;
    init_fonts();
    run_program(|dispatch| boot(&shell, dispatch), || shell.run())
}

/// Chooses the font in `[appearance]`. Call it before the first window.
pub fn init_fonts() {
    let font = Config::load().appearance.font;
    if !koon_theme::fonts::init(&font) {
        log::warn!("font \"{font}\" ([appearance].font) is not installed");
    }
}

/// An app whose only window is a surface that comes and goes.
pub trait Overlay: App {
    /// Whether the surface should be on the screen.
    fn is_open(&self) -> bool;

    /// Sent when the compositor took the surface away, for example with its
    /// screen.
    fn closed() -> Self::Message;

    /// Called when the surface is about to appear, after [`App::sync`]: the
    /// place to start its opening animation.
    fn opening(window: &Self::Window);
}

struct OverlayProgram<A: Overlay> {
    app: A,
    window: LayerWindow<A::Window>,
}

impl<A: Overlay> Program for OverlayProgram<A> {
    type Message = A::Message;

    fn update(&mut self, message: A::Message) -> Task<A::Message> {
        self.app.update(message)
    }

    fn sync(&mut self) {
        let (open, shown) = (self.app.is_open(), self.window.is_shown());
        if open || shown {
            // Also when it closes: nothing of what was on it stays behind.
            self.app.sync(&self.window);
        }
        let result = match (open, shown) {
            (true, false) => {
                A::opening(&self.window);
                self.window.show()
            }
            (false, true) => self.window.hide(),
            _ => Ok(()),
        };
        if let Err(err) = result {
            log::error!("{err}");
        }
    }
}

/// Runs an [`Overlay`]. `boot` makes the app and its first task, `window` its
/// window, which is kept while it is hidden.
pub fn run_overlay<A: Overlay>(
    options: LayerOptions,
    boot: impl FnOnce(&Shell) -> (A, Task<A::Message>),
    window: impl FnOnce(&A, Dispatch<A::Message>) -> Result<A::Window, PlatformError>,
) -> Result<(), String> {
    run(|shell, dispatch| {
        let (app, task) = boot(shell);
        let window = shell.layer(options, || window(&app, dispatch.clone()))?;
        window.on_closed(move || dispatch.send(A::closed()));
        Ok((OverlayProgram { app, window }, task))
    })
}

/// Connects a window to its look. Use it once, next to
/// `slint::include_modules!()`, whose root file must export `Look`, `Scheme`
/// and `Theme`.
#[macro_export]
macro_rules! ui_bindings {
    () => {
        koon_theme::theme_bindings!();

        /// Gives a window its colours, opacity and speed.
        pub fn apply_look<W>(ui: &W, look: &$crate::look::Look)
        where
            W: slint::ComponentHandle,
            for<'a> Look<'a>: slint::Global<'a, W>,
            for<'a> Theme<'a>: slint::Global<'a, W>,
        {
            apply_theme(ui, &look.palette, look.mode);
            ui.global::<Theme>().set_pace(look.pace);
            let global = ui.global::<Look>();
            global.set_glass(look.glass);
            global.set_solid(look.solid);
            global.set_calm(look.calm);
        }
    };
}
