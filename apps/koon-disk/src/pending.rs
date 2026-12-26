//! In-memory intent only. The helper still validates every individual request.
use crate::{
    capacity,
    disks::Drive,
    helper,
    partitions::{
        Extent, Layout, Request,
        resize::{Bounds, ResizePartition},
    },
};
use std::collections::VecDeque;

#[expect(
    clippy::enum_variant_names,
    reason = "Keep explicit partition action names consistent with ResizePartition"
)]
pub enum PendingOperation {
    CreatePartition(Request),
    FormatPartition(Request),
    DeletePartition(Request),
    ResizePartition(ResizePartition),
}

pub struct Entry {
    pub disk: Drive,
    op: PendingOperation,
    pub summary: String,
    pub title: &'static str,
}

impl Entry {
    pub fn new(disk: Drive, req: Request, size: &str) -> Result<Self, String> {
        use PendingOperation::*;
        if req.confirmation != req.target {
            return Err("Aygıt adı eşleşmiyor.".into());
        }
        let invalid = "Geçersiz bölüm veya boyut.";
        let bytes = |n: u64| capacity(n.into());
        let (op, title, summary) = if req.action == "create" && req.target == disk.name {
            let gap = req.allocation.ok_or(invalid)?;
            let summary = format!(
                "{} üzerinde {} yeni {} bölümü oluşturulacak (başlangıç: {})",
                disk.path(),
                bytes(gap.len),
                req.filesystem,
                bytes(gap.start)
            );
            (CreatePartition(req), "Bölüm oluşturma", summary)
        } else {
            let p = disk
                .partitions()
                .find(|p| p.name == req.target)
                .ok_or(invalid)?;
            let path = p.path();
            let fs = p.badge();
            let old = bytes(p.size);
            match req.action.as_str() {
                "delete" => (
                    DeletePartition(req),
                    "Bölüm silme",
                    format!("{path} ({fs}, {old}) bölümü silinecek"),
                ),
                "format" => {
                    let summary = format!(
                        "{path} ({fs}, {old}) bölümü {} olarak biçimlendirilecek",
                        req.filesystem
                    );
                    (FormatPartition(req), "Biçimlendirme", summary)
                }
                "resize" => {
                    let start = p.start.and_then(|n| n.checked_mul(512)).ok_or(invalid)?;
                    let extent = Extent {
                        start,
                        len: u64::MAX,
                    }
                    .sized(size, false, -1.)
                    .filter(|e| e.len != p.size)
                    .ok_or(invalid)?;
                    let verb = if extent.len < p.size {
                        "küçültülecek"
                    } else {
                        "büyütülecek"
                    };
                    let (old, new) = if old == bytes(extent.len) {
                        (
                            Extent { start, len: p.size }.label().into(),
                            extent.label().into(),
                        )
                    } else {
                        (old, bytes(extent.len))
                    };
                    (
                        ResizePartition(crate::partitions::resize::ResizePartition {
                            target: req.target,
                            confirmation: req.confirmation,
                            extent,
                        }),
                        "Yeniden boyutlandırma",
                        format!("{path} ({fs}) bölümü {old} → {new} olarak {verb}"),
                    )
                }
                _ => return Err(invalid.into()),
            }
        };
        Ok(Self {
            disk,
            op,
            title,
            summary,
        })
    }

    // A path can be reused after a delete and create in the same batch.
    // Keep the original snapshot for changed targets so helper verification fails closed.
    fn target_unchanged(&self, after: &Drive) -> bool {
        use PendingOperation::*;
        let name = match &self.op {
            CreatePartition(_) => return true, // The helper checks the exact free byte range.
            DeletePartition(r) | FormatPartition(r) => &r.target,
            ResizePartition(r) => &r.target,
        };
        self.disk
            .partitions()
            .find(|p| p.name == *name)
            .is_some_and(|original| after.partitions().any(|p| original.same_snapshot(p)))
    }

    // Accept only the specific delta just authorized. In particular, never replace
    // another queued target with whichever device now occupies the same path.
    fn matches_result(&self, after: &Drive) -> bool {
        use PendingOperation::*;
        let mut expected = self.disk.clone();
        match &self.op {
            DeletePartition(r) => expected.children.retain(|p| p.name != r.target),
            ResizePartition(r) => {
                let Some(p) = expected.children.iter_mut().find(|p| p.name == r.target) else {
                    return false;
                };
                p.size = r.extent.len;
            }
            FormatPartition(r) => {
                let Some(p) = expected.children.iter_mut().find(|p| p.name == r.target) else {
                    return false;
                };
                let Some(new) = after
                    .partitions()
                    .find(|n| n.name == r.target && n.badge().eq_ignore_ascii_case(&r.filesystem))
                else {
                    return false;
                };
                p.fstype.clone_from(&new.fstype);
                p.fsver.clone_from(&new.fsver);
                p.label.clone_from(&new.label);
                p.uuid.clone_from(&new.uuid);
            }
            CreatePartition(r) => {
                let Some(gap) = r.allocation else {
                    return false;
                };
                let Some((index, new)) = after
                    .children
                    .iter()
                    .enumerate()
                    .find(|(_, p)| !expected.children.iter().any(|old| old.name == p.name))
                else {
                    return false;
                };
                if index > expected.children.len()
                    || new.kind != "part"
                    || new.start != Some(gap.start / 512)
                    || new.size != gap.len
                    || !new.badge().eq_ignore_ascii_case(&r.filesystem)
                    || !after.idle()
                {
                    return false;
                }
                expected.children.insert(index, new.clone());
            }
        }
        expected.same_snapshot(after)
    }

    pub fn execute(&self, stage: impl FnMut(String)) -> Result<(), String> {
        use PendingOperation::*;
        match &self.op {
            ResizePartition(r) => helper::resize(self.disk.clone(), r.clone(), stage),
            CreatePartition(r) | FormatPartition(r) | DeletePartition(r) => {
                helper::write(self.disk.clone(), r.clone(), stage)
            }
        }
    }
}

#[derive(Default)]
pub struct Queue {
    entries: VecDeque<Entry>,
    skipped: usize,
}

// Display-only copy. Never pass this drive to a helper or UDisks.
pub struct Projection {
    pub disk: Drive,
    pub changed: Vec<String>,
    pub stale: bool,
}

impl Projection {
    fn project(&mut self, op: &PendingOperation) -> Option<()> {
        use PendingOperation::*;
        let disk = &mut self.disk;
        let name = match op {
            CreatePartition(r) => {
                let range = r.allocation?;
                if !Layout::new(disk)?
                    .gaps()
                    .any(|g| g.start == range.start && range.len > 0 && range.len <= g.len)
                {
                    return None;
                }
                let number = 1 + disk
                    .partitions()
                    .filter(|p| p.name.starts_with("Yeni "))
                    .count();
                let name = format!("Yeni {number}");
                disk.children.push(Drive {
                    name: name.clone(),
                    kind: "part".into(),
                    start: Some(range.start / 512),
                    size: range.len,
                    fstype: Some(r.filesystem.clone()),
                    label: (!r.label.is_empty()).then(|| r.label.clone()),
                    ..Default::default()
                });
                name
            }
            DeletePartition(r) => {
                let index = disk.children.iter().position(|p| p.name == r.target)?;
                disk.children.remove(index).name
            }
            FormatPartition(r) => {
                let p = disk.children.iter_mut().find(|p| p.name == r.target)?;
                p.fstype = Some(r.filesystem.clone());
                p.fsver = None;
                p.label = (!r.label.is_empty()).then(|| r.label.clone());
                r.target.clone()
            }
            ResizePartition(r) => {
                let p = disk.children.iter_mut().find(|p| p.name == r.target)?;
                if p.start?.checked_mul(512)? != r.extent.start {
                    return None;
                }
                p.size = r.extent.len;
                Layout::new(disk)?;
                r.target.clone()
            }
        };
        self.changed.push(name);
        Some(())
    }

    pub fn can_create(&self, real: &Drive) -> bool {
        !self.stale && real.can_create_with_count(self.disk.children.len())
    }

    // A queued create may have reserved space still reported free by Parted.
    // Never extend the bounds obtained from the real filesystem.
    pub fn limit_resize(&self, mut bounds: Bounds) -> Result<Bounds, String> {
        let current = bounds.current;
        if let Some(distance) = self
            .disk
            .partitions()
            .filter_map(|p| p.start?.checked_mul(512)?.checked_sub(current.start))
            .filter(|&distance| distance > 0)
            .min()
        {
            let mib = 1 << 20;
            bounds.max_bytes = bounds
                .max_bytes
                .min((distance / mib * mib).max(current.len));
        }
        if self.stale || bounds.min_bytes >= bounds.max_bytes {
            return Err("Bekleyen işlemler nedeniyle boyut değiştirilemiyor.".into());
        }
        Ok(bounds)
    }
}

impl Queue {
    pub fn preview(&self, real: &Drive) -> Projection {
        let mut view = Projection {
            disk: real.clone(),
            changed: Vec::new(),
            stale: false,
        };
        for entry in self.entries.iter().filter(|e| e.disk.name == real.name) {
            if !entry.disk.same_snapshot(real) || view.project(&entry.op).is_none() {
                return Projection {
                    disk: real.clone(),
                    changed: Vec::new(),
                    stale: true,
                };
            }
        }
        view
    }

    pub fn enqueue(&mut self, entry: Entry) -> Result<(), String> {
        let mut view = self.preview(&entry.disk);
        let allowed = match &entry.op {
            PendingOperation::CreatePartition(_) => view.can_create(&entry.disk),
            PendingOperation::DeletePartition(r) | PendingOperation::FormatPartition(r) => {
                !view.changed.contains(&r.target)
            }
            PendingOperation::ResizePartition(r) => !view.changed.contains(&r.target),
        };
        if view.stale || !allowed || view.project(&entry.op).is_none() {
            return Err("İşlem önizlemeyle çakışıyor. Bekleyen işlemleri gözden geçirin.".into());
        }
        self.push(entry);
        Ok(())
    }

    pub fn lines(&self) -> Vec<slint::SharedString> {
        self.entries
            .iter()
            .enumerate()
            .map(|(i, e)| {
                let prefix = if i < self.skipped {
                    "Uygulanmadı · "
                } else {
                    ""
                };
                format!("{}. {prefix}{}", i + 1, e.summary).into()
            })
            .collect()
    }
    fn push(&mut self, entry: Entry) {
        self.entries.push_back(entry)
    }
    pub fn undo(&mut self) {
        self.entries.pop_back();
        self.skipped = self.skipped.min(self.entries.len());
    }
    pub fn clear(&mut self) {
        *self = Self::default();
    }
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn apply(
        &mut self,
        mut run: impl FnMut(usize, &Entry) -> Result<Drive, String>,
    ) -> Result<(), String> {
        let total = self.len();
        while let Some(entry) = self.entries.pop_front() {
            // Consume before dispatch, even on IPC loss or a partial write.
            self.skipped = self.len();
            let after = run(total - self.len(), &entry)?;
            if !entry.matches_result(&after) {
                return Err("İşlem sonrası disk düzeni doğrulanamadı. Diski denetleyin.".into());
            }
            for next in &mut self.entries {
                if next.disk.same_snapshot(&entry.disk) && next.target_unchanged(&after) {
                    next.disk = after.clone();
                }
            }
        }
        Ok(())
    }
}

impl Entry {
    // Include initial snapshot check and final discovery in the stage count.
    pub fn steps(&self) -> usize {
        2 + match &self.op {
            PendingOperation::CreatePartition(_) => 3,
            PendingOperation::ResizePartition(r) => self
                .disk
                .partitions()
                .find(|p| p.name == r.target)
                .map_or(0, |p| {
                    crate::partitions::resize::stage_count(p.badge(), r.extent.len < p.size)
                }),
            _ => 1,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIB: u64 = 1 << 20;
    fn fixture() -> Drive {
        Drive {
            name: "sda".into(),
            kind: "disk".into(),
            pttype: Some("dos".into()),
            sequence: Some(1),
            size: MIB + 237_300_000_000,
            children: vec![Drive {
                kind: "part".into(),
                name: "sda3".into(),
                partn: Some(3),
                parttype: Some("0x83".into()),
                start: Some(MIB / 512),
                size: 237_300_000_000,
                fstype: Some("ext4".into()),
                ..Default::default()
            }],
            ..Default::default()
        }
    }

    fn operation(d: &Drive, action: &str, allocation: Option<Extent>) -> Entry {
        let name = if action == "create" { "sda" } else { "sda3" };
        Entry::new(
            d.clone(),
            Request {
                action: action.into(),
                target: name.into(),
                confirmation: name.into(),
                label: "Veri".into(),
                filesystem: "NTFS".into(),
                allocation,
            },
            "120000",
        )
        .unwrap()
    }

    #[test]
    fn shrink_then_create_and_undo_use_the_same_aligned_gap() {
        let d = fixture();
        let mut q = Queue::default();
        assert_eq!(Layout::new(&d).unwrap().free, 0);
        q.enqueue(operation(&d, "resize", None)).unwrap();
        let shrunk = q.preview(&d).disk;
        let layout = Layout::new(&shrunk).unwrap();
        let gap = layout.region(0).unwrap();
        assert_eq!(capacity(shrunk.children[0].size.into()), "120,0 GB");
        assert_eq!(gap.start, MIB + shrunk.children[0].size);
        assert_eq!(capacity(gap.len.into()), "117,3 GB");
        assert_eq!(gap.len, (d.size - gap.start) / MIB * MIB);
        let allocation = gap.sized("50000", false, -1.).unwrap();
        q.enqueue(operation(&d, "create", Some(allocation)))
            .unwrap();
        let created = q.preview(&d).disk;
        assert_eq!(created.children[1].badge(), "NTFS");
        assert_eq!(created.children[1].start, Some(gap.start / 512));
        assert_eq!(
            Layout::new(&created).unwrap().free,
            gap.len - allocation.len
        );
        assert!(
            q.enqueue(operation(&d, "create", Some(allocation)))
                .is_err()
        );
        assert!(q.entries.iter().all(|e| e.disk == d));
        q.undo();
        assert_eq!(q.preview(&d).disk, shrunk);
        q.undo();
        assert_eq!(q.preview(&d).disk, d);
    }

    #[test]
    fn format_updates_label_and_color_only_for_matching_snapshot() {
        let mut d = fixture();
        let mut q = Queue::default();
        q.enqueue(operation(&d, "format", None)).unwrap();
        let view = q.preview(&d);
        let p = &view.disk.children[0];
        assert_eq!(p.badge(), "NTFS");
        assert_eq!(crate::tint(p.badge()), crate::tint("ntfs"));
        assert_eq!(p.label.as_deref(), Some("Veri"));
        assert!(q.enqueue(operation(&d, "delete", None)).is_err());
        d.sequence = Some(2);
        assert!(q.preview(&d).stale);
        assert_eq!(q.preview(&d).disk, d);
        d.name = "sdb".into();
        assert!(q.preview(&d).changed.is_empty());
    }

    #[test]
    fn deleting_merges_both_gaps_and_clear_restores_them() {
        let mut d = fixture();
        d.children[0].start = Some(12 * MIB / 512);
        d.children[0].size = 20 * MIB;
        let mut q = Queue::default();
        assert_eq!(Layout::new(&d).unwrap().gaps().count(), 2);
        q.enqueue(operation(&d, "delete", None)).unwrap();
        let layout = Layout::new(&q.preview(&d).disk).unwrap();
        assert_eq!(layout.segments.len(), 1);
        assert_eq!(layout.free, (d.size - MIB) / MIB * MIB);
        q.enqueue(operation(&d, "create", layout.region(0)))
            .unwrap();
        assert_eq!(Layout::new(&q.preview(&d).disk).unwrap().free, 0);
        q.clear();
        assert_eq!(q.preview(&d).disk, d);
    }

    #[test]
    fn growth_consumes_only_unreserved_space() {
        let mut d = fixture();
        d.children[0].size = 100 * MIB;
        let mut q = Queue::default();
        let layout = Layout::new(&d).unwrap();
        q.enqueue(operation(&d, "resize", None)).unwrap();
        let grown = q.preview(&d).disk;
        assert_eq!(
            Layout::new(&grown).unwrap().free,
            layout.free + 100 * MIB - grown.children[0].size
        );
        q.clear();
        q.enqueue(operation(&d, "create", layout.region(0)))
            .unwrap();
        assert!(q.enqueue(operation(&d, "resize", None)).is_err());
        let bounds = Bounds {
            current: layout.segments[0].range,
            min_bytes: 80 * MIB,
            max_bytes: 150 * MIB,
        };
        assert_eq!(
            q.preview(&d).limit_resize(bounds).unwrap().max_bytes,
            100 * MIB
        );
    }

    fn entry(action: &str, target: &str) -> Entry {
        let disk = Drive {
            name: "test".into(),
            kind: "disk".into(),
            sequence: Some(5),
            children: (1..=3)
                .map(|i| Drive {
                    name: format!("test{i}"),
                    kind: "part".into(),
                    fstype: Some("btrfs".into()),
                    start: Some(i * 500_000_000),
                    size: 237_300_000_000,
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        };
        let req = Request {
            action: action.into(),
            target: target.into(),
            confirmation: target.into(),
            filesystem: "ext4".into(),
            label: String::new(),
            allocation: Some(Extent {
                start: 1 << 20,
                len: 17_300_000_000,
            }),
        };
        Entry::new(disk, req, "220000").unwrap()
    }

    #[test]
    fn turkish_summaries_use_decimal_sizes_and_actual_targets() {
        assert_eq!(
            entry("resize", "test3").summary,
            "/dev/test3 (btrfs) bölümü 237,3 GB → 220,0 GB olarak küçültülecek"
        );
        assert!(
            entry("create", "test")
                .summary
                .starts_with("/dev/test üzerinde 17,3 GB yeni ext4 bölümü oluşturulacak")
        );
        assert_eq!(
            entry("format", "test1").summary,
            "/dev/test1 (btrfs, 237,3 GB) bölümü ext4 olarak biçimlendirilecek"
        );
        assert_eq!(
            entry("delete", "test2").summary,
            "/dev/test2 (btrfs, 237,3 GB) bölümü silinecek"
        );
    }

    fn queued() -> Queue {
        let mut q = Queue::default();
        for name in ["test3", "test1", "test2"] {
            q.push(entry("delete", name));
        }
        q
    }

    #[test]
    fn undo_removes_last_and_clear_is_idempotent() {
        let mut q = queued();
        q.undo();
        assert_eq!(q.len(), 2);
        assert!(q.lines()[1].contains("test1"));
        q.clear();
        q.clear();
        q.undo();
        assert!(q.lines().is_empty());
    }

    fn deleted(e: &Entry) -> Drive {
        let PendingOperation::DeletePartition(req) = &e.op else {
            panic!()
        };
        let mut disk = e.disk.clone();
        disk.children.retain(|p| p.name != req.target);
        disk
    }

    #[test]
    fn fifo_advances_verified_snapshots() {
        let mut q = queued();
        let mut calls = vec![];
        q.apply(|index, e| {
            assert_eq!(e.disk.children.len(), 4 - index);
            calls.push(e.summary.clone());
            Ok(deleted(e))
        })
        .unwrap();
        assert_eq!(
            calls,
            ["test3", "test1", "test2"].map(|name| entry("delete", name).summary)
        );
        assert_eq!(q.len(), 0);
    }

    #[test]
    fn first_failure_preserves_only_unattempted_entries() {
        let mut q = queued();
        let mut calls = 0;
        let error = q
            .apply(|index, e| {
                calls += 1;
                if index == 2 {
                    Err("Yetki bağlantısı kesildi.".into())
                } else {
                    Ok(deleted(e))
                }
            })
            .unwrap_err();
        assert_eq!(error, "Yetki bağlantısı kesildi.");
        assert_eq!(calls, 2);
        assert_eq!(q.len(), 1);
        assert!(q.lines()[0].contains("Uygulanmadı · /dev/test2"));
        q.apply(|_, e| {
            assert!(e.summary.contains("test2"));
            Ok(deleted(e))
        })
        .unwrap();
    }

    #[test]
    fn deleted_target_never_follows_reused_device_name() {
        let mut q = Queue::default();
        q.push(entry("delete", "test1"));
        q.push(entry("format", "test1"));
        let original = entry("format", "test1").disk;
        let result = q.apply(|index, e| {
            if index == 1 {
                return Ok(deleted(e));
            }
            assert!(e.disk.same_snapshot(&original));
            Err("Disk veya bölüm değişti.".into())
        });
        assert_eq!(result.unwrap_err(), "Disk veya bölüm değişti.");
    }

    #[test]
    fn verify_each_kind_of_expected_change() {
        let format = entry("format", "test1");
        let mut disk = format.disk.clone();
        disk.children[0].fstype = Some("ext4".into());
        disk.children[0].uuid = Some("new".into());
        assert!(format.matches_result(&disk));
        disk.children[0].start = Some(1);
        assert!(!format.matches_result(&disk));
        let resize = entry("resize", "test3");
        let mut disk = resize.disk.clone();
        let PendingOperation::ResizePartition(r) = &resize.op else {
            panic!()
        };
        disk.children[2].size = r.extent.len;
        assert!(resize.matches_result(&disk));
        let create = entry("create", "test");
        let mut disk = create.disk.clone();
        disk.children.push(Drive {
            name: "test4".into(),
            kind: "part".into(),
            start: Some(2048),
            size: 17_300_000_000,
            fstype: Some("ext4".into()),
            ..Default::default()
        });
        assert!(create.matches_result(&disk));
        disk.sequence = Some(6);
        assert!(!create.matches_result(&disk));
    }

    #[test]
    fn unexpected_sibling_change_stops_before_next_dispatch() {
        let mut q = queued();
        assert!(
            q.apply(|_, e| {
                let mut after = deleted(e);
                after.children[0].uuid = Some("different".into());
                Ok(after)
            })
            .is_err()
        );
        assert_eq!(q.len(), 2);
    }
}
