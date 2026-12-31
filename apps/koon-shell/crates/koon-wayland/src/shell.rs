//! The connection to the compositor, and Slint's platform on top of it.

use std::cell::{Cell, RefCell};
use std::fmt;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use calloop::channel::{Channel, Sender, channel};
use calloop::{EventLoop, channel};
use calloop_wayland_source::WaylandSource;
use slint::platform::{Clipboard, EventLoopProxy, Platform, WindowAdapter};
use slint::{ComponentHandle, EventLoopError, PlatformError};
use smithay_client_toolkit::compositor::CompositorState;
use smithay_client_toolkit::data_device_manager::DataDeviceManagerState;
use smithay_client_toolkit::output::OutputState;
use smithay_client_toolkit::registry::RegistryState;
use smithay_client_toolkit::seat::SeatState;
use smithay_client_toolkit::seat::keyboard::Modifiers;
use smithay_client_toolkit::session_lock::SessionLockState;
use smithay_client_toolkit::shell::wlr_layer::LayerShell;
use smithay_client_toolkit::shm::Shm;
use wayland_client::globals::registry_queue_init;
use wayland_client::protocol::wl_output::WlOutput;
use wayland_client::protocol::wl_shm::WlShm;
use wayland_client::{Connection, QueueHandle};
use wayland_protocols::wp::fractional_scale::v1::client::wp_fractional_scale_manager_v1::WpFractionalScaleManagerV1;
use wayland_protocols::wp::viewporter::client::wp_viewporter::WpViewporter;

use crate::lock::{LockSurface, LockUpdate, SessionLock};
use crate::options::{LayerOptions, OutputChoice};
use crate::state::{Event, State, Task};
use crate::window::{LayerWindow, Role, SurfaceWindow, Windows};

/// How often animations go on that no frame of the compositor paces, because
/// they changed nothing on the screen so far.
const UNPACED_TICK: Duration = Duration::from_millis(16);

/// There is no usable compositor.
#[derive(Debug)]
pub struct Error(String);

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

fn failed<E: fmt::Display>(what: &str) -> impl FnOnce(E) -> Error {
    move |e| Error(format!("{what}: {e}"))
}

/// A screen.
#[derive(Debug, Clone, PartialEq)]
pub struct Output {
    pub(crate) handle: WlOutput,
    /// The connector, such as `eDP-1`.
    pub name: String,
    /// Logical pixels.
    pub size: (i32, i32),
    /// Its own pixels, as it stands.
    pub pixels: (i32, i32),
    /// Of its upper left corner among the other screens, in logical pixels.
    pub position: (i32, i32),
}

impl Output {
    /// Is it the same screen, whatever its size is now? One that was away has
    /// become another.
    pub fn is(&self, other: &Self) -> bool {
        self.handle == other.handle
    }
}

/// A callback that the program may set. It is taken out while it runs, so it
/// may set another.
type Callback<F> = RefCell<Option<Box<F>>>;

/// What all windows of the program share.
pub struct Shared {
    pub connection: Connection,
    pub queue: QueueHandle<State>,
    pub compositor: CompositorState,
    pub shm: WlShm,
    pub viewporter: Option<WpViewporter>,
    pub fractional: Option<WpFractionalScaleManagerV1>,
    layer_shell: Option<LayerShell>,
    session_lock: SessionLockState,
    /// Borrowed while the event loop reads events, and briefly by the windows.
    /// Its handlers never call Slint, so the two do not meet.
    pub state: RefCell<State>,
    event_loop: RefCell<EventLoop<'static, State>>,
    /// The windows that have a surface.
    pub windows: RefCell<Windows>,
    /// Passes the role to the window that Slint makes for a new component.
    role: RefCell<Option<Role>>,
    created: RefCell<Option<Rc<SurfaceWindow>>>,
    refuses_clipboard: Cell<bool>,
    outputs_changed: Callback<dyn FnMut()>,
    lock_changed: Callback<dyn FnMut(LockUpdate)>,
    proxy: Proxy,
}

impl Shared {
    pub fn layer_shell(&self) -> Result<&LayerShell, PlatformError> {
        let missing = || PlatformError::Other("the compositor has no wlr-layer-shell".into());
        self.layer_shell.as_ref().ok_or_else(missing)
    }

    fn outputs(&self) -> Vec<Output> {
        let state = self.state.borrow();
        let output = |handle: WlOutput| {
            let info = state.outputs.info(&handle)?;
            let size = info.logical_size.unwrap_or_default();
            let mode = info.modes.iter().find(|mode| mode.current);
            let (w, h) = mode.map_or(size, |mode| mode.dimensions);
            // Turned by 90° or 270°, it is as wide as it was high.
            let turned = (w > h) != (size.0 > size.1) && w != h;
            Some(Output {
                handle,
                name: info.name.unwrap_or_default(),
                size,
                pixels: if turned { (h, w) } else { (w, h) },
                position: info.logical_position.unwrap_or_default(),
            })
        };
        state.outputs.outputs().filter_map(output).collect()
    }

    pub fn find_output(&self, choice: &OutputChoice) -> Result<Option<WlOutput>, PlatformError> {
        let OutputChoice::Named(name) = choice else {
            return Ok(None);
        };
        let output = self.outputs().into_iter().find(|o| o.name == *name);
        let missing = || PlatformError::Other(format!("there is no screen {name}"));
        output.map(|o| Some(o.handle)).ok_or_else(missing)
    }

    fn window(&self, surface: &wayland_client::backend::ObjectId) -> Option<Rc<SurfaceWindow>> {
        self.windows.borrow().get(surface)?.upgrade()
    }

    fn shown(&self) -> Vec<Rc<SurfaceWindow>> {
        self.windows
            .borrow()
            .values()
            .filter_map(std::rc::Weak::upgrade)
            .collect()
    }

    /// Passes on what the compositor said. Callbacks may show, change and drop
    /// windows; events for a surface that is gone are dropped.
    fn handle_events(&self) {
        let events = std::mem::take(&mut self.state.borrow_mut().events);
        let mut outputs = false;
        for event in events {
            match event {
                Event::Configure(id, size) => self.with(&id, |w| w.configure(size)),
                Event::Scale(id, scale) => self.with(&id, |w| w.set_scale(scale)),
                Event::Frame(id) => self.with(&id, |w| w.frame_shown()),
                Event::Released(id) => self.with(&id, |w| w.buffer_released()),
                Event::Closed(id) => self.with(&id, |w| w.close()),
                Event::PointerEntered(id) => self.with(&id, |w| w.apply_cursor()),
                Event::Input(id, input) => self.with(&id, |w| w.dispatch(input)),
                Event::Outputs => outputs = true,
                Event::Lock(update) => {
                    let callback = self.lock_changed.borrow_mut().take();
                    if let Some(mut callback) = callback {
                        callback(update);
                        self.lock_changed.borrow_mut().get_or_insert(callback);
                    }
                }
            }
        }
        if outputs {
            let callback = self.outputs_changed.borrow_mut().take();
            if let Some(mut callback) = callback {
                callback();
                self.outputs_changed.borrow_mut().get_or_insert(callback);
            }
        }
    }

    fn with(&self, surface: &wayland_client::backend::ObjectId, f: impl FnOnce(&SurfaceWindow)) {
        if let Some(window) = self.window(surface) {
            f(&window);
        }
    }

    /// How long the program may sleep.
    fn timeout(&self) -> Option<Duration> {
        let windows = self.shown();
        if windows.iter().any(|w| w.is_due()) {
            return Some(Duration::ZERO);
        }
        let timer = slint::platform::duration_until_next_timer_update();
        let animates = windows
            .first()
            .is_some_and(|w| w.window().has_active_animations());
        if animates && !windows.iter().any(|w| w.is_waiting()) {
            return Some(timer.map_or(UNPACED_TICK, |t| t.min(UNPACED_TICK)));
        }
        timer
    }

    fn run(&self) -> Result<(), PlatformError> {
        let mut event_loop = self
            .event_loop
            .try_borrow_mut()
            .map_err(|_| "the event loop runs already")?;
        self.proxy.quit.store(false, Ordering::Release);
        while !self.proxy.quit.load(Ordering::Acquire) {
            // First: animations that start now have to start at this time.
            slint::platform::update_timers_and_animations();
            self.handle_events();
            let tasks = std::mem::take(&mut self.state.borrow_mut().tasks);
            tasks.into_iter().for_each(|task| task());
            for window in self.shown() {
                window.update()?;
            }
            if self.proxy.quit.load(Ordering::Acquire) {
                break;
            }
            let timeout = self.timeout();
            event_loop
                .dispatch(timeout, &mut self.state.borrow_mut())
                .map_err(|e| format!("lost the connection to the compositor: {e}"))?;
        }
        // What was hidden last should also disappear.
        self.connection
            .flush()
            .map_err(|e| format!("cannot reach the compositor: {e}"))?;
        Ok(())
    }
}

#[derive(Clone)]
struct Proxy {
    tasks: Sender<Task>,
    quit: Arc<AtomicBool>,
}

impl EventLoopProxy for Proxy {
    fn quit_event_loop(&self) -> Result<(), EventLoopError> {
        self.quit.store(true, Ordering::Release);
        self.invoke_from_event_loop(Box::new(|| ()))
    }

    fn invoke_from_event_loop(&self, task: Task) -> Result<(), EventLoopError> {
        self.tasks
            .send(task)
            .map_err(|_| EventLoopError::EventLoopTerminated)
    }
}

/// Slint calls this for everything it needs from the system.
struct SlintPlatform(Rc<Shared>);

impl Platform for SlintPlatform {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
        let role = self
            .0
            .role
            .take()
            .ok_or("make windows with koon_wayland::Shell")?;
        let window = SurfaceWindow::new(self.0.clone(), role);
        self.0.created.replace(Some(window.clone()));
        Ok(window)
    }

    fn run_event_loop(&self) -> Result<(), PlatformError> {
        self.0.run()
    }

    fn new_event_loop_proxy(&self) -> Option<Box<dyn EventLoopProxy>> {
        Some(Box::new(self.0.proxy.clone()))
    }

    fn set_clipboard_text(&self, text: &str, clipboard: Clipboard) {
        if let Clipboard::DefaultClipboard = clipboard
            && !self.0.refuses_clipboard.get()
        {
            self.0
                .state
                .borrow_mut()
                .clipboard
                .store(text, &self.0.queue);
        }
    }

    fn clipboard_text(&self, clipboard: Clipboard) -> Option<String> {
        match clipboard {
            Clipboard::DefaultClipboard if !self.0.refuses_clipboard.get() => {
                self.0.state.borrow().clipboard.load(&self.0.connection)
            }
            _ => None,
        }
    }
}

/// The program's connection to the compositor. There is one, on the main
/// thread; clones refer to it.
#[derive(Clone)]
pub struct Shell(Rc<Shared>);

impl Shell {
    /// Connects to the compositor and becomes Slint's platform. Call it before
    /// anything else uses Slint.
    pub fn connect() -> Result<Self, Error> {
        let connection =
            Connection::connect_to_env().map_err(failed("no Wayland compositor found"))?;
        let (globals, mut events) =
            registry_queue_init(&connection).map_err(failed("the compositor does not answer"))?;
        let queue = events.handle();
        let event_loop = EventLoop::try_new().map_err(failed("cannot start the event loop"))?;

        let compositor =
            CompositorState::bind(&globals, &queue).map_err(failed("no wl_compositor"))?;
        let shm = Shm::bind(&globals, &queue).map_err(failed("no wl_shm"))?;
        let (tasks, incoming): (_, Channel<Task>) = channel();
        let mut state = State {
            registry: RegistryState::new(&globals),
            outputs: OutputState::new(&globals, &queue),
            seats: SeatState::new(&globals, &queue),
            shm,
            compositor: compositor.clone(),
            handle: event_loop.handle(),
            events: Vec::new(),
            tasks: Vec::new(),
            clipboard: Default::default(),
            pointer: None,
            keyboard: None,
            focus: None,
            modifiers: Modifiers::default(),
            touch: None,
            finger: None,
        };
        state.clipboard.manager = DataDeviceManagerState::bind(&globals, &queue).ok();
        // The first answer lists screens and seats, the second describes them.
        for _ in 0..2 {
            events
                .roundtrip(&mut state)
                .map_err(failed("the compositor does not answer"))?;
        }

        let handle = event_loop.handle();
        WaylandSource::new(connection.clone(), events)
            .insert(handle.clone())
            .map_err(failed("cannot watch the compositor"))?;
        handle
            .insert_source(incoming, |event, _, state: &mut State| {
                if let channel::Event::Msg(task) = event {
                    state.tasks.push(task);
                }
            })
            .map_err(failed("cannot watch for messages"))?;

        let shared = Rc::new(Shared {
            layer_shell: LayerShell::bind(&globals, &queue).ok(),
            session_lock: SessionLockState::new(&globals, &queue),
            viewporter: globals.bind(&queue, 1..=1, ()).ok(),
            fractional: globals.bind(&queue, 1..=1, ()).ok(),
            shm: state.shm.wl_shm().clone(),
            connection,
            queue,
            compositor,
            state: RefCell::new(state),
            event_loop: RefCell::new(event_loop),
            windows: RefCell::default(),
            role: RefCell::default(),
            created: RefCell::default(),
            refuses_clipboard: Cell::new(false),
            outputs_changed: RefCell::default(),
            lock_changed: RefCell::default(),
            proxy: Proxy {
                tasks,
                quit: Arc::default(),
            },
        });
        slint::platform::set_platform(Box::new(SlintPlatform(shared.clone())))
            .map_err(failed("Slint runs already"))?;
        Ok(Self(shared))
    }

    /// Runs until `slint::quit_event_loop`, with or without windows. Fails when
    /// the compositor goes away.
    pub fn run(&self) -> Result<(), PlatformError> {
        slint::run_event_loop_until_quit()
    }

    /// Nothing can be pasted into this program or copied from it. For login and
    /// lock screens, where it would show the clipboard to anyone.
    pub fn refuse_clipboard(&self) {
        self.0.refuses_clipboard.set(true);
    }

    /// For protocols that refer to a surface of this program. Use an event
    /// queue of your own.
    pub fn connection(&self) -> Connection {
        self.0.connection.clone()
    }

    pub fn outputs(&self) -> Vec<Output> {
        self.0.outputs()
    }

    /// Called when a screen was added, removed or changed.
    pub fn on_outputs_changed(&self, callback: impl FnMut() + 'static) {
        *self.0.outputs_changed.borrow_mut() = Some(Box::new(callback));
    }

    fn create<C: ComponentHandle>(
        &self,
        role: Role,
        new: impl FnOnce() -> Result<C, PlatformError>,
    ) -> Result<(C, Rc<SurfaceWindow>), PlatformError> {
        self.0.role.replace(Some(role));
        let ui = new();
        // A component may make its window only when it is needed.
        if let Ok(ui) = &ui {
            ui.window();
        }
        self.0.role.take();
        let window = self.0.created.take();
        Ok((ui?, window.ok_or("the component did not make a window")?))
    }

    /// Makes a component that will appear on a layer surface. `new` is the
    /// `new` function of the component.
    pub fn layer<C: ComponentHandle>(
        &self,
        options: LayerOptions,
        new: impl FnOnce() -> Result<C, PlatformError>,
    ) -> Result<LayerWindow<C>, PlatformError> {
        let (ui, window) = self.create(Role::Layer(options), new)?;
        Ok(LayerWindow { ui, window })
    }

    /// Asks the compositor to lock the session; `on_update` gets its answer.
    /// Add a [`Shell::lock_surface`] for each screen.
    pub fn lock(&self, on_update: impl FnMut(LockUpdate) + 'static) -> Result<SessionLock, Error> {
        *self.0.lock_changed.borrow_mut() = Some(Box::new(on_update));
        let lock = self.0.session_lock.lock(&self.0.queue);
        let lock = lock.map_err(failed("the compositor has no ext-session-lock"))?;
        Ok(SessionLock {
            lock,
            shared: self.0.clone(),
        })
    }

    /// Makes a component that covers `output` while the session is locked.
    pub fn lock_surface<C: ComponentHandle>(
        &self,
        lock: &SessionLock,
        output: &Output,
        new: impl FnOnce() -> Result<C, PlatformError>,
    ) -> Result<LockSurface<C>, PlatformError> {
        let role = Role::Lock(lock.lock.clone(), output.handle.clone());
        let (ui, window) = self.create(role, new)?;
        Ok(LockSurface {
            ui,
            _window: window,
        })
    }
}
