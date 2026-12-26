//! The devices in the sidebar.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use files_core::devices::{Device, DeviceFilter, DeviceWatcher, mount_device, unmount_device};
use files_core::format;
use slint::{Model, ModelRc, VecModel};

use crate::ui::DeviceRow;

/// Mounts and unmounts. Called on worker threads, and may take as long as the
/// user needs to type a password.
pub trait DeviceBackend: Send + Sync {
    fn mount(&self, device: &Device) -> files_core::Result<PathBuf>;
    fn unmount(&self, device: &Device) -> files_core::Result<()>;
}

/// The real devices, through UDisks2.
pub struct SystemDevices;

impl DeviceBackend for SystemDevices {
    fn mount(&self, device: &Device) -> files_core::Result<PathBuf> {
        mount_device(device)
    }

    fn unmount(&self, device: &Device) -> files_core::Result<()> {
        unmount_device(device)
    }
}

pub struct Devices {
    pub backend: Arc<dyn DeviceBackend>,
    pub filter: DeviceFilter,
    pub watcher: Option<DeviceWatcher>,
    /// Only ever what the watcher says, so that it can't contradict itself.
    known: Vec<Device>,
    /// Being mounted or unmounted, by id.
    busy: HashSet<String>,
    rows: Rc<VecModel<DeviceRow>>,
}

impl Devices {
    pub fn new(filter: DeviceFilter) -> Self {
        Self {
            backend: Arc::new(SystemDevices),
            filter,
            watcher: None,
            known: Vec::new(),
            busy: HashSet::new(),
            rows: Rc::default(),
        }
    }

    pub fn rows(&self) -> ModelRc<DeviceRow> {
        self.rows.clone().into()
    }

    /// Takes over a new list and returns the devices, as they were, whose
    /// mount points are gone.
    pub fn replace(&mut self, devices: Vec<Device>) -> Vec<Device> {
        let old = std::mem::replace(&mut self.known, devices);
        let still = |d: &Device| self.known.iter().any(|new| new.mount_point == d.mount_point);
        old.into_iter().filter(|d| d.is_mounted() && !still(d)).collect()
    }

    /// The device, unless something is happening to it already.
    pub fn idle(&self, id: &str) -> Option<Device> {
        self.known.iter().find(|d| d.id == id && !self.busy.contains(id)).cloned()
    }

    pub fn set_busy(&mut self, id: &str, busy: bool) {
        if busy {
            self.busy.insert(id.to_owned());
        } else {
            self.busy.remove(id);
        }
    }

    pub fn refresh(&self) {
        if let Some(watcher) = &self.watcher {
            watcher.refresh();
        }
    }

    /// Updates the rows and returns whether any is different. Rows that stay
    /// are not made anew, which would interrupt a click or a hover.
    pub fn show(&self, here: &Path) -> bool {
        let rows: Vec<DeviceRow> = self.known.iter().map(|d| self.row(d, here)).collect();
        if rows.len() != self.rows.row_count() {
            self.rows.set_vec(rows);
            return true;
        }
        let mut changed = false;
        for (index, row) in rows.into_iter().enumerate() {
            if self.rows.row_data(index).as_ref() != Some(&row) {
                self.rows.set_row_data(index, row);
                changed = true;
            }
        }
        changed
    }

    fn row(&self, device: &Device, here: &Path) -> DeviceRow {
        DeviceRow {
            id: device.id.as_str().into(),
            label: device.label.as_str().into(),
            detail: detail(device).into(),
            removable: device.removable,
            locked: device.locked,
            mounted: device.is_mounted(),
            current: device.mount_point.as_deref() == Some(here),
            busy: self.busy.contains(&device.id),
            can_unmount: device.can_unmount(),
            measured: device.usage.is_some(),
            used: device.usage.map_or(0.0, |u| u.fraction()),
        }
    }
}

/// `Backup: 120 GB free of 500 GB, read-only`
fn detail(device: &Device) -> String {
    let state = match device.usage {
        _ if device.locked => "encrypted and locked".into(),
        _ if !device.is_mounted() => format!("{}, not mounted", format::size(device.size)),
        Some(usage) => {
            format!("{} free of {}", format::size(usage.free), format::size(usage.total))
        }
        None => format::size(device.size),
    };
    let read_only = if device.read_only { ", read-only" } else { "" };
    format!("{}: {state}{read_only}", device.label)
}

#[cfg(test)]
mod tests {
    use files_core::devices::Usage;

    use super::*;

    fn device(id: &str, mount_point: Option<&str>) -> Device {
        Device {
            id: id.into(),
            label: id.into(),
            fs_type: "ext4".into(),
            size: 500_000_000_000,
            usage: None,
            mount_point: mount_point.map(PathBuf::from),
            removable: true,
            read_only: false,
            locked: false,
            system: false,
            drive: None,
            can_power_off: true,
        }
    }

    #[test]
    fn details() {
        let usage = Some(Usage { used: 1, free: 120_000_000_000, total: 490_000_000_000 });
        let mounted = Device { usage, ..device("Disk", Some("/mnt")) };
        assert_eq!(detail(&mounted), "Disk: 120 GB free of 490 GB");
        let read_only = Device { read_only: true, ..mounted };
        assert_eq!(detail(&read_only), "Disk: 120 GB free of 490 GB, read-only");
        assert_eq!(detail(&device("Disk", None)), "Disk: 500 GB, not mounted");
        let locked = Device { locked: true, ..device("Disk", None) };
        assert_eq!(detail(&locked), "Disk: encrypted and locked");
    }

    #[test]
    fn tells_which_mount_points_are_gone() {
        let mut devices = Devices::new(DeviceFilter::default());
        let ids = |gone: Vec<Device>| gone.into_iter().map(|d| d.id).collect::<Vec<_>>();
        let all = vec![device("a", Some("/a")), device("b", Some("/b")), device("c", None)];
        assert!(devices.replace(all).is_empty());
        // `a` was unmounted, `b` unplugged, `c` was never mounted.
        assert_eq!(ids(devices.replace(vec![device("a", None)])), ["a", "b"]);
        assert!(devices.replace(Vec::new()).is_empty());
    }
}
