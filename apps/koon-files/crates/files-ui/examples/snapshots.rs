//! Saves a picture of every state of the window, to review the design:
//!
//!     cargo run --example snapshots -- FOLDER OUTPUT_DIR
//!
//! The pictures are PAM files (RGBA), without anything behind the window.
//! Nothing in FOLDER is changed.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::cell::RefCell;
use std::fs::File;
use std::io::Write;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use files_core::devices::{Device, DeviceEvent, Usage};
use files_ui::{Action, App, JobRow, MainWindow, Menu, Message, SortKey, State, load_config};
use slint::platform::{Key, WindowEvent};
use slint::{ComponentHandle, LogicalPosition, LogicalSize, ModelRc, Timer, TimerMode};

thread_local!(static APP: RefCell<Option<Rc<RefCell<App>>>> = const { RefCell::new(None) });

fn post(message: Message) {
    let _ = slint::invoke_from_event_loop(move || {
        if let Some(app) = APP.with_borrow(Clone::clone) {
            app.borrow_mut().update(message);
        }
    });
}

type Step = (&'static str, fn(&MainWindow, State));

fn row(state: &State, name: &str) -> i32 {
    use slint::Model;
    state.get_entries().iter().position(|e| e.name == name).map_or(0, |i| i as i32)
}

fn key(ui: &MainWindow, key: impl Into<slint::SharedString>) {
    ui.window().dispatch_event(WindowEvent::KeyPressed { text: key.into() });
}

fn job(id: i32, title: &str, detail: &str, percent: i32) -> JobRow {
    JobRow {
        id,
        title: title.into(),
        detail: detail.into(),
        percent: format!("{percent}%").into(),
        fraction: percent as f32 / 100.0,
    }
}

/// Made-up devices in every state. `used` is in percent; none = not mounted.
fn device(label: &str, used: Option<u64>, removable: bool) -> Device {
    let size = 500_000_000_000;
    let usage =
        used.map(|u| Usage { used: size / 100 * u, free: size / 100 * (100 - u), total: size });
    Device {
        id: format!("/{label}"),
        label: label.into(),
        fs_type: "ext4".into(),
        size,
        usage,
        mount_point: used.map(|_| PathBuf::from("/mnt").join(label)),
        removable,
        read_only: false,
        locked: false,
        system: false,
        drive: None,
        can_power_off: removable,
    }
}

fn devices() -> Vec<Device> {
    let root = device("684 GiB Internal Drive", Some(82), false);
    vec![
        Device { system: true, mount_point: Some("/".into()), ..root },
        device("Projeler", Some(47), false),
        device("2.0 GiB Internal Drive", None, false),
        device("Camera", Some(6), true),
        device("A stick with quite a long name", Some(96), true),
        device("Backup", None, true),
        Device { locked: true, ..device("Vault", None, true) },
    ]
}

/// Changes one row as if the app had.
fn device_row(state: &State, index: usize, change: fn(&mut files_ui::DeviceRow)) {
    use slint::Model;
    let rows = state.get_devices();
    let mut row = rows.row_data(index).unwrap();
    change(&mut row);
    rows.set_row_data(index, row);
}

const STEPS: &[Step] = &[
    ("01-list", |_, _| {}),
    ("02-selection", |ui, s| {
        s.invoke_press_item(3, false, false);
        s.invoke_press_item(5, false, true);
        let position = LogicalPosition::new(600.0, 340.0);
        ui.window().dispatch_event(WindowEvent::PointerMoved { position });
    }),
    ("03-context-menu", |_, s| {
        s.set_menu_x(520.0);
        s.set_menu_y(210.0);
        s.invoke_request_menu(4);
    }),
    ("04-sort-menu", |_, s| {
        s.set_menu(Menu::None);
        s.set_menu_x(936.0);
        s.set_menu_y(48.0);
        s.set_menu(Menu::Sort);
    }),
    ("05-rename", |_, s| {
        s.set_menu(Menu::None);
        s.invoke_press_item(row(&s, "Trip to Kyoto.jpg"), false, false);
        s.invoke_run(Action::Rename);
    }),
    ("06-grid", |ui, s| {
        key(ui, Key::Escape);
        s.invoke_set_grid(true);
    }),
    ("07-grid-hidden", |_, s| s.invoke_toggle_hidden()),
    ("08-cards", |_, s| {
        s.invoke_toggle_hidden();
        s.invoke_set_grid(false);
        s.set_jobs(ModelRc::from([
            job(1, "Copying 128 items", "A rather long file name that needs to be cut off.mkv", 42),
            job(2, "Moving 1 item", "backup.tar.zst", 7),
        ]));
        s.set_conflict_title("“Budget 2026.xlsx” already exists".into());
        s.set_conflict_detail(
            "In “Documents”. Replacing also merges folders of the same name.".into(),
        );
        s.set_conflict(true);
        s.set_notice(
            "You don’t have permission to access “secrets.txt” (and 2 more problems)".into(),
        );
    }),
    ("09-filter", |ui, s| {
        s.set_jobs(ModelRc::default());
        s.set_conflict(false);
        s.set_notice("".into());
        ui.invoke_focus_filter();
        s.set_filter("mp".into());
        s.invoke_filter_edited("mp".into());
    }),
    ("10-no-match", |_, s| {
        s.set_filter("zzz".into());
        s.invoke_filter_edited("zzz".into());
    }),
    ("11-path", |ui, s| {
        key(ui, Key::Escape);
        s.set_path_editing(true);
    }),
    ("12-empty", |_, s| s.invoke_open_path("Empty".into())),
    ("13-denied", |_, s| s.invoke_open_path("../Locked".into())),
    ("14-deep", |ui, s| {
        ui.window().set_size(LogicalSize::new(760.0, 460.0));
        s.invoke_open_path("../Projects/a long folder name/another long folder name/src".into());
    }),
    ("15-small", |_, s| s.invoke_open_place(0)),
    ("16-by-size", |ui, s| {
        ui.window().set_size(LogicalSize::new(1080.0, 700.0));
        s.invoke_set_sort(SortKey::Size);
        s.invoke_set_descending(true);
        let position = LogicalPosition::new(937.0, 26.0);
        ui.window().dispatch_event(WindowEvent::PointerMoved { position });
    }),
    ("17-devices", |ui, s| {
        device_row(&s, 3, |row| row.current = true);
        device_row(&s, 5, |row| row.busy = true);
        // Over the name that is cut off, for its tooltip.
        let position = LogicalPosition::new(70.0, 516.0);
        ui.window().dispatch_event(WindowEvent::PointerMoved { position });
    }),
    ("18-devices-small", |ui, _| {
        ui.window().set_size(LogicalSize::new(760.0, 460.0));
        let position = LogicalPosition::new(90.0, 200.0);
        let (delta_x, delta_y) = (0.0, -2000.0);
        ui.window().dispatch_event(WindowEvent::PointerScrolled { position, delta_x, delta_y });
    }),
];

fn main() {
    let mut args = std::env::args_os().skip(1).map(PathBuf::from);
    let (folder, out) = (args.next().expect("FOLDER"), args.next().expect("OUTPUT_DIR"));
    let config_dir = files_core::home_dir().join(".config/koon");
    let config = load_config(&config_dir).0;
    koon_theme::fonts::init(&config.theme.font);
    let ui = MainWindow::new().unwrap();
    config.theme.clone().follow(&ui);
    let app = App::new(&ui, &config, folder, Arc::new(post));
    app.borrow_mut().update(Message::Devices(DeviceEvent::Changed(devices())));
    APP.set(Some(app));

    let weak = ui.as_weak();
    let mut step = 0;
    let timer = Timer::default();
    timer.start(TimerMode::Repeated, Duration::from_millis(900), move || {
        let ui = weak.unwrap();
        if step > 0 {
            let picture = ui.window().take_snapshot().unwrap();
            let (width, height) = (picture.width(), picture.height());
            let mut file = File::create(out.join(format!("{}.pam", STEPS[step - 1].0))).unwrap();
            write!(
                file,
                "P7\nWIDTH {width}\nHEIGHT {height}\nDEPTH 4\nMAXVAL 255\nTUPLTYPE RGB_ALPHA\nENDHDR\n"
            )
            .unwrap();
            file.write_all(picture.as_bytes()).unwrap();
        }
        match STEPS.get(step) {
            Some((_, action)) => action(&ui, ui.global::<State>()),
            None => slint::quit_event_loop().unwrap(),
        }
        step += 1;
    });
    ui.run().unwrap();
}
