//! The D-Bus side: reads objects and calls methods of `org.freedesktop.UDisks2`.

use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::os::unix::ffi::OsStringExt;
use std::path::PathBuf;
use std::sync::OnceLock;

use zbus::blocking::Connection;
use zbus::blocking::fdo::ObjectManagerProxy;
use zbus::fdo::ManagedObjects;
use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};

use super::{Block, Device, DeviceFilter, Drive, arrange, space};
use crate::error::{FileManagerError, Result};

pub(super) const SERVICE: &str = "org.freedesktop.UDisks2";
pub(super) const ROOT: &str = "/org/freedesktop/UDisks2";
pub(super) const BLOCK: &str = "org.freedesktop.UDisks2.Block";
pub(super) const DRIVE: &str = "org.freedesktop.UDisks2.Drive";
pub(super) const ENCRYPTED: &str = "org.freedesktop.UDisks2.Encrypted";
pub(super) const FILESYSTEM: &str = "org.freedesktop.UDisks2.Filesystem";
pub(super) const LOOP: &str = "org.freedesktop.UDisks2.Loop";
pub(super) const PARTITION: &str = "org.freedesktop.UDisks2.Partition";

/// Reads all devices, once.
pub fn list_devices(filter: &DeviceFilter) -> Result<Vec<Device>> {
    list(&connection()?, filter)
}

/// Mounts a device and returns where. A device that is mounted already is
/// left as it is.
pub fn mount_device(device: &Device) -> Result<PathBuf> {
    if device.locked {
        return Err(FileManagerError::DeviceLocked { device: device.label.clone() });
    }
    mount(&connection()?, device)
}

/// Writes everything to the device and unmounts it. It can then be unplugged.
pub fn unmount_device(device: &Device) -> Result<()> {
    unmount(&connection()?, device)
}

/// Turns off the drive that a device is on, which makes all devices on it
/// disappear. All of them have to be unmounted first.
pub fn power_off(device: &Device) -> Result<()> {
    turn_off(&connection()?, device)
}

/// One connection for all calls: Polkit remembers a password for the
/// connection that asked for it.
fn connection() -> Result<Connection> {
    static CONNECTION: OnceLock<Connection> = OnceLock::new();
    if let Some(connection) = CONNECTION.get() {
        return Ok(connection.clone());
    }
    let new = Connection::system().map_err(unavailable)?;
    Ok(CONNECTION.get_or_init(|| new).clone())
}

pub(super) fn unavailable(error: impl ToString) -> FileManagerError {
    FileManagerError::DevicesUnavailable { message: error.to_string() }
}

pub(super) fn list(connection: &Connection, filter: &DeviceFilter) -> Result<Vec<Device>> {
    let objects = ObjectManagerProxy::builder(connection)
        .destination(SERVICE)
        .and_then(|b| b.path(ROOT))
        .and_then(|b| b.build())
        .map_err(unavailable)?
        .get_managed_objects()
        .map_err(unavailable)?;
    Ok(arrange(blocks(&objects), filter, space))
}

pub(super) fn mount(connection: &Connection, device: &Device) -> Result<PathBuf> {
    match call(connection, &device.id, FILESYSTEM, "Mount") {
        Ok(reply) => {
            let path: String = reply.body().deserialize().map_err(unavailable)?;
            Ok(path.into())
        }
        // Another program was faster.
        Err(error) if is(&error, "AlreadyMounted") => mount_points(connection, device)
            .into_iter()
            .next()
            .ok_or_else(|| classify(&device.label, error)),
        Err(error) => Err(classify(&device.label, error)),
    }
}

pub(super) fn unmount(connection: &Connection, device: &Device) -> Result<()> {
    match call(connection, &device.id, FILESYSTEM, "Unmount") {
        Err(error) if !is(&error, "NotMounted") => Err(classify(&device.label, error)),
        _ => Ok(()),
    }
}

pub(super) fn turn_off(connection: &Connection, device: &Device) -> Result<()> {
    let label = &device.label;
    let drive = device.drive.as_ref().filter(|_| device.can_power_off).ok_or_else(|| {
        let message = "This drive can’t be turned off".into();
        FileManagerError::Device { device: label.clone(), message }
    })?;
    call(connection, drive, DRIVE, "PowerOff").map(drop).map_err(|e| classify(label, e))
}

/// Calls a method that takes only options. Waits as long as it takes: there
/// may be a password prompt, or gigabytes to write before unmounting.
fn call(
    connection: &Connection,
    path: &str,
    interface: &str,
    method: &str,
) -> zbus::Result<zbus::Message> {
    let options = HashMap::from([("auth.no_user_interaction", Value::from(false))]);
    connection.call_method(Some(SERVICE), path, Some(interface), method, &options)
}

fn mount_points(connection: &Connection, device: &Device) -> Vec<PathBuf> {
    let interface = Some("org.freedesktop.DBus.Properties");
    connection
        .call_method(
            Some(SERVICE),
            device.id.as_str(),
            interface,
            "Get",
            &(FILESYSTEM, "MountPoints"),
        )
        .ok()
        .and_then(|reply| reply.body().deserialize::<OwnedValue>().ok())
        .map(paths)
        .unwrap_or_default()
}

/// Whether this is the UDisks2 error with that name.
fn is(error: &zbus::Error, name: &str) -> bool {
    matches!(error, zbus::Error::MethodError(full, ..)
        if full.strip_prefix("org.freedesktop.UDisks2.Error.") == Some(name))
}

fn classify(device: &str, error: zbus::Error) -> FileManagerError {
    let device = device.to_owned();
    let zbus::Error::MethodError(name, message, _) = error else {
        return unavailable(error);
    };
    let message = message.unwrap_or_else(|| name.to_string());
    match name.rsplit('.').next().unwrap_or_default() {
        "DeviceBusy" => FileManagerError::DeviceBusy { device },
        // What `umount` says, where UDisks2 passes that on as it is.
        "Failed" if message.contains("target is busy") => FileManagerError::DeviceBusy { device },
        "NotAuthorizedDismissed" | "Cancelled" => {
            FileManagerError::AuthorizationCancelled { device }
        }
        "NotAuthorized" | "NotAuthorizedCanObtain" | "AccessDenied" => {
            FileManagerError::DeviceDenied { device }
        }
        "UnknownObject" | "UnknownMethod" | "UnknownInterface" => {
            FileManagerError::DeviceGone { device }
        }
        "ServiceUnknown" | "NameHasNoOwner" => unavailable(message),
        _ => FileManagerError::Device { device, message },
    }
}

type Properties = HashMap<String, OwnedValue>;

/// A property, or the default for one that is missing or of another type.
fn get<T: TryFrom<OwnedValue> + Default>(properties: &Properties, name: &str) -> T {
    let value = properties.get(name).and_then(|v| v.try_clone().ok());
    value.and_then(|v| T::try_from(v).ok()).unwrap_or_default()
}

/// The object a property refers to; `/` means none.
fn object(properties: &Properties, name: &str) -> Option<OwnedObjectPath> {
    let value = properties.get(name)?.try_clone().ok()?;
    OwnedObjectPath::try_from(value).ok().filter(|p| p.as_str() != "/")
}

/// Paths are bytes that end with a zero, because they need not be UTF-8.
fn path(mut bytes: Vec<u8>) -> PathBuf {
    bytes.truncate(bytes.iter().position(|b| *b == 0).unwrap_or(bytes.len()));
    OsString::from_vec(bytes).into()
}

fn paths(value: OwnedValue) -> Vec<PathBuf> {
    let paths = Vec::<Vec<u8>>::try_from(value).unwrap_or_default();
    paths.into_iter().map(path).collect()
}

fn blocks(objects: &ManagedObjects) -> Vec<Block> {
    let interface = |id: &OwnedObjectPath, name: &str| objects.get(id)?.get(name);
    let backing = |block: &Properties| object(block, "CryptoBackingDevice");
    let opened: HashSet<OwnedObjectPath> =
        objects.values().filter_map(|i| backing(i.get(BLOCK)?)).collect();

    let read = |(id, interfaces): (&OwnedObjectPath, &HashMap<_, Properties>)| {
        let block = interfaces.get(BLOCK)?;
        // An unlocked volume names the encrypted one, and that the drive.
        let drive = object(block, "Drive")
            .or_else(|| object(interface(&backing(block)?, BLOCK)?, "Drive"))
            .and_then(|id| {
                let drive = interface(&id, DRIVE)?;
                Some(Drive {
                    id: id.to_string(),
                    removable: get(drive, "Removable") || get(drive, "MediaRemovable"),
                    optical: get(drive, "Optical"),
                    can_power_off: get(drive, "CanPowerOff"),
                })
            });
        let node = path(get(block, "Device")).to_string_lossy().into_owned();
        let name: String = get(block, "HintName");
        let filesystem = interfaces.get(FILESYSTEM);
        Some(Block {
            id: id.to_string(),
            label: if name.is_empty() { get(block, "IdLabel") } else { name },
            usage: get(block, "IdUsage"),
            fs_type: get(block, "IdType"),
            size: get(block, "Size"),
            read_only: get(block, "ReadOnly"),
            ignored: get(block, "HintIgnore"),
            has_filesystem: filesystem.is_some(),
            // Partitions of a loop device have no `Loop` interface.
            is_loop: interfaces.contains_key(LOOP) || node.starts_with("/dev/loop"),
            unlocked: opened.contains(id),
            partition_type: interfaces.get(PARTITION).map(|p| get(p, "Type")).unwrap_or_default(),
            mount_points: filesystem
                .and_then(|f| f.get("MountPoints")?.try_clone().ok())
                .map(paths)
                .unwrap_or_default(),
            drive,
            node,
        })
    };
    objects.iter().filter_map(read).collect()
}
