//! The devices in the sidebar. The devices are made up and mounting only
//! answers what the test wants: no real disk is touched.

// Helpers outside of #[test] functions may panic too.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};

use files_core::FileManagerError;
use files_core::devices::{Device, DeviceEvent, Usage};
use files_ui::{DeviceBackend, DeviceRow, Message};
use slint::platform::{Key, WindowEvent};
use slint::{ComponentHandle, LogicalPosition, LogicalSize, Model};

mod common;
use common::Window;

type Answer = files_core::Result<PathBuf>;

/// Every call is noted and then waits for the test to answer it.
struct Mock {
    calls: Mutex<Sender<String>>,
    answers: Mutex<Receiver<Answer>>,
}

impl Mock {
    fn call(&self, what: &str, device: &Device) -> Answer {
        self.calls.lock().unwrap().send(format!("{what} {}", device.label)).unwrap();
        self.answers.lock().unwrap().recv().unwrap()
    }
}

impl DeviceBackend for Mock {
    fn mount(&self, device: &Device) -> Answer {
        self.call("mount", device)
    }

    fn unmount(&self, device: &Device) -> files_core::Result<()> {
        self.call("unmount", device).map(drop)
    }
}

struct Bench {
    window: Window,
    calls: Receiver<String>,
    answers: Sender<Answer>,
    /// `stick/photos`, `disk`, `elsewhere` and `link`, which leads to `stick`.
    root: PathBuf,
    _dir: tempfile::TempDir,
}

fn device(label: &str, mount_point: Option<PathBuf>) -> Device {
    let usage = Usage { used: 25, free: 75, total: 100 };
    Device {
        id: format!("/{label}"),
        label: label.into(),
        fs_type: "ext4".into(),
        size: 2 << 30,
        usage: mount_point.is_some().then_some(usage),
        mount_point,
        removable: true,
        read_only: false,
        locked: false,
        system: false,
        drive: None,
        can_power_off: true,
    }
}

impl Bench {
    /// Shows a mounted “Stick” and an unmounted “Disk”.
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        for folder in ["stick/photos", "disk", "elsewhere"] {
            fs::create_dir_all(root.join(folder)).unwrap();
        }
        std::os::unix::fs::symlink(root.join("stick"), root.join("link")).unwrap();
        let window = Window::open(&root.join("elsewhere"));
        let (calls_tx, calls) = mpsc::channel();
        let (answers, answers_rx) = mpsc::channel();
        window.app.borrow_mut().set_device_backend(Arc::new(Mock {
            calls: Mutex::new(calls_tx),
            answers: Mutex::new(answers_rx),
        }));
        let bench = Self { window, calls, answers, root, _dir: dir };
        let stick = bench.root.join("stick");
        bench.show(vec![device("Stick", Some(stick)), device("Disk", None)]);
        bench
    }

    /// What the watcher does.
    fn show(&self, devices: Vec<Device>) {
        self.window.app.borrow_mut().update(Message::Devices(DeviceEvent::Changed(devices)));
        self.window.settle();
    }

    fn go(&self, path: &Path) {
        self.window.state().invoke_open_path(path.to_string_lossy().as_ref().into());
        self.window.wait_for("the folder", || self.window.path() == path);
        self.window.settle();
    }

    fn row(&self, index: usize) -> DeviceRow {
        self.window.state().get_devices().row_data(index).unwrap()
    }
}

#[test]
fn shows_mounted_and_unmounted_devices() {
    let b = Bench::new();
    let (stick, disk) = (b.row(0), b.row(1));
    assert!(stick.mounted && stick.measured && stick.can_unmount && !stick.current);
    assert!((stick.used - 0.25).abs() < 1e-6);
    assert!(!disk.mounted && !disk.measured && !disk.can_unmount);
    assert!(b.window.find("Devices").is_some());
    assert!(b.window.find("Unmount Stick").is_some());
    assert!(b.window.find("Unmount Disk").is_none());

    b.window.click("Stick");
    assert_eq!(b.window.path(), b.root.join("stick"));
    assert!(b.row(0).current);
    // Nothing had to be mounted.
    assert!(b.calls.try_recv().is_err());

    let system = Device { system: true, ..device("Root", Some(b.root.join("stick"))) };
    b.show(vec![system]);
    assert!(b.window.find("Root").is_some() && b.window.find("Unmount Root").is_none());
    b.show(Vec::new());
    assert!(b.window.find("Devices").is_none());
}

#[test]
fn a_click_mounts_and_then_opens() {
    let b = Bench::new();
    b.window.click("Disk");
    assert_eq!(b.calls.recv().unwrap(), "mount Disk");
    assert!(b.row(1).busy);
    assert_eq!(b.window.path(), b.root.join("elsewhere"));
    // Impatience changes nothing.
    b.window.click("Disk");
    assert!(b.calls.try_recv().is_err());

    b.answers.send(Ok(b.root.join("disk"))).unwrap();
    b.window.wait_for("the mount point", || b.window.path() == b.root.join("disk"));
    assert!(!b.row(1).busy);
}

#[test]
fn the_view_leaves_before_unmounting() {
    let b = Bench::new();
    // Directly, and through a link.
    for inside in ["stick/photos", "link/photos"] {
        b.go(&b.root.join(inside));
        b.window.click("Unmount Stick");
        // Home already, while the device is still being unmounted.
        assert_eq!(b.window.path(), files_core::home_dir());
        assert_eq!(b.calls.recv().unwrap(), "unmount Stick");
        assert!(b.row(0).busy && b.window.find("Unmount Stick").is_none());
        b.answers.send(Ok(PathBuf::new())).unwrap();
        b.window.wait_for("the answer", || !b.row(0).busy);
        assert_eq!(b.window.state().get_notice(), "");
    }
    // Elsewhere there is no reason to move.
    b.go(&b.root.join("elsewhere"));
    b.window.click("Unmount Stick");
    assert_eq!(b.window.path(), b.root.join("elsewhere"));
    b.answers.send(Ok(PathBuf::new())).unwrap();
}

#[test]
fn errors_are_shown_and_can_be_retried() {
    let b = Bench::new();
    b.window.click("Unmount Stick");
    b.answers.send(Err(FileManagerError::DeviceBusy { device: "Stick".into() })).unwrap();
    b.window.wait_for("the notice", || !b.window.state().get_notice().is_empty());
    assert!(b.window.state().get_notice().starts_with("“Stick” is in use"));
    assert!(!b.row(0).busy && b.row(0).can_unmount);

    b.window.click("Disk");
    let cancelled = FileManagerError::AuthorizationCancelled { device: "Disk".into() };
    b.answers.send(Err(cancelled)).unwrap();
    b.window.wait_for("the notice", || b.window.state().get_notice().contains("Disk"));
    assert!(b.window.state().get_notice().contains("password prompt was cancelled"));
    assert_eq!(b.window.path(), b.root.join("elsewhere"));
    assert!(!b.row(1).busy);
}

#[test]
fn unplugging_the_current_folder_leads_home() {
    let b = Bench::new();
    b.go(&b.root.join("stick/photos"));
    b.show(vec![device("Disk", None)]);
    assert_eq!(b.window.path(), files_core::home_dir());
    assert_eq!(b.window.state().get_notice(), "“Stick” is no longer mounted");

    // Somewhere else it goes unnoticed.
    b.window.state().set_notice("".into());
    b.go(&b.root.join("elsewhere"));
    b.show(vec![device("Disk", Some(b.root.join("disk")))]);
    b.show(Vec::new());
    assert_eq!(b.window.path(), b.root.join("elsewhere"));
    assert_eq!(b.window.state().get_notice(), "");
}

#[test]
fn many_devices_can_be_scrolled_to() {
    let b = Bench::new();
    b.window.ui.window().set_size(LogicalSize::new(760.0, 460.0));
    let disks = (0..12).map(|i| device(&format!("Disk {i}"), None)).collect();
    b.show(disks);
    // Only what is in sight is found.
    assert!(b.window.find("Disk 11").is_none());
    b.window.ui.window().dispatch_event(WindowEvent::PointerScrolled {
        position: LogicalPosition::new(90.0, 200.0),
        delta_x: 0.0,
        delta_y: -2000.0,
    });
    b.window.settle();
    assert!(b.window.find("Disk 11").is_some() && b.window.find("Home").is_none());
    b.window.click("Disk 11");
    assert_eq!(b.calls.recv().unwrap(), "mount Disk 11");
    b.answers.send(Err(FileManagerError::Cancelled)).unwrap();
    // The keyboard still belongs to the files.
    b.window.press(Key::Escape);
}
