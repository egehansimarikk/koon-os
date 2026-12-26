//! Runs an [`App`] or a [`Program`]: one tokio runtime for background work,
//! Slint's event loop for the windows, and a channel of messages between them.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use futures::StreamExt;
use slint::winit_030::{WinitWindowAccessor, winit};
use slint::{CloseRequestResponse, ComponentHandle};
use tokio::runtime::{Handle, Runtime};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

use crate::task::{Effect, Task, WindowCommand};

/// Messages handled before the windows are drawn again.
const MAX_BATCH: usize = 500;

/// Jobs are cancelled by dropping their streams at the end; this is the time
/// they have to pass that on to their processes.
const GRACE: Duration = Duration::from_millis(500);

pub trait App: 'static {
    type Message: Send + 'static;
    type Window: ComponentHandle + 'static;

    fn update(&mut self, message: Self::Message) -> Task<Self::Message>;

    /// Brings the window up to date. Called after every batch of messages;
    /// properties set to the value they have cause no redraw.
    fn sync(&self, window: &Self::Window);

    /// The window's close button; ends the program unless overridden.
    fn close_requested(&mut self) -> Task<Self::Message> {
        Task::exit()
    }
}

/// A program that opens and closes its windows itself, such as a panel. An
/// [`App`] has one window that is there from start to end.
pub trait Program: 'static {
    type Message: Send + 'static;

    fn update(&mut self, message: Self::Message) -> Task<Self::Message>;

    /// Opens, closes and changes windows so that they show the state. Called
    /// after every batch of messages.
    fn sync(&mut self);
}

/// Sends messages to the app, from window callbacks or other threads.
pub struct Dispatch<M>(UnboundedSender<M>);

impl<M> Clone for Dispatch<M> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<M> Dispatch<M> {
    /// A dispatcher and the messages sent through it.
    pub fn channel() -> (Self, UnboundedReceiver<M>) {
        let (tx, rx) = unbounded_channel();
        (Self(tx), rx)
    }

    pub fn send(&self, message: M) {
        // Fails only while the program ends.
        let _ = self.0.send(message);
    }
}

fn start<M: Send + 'static>(task: Task<M>, tokio: &Handle, dispatch: &Dispatch<M>) -> Vec<WindowCommand> {
    let mut commands = Vec::new();
    for effect in task.0 {
        let dispatch = dispatch.clone();
        match effect {
            Effect::Message(message) => dispatch.send(message),
            Effect::Window(command) => commands.push(command),
            Effect::Future(future) => {
                tokio.spawn(async move { dispatch.send(future.await) });
            }
            Effect::Stream(mut stream) => {
                tokio.spawn(async move {
                    while let Some(message) = stream.next().await {
                        dispatch.send(message);
                    }
                });
            }
        }
    }
    commands
}

fn apply(command: &WindowCommand, window: &slint::Window) {
    match command {
        WindowCommand::Exit => {
            let _ = slint::quit_event_loop();
        }
        WindowCommand::Minimize => window.set_minimized(true),
        WindowCommand::Attention => {
            window.set_minimized(false);
            window.with_winit_window(|w| {
                w.focus_window();
                // Wayland compositors may only highlight the window.
                w.request_user_attention(Some(winit::window::UserAttentionType::Informational));
            });
        }
    }
}

fn tokio_runtime() -> Result<Runtime, String> {
    let mut builder = tokio::runtime::Builder::new_multi_thread();
    let runtime = builder.worker_threads(2).enable_all().build();
    runtime.map_err(|e| format!("cannot start the tokio runtime: {e}"))
}

/// Applies the messages to come, a batch at a time.
fn pump<P: Program>(
    program: Rc<RefCell<P>>,
    mut messages: UnboundedReceiver<P::Message>,
    tokio: Handle,
    dispatch: Dispatch<P::Message>,
    on_command: impl Fn(&WindowCommand) + 'static,
) -> Result<(), String> {
    let run = async move {
        while let Some(first) = messages.recv().await {
            let mut program = program.borrow_mut();
            // A burst of output becomes one redraw.
            let (mut next, mut handled) = (Some(first), 0);
            while let Some(message) = next {
                let commands = start(program.update(message), &tokio, &dispatch);
                commands.iter().for_each(&on_command);
                handled += 1;
                next = if handled < MAX_BATCH { messages.try_recv().ok() } else { None };
            }
            program.sync();
        }
    };
    slint::spawn_local(run).map(drop).map_err(|e| e.to_string())
}

/// Runs the program made by `boot` until it exits; its task starts at once.
/// Slint's platform must be set, and `event_loop` runs it. There is no window
/// that commands other than [`Task::exit`] could be for.
pub fn run_program<P: Program>(
    boot: impl FnOnce(Dispatch<P::Message>) -> Result<(P, Task<P::Message>), slint::PlatformError>,
    event_loop: impl FnOnce() -> Result<(), slint::PlatformError>,
) -> Result<(), String> {
    let runtime = tokio_runtime()?;
    let tokio = runtime.handle().clone();
    let (dispatch, messages) = Dispatch::channel();
    let (mut program, task) = boot(dispatch.clone()).map_err(|e| e.to_string())?;
    program.sync();

    let exits = start(task, &tokio, &dispatch).contains(&WindowCommand::Exit);
    let program = Rc::new(RefCell::new(program));
    pump(program, messages, tokio, dispatch, |command| {
        if *command == WindowCommand::Exit {
            let _ = slint::quit_event_loop();
        }
    })?;
    let result = if exits { Ok(()) } else { event_loop() };
    runtime.shutdown_timeout(GRACE);
    result.map_err(|e| e.to_string())
}

/// An app and its window as a program.
struct Windowed<A: App> {
    app: A,
    window: slint::Weak<A::Window>,
}

impl<A: App> Program for Windowed<A> {
    type Message = A::Message;

    fn update(&mut self, message: A::Message) -> Task<A::Message> {
        self.app.update(message)
    }

    fn sync(&mut self) {
        if let Some(window) = self.window.upgrade() {
            self.app.sync(&window);
        }
    }
}

/// Opens the window made by `window` and runs `app` until it exits. `boot`
/// starts together with the window.
pub fn run<A: App>(
    app_id: &str,
    app: A,
    boot: Task<A::Message>,
    window: impl FnOnce(&A, Dispatch<A::Message>) -> Result<A::Window, slint::PlatformError>,
) -> Result<(), String> {
    let runtime = tokio_runtime()?;
    let tokio = runtime.handle().clone();
    let failed = |e: slint::PlatformError| format!("cannot open the window: {e}");

    koon_theme::fonts::init("");
    let (dispatch, messages) = Dispatch::channel();
    let ui = window(&app, dispatch.clone()).map_err(failed)?;
    // Wayland shows the desktop file's icon and name for this ID. It needs the
    // platform, which the first window starts, and applies when one is shown.
    slint::set_xdg_app_id(app_id).map_err(failed)?;
    app.sync(&ui);

    let app = Rc::new(RefCell::new(Windowed { app, window: ui.as_weak() }));
    {
        let (app, tokio, dispatch, weak) = (app.clone(), tokio.clone(), dispatch.clone(), ui.as_weak());
        ui.window().on_close_requested(move || {
            let task = app.borrow_mut().app.close_requested();
            let commands = start(task, &tokio, &dispatch);
            if let Some(ui) = weak.upgrade() {
                commands.iter().for_each(|c| apply(c, ui.window()));
            }
            CloseRequestResponse::KeepWindowShown
        });
    }

    let commands = start(boot, &tokio, &dispatch);
    ui.show().map_err(failed)?;
    commands.iter().for_each(|c| apply(c, ui.window()));

    let weak = ui.as_weak();
    pump(app, messages, tokio, dispatch, move |command| {
        if let Some(ui) = weak.upgrade() {
            apply(command, ui.window());
        }
    })?;

    let result = slint::run_event_loop().map_err(failed);
    ui.hide().map_err(failed)?;
    runtime.shutdown_timeout(GRACE);
    result
}
