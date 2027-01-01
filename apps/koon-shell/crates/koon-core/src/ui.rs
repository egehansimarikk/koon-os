//! Runs the Slint programs of the shell and connects them to `ui/shell.slint`,
//! which their `.slint` files import as `@koon-shell/shell.slint`.

use std::time::Duration;

use koon_m3::{App, Dispatch, Job, Program, Task, run_program, sync_model};
use koon_wayland::{LayerOptions, LayerWindow, Shell};
use slint::{ComponentHandle, Model, ModelRc, PlatformError, VecModel};

/// Runs a program whose windows are surfaces of the desktop shell.
pub fn run<P: Program>(
    boot: impl FnOnce(&Shell, Dispatch<P::Message>) -> Result<(P, Task<P::Message>), PlatformError>,
) -> Result<(), String> {
    let shell = Shell::connect().map_err(|e| e.to_string())?;
    init_fonts();
    run_program(|dispatch| boot(&shell, dispatch), || shell.run())
}

/// Connects callbacks of a window to messages:
///
/// ```ignore
/// connect!(ui, dispatch, {
///     on_leave() => Message::Leave,
///     on_edited(text) => Message::Edited(text.into()),
/// });
/// ```
#[macro_export]
macro_rules! connect {
    ($ui:ident, $dispatch:expr, { $($on:ident($($arg:ident),*) => $message:expr),* $(,)? }) => {
        $(
            let send = $dispatch.clone();
            $ui.$on(move |$($arg),*| send.send($message));
        )*
    };
}

/// How far a wheel and a touchpad scroll (`interactions.scrolling`).
pub(crate) fn set_scrolling(o: &crate::impulse::Options) {
    let number = |key: &str| o.number(&format!("interactions.scrolling.{key}")) as f32;
    let mut scrolling = koon_wayland::Scrolling::default();
    if o.enabled("interactions.scrolling.fasterTouchpadScroll") {
        let notch = 120. / number("mouseScrollDeltaThreshold").clamp(10., 1200.);
        scrolling.notch = (notch * number("mouseScrollFactor")).clamp(10., 2000.);
        // Against what the toolkit of end-4's shell does by itself.
        scrolling.fingers = (number("touchpadScrollFactor") / 150.).clamp(0.1, 20.);
    }
    koon_wayland::set_scrolling(scrolling);
}

/// Chooses the fonts of the options. Call it before the first window.
pub fn init_fonts() {
    let options = crate::impulse::Options::load();
    koon_theme::fonts::init_mono(options.text("appearance.fonts.monospace"));
    let font = options.text("appearance.fonts.main");
    if !koon_theme::fonts::init(font) {
        log::warn!("the font \"{font}\" is not installed");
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
        let (app, window) = (&self.app, &self.window);
        present(window, app.is_open(), |ui| app.sync(ui), A::opening);
    }
}

/// Brings the window of a surface up to date with `sync` and shows or hides it.
/// `opening` is called when it is about to appear.
pub fn present<W: ComponentHandle>(
    window: &LayerWindow<W>,
    open: bool,
    sync: impl FnOnce(&W),
    opening: impl FnOnce(&W),
) {
    let shown = window.is_shown();
    if open || shown {
        // Also when it closes: nothing of what was on it stays behind.
        sync(window);
    }
    let result = match (open, shown) {
        (true, false) => {
            opening(window);
            window.show()
        }
        (false, true) => window.hide(),
        _ => Ok(()),
    };
    if let Err(err) = result {
        log::error!("{err}");
    }
}

/// Theme.fast, Theme.medium for what is `far`, and the frame in which it ends.
const CLOSING: Duration = Duration::from_millis(120);
const CLOSING_FAR: Duration = Duration::from_millis(200);
const FRAME: Duration = Duration::from_millis(20);

/// A popover (`Slide` in `ui/shell.slint`), which is still seen while it
/// closes.
#[derive(Default)]
pub enum Popover {
    #[default]
    Closed,
    Open,
    Closing(Job),
}

impl Popover {
    pub fn is_open(&self) -> bool {
        matches!(self, Self::Open)
    }

    /// Whether it needs its surface.
    pub fn is_shown(&self) -> bool {
        !matches!(self, Self::Closed)
    }

    /// Opens it, also while it closes.
    pub fn open(&mut self) {
        *self = Self::Open;
    }

    /// Starts to close it. When that has been seen, `gone` is sent, for which
    /// [`Popover::gone`] is to be called. `pace` is that of the look.
    pub fn close<M: Send + 'static>(&mut self, pace: f32, gone: M) -> Task<M> {
        self.close_in(CLOSING.mul_f32(pace), gone)
    }

    /// The same for a `Slide` that is `far`.
    pub fn close_far<M: Send + 'static>(&mut self, pace: f32, gone: M) -> Task<M> {
        self.close_in(CLOSING_FAR.mul_f32(pace), gone)
    }

    fn close_in<M: Send + 'static>(&mut self, closing: Duration, gone: M) -> Task<M> {
        if !self.is_open() {
            return Task::none();
        }
        let end = async move {
            tokio::time::sleep(closing + FRAME).await;
            gone
        };
        let (task, job) = Task::job(futures::stream::once(end), |gone| gone);
        *self = Self::Closing(job);
        task
    }

    pub fn gone(&mut self) {
        // It may have been opened again.
        if !self.is_open() {
            *self = Self::Closed;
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

/// At most `max` characters of `text`, with `…` for the rest.
pub fn truncate(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let kept = text.chars().take(max.saturating_sub(1));
    kept.chain(['…']).collect()
}

/// `model` with other `rows`, or a new one the first time. What a window shows
/// of rows that stay the same is not drawn again.
pub fn refreshed<T: Clone + PartialEq + 'static>(model: ModelRc<T>, rows: Vec<T>) -> ModelRc<T> {
    match model.as_any().downcast_ref::<VecModel<T>>() {
        Some(own) => {
            sync_model(own, rows);
            model
        }
        None => ModelRc::new(VecModel::from(rows)),
    }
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
            let [layer0, layer1, layer2, layer3, layer4] = look.layers;
            global.set_layer0(layer0);
            global.set_layer1(layer1);
            global.set_layer2(layer2);
            global.set_layer3(layer3);
            global.set_layer4(layer4);
            global.set_edge(look.edge);
            global.set_waffle(look.waffle);
            global.set_footer(look.footer);
            global.set_control(look.control);
        }
    };
}
