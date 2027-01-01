//! Presses keys for the user (`virtual-keyboard-unstable-v1`), for the
//! keyboard on the screen.
//!
//! The compositor is told the layout as well, so a key types what is written
//! on it, whatever the real keyboard has.

use std::fs::File;
use std::io::{self, Write};
use std::os::fd::{AsFd, FromRawFd};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Instant;

use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::wl_keyboard::KeymapFormat;
use wayland_client::protocol::{wl_registry, wl_seat::WlSeat};
use wayland_client::{Connection, Dispatch, QueueHandle, delegate_noop};
use wayland_protocols_misc::zwp_virtual_keyboard_v1::client::{
    zwp_virtual_keyboard_manager_v1::ZwpVirtualKeyboardManagerV1,
    zwp_virtual_keyboard_v1::ZwpVirtualKeyboardV1,
};

/// Modifiers as every layout of `pc` has them.
pub mod modifier {
    pub const SHIFT: u32 = 1;
    pub const CAPS: u32 = 1 << 1;
    pub const CONTROL: u32 = 1 << 2;
    pub const ALT: u32 = 1 << 3;
    pub const ALT_GR: u32 = 1 << 7;
}

const DOWN: u32 = 1;
const UP: u32 = 0;

/// A keyboard that exists until its last handle is dropped, which lets go of
/// its keys.
#[derive(Clone)]
pub struct VirtualKeys(Arc<Device>);

struct Device {
    connection: Connection,
    keyboard: ZwpVirtualKeyboardV1,
    pressed: Mutex<Vec<u32>>,
    start: Instant,
}

impl std::fmt::Debug for VirtualKeys {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("VirtualKeys")
    }
}

struct State;

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for State {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}
delegate_noop!(State: ignore WlSeat);
delegate_noop!(State: ignore ZwpVirtualKeyboardManagerV1);
delegate_noop!(State: ignore ZwpVirtualKeyboardV1);

/// `layout` of xkeyboard-config, such as `de` or `tr(f)`.
fn keymap(layout: &str) -> String {
    format!(
        "xkb_keymap {{\n\
         xkb_keycodes {{ include \"evdev+aliases(qwerty)\" }};\n\
         xkb_types {{ include \"complete\" }};\n\
         xkb_compat {{ include \"complete\" }};\n\
         xkb_symbols {{ include \"pc+{layout}+inet(evdev)\" }};\n\
         }};\n"
    )
}

/// A file without a name, as the compositor maps it.
fn unnamed(text: &str) -> io::Result<File> {
    // SAFETY: the name is a C string, and the descriptor belongs to nobody else.
    let mut file = unsafe {
        let fd = libc::memfd_create(c"koon-keymap".as_ptr(), libc::MFD_CLOEXEC);
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        File::from_raw_fd(fd)
    };
    file.write_all(text.as_bytes())?;
    file.write_all(&[0])?;
    Ok(file)
}

impl VirtualKeys {
    /// Asks the compositor, so not on the thread of the windows.
    pub fn open(layout: &str) -> Result<Self, String> {
        let connection = Connection::connect_to_env().map_err(|e| e.to_string())?;
        let (globals, mut queue) =
            registry_queue_init::<State>(&connection).map_err(|e| e.to_string())?;
        let handle = queue.handle();
        let seat: WlSeat = globals
            .bind(&handle, 1..=1, ())
            .map_err(|e| e.to_string())?;
        let manager: ZwpVirtualKeyboardManagerV1 = globals
            .bind(&handle, 1..=1, ())
            .map_err(|e| format!("the compositor has no virtual keyboards: {e}"))?;
        let keyboard = manager.create_virtual_keyboard(&seat, &handle, ());
        let map = keymap(layout);
        let file = unnamed(&map).map_err(|e| e.to_string())?;
        let size = map.len() as u32 + 1;
        keyboard.keymap(KeymapFormat::XkbV1 as u32, file.as_fd(), size);
        // Any error, such as a layout that does not exist, comes with this.
        queue.roundtrip(&mut State).map_err(|e| e.to_string())?;
        Ok(Self(Arc::new(Device {
            connection,
            keyboard,
            pressed: Mutex::default(),
            start: Instant::now(),
        })))
    }

    /// `key` as in `linux/input-event-codes.h`.
    pub fn press(&self, key: u32) {
        let mut pressed = self
            .0
            .pressed
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if !pressed.contains(&key) {
            pressed.push(key);
            self.0.send(key, DOWN);
        }
    }

    pub fn release(&self, key: u32) {
        let mut pressed = self
            .0
            .pressed
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(at) = pressed.iter().position(|k| *k == key) {
            pressed.swap_remove(at);
            self.0.send(key, UP);
        }
    }

    /// The modifiers that are held, as a sum of [`modifier`].
    pub fn modifiers(&self, held: u32) {
        self.0.modifiers(held);
    }
}

impl Device {
    fn send(&self, key: u32, state: u32) {
        let time = self.start.elapsed().as_millis() as u32;
        self.keyboard.key(time, key, state);
        let _ = self.connection.flush();
    }

    fn modifiers(&self, held: u32) {
        let locked = held & modifier::CAPS;
        self.keyboard.modifiers(held & !locked, 0, locked, 0);
        let _ = self.connection.flush();
    }
}

impl Drop for Device {
    fn drop(&mut self) {
        let pressed = std::mem::take(
            self.pressed
                .get_mut()
                .unwrap_or_else(PoisonError::into_inner),
        );
        for key in pressed {
            self.send(key, UP);
        }
        self.modifiers(0);
        self.keyboard.destroy();
        let _ = self.connection.flush();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Types into the focused window, so it needs a session made for it:
    /// `echo ğÜ@` and Enter.
    #[test]
    #[ignore = "types into the focused window"]
    fn types_with_the_layout_it_was_given() {
        let keys = VirtualKeys::open("tr").unwrap();
        let tap = |key: u32, modifiers: u32| {
            keys.modifiers(modifiers);
            keys.press(key);
            keys.release(key);
            keys.modifiers(0);
            std::thread::sleep(std::time::Duration::from_millis(30));
        };
        std::thread::sleep(std::time::Duration::from_millis(300));
        for key in [18, 46, 35, 24, 57, 26] {
            tap(key, 0);
        }
        tap(27, modifier::SHIFT);
        tap(16, modifier::ALT_GR);
        tap(28, 0);
    }
}
