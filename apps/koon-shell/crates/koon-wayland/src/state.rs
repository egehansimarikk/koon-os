//! What the compositor tells this program. The handlers only take notes:
//! [`Event`]s are handled after the queue was read, when Slint may call back
//! into this crate.

use calloop::LoopHandle;
use slint::LogicalPosition;
use slint::platform::{PointerEventButton, WindowEvent};
use smithay_client_toolkit::compositor::{CompositorHandler, CompositorState};
use smithay_client_toolkit::error::GlobalError;
use smithay_client_toolkit::globals::ProvidesBoundGlobal;
use smithay_client_toolkit::output::{OutputHandler, OutputState};
use smithay_client_toolkit::registry::{ProvidesRegistryState, RegistryState};
use smithay_client_toolkit::seat::keyboard::{
    KeyEvent, KeyboardHandler, Keysym, Modifiers, RawModifiers,
};
use smithay_client_toolkit::seat::pointer::{
    AxisScroll, CursorIcon, PointerEvent, PointerEventKind, PointerHandler, ThemeSpec,
    ThemedPointer,
};
use smithay_client_toolkit::seat::touch::TouchHandler;
use smithay_client_toolkit::seat::{Capability, SeatHandler, SeatState};
use smithay_client_toolkit::session_lock::{
    SessionLock, SessionLockHandler, SessionLockSurface, SessionLockSurfaceConfigure,
};
use smithay_client_toolkit::shell::WaylandSurface;
use smithay_client_toolkit::shell::wlr_layer::{
    LayerShellHandler, LayerSurface, LayerSurfaceConfigure,
};
use smithay_client_toolkit::shm::{Shm, ShmHandler};
use smithay_client_toolkit::{
    delegate_compositor, delegate_data_device, delegate_keyboard, delegate_layer, delegate_output,
    delegate_pointer, delegate_registry, delegate_seat, delegate_session_lock, delegate_shm,
    delegate_touch, registry_handlers,
};
use wayland_client::backend::ObjectId;
use wayland_client::protocol::wl_buffer::{self, WlBuffer};
use wayland_client::protocol::wl_keyboard::WlKeyboard;
use wayland_client::protocol::wl_output::{Transform, WlOutput};
use wayland_client::protocol::wl_pointer::WlPointer;
use wayland_client::protocol::wl_seat::WlSeat;
use wayland_client::protocol::wl_shm::WlShm;
use wayland_client::protocol::wl_surface::WlSurface;
use wayland_client::protocol::wl_touch::WlTouch;
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle};
use wayland_protocols::wp::fractional_scale::v1::client::wp_fractional_scale_manager_v1::{
    self, WpFractionalScaleManagerV1,
};
use wayland_protocols::wp::fractional_scale::v1::client::wp_fractional_scale_v1::{
    self, WpFractionalScaleV1,
};
use wayland_protocols::wp::viewporter::client::wp_viewport::{self, WpViewport};
use wayland_protocols::wp::viewporter::client::wp_viewporter::{self, WpViewporter};

use crate::clipboard::Clipboard;
use crate::frames::BufferData;
use crate::keys;
use crate::lock::LockUpdate;

/// How far one notch of a wheel scrolls, as in Slint's other backends.
const WHEEL_STEP: f32 = 60.0;

/// How far wheels and touchpads scroll in this program.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Scrolling {
    /// Pixels for one notch of a wheel.
    pub notch: f32,
    /// Times as far as the fingers go.
    pub fingers: f32,
}

impl Default for Scrolling {
    fn default() -> Self {
        Self {
            notch: WHEEL_STEP,
            fingers: 1.,
        }
    }
}

static SCROLLING: std::sync::RwLock<Option<Scrolling>> = std::sync::RwLock::new(None);

/// Changes it for every surface, also those that are there.
pub fn set_scrolling(new: Scrolling) {
    *SCROLLING.write().unwrap_or_else(|e| e.into_inner()) = Some(new);
}

fn scrolling() -> Scrolling {
    let now = *SCROLLING.read().unwrap_or_else(|e| e.into_inner());
    now.unwrap_or_default()
}

pub type Task = Box<dyn FnOnce() + Send>;

/// Something to handle in the window of a surface, or everywhere.
#[derive(Debug)]
pub enum Event {
    /// The size the compositor gives the surface; 0 leaves it to the client.
    Configure(ObjectId, (u32, u32)),
    Scale(ObjectId, f64),
    /// Time to draw the next frame of an animation.
    Frame(ObjectId),
    /// A buffer is free again.
    Released(ObjectId),
    /// The compositor removed the surface, for example with its screen.
    Closed(ObjectId),
    PointerEntered(ObjectId),
    Input(ObjectId, WindowEvent),
    Outputs,
    Lock(LockUpdate),
}

/// `wl_shm`, for toolkit functions that want a bound global.
pub struct ShmGlobal<'a>(pub &'a WlShm);

impl ProvidesBoundGlobal<WlShm, 1> for ShmGlobal<'_> {
    fn bound_global(&self) -> Result<WlShm, GlobalError> {
        Ok(self.0.clone())
    }
}

pub struct State {
    pub registry: RegistryState,
    pub outputs: OutputState,
    pub seats: SeatState,
    pub shm: Shm,
    pub compositor: CompositorState,
    pub handle: LoopHandle<'static, State>,
    pub events: Vec<Event>,
    /// From `slint::invoke_from_event_loop`.
    pub tasks: Vec<Task>,
    pub clipboard: Clipboard,
    pub pointer: Option<ThemedPointer>,
    pub keyboard: Option<WlKeyboard>,
    /// The surface that has the keyboard.
    pub focus: Option<ObjectId>,
    pub modifiers: Modifiers,
    pub touch: Option<WlTouch>,
    /// The first finger, which acts as the pointer.
    pub finger: Option<Finger>,
}

#[derive(Clone)]
pub struct Finger {
    id: i32,
    surface: ObjectId,
    position: LogicalPosition,
}

impl State {
    fn input(&mut self, surface: ObjectId, event: WindowEvent) {
        self.events.push(Event::Input(surface, event));
    }

    pub fn set_cursor(&self, connection: &Connection, cursor: Option<CursorIcon>) {
        let Some(pointer) = &self.pointer else { return };
        let result = match cursor {
            Some(icon) => pointer.set_cursor(connection, icon),
            None => pointer.hide_cursor(),
        };
        if let Err(e) = result {
            log::debug!("cannot set the pointer to {cursor:?}: {e}");
        }
    }

    fn key(&mut self, event: &KeyEvent, kind: impl FnOnce(slint::SharedString) -> WindowEvent) {
        if let Some(surface) = self.focus.clone()
            && let Some(text) = keys::text(event, self.modifiers)
        {
            self.input(surface, kind(text));
        }
    }

    fn modifiers(&mut self, new: Modifiers) {
        let old = std::mem::replace(&mut self.modifiers, new);
        let Some(surface) = self.focus.clone() else {
            return;
        };
        for (key, down) in keys::changed_modifiers(old, new) {
            let text = key.into();
            let event = if down {
                WindowEvent::KeyPressed { text }
            } else {
                WindowEvent::KeyReleased { text }
            };
            self.input(surface.clone(), event);
        }
    }
}

fn position((x, y): (f64, f64)) -> LogicalPosition {
    LogicalPosition::new(x as f32, y as f32)
}

/// The button codes of `linux/input-event-codes.h`.
fn button(code: u32) -> PointerEventButton {
    match code {
        0x110 => PointerEventButton::Left,
        0x111 => PointerEventButton::Right,
        0x112 => PointerEventButton::Middle,
        0x113 | 0x116 => PointerEventButton::Back,
        0x114 | 0x115 => PointerEventButton::Forward,
        _ => PointerEventButton::Other,
    }
}

/// How far the content moves. Wayland counts the other way round.
fn scroll(axis: &AxisScroll, by: Scrolling) -> f32 {
    let notches = match axis.value120 {
        0 => axis.discrete as f32,
        units => units as f32 / 120.0,
    };
    let distance = if notches == 0.0 {
        axis.absolute as f32 * by.fingers
    } else {
        notches * by.notch
    };
    // Not `-distance`, which makes a negative zero.
    0.0 - distance
}

impl CompositorHandler for State {
    fn scale_factor_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        surface: &WlSurface,
        factor: i32,
    ) {
        self.events
            .push(Event::Scale(surface.id(), f64::from(factor)));
    }

    fn frame(&mut self, _: &Connection, _: &QueueHandle<Self>, surface: &WlSurface, _: u32) {
        self.events.push(Event::Frame(surface.id()));
    }

    fn transform_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlSurface,
        _: Transform,
    ) {
    }
    fn surface_enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlSurface,
        _: &WlOutput,
    ) {
    }
    fn surface_leave(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlSurface,
        _: &WlOutput,
    ) {
    }
}

impl OutputHandler for State {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.outputs
    }
    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlOutput) {
        self.events.push(Event::Outputs);
    }
    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlOutput) {
        self.events.push(Event::Outputs);
    }
    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlOutput) {
        self.events.push(Event::Outputs);
    }
}

impl LayerShellHandler for State {
    fn closed(&mut self, _: &Connection, _: &QueueHandle<Self>, layer: &LayerSurface) {
        self.events.push(Event::Closed(layer.wl_surface().id()));
    }

    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        layer: &LayerSurface,
        configure: LayerSurfaceConfigure,
        _serial: u32,
    ) {
        self.events.push(Event::Configure(
            layer.wl_surface().id(),
            configure.new_size,
        ));
    }
}

impl SessionLockHandler for State {
    fn locked(&mut self, _: &Connection, _: &QueueHandle<Self>, _: SessionLock) {
        self.events.push(Event::Lock(LockUpdate::Locked));
    }

    fn finished(&mut self, _: &Connection, _: &QueueHandle<Self>, _: SessionLock) {
        self.events.push(Event::Lock(LockUpdate::Finished));
    }

    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        surface: SessionLockSurface,
        configure: SessionLockSurfaceConfigure,
        _serial: u32,
    ) {
        self.events.push(Event::Configure(
            surface.wl_surface().id(),
            configure.new_size,
        ));
    }
}

impl SeatHandler for State {
    fn seat_state(&mut self) -> &mut SeatState {
        &mut self.seats
    }

    fn new_seat(&mut self, _: &Connection, queue: &QueueHandle<Self>, seat: WlSeat) {
        self.clipboard.new_seat(&seat, queue);
    }

    fn new_capability(
        &mut self,
        _: &Connection,
        queue: &QueueHandle<Self>,
        seat: WlSeat,
        capability: Capability,
    ) {
        // The seats that were there from the start are not announced.
        self.clipboard.new_seat(&seat, queue);
        let result = match capability {
            Capability::Keyboard if self.keyboard.is_none() => {
                let repeat = Box::new(|state: &mut State, _: &WlKeyboard, event: KeyEvent| {
                    state.key(&event, |text| WindowEvent::KeyPressRepeated { text });
                });
                let handle = self.handle.clone();
                self.seats
                    .get_keyboard_with_repeat(queue, &seat, None, handle, repeat)
                    .map(|keyboard| self.keyboard = Some(keyboard))
                    .map_err(|e| e.to_string())
            }
            Capability::Pointer if self.pointer.is_none() => {
                let surface = self.compositor.create_surface(queue);
                let shm = self.shm.wl_shm().clone();
                self.seats
                    .get_pointer_with_theme(queue, &seat, &shm, surface, ThemeSpec::System)
                    .map(|pointer| self.pointer = Some(pointer))
                    .map_err(|e| e.to_string())
            }
            Capability::Touch if self.touch.is_none() => self
                .seats
                .get_touch(queue, &seat)
                .map(|touch| self.touch = Some(touch))
                .map_err(|e| e.to_string()),
            _ => return,
        };
        if let Err(e) = result {
            log::error!("no {capability} input: {e}");
        }
    }

    fn remove_capability(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: WlSeat,
        capability: Capability,
    ) {
        match capability {
            Capability::Keyboard => {
                if let Some(keyboard) = self.keyboard.take()
                    && keyboard.version() >= 3
                {
                    keyboard.release();
                }
            }
            // Releases itself when dropped.
            Capability::Pointer => self.pointer = None,
            Capability::Touch => {
                if let Some(touch) = self.touch.take()
                    && touch.version() >= 3
                {
                    touch.release();
                }
            }
            _ => {}
        }
    }

    fn remove_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlSeat) {}
}

impl KeyboardHandler for State {
    fn enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlKeyboard,
        surface: &WlSurface,
        _: u32,
        _: &[u32],
        // Not typed here: they were held when the surface got the keyboard.
        _held: &[Keysym],
    ) {
        self.focus = Some(surface.id());
        self.modifiers = Modifiers::default();
        self.input(surface.id(), WindowEvent::WindowActiveChanged(true));
    }

    fn leave(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlKeyboard,
        surface: &WlSurface,
        _: u32,
    ) {
        self.modifiers(Modifiers::default());
        self.focus = None;
        self.input(surface.id(), WindowEvent::WindowActiveChanged(false));
    }

    fn press_key(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlKeyboard,
        serial: u32,
        event: KeyEvent,
    ) {
        self.clipboard.serial = serial;
        self.key(&event, |text| WindowEvent::KeyPressed { text });
    }

    // Only for keyboards that repeat by themselves; see `new_capability`.
    fn repeat_key(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlKeyboard,
        _: u32,
        event: KeyEvent,
    ) {
        self.key(&event, |text| WindowEvent::KeyPressRepeated { text });
    }

    fn release_key(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlKeyboard,
        _: u32,
        event: KeyEvent,
    ) {
        self.key(&event, |text| WindowEvent::KeyReleased { text });
    }

    fn update_modifiers(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlKeyboard,
        _: u32,
        modifiers: Modifiers,
        _: RawModifiers,
        _: u32,
    ) {
        self.modifiers(modifiers);
    }
}

impl PointerHandler for State {
    fn pointer_frame(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlPointer,
        events: &[PointerEvent],
    ) {
        for event in events {
            let surface = event.surface.id();
            let position = position(event.position);
            let input = match event.kind {
                PointerEventKind::Enter { .. } => {
                    self.events.push(Event::PointerEntered(surface.clone()));
                    WindowEvent::PointerMoved { position }
                }
                PointerEventKind::Motion { .. } => WindowEvent::PointerMoved { position },
                PointerEventKind::Leave { .. } => WindowEvent::PointerExited,
                PointerEventKind::Press {
                    button: code,
                    serial,
                    ..
                } => {
                    self.clipboard.serial = serial;
                    WindowEvent::PointerPressed {
                        position,
                        button: button(code),
                    }
                }
                PointerEventKind::Release { button: code, .. } => WindowEvent::PointerReleased {
                    position,
                    button: button(code),
                },
                PointerEventKind::Axis {
                    horizontal,
                    vertical,
                    ..
                } => {
                    let by = scrolling();
                    let (delta_x, delta_y) = (scroll(&horizontal, by), scroll(&vertical, by));
                    if (delta_x, delta_y) == (0.0, 0.0) {
                        continue;
                    }
                    WindowEvent::PointerScrolled {
                        position,
                        delta_x,
                        delta_y,
                    }
                }
            };
            self.input(surface, input);
        }
    }
}

impl TouchHandler for State {
    fn down(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlTouch,
        serial: u32,
        _: u32,
        surface: WlSurface,
        id: i32,
        at: (f64, f64),
    ) {
        if self.finger.is_some() {
            return;
        }
        self.clipboard.serial = serial;
        let (position, button) = (position(at), PointerEventButton::Left);
        self.finger = Some(Finger {
            id,
            surface: surface.id(),
            position,
        });
        self.input(surface.id(), WindowEvent::PointerMoved { position });
        self.input(
            surface.id(),
            WindowEvent::PointerPressed { position, button },
        );
    }

    fn up(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlTouch, _: u32, _: u32, id: i32) {
        if let Some(Finger {
            surface, position, ..
        }) = self.finger.take_if(|f| f.id == id)
        {
            let button = PointerEventButton::Left;
            self.input(
                surface.clone(),
                WindowEvent::PointerReleased { position, button },
            );
            self.input(surface, WindowEvent::PointerExited);
        }
    }

    fn motion(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlTouch,
        _: u32,
        id: i32,
        at: (f64, f64),
    ) {
        if let Some(finger) = self.finger.as_mut().filter(|f| f.id == id) {
            finger.position = position(at);
            let Finger {
                surface, position, ..
            } = finger.clone();
            self.input(surface, WindowEvent::PointerMoved { position });
        }
    }

    fn cancel(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlTouch) {
        if let Some(finger) = self.finger.take() {
            self.input(finger.surface, WindowEvent::PointerExited);
        }
    }

    fn shape(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlTouch,
        _: i32,
        _: f64,
        _: f64,
    ) {
    }
    fn orientation(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlTouch, _: i32, _: f64) {}
}

impl ShmHandler for State {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.shm
    }
}

impl ProvidesRegistryState for State {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry
    }
    registry_handlers![OutputState, SeatState];
}

impl Dispatch<WlBuffer, BufferData> for State {
    fn event(
        state: &mut Self,
        _: &WlBuffer,
        event: wl_buffer::Event,
        data: &BufferData,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_buffer::Event::Release = event {
            data.release();
            state.events.push(Event::Released(data.surface.clone()));
        }
    }
}

impl Dispatch<WpFractionalScaleV1, ObjectId> for State {
    fn event(
        state: &mut Self,
        _: &WpFractionalScaleV1,
        event: wp_fractional_scale_v1::Event,
        surface: &ObjectId,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wp_fractional_scale_v1::Event::PreferredScale { scale } = event {
            state
                .events
                .push(Event::Scale(surface.clone(), f64::from(scale) / 120.0));
        }
    }
}

/// Protocol objects that send no events.
macro_rules! silent {
    ($($object:ty => $event:ty),* $(,)?) => {$(
        impl Dispatch<$object, ()> for State {
            fn event(
                _: &mut Self,
                _: &$object,
                _: $event,
                _: &(),
                _: &Connection,
                _: &QueueHandle<Self>,
            ) {
            }
        }
    )*};
}
silent!(
    WpFractionalScaleManagerV1 => wp_fractional_scale_manager_v1::Event,
    WpViewporter => wp_viewporter::Event,
    WpViewport => wp_viewport::Event,
);

delegate_compositor!(State);
delegate_data_device!(State);
delegate_keyboard!(State);
delegate_layer!(State);
delegate_output!(State);
delegate_pointer!(State);
delegate_registry!(State);
delegate_seat!(State);
delegate_session_lock!(State);
delegate_shm!(State);
delegate_touch!(State);

#[cfg(test)]
mod tests {
    use super::*;

    fn scroll(axis: &AxisScroll) -> f32 {
        super::scroll(axis, Scrolling::default())
    }

    #[test]
    fn a_program_may_scroll_faster() {
        let by = Scrolling {
            notch: 120.,
            fingers: 3.,
        };
        assert_eq!(super::scroll(&axis(15.0, 0, 120), by), -120.0);
        assert_eq!(super::scroll(&axis(7.5, 0, 0), by), -22.5);
    }

    fn axis(absolute: f64, discrete: i32, value120: i32) -> AxisScroll {
        AxisScroll {
            absolute,
            discrete,
            value120,
            ..AxisScroll::default()
        }
    }

    #[test]
    fn scrolls_by_notches_or_by_distance() {
        // One notch down moves the content up; some wheels send parts of one.
        assert_eq!(scroll(&axis(15.0, 0, 120)), -60.0);
        assert_eq!(scroll(&axis(15.0, 1, 0)), -60.0);
        assert_eq!(scroll(&axis(-3.75, 0, -30)), 15.0);
        // A touchpad has no notches.
        assert_eq!(scroll(&axis(7.5, 0, 0)), -7.5);
        assert!(scroll(&axis(0.0, 0, 0)).is_sign_positive());
    }
}
