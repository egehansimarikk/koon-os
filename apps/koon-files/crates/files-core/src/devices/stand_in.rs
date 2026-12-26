//! Tests of the D-Bus side with a stand-in for UDisks2 at the other end of a
//! socket pair. No bus, no real device and no password prompt is involved.

use std::collections::HashMap;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::Duration;

use zbus::blocking::Connection;
use zbus::blocking::connection::Builder;
use zbus::zvariant::{ObjectPath, OwnedObjectPath, OwnedValue};
use zbus::{DBusError, Guid, fdo, interface};

use super::udisks::{ROOT, list, mount, turn_off, unmount};
use super::watch::start;
use super::{Device, DeviceEvent, DeviceFilter, DeviceWatcher};
use crate::error::FileManagerError;

const STICK: &str = "/org/freedesktop/UDisks2/block_devices/sdb1";
const VAULT: &str = "/org/freedesktop/UDisks2/block_devices/sdc1";
const VAULT_OPEN: &str = "/org/freedesktop/UDisks2/block_devices/dm_2d0";
const DRIVE: &str = "/org/freedesktop/UDisks2/drives/Stick";

#[derive(Debug, Clone, DBusError)]
#[zbus(prefix = "org.freedesktop.UDisks2.Error")]
enum Refusal {
    #[zbus(error)]
    ZBus(zbus::Error),
    Failed(String),
    DeviceBusy(String),
    NotAuthorized(String),
    NotAuthorizedDismissed(String),
    AlreadyMounted(String),
    NotMounted(String),
}

struct Block {
    node: &'static str,
    label: &'static str,
    usage: &'static str,
    drive: &'static str,
    backing: &'static str,
}

#[interface(name = "org.freedesktop.UDisks2.Block")]
impl Block {
    #[zbus(property)]
    fn device(&self) -> Vec<u8> {
        format!("{}\0", self.node).into_bytes()
    }
    #[zbus(property)]
    fn id_label(&self) -> &str {
        self.label
    }
    #[zbus(property)]
    fn id_usage(&self) -> &str {
        self.usage
    }
    #[zbus(property)]
    fn id_type(&self) -> &str {
        "vfat"
    }
    #[zbus(property)]
    fn size(&self) -> u64 {
        8 << 30
    }
    #[zbus(property)]
    fn read_only(&self) -> bool {
        false
    }
    #[zbus(property)]
    fn hint_ignore(&self) -> bool {
        false
    }
    #[zbus(property)]
    fn drive(&self) -> OwnedObjectPath {
        ObjectPath::from_static_str_unchecked(self.drive).into()
    }
    #[zbus(property)]
    fn crypto_backing_device(&self) -> OwnedObjectPath {
        ObjectPath::from_static_str_unchecked(self.backing).into()
    }
}

struct Drive {
    refusal: Arc<Mutex<Option<Refusal>>>,
}

#[interface(name = "org.freedesktop.UDisks2.Drive")]
impl Drive {
    #[zbus(property)]
    fn removable(&self) -> bool {
        true
    }
    #[zbus(property)]
    fn can_power_off(&self) -> bool {
        true
    }
    fn power_off(&self, options: HashMap<String, OwnedValue>) -> Result<(), Refusal> {
        asks_for_password(&options);
        self.refusal.lock().unwrap().take().map_or(Ok(()), Err)
    }
}

struct Filesystem {
    mounted: bool,
    refusal: Arc<Mutex<Option<Refusal>>>,
}

/// Where the stand-in “mounts”: a folder that exists, for its free space.
const MOUNT_POINT: &str = "/tmp";

fn asks_for_password(options: &HashMap<String, OwnedValue>) {
    let value = options["auth.no_user_interaction"].try_clone().unwrap();
    assert_eq!(bool::try_from(value), Ok(false));
}

#[interface(name = "org.freedesktop.UDisks2.Filesystem")]
impl Filesystem {
    #[zbus(property)]
    fn mount_points(&self) -> Vec<Vec<u8>> {
        if self.mounted { vec![format!("{MOUNT_POINT}\0").into_bytes()] } else { vec![] }
    }

    async fn mount(
        &mut self,
        options: HashMap<String, OwnedValue>,
        #[zbus(signal_emitter)] emitter: zbus::object_server::SignalEmitter<'_>,
    ) -> Result<String, Refusal> {
        asks_for_password(&options);
        let refusal = self.refusal.lock().unwrap().take();
        if let Some(refusal) = refusal {
            return Err(refusal);
        }
        self.mounted = true;
        self.mount_points_changed(&emitter).await?;
        Ok(MOUNT_POINT.into())
    }

    async fn unmount(
        &mut self,
        options: HashMap<String, OwnedValue>,
        #[zbus(signal_emitter)] emitter: zbus::object_server::SignalEmitter<'_>,
    ) -> Result<(), Refusal> {
        asks_for_password(&options);
        let refusal = self.refusal.lock().unwrap().take();
        if let Some(refusal) = refusal {
            return Err(refusal);
        }
        self.mounted = false;
        self.mount_points_changed(&emitter).await?;
        Ok(())
    }
}

/// Stands in for UDisks2.
struct Service {
    connection: Connection,
    /// How the next call fails.
    refusal: Arc<Mutex<Option<Refusal>>>,
}

impl Service {
    fn start() -> (Self, Connection) {
        let (here, there) = UnixStream::pair().unwrap();
        let client = thread::spawn(|| {
            Builder::async_io_unix_stream(there).p2p().build().expect("the client end")
        });
        let refusal = Arc::new(Mutex::new(None));
        let connection = Builder::async_io_unix_stream(here)
            .server(Guid::generate())
            .unwrap()
            .p2p()
            .serve_at(ROOT, fdo::ObjectManager)
            .unwrap()
            .serve_at(DRIVE, Drive { refusal: refusal.clone() })
            .unwrap()
            .build()
            .unwrap();
        (Self { connection, refusal }, client.join().unwrap())
    }

    fn refuse(&self, refusal: Refusal) {
        *self.refusal.lock().unwrap() = Some(refusal);
    }

    fn add(&self, path: &str, block: Block, filesystem: bool) {
        let objects = self.connection.object_server();
        if filesystem {
            let filesystem = Filesystem { mounted: false, refusal: self.refusal.clone() };
            objects.at(path, filesystem).unwrap();
        }
        objects.at(path, block).unwrap();
    }

    fn plug_in(&self) {
        let (label, usage) = ("Stick", "filesystem");
        self.add(
            STICK,
            Block { node: "/dev/sdb1", label, usage, drive: DRIVE, backing: "/" },
            true,
        );
    }

    fn unplug(&self) {
        let objects = self.connection.object_server();
        objects.remove::<Block, _>(STICK).unwrap();
        objects.remove::<Filesystem, _>(STICK).unwrap();
    }
}

fn devices(connection: &Connection) -> Vec<Device> {
    list(connection, &DeviceFilter::default()).unwrap()
}

#[test]
fn mounts_and_unmounts() {
    let (service, bus) = Service::start();
    service.plug_in();
    let [stick] = &devices(&bus)[..] else { panic!("one device") };
    assert_eq!((stick.label.as_str(), stick.fs_type.as_str()), ("Stick", "vfat"));
    assert!(stick.removable && stick.can_power_off && !stick.is_mounted());
    assert_eq!((stick.size, stick.drive.as_deref()), (8 << 30, Some(DRIVE)));

    assert_eq!(mount(&bus, stick).unwrap(), Path::new(MOUNT_POINT));
    let [mounted] = &devices(&bus)[..] else { panic!("one device") };
    assert_eq!(mounted.mount_point.as_deref(), Some(Path::new(MOUNT_POINT)));
    assert!(mounted.can_unmount() && mounted.usage.is_some_and(|u| u.total > 0));

    // Another program was faster. That is what we wanted anyway.
    service.refuse(Refusal::AlreadyMounted("Device is already mounted".into()));
    assert_eq!(mount(&bus, stick).unwrap(), Path::new(MOUNT_POINT));
    unmount(&bus, stick).unwrap();
    assert!(!devices(&bus)[0].is_mounted());
    service.refuse(Refusal::NotMounted("Device is not mounted".into()));
    unmount(&bus, stick).unwrap();
    turn_off(&bus, stick).unwrap();
}

#[test]
fn explains_what_went_wrong() {
    let (service, bus) = Service::start();
    service.plug_in();
    let stick = &devices(&bus)[0];
    let refused = |refusal| {
        service.refuse(refusal);
        unmount(&bus, stick).unwrap_err()
    };
    use FileManagerError as E;
    let text = || String::from("why");
    assert!(matches!(refused(Refusal::DeviceBusy(text())), E::DeviceBusy { .. }));
    let busy = "Error unmounting /dev/sdb1: target is busy".into();
    assert!(matches!(refused(Refusal::Failed(busy)), E::DeviceBusy { .. }));
    assert!(matches!(refused(Refusal::NotAuthorized(text())), E::DeviceDenied { .. }));
    assert!(matches!(
        refused(Refusal::NotAuthorizedDismissed(text())),
        E::AuthorizationCancelled { .. }
    ));
    let other = refused(Refusal::Failed(text()));
    assert_eq!(other.to_string(), "“Stick”: why");

    service.refuse(Refusal::DeviceBusy(text()));
    assert!(matches!(turn_off(&bus, stick), Err(E::DeviceBusy { .. })));
    let fixed = Device { can_power_off: false, ..stick.clone() };
    assert!(matches!(turn_off(&bus, &fixed), Err(E::Device { .. })));

    service.unplug();
    assert!(matches!(mount(&bus, stick), Err(E::DeviceGone { .. })));
    let locked = Device { locked: true, ..stick.clone() };
    // Refused before anything is asked over the bus.
    assert!(matches!(super::mount_device(&locked), Err(E::DeviceLocked { .. })));
}

#[test]
fn shows_an_encrypted_volume_once() {
    let (service, bus) = Service::start();
    let (node, label) = ("/dev/sdc1", "");
    let closed = Block { node, label, usage: "crypto", drive: DRIVE, backing: "/" };
    service.add(VAULT, closed, false);
    let [vault] = &devices(&bus)[..] else { panic!("one device") };
    assert!(vault.locked && vault.label == "8.0 GiB Encrypted Drive");

    // Unlocking adds the content as a device without a drive of its own.
    let (node, label) = ("/dev/dm-0", "Vault");
    let open = Block { node, label, usage: "filesystem", drive: "/", backing: VAULT };
    service.add(VAULT_OPEN, open, true);
    let [vault] = &devices(&bus)[..] else { panic!("one device") };
    assert!(!vault.locked && vault.label == "Vault" && vault.id == VAULT_OPEN);
    assert!(vault.removable && vault.drive.as_deref() == Some(DRIVE));
}

fn watch(bus: &Connection) -> (DeviceWatcher, Receiver<DeviceEvent>) {
    let (tx, events) = mpsc::channel();
    let bus = bus.clone();
    let watcher =
        start(DeviceFilter::default(), || Ok(bus), move |e| drop(tx.send(e))).expect("a thread");
    (watcher, events)
}

#[test]
fn notices_changes_by_itself() {
    let (service, bus) = Service::start();
    let (watcher, events) = watch(&bus);
    let next = || match events.recv_timeout(Duration::from_secs(10)) {
        Ok(DeviceEvent::Changed(devices)) => devices,
        other => panic!("{other:?}"),
    };
    assert_eq!(next(), []);
    service.plug_in();
    let stick = next().remove(0);
    assert!(!stick.is_mounted());
    // As if another program did it: nothing is told to the watcher.
    mount(&bus, &stick).unwrap();
    assert!(next()[0].is_mounted());
    unmount(&bus, &stick).unwrap();
    assert!(!next()[0].is_mounted());
    service.unplug();
    assert_eq!(next(), []);

    // Nothing is different, so nothing is said.
    watcher.refresh();
    let quiet = events.recv_timeout(Duration::from_millis(400));
    assert!(matches!(quiet, Err(RecvTimeoutError::Timeout)), "{quiet:?}");
    // The thread ends with its watcher, and with it the channel.
    drop(watcher);
    let end = events.recv_timeout(Duration::from_secs(10));
    assert!(matches!(end, Err(RecvTimeoutError::Disconnected)), "{end:?}");
}
