//! A Slint window on a Wayland surface.

use std::cell::{Cell, RefCell};
use std::ops::Deref;
use std::rc::{Rc, Weak};

use i_slint_core::InternalToken;
use i_slint_core::cursor::{MouseCursorHandling, MouseCursorInner};
use i_slint_core::items::BuiltInMouseCursor;
use i_slint_core::lengths::{LogicalRect, LogicalSize as InnerSize};
use i_slint_core::renderer::RendererSealed;
use i_slint_core::window::WindowAdapterInternal;
use slint::platform::software_renderer::{RepaintBufferType, SoftwareRenderer};
use slint::platform::{Renderer, WindowAdapter, WindowEvent, WindowProperties};
use slint::{ComponentHandle, LogicalSize, PhysicalSize, PlatformError, WindowSize};
use smithay_client_toolkit::compositor::Region;
use smithay_client_toolkit::seat::pointer::CursorIcon;
use smithay_client_toolkit::session_lock::SessionLockSurface;
use smithay_client_toolkit::shell::WaylandSurface;
use smithay_client_toolkit::shell::wlr_layer::LayerSurface;
use wayland_client::Proxy;
use wayland_client::backend::ObjectId;
use wayland_client::protocol::wl_output::WlOutput;
use wayland_client::protocol::wl_surface::WlSurface;
use wayland_protocols::wp::fractional_scale::v1::client::wp_fractional_scale_v1::WpFractionalScaleV1;
use wayland_protocols::wp::viewporter::client::wp_viewport::WpViewport;

use crate::frames::{Area, Frames};
use crate::options::{InputRegion, LayerOptions, Length};
use crate::shell::Shared;

/// What a window is on the screen.
pub enum Role {
    Layer(LayerOptions),
    Lock(smithay_client_toolkit::session_lock::SessionLock, WlOutput),
}

/// Keeps the role's protocol object, which also owns the surface.
enum Shape {
    Layer(LayerSurface),
    Lock(#[expect(dead_code, reason = "destroys the surface when dropped")] SessionLockSurface),
}

/// The Wayland side of a window; there is none while it is hidden.
struct Mapped {
    surface: WlSurface,
    viewport: Option<WpViewport>,
    fractional: Option<WpFractionalScaleV1>,
    shape: Shape,
    frames: Frames,
    /// The compositor gave the surface a size. Drawing earlier is an error.
    configured: bool,
    /// The compositor has a frame that it did not show yet.
    waiting: bool,
    /// All buffers are with the compositor.
    starved: bool,
    /// The surface still has its old size or scale. The new ones go with the
    /// first picture drawn for them: the compositor would stretch the old
    /// picture until then.
    outgrown: bool,
}

impl Drop for Mapped {
    fn drop(&mut self) {
        if let Some(fractional) = &self.fractional {
            fractional.destroy();
        }
        if let Some(viewport) = &self.viewport {
            viewport.destroy();
        }
    }
}

pub struct SurfaceWindow {
    shared: Rc<Shared>,
    weak: Weak<Self>,
    window: slint::Window,
    renderer: SoftwareRenderer,
    role: RefCell<Role>,
    mapped: RefCell<Option<Mapped>>,
    /// Logical pixels.
    size: Cell<(u32, u32)>,
    scale: Cell<f64>,
    /// The preferred size of the component.
    content: Cell<(u32, u32)>,
    /// Something has to be drawn.
    redraw: Cell<bool>,
    /// Something else changed that the compositor learns with a commit.
    commit: Cell<bool>,
    /// `None` hides the pointer.
    cursor: Cell<Option<CursorIcon>>,
    closed: RefCell<Option<Box<dyn FnMut()>>>,
    /// The compositor gave the surface a place that `on_placed` has not heard
    /// about.
    moved: Cell<bool>,
    placed: RefCell<Option<Box<dyn FnMut()>>>,
}

impl SurfaceWindow {
    pub fn new(shared: Rc<Shared>, role: Role) -> Rc<Self> {
        Rc::new_cyclic(|weak: &Weak<Self>| Self {
            shared,
            weak: weak.clone(),
            window: slint::Window::new(weak.clone()),
            renderer: SoftwareRenderer::new_with_repaint_buffer_type(
                RepaintBufferType::ReusedBuffer,
            ),
            role: RefCell::new(role),
            mapped: RefCell::new(None),
            size: Cell::new((0, 0)),
            scale: Cell::new(1.0),
            content: Cell::new((0, 0)),
            redraw: Cell::new(false),
            commit: Cell::new(false),
            cursor: Cell::new(Some(CursorIcon::Default)),
            closed: RefCell::new(None),
            moved: Cell::new(false),
            placed: RefCell::new(None),
        })
    }

    fn physical(&self) -> (u32, u32) {
        let axis = |v: u32| ((f64::from(v) * self.scale.get()).round() as u32).max(1);
        let (width, height) = self.size.get();
        (axis(width), axis(height))
    }

    pub fn is_mapped(&self) -> bool {
        self.mapped.borrow().is_some()
    }

    /// Creates the surface. It appears when the compositor has answered and
    /// the first frame is drawn.
    fn map(&self) -> Result<(), PlatformError> {
        let shared = &self.shared;
        let queue = &shared.queue;
        // Before the surface exists, so that an error leaves nothing behind.
        let role = self.role.borrow();
        let output = match &*role {
            Role::Layer(options) => shared.find_output(&options.output)?,
            Role::Lock(_, output) => Some(output.clone()),
        };
        let surface = shared.compositor.create_surface(queue);
        let id = surface.id();
        let viewport = shared
            .viewporter
            .as_ref()
            .map(|v| v.get_viewport(&surface, queue, ()));
        // Only a viewport can show a buffer at a fractional scale.
        let fractional = shared
            .fractional
            .as_ref()
            .filter(|_| viewport.is_some())
            .map(|manager| manager.get_fractional_scale(&surface, queue, id.clone()));
        let shape = match (&*role, output) {
            (Role::Layer(options), output) => {
                let layer = shared.layer_shell()?.create_layer_surface(
                    queue,
                    surface.clone(),
                    options.layer,
                    Some(options.namespace.clone()),
                    output.as_ref(),
                );
                options.apply(&layer, self.content.get());
                self.set_input_region(&surface, &options.input);
                // Without a buffer: asks for the size.
                layer.commit();
                Shape::Layer(layer)
            }
            // The compositor sends the size by itself; a commit would be an error.
            (Role::Lock(lock, _), Some(output)) => {
                Shape::Lock(lock.create_lock_surface(surface.clone(), &output, queue))
            }
            (Role::Lock(..), None) => unreachable!("lock surfaces have an output"),
        };
        drop(role);
        shared.windows.borrow_mut().insert(id, self.weak.clone());
        *self.mapped.borrow_mut() = Some(Mapped {
            surface,
            viewport,
            fractional,
            shape,
            frames: Frames::default(),
            configured: false,
            waiting: false,
            starved: false,
            outgrown: false,
        });
        Ok(())
    }

    /// Removes the surface and frees its memory.
    fn unmap(&self) {
        // Slint must not be called while `mapped` is borrowed.
        let mapped = self.mapped.borrow_mut().take();
        if let Some(mapped) = mapped {
            self.shared
                .windows
                .borrow_mut()
                .remove(&mapped.surface.id());
            drop(mapped);
            self.redraw.set(false);
            self.commit.set(false);
            self.moved.set(false);
            // Nothing tells a hidden window that the pointer and the keyboard left.
            self.dispatch(WindowEvent::PointerExited);
            self.dispatch(WindowEvent::WindowActiveChanged(false));
        }
    }

    fn set_input_region(&self, surface: &WlSurface, input: &InputRegion) {
        let InputRegion::Only(areas) = input else {
            surface.set_input_region(None);
            return;
        };
        match Region::new(&self.shared.compositor) {
            Ok(region) => {
                for area in areas {
                    region.add(area.x, area.y, area.width, area.height);
                }
                surface.set_input_region(Some(region.wl_region()));
            }
            Err(e) => log::error!("cannot limit where a surface takes clicks: {e}"),
        }
    }

    pub fn dispatch(&self, event: WindowEvent) {
        if let Err(e) = self.window.dispatch_event_with_result(event) {
            log::error!("a window event failed: {e}");
        }
    }

    /// Brings buffers, viewport and component to a size and scale.
    fn set_geometry(&self, size: (u32, u32), scale: f64) {
        let old = (self.size.replace(size), self.scale.replace(scale));
        let (width, height) = self.physical();
        if let Some(mapped) = &mut *self.mapped.borrow_mut() {
            if old.1 != scale {
                mapped.frames = Frames::default();
            }
            mapped.frames.resize((width, height));
            mapped.outgrown = true;
        }
        self.redraw.set(true);
        let factor = scale as f32;
        if old.1 != scale {
            self.dispatch(WindowEvent::ScaleFactorChanged {
                scale_factor: factor,
            });
        }
        // Slint rounds down; it must arrive at exactly the size of the buffer.
        let logical = |physical: u32| (physical as f32 + 0.01) / factor;
        let size = LogicalSize::new(logical(width), logical(height));
        self.dispatch(WindowEvent::Resized { size });
    }

    pub fn configure(&self, (width, height): (u32, u32)) {
        let wanted = match &*self.role.borrow() {
            Role::Layer(options) => options.request(self.content.get()),
            Role::Lock(..) => (0, 0),
        };
        let choose = |given: u32, wanted: u32| if given == 0 { wanted.max(1) } else { given };
        let size = (choose(width, wanted.0), choose(height, wanted.1));
        let first = match &mut *self.mapped.borrow_mut() {
            Some(mapped) => !std::mem::replace(&mut mapped.configured, true),
            None => return,
        };
        if first || size != self.size.get() {
            self.set_geometry(size, self.scale.get());
        }
        // The answer to a configure event counts from the next commit on.
        self.commit.set(true);
        self.moved.set(true);
    }

    pub fn set_scale(&self, scale: f64) {
        if scale > 0.0 && scale != self.scale.get() {
            // Before the first configure event there is no size to scale.
            let configured = self.mapped.borrow().as_ref().is_some_and(|m| m.configured);
            if configured {
                self.set_geometry(self.size.get(), scale);
            } else {
                self.scale.set(scale);
                let scale_factor = scale as f32;
                self.dispatch(WindowEvent::ScaleFactorChanged { scale_factor });
            }
        }
    }

    /// The compositor showed the last frame.
    pub fn frame_shown(&self) {
        if let Some(mapped) = &mut *self.mapped.borrow_mut() {
            mapped.waiting = false;
        }
    }

    pub fn buffer_released(&self) {
        if let Some(mapped) = &mut *self.mapped.borrow_mut() {
            mapped.starved = false;
        }
    }

    pub fn close(&self) {
        self.unmap();
        // The callback may replace itself, or drop this window.
        let callback = self.closed.borrow_mut().take();
        if let Some(mut callback) = callback {
            callback();
            self.closed.borrow_mut().get_or_insert(callback);
        }
    }

    pub fn apply_cursor(&self) {
        self.shared
            .state
            .borrow()
            .set_cursor(&self.shared.connection, self.cursor.get());
    }

    /// Is there something to send that need not wait for the compositor?
    pub fn is_due(&self) -> bool {
        self.mapped.borrow().as_ref().is_some_and(|mapped| {
            mapped.configured
                && (self.commit.get() || (self.redraw.get() && !mapped.waiting && !mapped.starved))
        })
    }

    /// Is a frame on its way whose arrival continues the animations?
    pub fn is_waiting(&self) -> bool {
        self.mapped
            .borrow()
            .as_ref()
            .is_some_and(|m| m.waiting || !m.configured)
    }

    /// Draws and sends what [`SurfaceWindow::is_due`].
    pub fn update(&self) -> Result<(), PlatformError> {
        self.send()?;
        // With its picture sent, the surface is on the screen and in place.
        if !self.redraw.get() && self.is_mapped() && self.moved.replace(false) {
            // The callback may replace itself, or hide this window.
            let callback = self.placed.borrow_mut().take();
            if let Some(mut callback) = callback {
                callback();
                self.placed.borrow_mut().get_or_insert(callback);
            }
        }
        Ok(())
    }

    fn send(&self) -> Result<(), PlatformError> {
        let mut mapped = self.mapped.borrow_mut();
        let Some(mapped) = mapped.as_mut().filter(|m| m.configured) else {
            return Ok(());
        };
        if !mapped.waiting && !mapped.starved && self.redraw.replace(false) {
            self.draw(mapped)
                .map_err(|e| format!("cannot draw a surface: {e}"))?;
        }
        if self.commit.replace(false) {
            mapped.surface.commit();
        }
        Ok(())
    }

    fn draw(&self, mapped: &mut Mapped) -> std::io::Result<()> {
        let (shared, id) = (&self.shared, mapped.surface.id());
        let width = mapped.frames.width();
        let Some(canvas) = mapped.frames.next(&id, &shared.shm, &shared.queue)? else {
            self.redraw.set(true);
            mapped.starved = true;
            return Ok(());
        };
        if canvas.fresh {
            // Slint only knows what changed, not that the buffer is empty.
            let size = self.window.size().to_logical(self.window.scale_factor());
            let all = LogicalRect::from_size(InnerSize::new(size.width, size.height));
            self.renderer.mark_dirty_region(all.into());
        }
        let index = canvas.index();
        let region = self.renderer.render(canvas.pixels, width);
        let areas: Vec<Area> = region
            .iter()
            .filter(|(_, size)| size.width > 0 && size.height > 0)
            .map(|(at, size)| Area {
                x: at.x.max(0) as u32,
                y: at.y.max(0) as u32,
                width: size.width,
                height: size.height,
            })
            .collect();
        if std::mem::take(&mut mapped.outgrown) {
            let (width, height) = self.size.get();
            match &mapped.viewport {
                Some(viewport) => viewport.set_destination(width as i32, height as i32),
                None => mapped.surface.set_buffer_scale(self.scale.get() as i32),
            }
            self.commit.set(true);
        }
        if areas.is_empty() {
            return Ok(());
        }
        mapped.frames.drawn(index, &areas);
        mapped.surface.attach(Some(mapped.frames.send(index)), 0, 0);
        for area in areas {
            let [x, y, width, height] = [area.x, area.y, area.width, area.height].map(|v| v as i32);
            mapped.surface.damage_buffer(x, y, width, height);
        }
        mapped.surface.frame(&shared.queue, mapped.surface.clone());
        mapped.waiting = true;
        self.commit.set(true);
        Ok(())
    }

    fn options(&self) -> LayerOptions {
        match &*self.role.borrow() {
            Role::Layer(options) => options.clone(),
            Role::Lock(..) => unreachable!("lock surfaces have no layer options"),
        }
    }

    fn set_options(&self, new: LayerOptions) {
        let old = match &mut *self.role.borrow_mut() {
            Role::Layer(options) => std::mem::replace(options, new.clone()),
            Role::Lock(..) => return,
        };
        if old != new {
            self.send_options(&new, old.input != new.input);
        }
    }

    fn send_options(&self, options: &LayerOptions, input: bool) {
        if let Some(Mapped {
            shape: Shape::Layer(layer),
            surface,
            configured,
            ..
        }) = &*self.mapped.borrow()
        {
            options.apply(layer, self.content.get());
            if input {
                self.set_input_region(surface, &options.input);
            }
            // Until the first configure event, the loop does not commit.
            if *configured {
                self.commit.set(true);
            } else {
                layer.commit();
            }
        }
    }
}

impl Drop for SurfaceWindow {
    fn drop(&mut self) {
        if let Some(mapped) = self.mapped.get_mut().take() {
            self.shared
                .windows
                .borrow_mut()
                .remove(&mapped.surface.id());
        }
    }
}

impl WindowAdapter for SurfaceWindow {
    fn window(&self) -> &slint::Window {
        &self.window
    }

    fn set_visible(&self, visible: bool) -> Result<(), PlatformError> {
        match visible {
            true if self.is_mapped() => Ok(()),
            true => self.map(),
            false => {
                self.unmap();
                Ok(())
            }
        }
    }

    fn set_size(&self, size: WindowSize) {
        if matches!(&*self.role.borrow(), Role::Lock(..)) {
            return;
        }
        let size = size.to_logical(self.scale.get() as f32);
        let mut options = self.options();
        options.width = Length::Px(size.width.ceil() as u32);
        options.height = Length::Px(size.height.ceil() as u32);
        self.set_options(options);
    }

    fn size(&self) -> PhysicalSize {
        let (width, height) = self.physical();
        PhysicalSize::new(width, height)
    }

    fn request_redraw(&self) {
        self.redraw.set(true);
    }

    fn renderer(&self) -> &dyn Renderer {
        &self.renderer
    }

    fn update_window_properties(&self, properties: WindowProperties<'_>) {
        let options = match &*self.role.borrow() {
            Role::Layer(options) => options.clone(),
            Role::Lock(..) => return,
        };
        if options.width != Length::Content && options.height != Length::Content {
            return;
        }
        let preferred = properties.layout_constraints().preferred;
        // A little less than a pixel is a rounding error, not content.
        let round = |v: f32| (v - 0.01).ceil().max(1.0) as u32;
        let content = (round(preferred.width), round(preferred.height));
        if self.content.replace(content) != content {
            self.send_options(&options, false);
        }
    }

    fn internal(&self, _: InternalToken) -> Option<&dyn WindowAdapterInternal> {
        Some(self)
    }
}

impl WindowAdapterInternal for SurfaceWindow {
    fn set_mouse_cursor(&self, cursor: MouseCursorInner) -> MouseCursorHandling {
        let icon = match cursor {
            MouseCursorInner::BuiltIn(BuiltInMouseCursor::None) => None,
            MouseCursorInner::BuiltIn(cursor) => Some(icon(cursor)),
            // Pictures as pointers are not supported.
            _ => Some(CursorIcon::Default),
        };
        if self.cursor.replace(icon) != icon {
            self.apply_cursor();
        }
        MouseCursorHandling::Platform
    }
}

fn icon(cursor: BuiltInMouseCursor) -> CursorIcon {
    match cursor {
        BuiltInMouseCursor::Help => CursorIcon::Help,
        BuiltInMouseCursor::Pointer => CursorIcon::Pointer,
        BuiltInMouseCursor::Progress => CursorIcon::Progress,
        BuiltInMouseCursor::Wait => CursorIcon::Wait,
        BuiltInMouseCursor::Crosshair => CursorIcon::Crosshair,
        BuiltInMouseCursor::Text => CursorIcon::Text,
        BuiltInMouseCursor::Alias => CursorIcon::Alias,
        BuiltInMouseCursor::Copy => CursorIcon::Copy,
        BuiltInMouseCursor::Move => CursorIcon::Move,
        BuiltInMouseCursor::NoDrop => CursorIcon::NoDrop,
        BuiltInMouseCursor::NotAllowed => CursorIcon::NotAllowed,
        BuiltInMouseCursor::Grab => CursorIcon::Grab,
        BuiltInMouseCursor::Grabbing => CursorIcon::Grabbing,
        BuiltInMouseCursor::ColResize => CursorIcon::ColResize,
        BuiltInMouseCursor::RowResize => CursorIcon::RowResize,
        BuiltInMouseCursor::EwResize => CursorIcon::EwResize,
        BuiltInMouseCursor::NsResize => CursorIcon::NsResize,
        _ => CursorIcon::Default,
    }
}

/// A component on a layer surface. It has a surface only while it is shown,
/// and the same component can be shown again.
///
/// Dereferences to the component.
pub struct LayerWindow<C: ComponentHandle> {
    pub(crate) ui: C,
    pub(crate) window: Rc<SurfaceWindow>,
}

impl<C: ComponentHandle> LayerWindow<C> {
    pub fn show(&self) -> Result<(), PlatformError> {
        self.ui.show()
    }

    pub fn hide(&self) -> Result<(), PlatformError> {
        self.ui.hide()
    }

    pub fn is_shown(&self) -> bool {
        self.window.is_mapped()
    }

    pub fn options(&self) -> LayerOptions {
        self.window.options()
    }

    /// Changes how the surface is placed. Costs nothing if `change` changes
    /// nothing. The namespace and the output apply when it is shown again.
    pub fn update(&self, change: impl FnOnce(&mut LayerOptions)) {
        let mut options = self.window.options();
        change(&mut options);
        self.window.set_options(options);
    }

    /// Called when the compositor removes the surface, for example because its
    /// screen is gone. The window is hidden then.
    pub fn on_closed(&self, callback: impl FnMut() + 'static) {
        *self.window.closed.borrow_mut() = Some(Box::new(callback));
    }

    /// Called when the surface is on the screen with the size and place that
    /// the compositor gave it: after it appeared and after each change.
    pub fn on_placed(&self, callback: impl FnMut() + 'static) {
        *self.window.placed.borrow_mut() = Some(Box::new(callback));
    }

    /// The surface while it is shown, for requests of other protocols on
    /// [`Shell::connection`](crate::Shell::connection).
    pub fn surface(&self) -> Option<WlSurface> {
        let mapped = self.window.mapped.borrow();
        mapped.as_ref().map(|m| m.surface.clone())
    }
}

impl<C: ComponentHandle> Drop for LayerWindow<C> {
    fn drop(&mut self) {
        // Slint keeps a component that is shown.
        let _ = self.ui.hide();
    }
}

impl<C: ComponentHandle> Deref for LayerWindow<C> {
    type Target = C;

    fn deref(&self) -> &C {
        &self.ui
    }
}

/// What has to be known about a window by its surface.
pub type Windows = std::collections::HashMap<ObjectId, Weak<SurfaceWindow>>;
