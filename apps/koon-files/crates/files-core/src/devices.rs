//! Disks, partitions and USB drives, from UDisks2 on the system bus.
//!
//! Like the rest of the crate this knows nothing about a user interface, so
//! that the sidebar of koon-files and a popup in koon-shell can share it:
//!
//! - [`list_devices`] reads the devices once;
//! - [`watch_devices`] sends the list now and after every change, over a
//!   channel, and [`watch_devices_with`] hands it to a closure;
//! - [`mount_device`], [`unmount_device`] and [`power_off`] act on a device.
//!   Polkit may ask the user for a password meanwhile.
//!
//! All of these except the two `watch` functions block, so call them from a
//! worker thread (`tokio::task::spawn_blocking` will do), never from the UI
//! thread or directly from an async task.

#[cfg(test)]
mod stand_in;
mod udisks;
mod watch;

use std::path::{Path, PathBuf};

use rustix::fs::StatVfsMountFlags;

use crate::format;

pub use udisks::{list_devices, mount_device, power_off, unmount_device};
pub use watch::{DeviceEvent, DeviceWatcher, watch_devices, watch_devices_with};

/// Space on a mounted device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Usage {
    pub used: u64,
    /// Free for this user (without the blocks reserved for root).
    pub free: u64,
    pub total: u64,
}

impl Usage {
    /// 0.0–1.0.
    pub fn fraction(&self) -> f32 {
        if self.total == 0 { 0.0 } else { (self.used as f64 / self.total as f64).min(1.0) as f32 }
    }
}

/// A file system, or an encrypted volume that may hold one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Device {
    /// The D-Bus object path. Stays the same while the device is connected.
    pub id: String,
    /// The name of the file system, or its size and kind if it has none.
    pub label: String,
    /// `ext4`, `btrfs`, `vfat`, `ntfs`, `crypto_LUKS`…
    pub fs_type: String,
    pub size: u64,
    /// Known while the device is mounted.
    pub usage: Option<Usage>,
    /// Where it is mounted, if it is.
    pub mount_point: Option<PathBuf>,
    /// The drive, or the medium in it, is meant to be taken out.
    pub removable: bool,
    pub read_only: bool,
    /// Encrypted, and not unlocked. Can't be mounted like this.
    pub locked: bool,
    /// Holds the running system, so it can't be unmounted.
    pub system: bool,
    /// The D-Bus object path of the drive it is on.
    pub drive: Option<String>,
    /// Whether [`power_off`] works for its drive.
    pub can_power_off: bool,
}

impl Device {
    pub fn is_mounted(&self) -> bool {
        self.mount_point.is_some()
    }

    /// Whether to offer unmounting.
    pub fn can_unmount(&self) -> bool {
        self.is_mounted() && !self.system
    }
}

/// Which devices to leave out. The default leaves out all that are of no use
/// in a list of drives. Swap, empty and unformatted partitions never appear.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DeviceFilter {
    /// Show EFI system partitions and `/boot`.
    pub show_boot: bool,
    /// Show mounted image files, such as those of snap.
    pub show_loop: bool,
}

/// Where a view of the folder `here` has to go before `mount_point` is
/// unmounted: home, or `/` if home is on that device too. `None` if the view
/// is somewhere else and can stay.
pub fn fallback_folder(here: &Path, mount_point: &Path, home: &Path) -> Option<PathBuf> {
    if !here.starts_with(mount_point) {
        None
    } else if home.starts_with(mount_point) {
        Some(PathBuf::from("/"))
    } else {
        Some(home.to_owned())
    }
}

/// What UDisks2 says about a block device, as far as it matters here.
#[derive(Debug, Clone, Default)]
struct Block {
    id: String,
    /// `/dev/sda1`
    node: String,
    label: String,
    /// `filesystem`, `crypto`, `raid`, `other` or empty.
    usage: String,
    fs_type: String,
    size: u64,
    read_only: bool,
    /// The administrator's or the distribution's udev rules hide it.
    ignored: bool,
    has_filesystem: bool,
    is_loop: bool,
    /// An encrypted volume whose content is there as another block device.
    unlocked: bool,
    /// GUID, or `0x…` with an MBR.
    partition_type: String,
    mount_points: Vec<PathBuf>,
    drive: Option<Drive>,
}

#[derive(Debug, Clone, Default)]
struct Drive {
    id: String,
    removable: bool,
    optical: bool,
    can_power_off: bool,
}

/// EFI system partition (GPT and MBR) and the boot loader's partition.
const BOOT_TYPES: [&str; 3] =
    ["c12a7328-f81f-11d2-ba4b-00a0c93ec93b", "0xef", "bc13c2ff-59e6-4262-a352-b275fd6f7172"];
const BOOT_FOLDERS: [&str; 2] = ["/boot", "/efi"];
/// The system stops working without these.
const SYSTEM_FOLDERS: [&str; 6] = ["/", "/usr", "/var", "/home", "/boot", "/efi"];

impl Block {
    fn is_boot(&self) -> bool {
        BOOT_TYPES.contains(&self.partition_type.to_ascii_lowercase().as_str())
            || self.mount_points.iter().any(|m| BOOT_FOLDERS.iter().any(|b| m.starts_with(b)))
    }

    fn is_locked(&self) -> bool {
        self.usage == "crypto" && !self.unlocked
    }

    fn is_shown(&self, filter: &DeviceFilter) -> bool {
        let usable = self.usage == "filesystem" && self.has_filesystem || self.is_locked();
        // Boot partitions are ignored by UDisks2's own rules too, so that
        // choice must not depend on `ignored`.
        let allowed = if self.is_boot() { filter.show_boot } else { !self.ignored };
        usable && self.size > 0 && allowed && (!self.is_loop || filter.show_loop)
    }

    fn label(&self) -> String {
        match self.label.trim() {
            "" => {
                let drive = self.drive.as_ref();
                let kind = match () {
                    () if self.is_locked() => "Encrypted Drive",
                    () if drive.is_some_and(|d| d.optical) => "Optical Disc",
                    () if drive.is_some_and(|d| d.removable) => "Removable Drive",
                    () => "Internal Drive",
                };
                format!("{} {kind}", format::size_binary(self.size))
            }
            label => label.to_owned(),
        }
    }

    /// Internal before removable, the running system first, then by node with
    /// `sda2` before `sda10`.
    fn sort_key(&self) -> (bool, bool, &str, u32) {
        let disk = self.node.trim_end_matches(|c: char| c.is_ascii_digit());
        let number = self.node[disk.len()..].parse().unwrap_or(0);
        let removable = self.drive.as_ref().is_some_and(|d| d.removable);
        let root = self.mount_points.iter().any(|m| m == Path::new("/"));
        (removable, !root, disk, number)
    }

    fn into_device(self, space: impl Fn(&Path) -> Option<Space>) -> Device {
        let system =
            self.mount_points.iter().any(|m| SYSTEM_FOLDERS.iter().any(|s| m == Path::new(s)));
        let (label, locked) = (self.label(), self.is_locked());
        // UDisks2 unmounts the first one too.
        let root = self.mount_points.iter().find(|m| *m == Path::new("/"));
        let mount_point = root.or(self.mount_points.first()).cloned();
        let space = mount_point.as_deref().and_then(space);
        let drive = self.drive.unwrap_or_default();
        Device {
            id: self.id,
            label,
            fs_type: self.fs_type,
            size: self.size,
            usage: space.map(|s| s.usage),
            mount_point,
            removable: drive.removable,
            read_only: self.read_only || space.is_some_and(|s| s.read_only),
            locked,
            system,
            can_power_off: drive.can_power_off && drive.removable,
            drive: Some(drive.id).filter(|id| !id.is_empty()),
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct Space {
    usage: Usage,
    read_only: bool,
}

fn space(mount_point: &Path) -> Option<Space> {
    let stat = rustix::fs::statvfs(mount_point).ok()?;
    let bytes = |blocks: u64| blocks.saturating_mul(stat.f_frsize);
    Some(Space {
        usage: Usage {
            used: bytes(stat.f_blocks.saturating_sub(stat.f_bfree)),
            free: bytes(stat.f_bavail),
            total: bytes(stat.f_blocks),
        },
        read_only: stat.f_flag.contains(StatVfsMountFlags::RDONLY),
    })
}

/// Filters, names and sorts. The part that needs neither a bus nor a disk.
fn arrange(
    mut blocks: Vec<Block>,
    filter: &DeviceFilter,
    space: impl Fn(&Path) -> Option<Space>,
) -> Vec<Device> {
    blocks.retain(|b| b.is_shown(filter));
    blocks.sort_by(|a, b| a.sort_key().cmp(&b.sort_key()));
    blocks.into_iter().map(|b| b.into_device(&space)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block(node: &str, size: u64) -> Block {
        Block {
            id: format!("/org/freedesktop/UDisks2/block_devices/{node}"),
            node: format!("/dev/{node}"),
            usage: "filesystem".into(),
            fs_type: "ext4".into(),
            size,
            has_filesystem: true,
            ..Block::default()
        }
    }

    fn usb() -> Option<Drive> {
        Some(Drive { id: "/usb".into(), removable: true, optical: false, can_power_off: true })
    }

    fn no_space(_: &Path) -> Option<Space> {
        None
    }

    fn labels(blocks: Vec<Block>, filter: DeviceFilter) -> Vec<String> {
        arrange(blocks, &filter, no_space).into_iter().map(|d| d.label).collect()
    }

    const GIB: u64 = 1 << 30;

    #[test]
    fn leaves_out_noise() {
        let named = |label: &str, b: Block| Block { label: label.into(), ..b };
        let b = || block("sdx1", GIB);
        let blocks = vec![
            named("good", b()),
            named("swap", Block { usage: "other".into(), has_filesystem: false, ..b() }),
            named("unformatted", Block { usage: String::new(), has_filesystem: false, ..b() }),
            named("raid member", Block { usage: "raid".into(), has_filesystem: false, ..b() }),
            named("no medium", Block { size: 0, ..b() }),
            named("hidden by udev", Block { ignored: true, ..b() }),
            named("snap", Block { is_loop: true, ..b() }),
            named("esp", Block { partition_type: BOOT_TYPES[0].to_uppercase(), ..b() }),
            named("esp mbr", Block { partition_type: "0xef".into(), ..b() }),
            named("boot", Block { mount_points: vec!["/boot".into()], ..b() }),
            named("efi", Block { mount_points: vec!["/boot/efi".into()], ignored: true, ..b() }),
            named("opened", Block { usage: "crypto".into(), unlocked: true, ..b() }),
        ];
        assert_eq!(labels(blocks.clone(), DeviceFilter::default()), ["good"]);
        assert_eq!(
            labels(blocks.clone(), DeviceFilter { show_boot: true, show_loop: false }),
            ["good", "esp", "esp mbr", "boot", "efi"]
        );
        assert_eq!(
            labels(blocks, DeviceFilter { show_boot: false, show_loop: true }),
            ["good", "snap"]
        );
    }

    #[test]
    fn names_devices_without_a_label() {
        let crypt = Block { usage: "crypto".into(), has_filesystem: false, ..block("sdc1", GIB) };
        let disc = Some(Drive { removable: true, optical: true, ..Drive::default() });
        for (block, label) in [
            (block("nvme0n1p4", 2 * GIB), "2.0 GiB Internal Drive"),
            (Block { label: "  ".into(), ..block("sda1", 2 * GIB) }, "2.0 GiB Internal Drive"),
            (Block { drive: usb(), ..block("sdb1", 31_000_000_000) }, "29 GiB Removable Drive"),
            (Block { drive: disc, ..block("sr0", 700 << 20) }, "700 MiB Optical Disc"),
            (Block { drive: usb(), ..crypt }, "1.0 GiB Encrypted Drive"),
            (Block { label: " Projeler ".into(), ..block("sda2", GIB) }, "Projeler"),
        ] {
            assert_eq!(block.label(), label);
        }
    }

    #[test]
    fn sorts_the_system_first_and_removable_drives_last() {
        let blocks = vec![
            Block { label: "stick".into(), drive: usb(), ..block("sda1", GIB) },
            Block { label: "tenth".into(), ..block("sdb10", GIB) },
            Block { label: "second".into(), ..block("sdb2", GIB) },
            Block { mount_points: vec!["/".into()], label: "root".into(), ..block("sdc1", GIB) },
        ];
        assert_eq!(labels(blocks, DeviceFilter::default()), ["root", "second", "tenth", "stick"]);
    }

    #[test]
    fn describes_mounted_and_unmounted_devices() {
        let at = |mounts: &[&str]| Block {
            mount_points: mounts.iter().map(PathBuf::from).collect(),
            drive: usb(),
            ..block("sda1", GIB)
        };
        let space = |_: &Path| {
            Some(Space { usage: Usage { used: 30, free: 60, total: 100 }, read_only: true })
        };
        let stick = at(&["/run/media/me/Stick", "/mnt/again"]).into_device(space);
        assert_eq!(stick.mount_point.as_deref(), Some(Path::new("/run/media/me/Stick")));
        assert!(stick.can_unmount() && stick.read_only && stick.can_power_off);
        assert!((stick.usage.unwrap().fraction() - 0.3).abs() < 1e-6);

        let idle = at(&[]).into_device(space);
        assert!(!idle.is_mounted() && !idle.can_unmount() && idle.usage.is_none());

        // `/home` as a subvolume next to `/`, in either order.
        let root = at(&["/home", "/"]).into_device(space);
        assert_eq!(root.mount_point.as_deref(), Some(Path::new("/")));
        assert!(root.system && !root.can_unmount());
        assert!(!at(&["/home"]).into_device(space).can_unmount());
        assert!(at(&["/home/me/disk"]).into_device(space).can_unmount());
        assert_eq!(Usage { used: 0, free: 0, total: 0 }.fraction(), 0.0);
    }

    #[test]
    fn a_view_leaves_a_device_before_it_is_unmounted() {
        let of = |here: &str, mount: &str, home: &str| {
            fallback_folder(Path::new(here), Path::new(mount), Path::new(home))
        };
        let home = Some(PathBuf::from("/home/me"));
        assert_eq!(of("/run/media/me/Stick", "/run/media/me/Stick", "/home/me"), home);
        assert_eq!(of("/run/media/me/Stick/a/b", "/run/media/me/Stick", "/home/me"), home);
        // Whole names are compared, not letters.
        assert_eq!(of("/run/media/me/Stick2", "/run/media/me/Stick", "/home/me"), None);
        assert_eq!(of("/run/media/me", "/run/media/me/Stick", "/home/me"), None);
        assert_eq!(of("/home/me/x", "/mnt/disk", "/home/me"), None);
        // Home would go away as well.
        assert_eq!(of("/data/x", "/data", "/data/me"), Some("/".into()));
    }
}
