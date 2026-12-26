//! Live updates. Sleeps until UDisks2 sends a signal; nothing is polled.

use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, Instant};

use zbus::MatchRule;
use zbus::blocking::{Connection, MessageIterator};
use zbus::message::{Message, Type};
use zbus::zvariant::Value;

use super::udisks::{
    BLOCK, DRIVE, ENCRYPTED, FILESYSTEM, LOOP, PARTITION, ROOT, SERVICE, list, unavailable,
};
use super::{Device, DeviceFilter};
use crate::error::{FileManagerError, Result};

/// Plugging in a drive sends dozens of signals. The devices are read once they
/// stop for this long…
const SETTLE: Duration = Duration::from_millis(100);
/// …or have gone on for this long.
const PATIENCE: Duration = Duration::from_secs(1);

#[derive(Debug)]
pub enum DeviceEvent {
    /// All devices, whenever something about them is different.
    Changed(Vec<Device>),
    /// UDisks2 can't be reached. More events follow if it comes back.
    Unavailable(FileManagerError),
}

enum Wake {
    Read,
    Stop,
}

/// Watches the devices until it is dropped.
#[derive(Debug)]
pub struct DeviceWatcher {
    wake: Sender<Wake>,
}

impl DeviceWatcher {
    /// Reads the devices again. Mounting and plugging in is noticed without
    /// it, but nobody tells when the used space has changed.
    pub fn refresh(&self) {
        // Fails only after the thread has given up.
        let _ = self.wake.send(Wake::Read);
    }
}

impl Drop for DeviceWatcher {
    fn drop(&mut self) {
        let _ = self.wake.send(Wake::Stop);
    }
}

/// Starts watching and returns a channel with the events. The first one, with
/// all current devices, comes at once.
pub fn watch_devices(filter: DeviceFilter) -> Result<(DeviceWatcher, Receiver<DeviceEvent>)> {
    let (tx, events) = mpsc::channel();
    // Fails when nobody listens any more, which is fine.
    let watcher = watch_devices_with(filter, move |event| drop(tx.send(event)))?;
    Ok((watcher, events))
}

/// Starts watching and hands the events to `sink`, on the watcher's thread.
/// For event loops that can be woken from another thread.
pub fn watch_devices_with(
    filter: DeviceFilter,
    sink: impl FnMut(DeviceEvent) + Send + 'static,
) -> Result<DeviceWatcher> {
    start(filter, Connection::system, sink)
}

pub(super) fn start(
    filter: DeviceFilter,
    connect: impl FnOnce() -> zbus::Result<Connection> + Send + 'static,
    mut sink: impl FnMut(DeviceEvent) + Send + 'static,
) -> Result<DeviceWatcher> {
    let (wake, woken) = mpsc::channel();
    let signals = wake.clone();
    thread::Builder::new()
        .name("devices".into())
        .spawn(move || {
            // Connecting may take a while, so it is done here.
            let connection = match connect().and_then(|c| listen(&c, signals).map(|()| c)) {
                Ok(connection) => connection,
                Err(error) => return sink(DeviceEvent::Unavailable(unavailable(error))),
            };
            watch(&connection, &filter, &woken, &mut sink);
            // Ends the listeners, which wait for the next signal.
            let _ = connection.close();
        })
        .map_err(|e| FileManagerError::Worker(e.to_string()))?;
    Ok(DeviceWatcher { wake })
}

fn watch(
    connection: &Connection,
    filter: &DeviceFilter,
    woken: &Receiver<Wake>,
    sink: &mut impl FnMut(DeviceEvent),
) {
    let mut known = None;
    loop {
        match list(connection, filter) {
            Ok(devices) => {
                if known.as_ref() != Some(&devices) {
                    known = Some(devices.clone());
                    sink(DeviceEvent::Changed(devices));
                }
            }
            Err(error) => {
                known = None;
                sink(DeviceEvent::Unavailable(error));
            }
        }
        let Ok(Wake::Read) = woken.recv() else { return };
        let start = Instant::now();
        while start.elapsed() < PATIENCE {
            match woken.recv_timeout(SETTLE) {
                Ok(Wake::Read) => {}
                Err(RecvTimeoutError::Timeout) => break,
                Ok(Wake::Stop) | Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    }
}

/// Subscribes to the signals. Done before the devices are first read, so that
/// no change is missed in between.
fn listen(connection: &Connection, wake: Sender<Wake>) -> zbus::Result<()> {
    // InterfacesAdded, InterfacesRemoved and PropertiesChanged.
    let changes =
        MatchRule::builder().msg_type(Type::Signal).sender(SERVICE)?.path_namespace(ROOT)?.build();
    // UDisks2 was started, or restarted by an update.
    let restarts = MatchRule::builder()
        .msg_type(Type::Signal)
        .sender("org.freedesktop.DBus")?
        .member("NameOwnerChanged")?
        .arg(0, SERVICE)?
        .build();
    for rule in [changes, restarts] {
        let messages = MessageIterator::for_match_rule(rule, connection, None)?;
        let wake = wake.clone();
        thread::Builder::new().name("device-signals".into()).spawn(move || {
            // An error means that the connection is closed.
            for message in messages.map_while(zbus::Result::ok) {
                if matters(&message) && wake.send(Wake::Read).is_err() {
                    return;
                }
            }
        })?;
    }
    Ok(())
}

/// Leaves out the progress of jobs, SMART values and the like.
fn matters(message: &Message) -> bool {
    let (header, body) = (message.header(), message.body());
    match header.member().map(|m| m.as_str()) {
        Some("InterfacesAdded" | "InterfacesRemoved") => true,
        Some("PropertiesChanged") => {
            type Changed<'a> =
                (&'a str, std::collections::HashMap<&'a str, Value<'a>>, Vec<&'a str>);
            body.deserialize::<Changed>().is_ok_and(|(interface, ..)| {
                [BLOCK, DRIVE, ENCRYPTED, FILESYSTEM, LOOP, PARTITION].contains(&interface)
            })
        }
        // An empty new owner: it was stopped, and asking would start it.
        Some("NameOwnerChanged") => {
            body.deserialize::<(&str, &str, &str)>().is_ok_and(|(.., owner)| !owner.is_empty())
        }
        _ => false,
    }
}
