//! Lists the devices of this computer and every change until Ctrl+C. Only
//! reads: nothing is mounted or unmounted.
//!
//!     cargo run -p files-core --example devices

use files_core::devices::{DeviceEvent, DeviceFilter, watch_devices};
use files_core::format;

fn main() -> files_core::Result<()> {
    let (_watcher, events) = watch_devices(DeviceFilter::default())?;
    for event in events {
        match event {
            DeviceEvent::Unavailable(error) => println!("{error}"),
            DeviceEvent::Changed(devices) => {
                println!("{} devices", devices.len());
                for d in devices {
                    let mount = d.mount_point.as_deref().map(|m| m.display().to_string());
                    let used = d.usage.map(|u| format!(", {:.0}% used", u.fraction() * 100.0));
                    println!(
                        "  {} ({}, {}) {}{}",
                        d.label,
                        d.fs_type,
                        format::size(d.size),
                        mount.as_deref().unwrap_or("not mounted"),
                        used.unwrap_or_default(),
                    );
                }
            }
        }
    }
    Ok(())
}
