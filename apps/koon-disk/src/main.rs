mod deps;
mod disks;
mod helper;
mod partitions;
mod pending;
mod smart;
mod updater;
#[cfg(test)]
mod window_tests;
use disks::Drive;
use partitions::resize;

use slint::{ComponentHandle, Model, SharedString, VecModel};
use smart::{Health, Report};
use std::rc::Rc;

slint::include_modules!();
koon_theme::theme_bindings!();

fn number(value: Option<impl std::fmt::Display>, unit: &str) -> SharedString {
    value.map_or_else(|| "—".into(), |n| format!("{n}{unit}").into())
}

fn capacity(bytes: u128) -> SharedString {
    let gb = bytes as f64 / 1e9;
    if gb >= 1000. {
        format!("{:.2} TB", gb / 1000.)
    } else if gb >= 1. {
        format!("{gb:.1} GB")
    } else {
        format!("{:.1} MB", gb * 1000.)
    }
    .replace('.', ",")
    .into()
}

fn data_volume(units: u64) -> SharedString {
    capacity(u128::from(units) * 512_000)
}

fn endurance(log: &smart::NvmeHealth) -> Vec<Stat> {
    let percent = |n: u8| SharedString::from(format!("%{n}"));
    [
        ("Kullanılan ömür", log.percentage_used.map(percent)),
        ("Yazılan (TBW)", log.data_units_written.map(data_volume)),
        ("Okunan", log.data_units_read.map(data_volume)),
        ("Yedek alan", log.available_spare.map(percent)),
        (
            "Yedek alan eşiği",
            log.available_spare_threshold.map(percent),
        ),
    ]
    .into_iter()
    .filter_map(|(caption, value)| {
        Some(Stat {
            caption: caption.into(),
            value: value?,
        })
    })
    .collect()
}

fn present(ui: &MainWindow, drive: &Drive, report: Option<&Report>, status: &str, note: &str) {
    let mut d = Details {
        title: drive.title().into(),
        subtitle: format!("{}   ·   {}", drive.path(), drive.bus()).into(),
        status: status.into(),
        note: note.into(),
        level: 0,
        temp: "—".into(),
        hours: "—".into(),
        cycles: "—".into(),
        capacity: capacity(drive.size.into()),
        nvme: drive.tran.as_deref() == Some("nvme") || drive.name.starts_with("nvme"),
        ..Default::default()
    };
    let mut entries = Vec::new();
    if let Some(r) = report {
        let (health, summary) = r.health();
        (d.level, d.status) = match health {
            Health::Healthy => (1, "Sağlıklı".into()),
            Health::Warning => (2, "Dikkat".into()),
            Health::Critical => (3, "Kritik".into()),
            Health::Unknown => (0, "Bilinmiyor".into()),
        };
        d.note = summary.into();
        if let Some(model) = &r.model_name {
            d.title = model.as_str().into();
        }
        d.subtitle = format!(
            "{}   ·   {}   ·   {}   ·   Seri no. {}",
            drive.path(),
            drive.bus(),
            r.kind(),
            r.serial_number.as_deref().unwrap_or("—")
        )
        .into();
        let temperature = r.temperature.as_ref().and_then(|t| t.current);
        d.temp = number(temperature, " °C");
        d.celsius = temperature.unwrap_or_default();
        d.hours = number(r.power_on_time.as_ref().and_then(|t| t.hours), " sa");
        d.cycles = number(r.power_cycle_count, "");
        if let Some(c) = &r.user_capacity {
            d.capacity = capacity(c.bytes.into());
        }
        d.loaded = true;
        d.nvme |= r.nvme.is_some();
        if let Some(log) = &r.nvme {
            d.stats = Rc::new(VecModel::from(endurance(log))).into();
        }
        if let Some(m) = r.minutes() {
            d.short_time = m
                .short
                .map(|n| format!("Kısa · {n} dk").into())
                .unwrap_or_default();
            d.long_time = m
                .extended
                .map(|n| format!("Genişletilmiş · {n} dk").into())
                .unwrap_or_default();
        }
        d.test_status = r
            .self_test()
            .and_then(|t| t.status.as_ref())
            .and_then(smart::TestStatus::description)
            .unwrap_or("Durum bildirilmedi")
            .into();
        entries = r
            .rows()
            .iter()
            .map(|a| Entry {
                code: a.id.to_string().into(),
                label: a.name.as_str().into(),
                info: a.description().into(),
                current: number(a.value, ""),
                worst: number(a.worst, ""),
                threshold: number(a.thresh, ""),
                raw: a.display_raw().into(),
            })
            .collect();
    }
    ui.set_details(d);
    ui.set_rows(Rc::new(VecModel::from(entries)).into());
}

/// The colour of a file system: a number for `Theme.series()`.
fn tint(fs: &str) -> i32 {
    match fs.to_ascii_lowercase().as_str() {
        "ext4" => 0,
        "btrfs" => 1,
        "exfat" => 2,
        "fat32" | "vfat" => 3,
        "ntfs" => 4,
        "swap" => 5,
        _ => -1,
    }
}

fn preview(layout: &partitions::Layout, index: i32, input: &str, gb: bool, ratio: f32) -> Preview {
    let Some(region) = layout.region(index) else {
        return Preview::default();
    };
    let Some(selection) = region.sized(input, gb, ratio) else {
        return Preview {
            feedback: format!("Geçerli aralık: 1 MiB – {}", region.label()).into(),
            ..Default::default()
        };
    };
    Preview {
        mb: selection.decimal(false).into(),
        gb: selection.decimal(true).into(),
        default_gb: region.use_gb(),
        ratio: selection.len as f32 / region.len as f32,
        feedback: format!(
            "Kalan ayrılmamış alan: {}",
            capacity((layout.free - selection.len).into())
        )
        .into(),
    }
}

fn resize_preview(b: resize::Bounds, text: &str, gb: bool, ratio: f32) -> Preview {
    let extent = |len| partitions::Extent { len, ..b.current };
    let span = b.max_bytes - b.min_bytes;
    let len = if ratio == -2. || text == b.current.decimal(gb) {
        b.current.len
    } else if (0.0..=1.0).contains(&ratio) {
        let raw = b.min_bytes + (span as f64 * ratio as f64).round() as u64;
        if ratio == 1. {
            b.max_bytes
        } else {
            (raw / (1 << 20) * (1 << 20)).max(b.min_bytes)
        }
    } else {
        let Some(v) = extent(b.max_bytes)
            .sized(text, gb, -1.)
            .filter(|v| v.len >= b.min_bytes)
        else {
            return Preview {
                feedback: format!(
                    "Geçerli aralık: {} – {}",
                    extent(b.min_bytes).label(),
                    extent(b.max_bytes).label()
                )
                .into(),
                ..Default::default()
            };
        };
        v.len
    };
    let selection = extent(len);
    let delta = if len < b.current.len {
        "Kazanılacak boş alan"
    } else {
        "Eklenecek alan"
    };
    Preview {
        mb: selection.decimal(false).into(),
        gb: selection.decimal(true).into(),
        default_gb: selection.use_gb(),
        ratio: (len - b.min_bytes) as f32 / span as f32,
        feedback: format!(
            "Yeni boyut: {}\n{delta}: {}\nSağda kalan boş alan: {}",
            selection.label(),
            extent(len.abs_diff(b.current.len)).label(),
            extent(b.max_bytes - len).label()
        )
        .into(),
    }
}

fn show_partitions(ui: &MainWindow, real: &Drive, queue: &pending::Queue) {
    let view = queue.preview(real);
    let d = &view.disk;
    let original = partitions::Layout::new(real);
    let previewing = !view.changed.is_empty();
    let mut legend = Vec::new();
    let rows: Vec<_> = d
        .partitions()
        .map(|p| {
            let old = real.partitions().find(|part| part.name == p.name);
            let pending = view.changed.contains(&p.name);
            let editable = !pending && !view.stale;
            let size = capacity(p.size.into());
            let size = match old {
                Some(before) if before.size != p.size => {
                    format!("{} → {size}", capacity(before.size.into())).into()
                }
                _ => size,
            };
            if !legend
                .iter()
                .any(|item: &LegendItem| item.fs.eq_ignore_ascii_case(p.badge()))
            {
                legend.push(LegendItem {
                    fs: p.badge().into(),
                    tint: tint(p.badge()),
                });
            }
            let mounts = p.mounts().collect::<Vec<_>>().join(" · ");
            let usage = p
                .fsused
                .zip(p.fssize)
                .filter(|&(used, total)| p.mounted() && total > 0 && used <= total);
            Partition {
                tint: tint(p.badge()),
                usage: usage
                    .map(|(used, total)| {
                        format!("{} / {}", capacity(used.into()), capacity(total.into())).into()
                    })
                    .unwrap_or_default(),
                fraction: usage.map_or(0., |(used, total)| used as f32 / total as f32),
                name: p.name.as_str().into(),
                size,
                pending,
                created: old.is_none(),
                fs: p.badge().into(),
                label: p.label.as_deref().unwrap_or("Etiketsiz").into(),
                mounts: if mounts.is_empty() {
                    "Bağlı değil".into()
                } else {
                    mounts.into()
                },
                resize_hint: if pending {
                    SharedString::default()
                } else if view.stale {
                    "Disk değişti. Bekleyen işlemleri gözden geçirin.".into()
                } else {
                    resize::eligible(real, p)
                        .and_then(|_| deps::resize_tools(p.badge()))
                        .err()
                        .unwrap_or_default()
                        .into()
                },
                mounted: p.mounted(),
                can_mount: editable && real.can_mount(p),
                can_format: editable && real.can_format(p),
                can_delete: editable && real.can_delete(p),
            }
        })
        .collect();
    ui.set_legend(Rc::new(VecModel::from(legend)).into());
    ui.set_disk_total(format!("Toplam {}", capacity(real.size.into())).into());
    let layout = partitions::Layout::new(d);
    ui.set_free_label(layout.as_ref().map_or_else(
        || "Disk düzeni belirlenemedi".into(),
        |l| {
            if view.stale {
                "Disk değişti · Gerçek düzen gösteriliyor".into()
            } else if previewing {
                format!(
                    "Önizleme: {} ayrılmamış alan kalacak",
                    capacity(l.free.into())
                )
                .into()
            } else if l.free == 0 {
                "Kullanılabilir ayrılmamış alan yok".into()
            } else {
                format!("Ayrılmamış alan: {}", capacity(l.free.into())).into()
            }
        },
    ));
    let layout = layout.unwrap_or_default();
    let largest = layout.largest_gap().map_or(-1, |i| i as i32);
    let mut choices = Vec::<SharedString>::new();
    let segments = layout
        .segments
        .iter()
        .map(|s| {
            let (offset, fraction) = s.proportions(d.size);
            let part = s.part.map(|i| &rows[i]);
            let gap_index = choices.len() as i32;
            if part.is_none() {
                choices.push(s.range.choice().into());
            }
            Segment {
                pending: part.map_or_else(
                    || {
                        previewing
                            && !original
                                .as_ref()
                                .is_some_and(|l| l.gaps().any(|g| g == s.range))
                    },
                    |p| p.pending,
                ),
                gap_index,
                offset,
                fraction,
                row: s.part.map_or(-1, |i| i as i32),
                tint: part.map_or(-1, |p| p.tint),
                title: part.map_or_else(
                    || format!("{} · Ayrılmamış", capacity(s.range.len.into())).into(),
                    |p| format!("{} · {} · {}", p.name, p.fs, capacity(s.range.len.into())).into(),
                ),
            }
        })
        .collect::<Vec<_>>();
    // Keep repeater instances alive so Slint can interpolate changed geometry.
    let old = ui.get_segments();
    if ui.get_disk_name() == d.name.as_str()
        && let Some(model) = old.as_any().downcast_ref::<VecModel<Segment>>()
    {
        while model.row_count() > segments.len() {
            model.remove(model.row_count() - 1);
        }
        for (i, segment) in segments.into_iter().enumerate() {
            if i < model.row_count() {
                model.set_row_data(i, segment);
            } else {
                model.push(segment);
            }
        }
    } else {
        ui.set_segments(Rc::new(VecModel::from(segments)).into());
    }
    ui.set_gap_choices(Rc::new(VecModel::from(choices)).into());
    ui.set_largest(largest);
    ui.on_preview(move |index, text, gb, ratio| preview(&layout, index, &text, gb, ratio));
    ui.set_parts(Rc::new(VecModel::from(rows)).into());
    ui.set_disk_name(d.name.as_str().into());
    ui.set_usb(d.tran.as_deref() == Some("usb"));
    ui.set_can_eject(d.can_eject());
    ui.set_can_create(view.can_create(real) && largest >= 0);
    ui.set_disk_info(if d.system() {
        "Sistem diski — korumalı".into()
    } else if !d.writable() {
        "Disk yazmaya karşı korumalı".into()
    } else if !d.idle() {
        "Tabloyu değiştirmek için tüm bölümleri ayırın.".into()
    } else if !real.simple_table() {
        "GPT veya basit MBR tablosu gerekli.".into()
    } else if view.stale {
        "Bekleyen işlemleri denetleyin.".into()
    } else if !view.can_create(real) {
        "MBR bölüm sınırına ulaşıldı.".into()
    } else if d.pttype.as_deref() == Some("gpt") {
        "GPT".into()
    } else {
        "MBR".into()
    });
}

type Pending = std::sync::Arc<std::sync::Mutex<pending::Queue>>;

fn show_queue(ui: &MainWindow, queue: &pending::Queue) {
    ui.set_pending(Rc::new(VecModel::from(queue.lines())).into());
}

fn bind_queue(ui: &MainWindow, queue: Pending) {
    let weak = ui.as_weak();
    ui.on_apply_pending(move || {
        let ui = weak.unwrap();
        if ui.get_busy() || !ui.get_authorized() {
            return;
        }
        let mut batch = std::mem::take(&mut *queue.lock().unwrap());
        let total = batch.len();
        if total == 0 {
            return;
        }
        ui.set_busy(true);
        ui.set_stage("İşlemler hazırlanıyor…".into());
        ui.set_progress_error("".into());
        ui.set_progress_log("".into());
        ui.set_progress(0.);
        let preferred = ui.get_disk_name().to_string();
        let queue = queue.clone();
        let weak = ui.as_weak();
        std::thread::spawn(move || {
            let mut log = std::collections::VecDeque::new();
            let mut discovery = None;
            let result = batch.apply(|index, entry| {
                let title = format!("{}  ·  İşlem {index} / {total}", entry.title);
                let summary = entry.summary.clone();
                log.push_front(format!("{index}. {summary}"));
                let _ = weak.upgrade_in_event_loop(move |ui| {
                    ui.set_progress_title(title.into());
                    ui.set_progress_summary(summary.into());
                });
                let mut step = 0;
                let steps = entry.steps();
                let mut report = |line: String| {
                    let output = line.starts_with('✓');
                    if !output {
                        step += 1;
                    }
                    log.push_front(line.clone());
                    log.truncate(48);
                    let recent = log.make_contiguous().join("\n");
                    let fraction =
                        ((index - 1) as f32 + (step - 1) as f32 / steps as f32) / total as f32;
                    let _ = weak.upgrade_in_event_loop(move |ui| {
                        if !output {
                            ui.set_stage(line.into());
                            ui.set_step(format!("Adım {step} / {steps}").into());
                            ui.set_progress(fraction);
                        }
                        ui.set_progress_log(recent.into());
                    });
                };
                report("Aygıt doğrulanıyor…".into());
                let result = entry.execute(&mut report);
                if result.is_ok() {
                    report("Disk düzeni doğrulanıyor…".into());
                }
                partitions::settle();
                discovery = Some(disks::discover());
                result?;
                discovery
                    .as_ref()
                    .unwrap()
                    .as_ref()
                    .map_err(Clone::clone)?
                    .iter()
                    .find(|d| d.name == entry.disk.name)
                    .cloned()
                    .ok_or_else(|| "İşlem sonrası disk bulunamadı.".into())
            });
            let connected = helper::connected();
            let _ = weak.upgrade_in_event_loop(move |ui| {
                ui.set_authorized(connected);
                ui.set_stage("".into());
                if let Err(error) = result {
                    ui.set_progress_error(
                        format!("{error}\n{} işlem uygulanmadı.", batch.len()).into(),
                    );
                } else {
                    ui.set_progress(1.);
                }
                show_queue(&ui, &batch);
                *queue.lock().unwrap() = batch;
                update(&ui, discovery.unwrap(), &preferred, "", queue);
            });
        });
    });
}

fn bind_drives(ui: &MainWindow, list: Vec<Drive>, queue: Pending) {
    let drives = Rc::new(list);
    for clear in [false, true] {
        let weak = ui.as_weak();
        let queue = queue.clone();
        let drives = drives.clone();
        let edit = move || {
            let ui = weak.unwrap();
            if ui.get_busy() {
                return;
            }
            let mut q = queue.lock().unwrap();
            if clear {
                q.clear()
            } else {
                q.undo()
            }
            show_queue(&ui, &q);
            if let Some(d) = drives.get(ui.get_selected() as usize) {
                show_partitions(&ui, d, &q);
                ui.set_feedback("".into());
            }
        };
        if clear {
            ui.on_clear_pending(edit)
        } else {
            ui.on_undo_pending(edit)
        }
    }
    ui.on_select_drive({
        let queue = queue.clone();
        let weak = ui.as_weak();
        let drives = drives.clone();
        move |index| {
            let ui = weak.unwrap();
            if ui.get_busy() {
                return;
            }
            if let Some(drive) = drives.get(index as usize) {
                ui.set_selected(index);
                ui.set_feedback("".into());
                show_partitions(&ui, drive, &queue.lock().unwrap());
                present(&ui, drive, None, "Okumaya hazır", "");
            }
        }
    });
    ui.on_inspect_resize({
        let queue = queue.clone();
        let weak = ui.as_weak();
        let drives = drives.clone();
        move |target| {
            let ui = weak.unwrap();
            if ui.get_busy() || !ui.get_authorized() {
                return;
            }
            let Some(disk) = drives.get(ui.get_selected() as usize).cloned() else {
                return;
            };
            ui.set_busy(true);
            ui.set_feedback("".into());
            let view = queue.lock().unwrap().preview(&disk);
            ui.set_stage("Boyut sınırları hesaplanıyor…".into());
            let weak = ui.as_weak();
            std::thread::spawn(move || {
                let result =
                    helper::bounds(disk, target.to_string()).and_then(|b| view.limit_resize(b));
                let connected = helper::connected();
                let _ = weak.upgrade_in_event_loop(move |ui| {
                    ui.set_authorized(connected);
                    ui.set_busy(false);
                    ui.set_stage("".into());
                    match result {
                        Ok(bounds) => {
                            ui.on_resize_preview(move |text, gb, ratio| {
                                resize_preview(bounds, &text, gb, ratio)
                            });
                            ui.invoke_open_resize();
                        }
                        Err(e) => ui.set_feedback(e.into()),
                    }
                });
            });
        }
    });
    ui.on_operate({
        let weak = ui.as_weak();
        let drives = drives.clone();
        move |action, target, confirmation, filesystem, label, size, region| {
            let ui = weak.unwrap();
            if ui.get_busy() {
                return;
            }
            let Some(disk) = drives.get(ui.get_selected() as usize).cloned() else {
                return;
            };
            let req = partitions::Request {
                action: action.to_string(),
                target: target.to_string(),
                confirmation: confirmation.to_string(),
                filesystem: filesystem.to_string(),
                label: label.to_string(),
                allocation: partitions::Layout::new(&queue.lock().unwrap().preview(&disk).disk)
                    .and_then(|layout| layout.region(region))
                    .and_then(|gap| gap.sized(&size, false, -1.)),
            };
            let success = match req.action.as_str() {
                "mount" => "Bağlama durumu güncellendi",
                "eject" => "Disk güvenle çıkarıldı",
                _ if !ui.get_authorized() => return,
                "resize" | "create" | "format" | "delete" => {
                    let mut batch = queue.lock().unwrap();
                    match pending::Entry::new(disk.clone(), req, &size)
                        .and_then(|entry| batch.enqueue(entry))
                    {
                        Ok(()) => {
                            show_partitions(&ui, &disk, &batch);
                            show_queue(&ui, &batch);
                            ui.set_feedback("".into());
                        }
                        Err(e) => ui.set_feedback(e.into()),
                    }
                    return;
                }
                _ => return,
            };
            ui.set_busy(true);
            ui.set_feedback("".into());
            ui.set_stage("Bağlantı güncelleniyor…".into());
            let weak = ui.as_weak();
            let queue = queue.clone();
            std::thread::spawn(move || {
                let result = partitions::udisks(&disk, &req);
                partitions::settle();
                let list = disks::discover();
                let _ = weak.upgrade_in_event_loop(move |ui| {
                    ui.set_stage("".into());
                    if result.is_ok() {
                        ui.invoke_notify(success.into());
                    }
                    update(
                        &ui,
                        list,
                        &disk.name,
                        &result.err().unwrap_or_default(),
                        queue,
                    );
                });
            });
        }
    });
    ui.on_read_smart({
        let weak = ui.as_weak();
        move || {
            let ui = weak.unwrap();
            if ui.get_busy() || !ui.get_authorized() {
                return;
            }
            let Some(drive) = drives.get(ui.get_selected() as usize).cloned() else {
                return;
            };
            ui.set_busy(true);
            present(&ui, &drive, None, "Okunuyor…", "SMART yanıtı bekleniyor.");
            let weak = ui.as_weak();
            std::thread::spawn(move || {
                let result = helper::read(drive.clone());
                let authorized = helper::connected();
                let _ = weak.upgrade_in_event_loop(move |ui| {
                    ui.set_authorized(authorized);
                    ui.set_busy(false);
                    match result {
                        Ok(report) => present(&ui, &drive, Some(&report), "", ""),
                        Err(error) => present(&ui, &drive, None, "Okunamadı", &error),
                    }
                });
            });
        }
    });
}

fn update(
    ui: &MainWindow,
    result: Result<Vec<Drive>, String>,
    preferred: &str,
    feedback: &str,
    queue: Pending,
) {
    ui.set_selected(-1);
    ui.set_discovery_error(format!("{feedback} Disk bulunamadı.").trim().into());
    let list = result.unwrap_or_else(|error| {
        ui.set_discovery_error(format!("{feedback} {error}").trim().into());
        Vec::new()
    });
    let items: Vec<_> = list
        .iter()
        .map(|d| Tab {
            text: d.title().into(),
            detail: format!("{} · {} · {}", d.bus(), d.name, capacity(d.size.into())).into(),
            icon: ui.get_drive_icon(),
            ..Default::default()
        })
        .collect();
    ui.set_drives(Rc::new(VecModel::from(items)).into());

    ui.set_busy(false);
    let index = list.iter().position(|d| d.name == preferred).unwrap_or(0);
    bind_drives(ui, list, queue);
    ui.invoke_select_drive(index as i32);
    ui.set_feedback(feedback.into());
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let status = std::fs::read_to_string("/proc/self/status")?;
    let uid = status
        .lines()
        .find_map(|line| line.strip_prefix("Uid:"))
        .and_then(|ids| ids.split_whitespace().nth(1))
        .ok_or("UID okunamadı.")?;
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--helper")) {
        if uid != "0" {
            return Err("Yardımcı için yönetici yetkisi gerekli.".into());
        }
        return Ok(helper::run()?);
    }
    if uid == "0" {
        return Err("Kōon Disk'i normal kullanıcı olarak başlatın.".into());
    }
    koon_theme::fonts::init("");
    let ui = MainWindow::new()?;
    slint::set_xdg_app_id("io.github.egehansimarikk.KoonDisk")?;
    koon_theme::watch::start(&ui, apply_theme);
    deps::refresh(&ui);
    let weak = ui.as_weak();
    ui.on_recheck(move || {
        let ui = weak.unwrap();
        deps::refresh(&ui);
        ui.invoke_scan();
    });
    updater::start(ui.as_weak());
    let queue = Pending::default();
    bind_queue(&ui, queue.clone());
    ui.on_scan({
        let weak = ui.as_weak();

        move || {
            let ui = weak.unwrap();
            if ui.get_busy() {
                return;
            }
            ui.set_busy(true);
            ui.set_discovery_error("Diskler aranıyor…".into());
            let queue = queue.clone();
            let preferred = ui.get_disk_name().to_string();
            let weak = ui.as_weak();

            std::thread::spawn(move || {
                let result = disks::discover();
                let _ = weak.upgrade_in_event_loop(move |ui| {
                    update(&ui, result, &preferred, "", queue);
                });
            });
        }
    });
    ui.on_unlock({
        let weak = ui.as_weak();
        move || {
            let ui = weak.unwrap();
            if ui.get_authorizing() || ui.get_authorized() {
                return;
            }
            ui.set_authorizing(true);
            let weak = ui.as_weak();
            std::thread::spawn(move || {
                let result = helper::unlock();
                let _ = weak.upgrade_in_event_loop(move |ui| {
                    ui.set_authorizing(false);
                    ui.set_authorized(result.is_ok());
                    ui.set_auth_error(result.err().unwrap_or_default().into());
                });
            });
        }
    });
    ui.window().on_close_requested({
        let weak = ui.as_weak();
        move || {
            if !weak.unwrap().get_stage().is_empty() {
                slint::CloseRequestResponse::KeepWindowShown
            } else {
                slint::CloseRequestResponse::HideWindow
            }
        }
    });
    ui.invoke_scan();
    let weak = ui.as_weak();
    slint::Timer::single_shot(std::time::Duration::from_millis(450), move || {
        if let Some(ui) = weak.upgrade()
            && ui.get_auth_error().is_empty()
        {
            ui.invoke_unlock();
        }
    });
    let result = ui.run();
    helper::close();
    Ok(result?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resize_presets_and_decimal_input() {
        let b = resize::Bounds {
            current: partitions::Extent {
                start: 1 << 20,
                len: 1024 << 20,
            },
            min_bytes: 512 << 20,
            max_bytes: 1536 << 20,
        };
        for (ratio, mb) in [
            (0., "536,870912"),
            (-2., "1073,741824"),
            (1., "1610,612736"),
        ] {
            let v = resize_preview(b, "", true, ratio);
            assert_eq!(v.mb, mb);
            assert_eq!(resize_preview(b, &v.gb, true, -1.).mb, mb);
            assert_eq!(resize_preview(b, mb, false, -1.).mb, mb);
        }
        for text in ["0", "-1", "0,536", "1,611", "abc"] {
            assert!(resize_preview(b, text, true, -1.).mb.is_empty());
        }
        assert!(
            resize_preview(b, "1", true, -1.)
                .feedback
                .contains("Kazanılacak")
        );
        assert!(
            resize_preview(b, "1,3", true, -1.)
                .feedback
                .contains("Eklenecek")
        );
    }

    #[test]
    fn full_slider_matches_decimal_header_and_both_units() {
        for (mib, gb, label) in [
            (4, false, "4,194304 MB"),
            (953, false, "999,292928 MB"),
            (954, true, "1,000341504 GB"),
            (1024, true, "1,073741824 GB"),
        ] {
            let disk = Drive {
                size: (mib + 1) << 20,
                ..Default::default()
            };
            let layout = partitions::Layout::new(&disk).unwrap();
            let gap = layout.region(0).unwrap();
            let plan = preview(&layout, 0, "", gb, 1.);
            assert_eq!(plan.default_gb, gb);
            let header = if gb {
                format!("{} GB", plan.gb)
            } else {
                format!("{} MB", plan.mb)
            };
            assert_eq!(header, label);
            assert_eq!(gap.label(), header);
            assert_eq!(plan.ratio, 1.);
            assert_eq!(gap.sized(&plan.mb, false, -1.), Some(gap));
            assert_eq!(gap.sized(&plan.gb, true, -1.), Some(gap));
            assert_eq!(gap.sized("1.048576", false, -1.).unwrap().len, 1 << 20);
            assert_eq!(gap.sized("0,001048576", true, -1.).unwrap().len, 1 << 20);
            if mib == 4 {
                assert_eq!(gap.sized("4,194305", false, -1.), None);
                assert_eq!(gap.sized("0,004194305", true, -1.), None);
            }
        }
    }

    #[test]
    fn sizing_round_trips_and_reports_other_gaps() {
        let disk = Drive {
            size: 1024 << 20,
            children: vec![Drive {
                kind: "part".into(),
                start: Some(101 * 2048),
                size: 200 << 20,
                ..Default::default()
            }],
            ..Default::default()
        };
        let layout = partitions::Layout::new(&disk).unwrap();
        let gap = layout.region(1).unwrap();
        for ratio in [0., 0.25, 0.5, 1.] {
            let plan = preview(&layout, 1, "", true, ratio);
            let expected = gap.sized("", true, ratio);
            assert_eq!(gap.sized(&plan.mb, false, -1.), expected);
            assert_eq!(gap.sized(&plan.gb, true, -1.), expected);
        }
        assert_eq!(
            preview(&layout, 1, "", true, 1.).feedback,
            "Kalan ayrılmamış alan: 104,9 MB"
        );
        assert!(preview(&layout, 1, "999", true, -1.).mb.is_empty());
    }

    #[test]
    fn decimal_capacity_uses_turkish_separator() {
        assert_eq!(capacity(250_059_350_016), "250,1 GB");
        assert_eq!(capacity(1_000_000_000_000), "1,00 TB");
        assert_eq!(capacity(512_000_000), "512,0 MB");
    }

    #[test]
    fn partial_log_shows_only_reported_stats() {
        let log = serde_json::from_str(
            r#"{"percentage_used":0,"data_units_written":2000000,"data_units_read":500000}"#,
        )
        .unwrap();
        let stats = endurance(&log);
        assert_eq!(stats.len(), 3);
        assert_eq!(stats[0].value, "%0");
        assert_eq!(stats[1].value, "1,02 TB");
        assert_eq!(stats[2].value, "256,0 GB");
    }
}
