//! Drives the window with made-up disks. Nothing here may read a real disk,
//! ask for a password or run a command: never press "Bağla", "Ayır",
//! "Güvenli çıkar", "SMART oku", "Yetki al" or "Uygula".
//!
//! `KOON_SHOTS=folder cargo test -p koon-disk` also saves pictures.

use i_slint_backend_testing::{AccessibleRole, ElementHandle};
use koon_theme::testing::{init, settle, shot};
use koon_theme::{Mode, Palette};
use slint::{ComponentHandle, Model};

use crate::disks::Drive;
use crate::{MainWindow, Pending, apply_theme, bind_queue, present, smart, update};

const MIB: u64 = 1 << 20;
const GB: u64 = 1_000_000_000;

/// A partition that starts at `start` MiB.
fn part(name: &str, number: u32, start: u64, size: u64, fs: &str, mount: &str) -> Drive {
    Drive {
        kind: "part".into(),
        name: name.into(),
        partn: Some(number),
        start: Some(start * MIB / 512),
        size: size / MIB * MIB,
        fstype: Some(fs.into()),
        mountpoints: vec![(!mount.is_empty()).then(|| mount.into())],
        ..Default::default()
    }
}

fn disks() -> Vec<Drive> {
    let end = |p: &Drive| (p.start.unwrap() * 512 + p.size).div_ceil(MIB);
    let efi = part("nvme0n1p1", 1, 1, 600 * MIB, "vfat", "/boot/efi");
    let mut root = part("nvme0n1p2", 2, end(&efi), 700 * GB, "btrfs", "/");
    root.label = Some("Kōon OS".into());
    root.fsused = Some(312 * GB);
    root.fssize = Some(700 * GB);
    let swap = part("nvme0n1p3", 3, end(&root), 16 * GB, "swap", "[SWAP]");
    let system = Drive {
        name: "nvme0n1".into(),
        kind: "disk".into(),
        model: Some("Örnek NVMe 1 TB".into()),
        tran: Some("nvme".into()),
        pttype: Some("gpt".into()),
        sequence: Some(1),
        size: 1000 * GB,
        children: vec![efi, root, swap],
        ..Default::default()
    };
    let mut photos = part("sdb1", 1, 1, 120 * GB, "exfat", "");
    photos.label = Some("FOTOĞRAF".into());
    let backup = part("sdb2", 2, end(&photos), 200 * GB, "ext4", "");
    let windows = part("sdb3", 3, end(&backup) + 40_000, 60 * GB, "ntfs", "");
    let stick = Drive {
        name: "sdb".into(),
        kind: "disk".into(),
        model: Some("Örnek USB Disk".into()),
        tran: Some("usb".into()),
        pttype: Some("gpt".into()),
        sequence: Some(2),
        size: 500 * GB,
        children: vec![photos, backup, windows],
        ..Default::default()
    };
    let archive = Drive {
        name: "sda".into(),
        kind: "disk".into(),
        model: Some("Örnek SATA Arşiv Diski".into()),
        tran: Some("sata".into()),
        pttype: Some("gpt".into()),
        sequence: Some(3),
        size: 4000 * GB,
        ..Default::default()
    };
    vec![system, stick, archive]
}

/// The window with [`disks`] and the queue behind it.
fn window(authorized: bool) -> (MainWindow, Pending) {
    init();
    let ui = MainWindow::new().unwrap();
    apply_theme(&ui, &Palette::default(), Mode::Dark);
    // Tall enough that no card is scrolled out: only what lies inside the
    // window can be found.
    ui.window()
        .set_size(slint::LogicalSize::new(1120.0, 2000.0));
    ui.set_authorized(authorized);
    let queue = Pending::default();
    bind_queue(&ui, queue.clone());
    update(&ui, Ok(disks()), "nvme0n1", "", queue.clone());
    (ui, queue)
}

/// The enabled button or tab with this label; the last one, since a dialog
/// lies over the page.
fn button(ui: &MainWindow, label: &str) -> Option<ElementHandle> {
    ElementHandle::find_by_accessible_label(ui, label)
        .filter(|e| {
            matches!(
                e.accessible_role(),
                Some(AccessibleRole::Button | AccessibleRole::Tab)
            )
        })
        .filter(|e| e.accessible_enabled() != Some(false))
        .last()
}

#[track_caller]
fn press(ui: &MainWindow, label: &str) {
    let button = button(ui, label).unwrap_or_else(|| panic!("no {label:?} to press"));
    button.invoke_accessible_default_action();
    settle();
}

fn shows(ui: &MainWindow, text: &str) -> bool {
    ElementHandle::find_by_accessible_label(ui, text)
        .next()
        .is_some()
}

fn write(ui: &MainWindow, label: &str, text: &str) {
    let field = ElementHandle::find_by_accessible_label(ui, label)
        .find(|e| e.accessible_role() == Some(AccessibleRole::TextInput))
        .unwrap_or_else(|| panic!("no field {label:?}"));
    field.set_accessible_value(text);
    settle();
}

fn report(json: &str) -> smart::Report {
    serde_json::from_str(json).unwrap()
}

#[test]
fn a_new_partition_waits_in_the_queue_until_its_name_is_typed() {
    let (ui, queue) = window(true);
    assert_eq!(ui.get_drives().row_count(), 3);
    press(&ui, "Bölümler");
    // The system's disk is protected.
    assert!(shows(&ui, "Sistem diski — korumalı"));
    assert!(button(&ui, "Bölüm oluştur").is_none() && button(&ui, "Sil").is_none());
    shot(&ui, "disk-system", 1120.0, 730.0);

    press(&ui, "Örnek USB Disk");
    assert_eq!(ui.get_selected(), 1);
    shot(&ui, "disk-partitions", 1120.0, 730.0);
    press(&ui, "Bölüm oluştur");
    shot(&ui, "disk-create", 1120.0, 730.0);
    assert!(button(&ui, "Sıraya ekle").is_none(), "not without the name");
    // What lies behind the dialog cannot be pressed.
    assert!(button(&ui, "Yeniden tara").is_none());
    press(&ui, "%50");
    write(&ui, "Aygıt adı", "sdb");
    shot(&ui, "disk-create-ready", 990.0, 660.0);
    press(&ui, "Sıraya ekle");

    assert_eq!(queue.lock().unwrap().len(), 1);
    assert_eq!(ui.get_pending().row_count(), 1);
    assert_eq!(ui.get_parts().row_count(), 4);
    assert!(shows(&ui, "Bekleyen işlemler") && shows(&ui, "Bekliyor"));
    shot(&ui, "disk-pending", 1120.0, 730.0);

    press(&ui, "Sil");
    shot(&ui, "disk-delete", 1120.0, 730.0);
    press(&ui, "Vazgeç");
    assert!(button(&ui, "Yeniden tara").is_some());
    press(&ui, "Son işlemi geri al");
    assert_eq!(queue.lock().unwrap().len(), 0);
    assert!(!shows(&ui, "Bekleyen işlemler"));
}

#[test]
fn escape_closes_the_dialog() {
    let (ui, _queue) = window(true);
    press(&ui, "Örnek USB Disk");
    press(&ui, "Bölümler");
    press(&ui, "Biçimlendir");
    assert!(shows(&ui, "Vazgeç"));
    let text: slint::SharedString = slint::platform::Key::Escape.into();
    let event = slint::platform::WindowEvent::KeyPressed { text };
    ui.window().dispatch_event_with_result(event).unwrap();
    settle();
    assert!(!shows(&ui, "Vazgeç"));
}

#[test]
fn nothing_can_be_written_without_permission() {
    let (ui, _queue) = window(false);
    press(&ui, "Örnek USB Disk");
    press(&ui, "Bölümler");
    for label in [
        "Bölüm oluştur",
        "Boyutlandır",
        "Biçimlendir",
        "Sil",
        "SMART oku",
    ] {
        assert!(button(&ui, label).is_none(), "{label:?} is enabled");
    }
    assert!(button(&ui, "Yetki al").is_some());
    ui.set_missing("Bazı araçlar eksik: ntfsresize (NTFS boyutlandırma)".into());
    ui.set_install_command("sudo dnf install ntfsprogs".into());
    ui.set_feedback("Bölüm bağlı olduğu için ayrılamadı: hedef meşgul.".into());
    settle();
    shot(&ui, "disk-limited", 990.0, 660.0);
    press(&ui, "Kapat");
    assert_eq!(ui.get_missing(), "");
}

#[test]
fn health_is_shown_for_both_kinds_of_disk() {
    let (ui, _queue) = window(true);
    let disks = disks();
    let nvme = report(
        r#"{"smart_status":{"passed":true},"model_name":"Örnek NVMe 1 TB","serial_number":"ÖRNEK-0001",
        "rotation_rate":0,"temperature":{"current":43},"power_on_time":{"hours":5120},"power_cycle_count":812,
        "nvme_smart_health_information_log":{"critical_warning":0,"percentage_used":4,"available_spare":100,
        "available_spare_threshold":10,"data_units_read":41234567,"data_units_written":28765432,"media_errors":0}}"#,
    );
    present(&ui, &disks[0], Some(&nvme), "", "");
    settle();
    assert!(shows(&ui, "Sağlıklı") && shows(&ui, "NVMe dayanıklılığı"));
    assert!(button(&ui, "SMART verileri").is_none(), "no table for NVMe");
    shot(&ui, "disk-health", 1120.0, 730.0);
    apply_theme(&ui, &Palette::default(), Mode::Light);
    shot(&ui, "disk-health-light", 990.0, 660.0);
    apply_theme(&ui, &Palette::default(), Mode::Dark);

    press(&ui, "Örnek SATA Arşiv Diski");
    let sata = report(
        r#"{"smart_status":{"passed":true},"model_name":"Örnek SATA Arşiv Diski","serial_number":"ÖRNEK-0002",
        "rotation_rate":7200,"temperature":{"current":52},"power_on_time":{"hours":31822},"power_cycle_count":96,
        "ata_smart_data":{"self_test":{"status":{"value":0,"string":"completed without error","passed":true},
        "polling_minutes":{"short":2,"extended":410}}},
        "ata_smart_attributes":{"table":[
        {"id":5,"name":"Reallocated_Sector_Ct","value":100,"worst":100,"thresh":10,"raw":{"value":8,"string":"8"}},
        {"id":9,"name":"Power_On_Hours","value":57,"worst":57,"thresh":0,"raw":{"value":31822,"string":"31822"}},
        {"id":194,"name":"Temperature_Celsius","value":48,"worst":61,"thresh":0,"raw":{"value":52,"string":"52 (Min/Max 18/61)"}},
        {"id":197,"name":"Current_Pending_Sector","value":100,"worst":100,"thresh":0,"raw":{"value":0,"string":"0"}}
        ]}}"#,
    );
    present(&ui, &disks[2], Some(&sata), "", "");
    settle();
    shot(&ui, "disk-tests", 1120.0, 730.0);
    press(&ui, "SMART verileri");
    assert!(shows(&ui, "Reallocated_Sector_Ct"));
    shot(&ui, "disk-table", 1120.0, 730.0);
}

#[test]
fn a_failed_operation_says_why() {
    let (ui, _queue) = window(true);
    ui.set_progress_title("Boyutlandır  ·  İşlem 1 / 2".into());
    ui.set_progress_summary("sdb2 bölümünü 200,0 GB boyutundan 120,0 GB boyutuna küçült".into());
    ui.set_stage("Dosya sistemi denetleniyor…".into());
    ui.set_step("Adım 2 / 5".into());
    ui.set_progress(0.3);
    ui.set_progress_log(
        "Dosya sistemi denetleniyor…\nAygıt doğrulanıyor…\n1. sdb2 bölümünü küçült".into(),
    );
    settle();
    assert!(
        button(&ui, "Kapat").is_none(),
        "cannot be closed while it works"
    );
    shot(&ui, "disk-progress", 1120.0, 730.0);
    ui.set_stage("".into());
    ui.set_progress_error("e2fsck: dosya sistemi hatalı\n2 işlem uygulanmadı.".into());
    settle();
    assert!(shows(&ui, "İşlem durduruldu"));
    press(&ui, "Ayrıntılar");
    shot(&ui, "disk-failed", 990.0, 660.0);
    press(&ui, "Kapat");
    assert_eq!(ui.get_progress_title(), "");
}
