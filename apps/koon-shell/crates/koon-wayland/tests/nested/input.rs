//! A pointer and a keyboard for the headless compositor.

use std::io::{Seek, Write};
use std::os::fd::AsFd;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::time::Duration;

use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::wl_keyboard::KeymapFormat;
use wayland_client::protocol::wl_pointer::{Axis, AxisSource, ButtonState};
use wayland_client::protocol::wl_registry::WlRegistry;
use wayland_client::protocol::wl_seat::WlSeat;
use wayland_client::{Connection, Dispatch, EventQueue, Proxy, QueueHandle};
use wayland_protocols_misc::zwp_virtual_keyboard_v1::client::zwp_virtual_keyboard_manager_v1::ZwpVirtualKeyboardManagerV1;
use wayland_protocols_misc::zwp_virtual_keyboard_v1::client::zwp_virtual_keyboard_v1::ZwpVirtualKeyboardV1;
use wayland_protocols_wlr::virtual_pointer::v1::client::zwlr_virtual_pointer_manager_v1::ZwlrVirtualPointerManagerV1;
use wayland_protocols_wlr::virtual_pointer::v1::client::zwlr_virtual_pointer_v1::ZwlrVirtualPointerV1;

// linux/input-event-codes.h
pub const ESC: u32 = 1;
pub const BACKSPACE: u32 = 14;
pub const ENTER: u32 = 28;
pub const CTRL: u32 = 29;
pub const A: u32 = 30;
pub const C: u32 = 46;
pub const V: u32 = 47;

const KEYMAP: &str = r#"xkb_keymap {
xkb_keycodes { include "evdev+aliases(qwerty)" };
xkb_types { include "complete" };
xkb_compat { include "complete" };
xkb_symbols { include "pc+us+inet(evdev)" };
};"#;

const SCREEN: (u32, u32) = (1280, 720);
/// Long enough for the compositor to pass each step on.
const STEP: Duration = Duration::from_millis(30);

struct Silent;

macro_rules! silent {
    ($($object:ty => $data:ty),* $(,)?) => {$(
        impl Dispatch<$object, $data> for Silent {
            fn event(
                _: &mut Self,
                _: &$object,
                _: <$object as Proxy>::Event,
                _: &$data,
                _: &Connection,
                _: &QueueHandle<Self>,
            ) {
            }
        }
    )*};
}
silent!(
    WlRegistry => GlobalListContents,
    WlSeat => (),
    ZwpVirtualKeyboardManagerV1 => (),
    ZwpVirtualKeyboardV1 => (),
    ZwlrVirtualPointerManagerV1 => (),
    ZwlrVirtualPointerV1 => (),
);

pub struct Input {
    queue: EventQueue<Silent>,
    keyboard: ZwpVirtualKeyboardV1,
    pointer: ZwlrVirtualPointerV1,
    time: u32,
}

impl Input {
    pub fn connect(socket: &Path) -> Self {
        let connection = Connection::from_socket(UnixStream::connect(socket).unwrap()).unwrap();
        let (globals, queue) = registry_queue_init::<Silent>(&connection).unwrap();
        let handle = queue.handle();
        let seat: WlSeat = globals.bind(&handle, 1..=1, ()).unwrap();
        let keyboards: ZwpVirtualKeyboardManagerV1 = globals.bind(&handle, 1..=1, ()).unwrap();
        let pointers: ZwlrVirtualPointerManagerV1 = globals.bind(&handle, 1..=1, ()).unwrap();
        let keyboard = keyboards.create_virtual_keyboard(&seat, &handle, ());
        let pointer = pointers.create_virtual_pointer(Some(&seat), &handle, ());

        let path = std::env::temp_dir().join(format!("koon-keymap-{}", std::process::id()));
        let mut file = std::fs::File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(true)
            .open(&path)
            .unwrap();
        std::fs::remove_file(&path).unwrap();
        file.write_all(KEYMAP.as_bytes()).unwrap();
        file.write_all(&[0]).unwrap();
        file.rewind().unwrap();
        let size = KEYMAP.len() as u32 + 1;
        keyboard.keymap(KeymapFormat::XkbV1.into(), file.as_fd(), size);
        let mut this = Self {
            queue,
            keyboard,
            pointer,
            time: 0,
        };
        this.sync();
        this
    }

    fn sync(&mut self) {
        self.queue.roundtrip(&mut Silent).unwrap();
        std::thread::sleep(STEP);
        self.time += STEP.as_millis() as u32;
    }

    pub fn move_to(&mut self, x: u32, y: u32) {
        self.pointer
            .motion_absolute(self.time, x, y, SCREEN.0, SCREEN.1);
        self.pointer.frame();
        self.sync();
    }

    pub fn click(&mut self, x: u32, y: u32, button: u32) {
        self.move_to(x, y);
        for state in [ButtonState::Pressed, ButtonState::Released] {
            self.pointer.button(self.time, button, state);
            self.pointer.frame();
            self.sync();
        }
    }

    pub fn wheel(&mut self, notches: i32) {
        self.pointer.axis_source(AxisSource::Wheel);
        let distance = f64::from(notches) * 15.0;
        self.pointer
            .axis_discrete(self.time, Axis::VerticalScroll, distance, notches);
        self.pointer.frame();
        self.sync();
    }

    fn press(&mut self, key: u32, down: bool) {
        self.keyboard.key(self.time, key, u32::from(down));
        self.sync();
    }

    pub fn key(&mut self, key: u32) {
        self.hold(key, Duration::ZERO);
    }

    pub fn hold(&mut self, key: u32, time: Duration) {
        self.press(key, true);
        std::thread::sleep(time);
        self.press(key, false);
    }

    /// `key` while the modifier key `with` is held.
    pub fn key_with(&mut self, with: u32, key: u32) {
        // A virtual keyboard sends its modifier state itself: Control is bit 2.
        self.press(with, true);
        self.keyboard.modifiers(1 << 2, 0, 0, 0);
        self.key(key);
        self.press(with, false);
        self.keyboard.modifiers(0, 0, 0, 0);
        self.sync();
    }

    /// Types lowercase letters and digits.
    pub fn text(&mut self, text: &str) {
        const ROWS: [(&str, u32); 4] = [
            ("1234567890", 2),
            ("qwertyuiop", 16),
            ("asdfghjkl", 30),
            ("zxcvbnm", 44),
        ];
        for c in text.chars() {
            let code = ROWS
                .iter()
                .find_map(|(row, first)| Some(row.find(c)? as u32 + first));
            self.key(code.expect("a key for the character"));
        }
    }
}
