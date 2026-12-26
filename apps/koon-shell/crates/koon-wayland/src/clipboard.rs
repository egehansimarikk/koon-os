//! The clipboard, for text fields.

use std::io::{self, Read, Write};
use std::os::fd::AsFd;
use std::sync::Arc;
use std::time::{Duration, Instant};

use rustix::event::{PollFd, PollFlags, Timespec, poll};
use smithay_client_toolkit::data_device_manager::data_device::{DataDevice, DataDeviceHandler};
use smithay_client_toolkit::data_device_manager::data_offer::{DataOfferHandler, DragOffer};
use smithay_client_toolkit::data_device_manager::data_source::{
    CopyPasteSource, DataSourceHandler,
};
use smithay_client_toolkit::data_device_manager::{DataDeviceManagerState, WritePipe};
use wayland_client::protocol::wl_data_device::WlDataDevice;
use wayland_client::protocol::wl_data_device_manager::DndAction;
use wayland_client::protocol::wl_data_source::WlDataSource;
use wayland_client::protocol::wl_seat::WlSeat;
use wayland_client::protocol::wl_surface::WlSurface;
use wayland_client::{Connection, QueueHandle};

use crate::state::State;

const TEXT: [&str; 4] = [
    "text/plain;charset=utf-8",
    "UTF8_STRING",
    "text/plain",
    "STRING",
];
/// Pasting waits for the other program, and the surface with it.
const PATIENCE: Duration = Duration::from_millis(500);
/// A text field needs no more.
const MAX_BYTES: usize = 1 << 20;

#[derive(Default)]
pub struct Clipboard {
    pub manager: Option<DataDeviceManagerState>,
    device: Option<DataDevice>,
    /// The text this program copied, while nothing else was copied since.
    own: Option<(CopyPasteSource, Arc<str>)>,
    /// Of the last key or button press. The compositor asks for it as proof
    /// that the user copied something.
    pub serial: u32,
}

impl Clipboard {
    pub fn new_seat(&mut self, seat: &WlSeat, queue: &QueueHandle<State>) {
        if self.device.is_none()
            && let Some(manager) = &self.manager
        {
            self.device = Some(manager.get_data_device(queue, seat));
        }
    }

    pub fn store(&mut self, text: &str, queue: &QueueHandle<State>) {
        let (Some(manager), Some(device)) = (&self.manager, &self.device) else {
            return;
        };
        let source = manager.create_copy_paste_source(queue, TEXT);
        source.set_selection(device, self.serial);
        self.own = Some((source, text.into()));
    }

    pub fn load(&self, connection: &Connection) -> Option<String> {
        if let Some((_, text)) = &self.own {
            return Some(text.to_string());
        }
        let offer = self.device.as_ref()?.data().selection_offer()?;
        let known = |types: &[String]| TEXT.into_iter().find(|t| types.iter().any(|o| o == t));
        let mime = offer.with_mime_types(known)?;
        let mut pipe = offer.receive(mime.to_owned()).ok()?;
        connection.flush().ok()?;
        match read(&mut pipe, Instant::now() + PATIENCE) {
            Ok(bytes) => Some(String::from_utf8_lossy(&bytes).into_owned()),
            Err(e) => {
                log::warn!("cannot read the clipboard: {e}");
                None
            }
        }
    }
}

/// Everything `source` sends, up to [`MAX_BYTES`], before `deadline`.
fn read(source: &mut (impl Read + AsFd), deadline: Instant) -> io::Result<Vec<u8>> {
    let (mut text, mut chunk) = (Vec::new(), [0; 4096]);
    while text.len() < MAX_BYTES {
        let left = deadline.saturating_duration_since(Instant::now());
        let left = Timespec::try_from(left).map_err(io::Error::other)?;
        if poll(&mut [PollFd::new(source, PollFlags::IN)], Some(&left))? == 0 {
            return Err(io::ErrorKind::TimedOut.into());
        }
        match source.read(&mut chunk)? {
            0 => break,
            n => text.extend_from_slice(&chunk[..n]),
        }
    }
    Ok(text)
}

impl DataSourceHandler for State {
    fn send_request(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        source: &WlDataSource,
        _mime: String,
        mut pipe: WritePipe,
    ) {
        let own = self
            .clipboard
            .own
            .as_ref()
            .filter(|(own, _)| own.inner() == source);
        let Some((_, text)) = own else { return };
        let text = text.clone();
        // The reader may be slow, and a full pipe blocks.
        std::thread::spawn(move || {
            if let Err(e) = pipe.write_all(text.as_bytes()) {
                log::debug!("a program stopped pasting: {e}");
            }
        });
    }

    fn cancelled(&mut self, _: &Connection, _: &QueueHandle<Self>, source: &WlDataSource) {
        if self
            .clipboard
            .own
            .as_ref()
            .is_some_and(|(own, _)| own.inner() == source)
        {
            self.clipboard.own = None;
        }
    }

    fn accept_mime(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlDataSource,
        _: Option<String>,
    ) {
    }
    fn dnd_dropped(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataSource) {}
    fn dnd_finished(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataSource) {}
    fn action(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataSource, _: DndAction) {}
}

// The current selection is asked for when pasting; drag and drop is not
// supported.
impl DataDeviceHandler for State {
    fn enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlDataDevice,
        _: f64,
        _: f64,
        _: &WlSurface,
    ) {
    }
    fn leave(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataDevice) {}
    fn motion(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataDevice, _: f64, _: f64) {}
    fn selection(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataDevice) {}
    fn drop_performed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataDevice) {}
}

impl DataOfferHandler for State {
    fn source_actions(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &mut DragOffer,
        _: DndAction,
    ) {
    }
    fn selected_action(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &mut DragOffer,
        _: DndAction,
    ) {
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::net::UnixStream;

    #[test]
    fn pastes_what_arrives_in_time() {
        let (mut from, mut to) = UnixStream::pair().unwrap();
        to.write_all(b"merhaba").unwrap();
        drop(to);
        let text = read(&mut from, Instant::now() + PATIENCE).unwrap();
        assert_eq!(text, b"merhaba");
    }

    #[test]
    fn gives_up_on_a_silent_program() {
        let (mut from, _to) = UnixStream::pair().unwrap();
        let error = read(&mut from, Instant::now() + Duration::from_millis(20)).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::TimedOut);
    }
}
