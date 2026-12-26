pub mod resize;
use crate::deps::tool;
use crate::disks::{self, Drive};
use std::process::Command;

const CHANGED: &str = "Disk veya bölüm değişti. İşlem durduruldu.";
const BLOCKED: &str = "Disk korumalı, kullanımda veya işlem desteklenmiyor.";
const MIB: u64 = 1 << 20;
const MIN_GAP: u64 = 4 * MIB;
const MB: u64 = 1_000_000;
const GB: u64 = 1_000_000_000;

#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub action: String,
    pub target: String,
    pub confirmation: String,
    pub filesystem: String,
    pub label: String,
    pub allocation: Option<Extent>,
}

fn run(program: &str, args: &[&str]) -> Result<String, String> {
    let output = Command::new(program)
        .args(args)
        .output()
        .map_err(|e| format!("{program}: {e}"))?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    if output.status.success() {
        return Ok(stdout.into_owned());
    }
    let stderr = String::from_utf8_lossy(&output.stderr);
    let msg = if stderr.trim().is_empty() {
        stdout
    } else {
        stderr
    };
    Err(format!(
        "{} başarısız. {}",
        program,
        msg.trim().chars().take(300).collect::<String>()
    ))
}

fn command_summary(program: &str, output: &str) -> String {
    let line = output
        .lines()
        .rev()
        .map(str::trim)
        .find(|v| !v.is_empty())
        .unwrap_or("Tamamlandı");
    let text: String = line.chars().filter(|c| !c.is_control()).take(160).collect();
    format!("✓ {program} · {text}")
}

struct Format<'a> {
    program: String,
    hint: &'static str,
    args: Vec<&'a str>,
}
impl<'a> Format<'a> {
    fn new(fs: &str, label: &'a str) -> Result<Self, String> {
        let (name, hint, mut args, flag, max) = match fs {
            "ext4" => ("mkfs.ext4", "ext4", vec!["-F"], "-L", 16),
            // Parted uses the same Microsoft data partition type for NTFS and exFAT.
            "exFAT" => ("mkfs.exfat", "ntfs", vec![], "-L", 11),
            "FAT32" => ("mkfs.vfat", "fat32", vec!["-F", "32"], "-n", 11),
            "NTFS" => ("mkfs.ntfs", "ntfs", vec!["-Q"], "-L", 32),
            "Btrfs" => ("mkfs.btrfs", "btrfs", vec!["-f"], "-L", 255),
            _ => return Err("Geçersiz dosya sistemi.".into()),
        };
        let len = if matches!(fs, "NTFS" | "exFAT") {
            label.encode_utf16().count()
        } else {
            label.len()
        };
        if len > max
            || label.chars().any(char::is_control)
            || label.contains('/')
            || (matches!(fs, "FAT32" | "exFAT")
                && label.contains(['"', '*', ':', '<', '>', '?', '\\', '|']))
        {
            return Err(format!("{fs} için etiket geçersiz veya çok uzun."));
        }
        if !label.is_empty() {
            args.extend([flag, label])
        }
        Ok(Self {
            program: tool(name)?,
            hint,
            args,
        })
    }
    fn apply(&self, disk: &Drive, p: &Drive) -> Result<String, String> {
        if !disk.can_format(p) {
            return Err(BLOCKED.into());
        }
        let path = p.path();
        let mut args = self.args.clone();
        args.push(&path);
        verify(disk)?;
        run(&self.program, &args).map(|out| command_summary(&self.program, &out))
    }
}

pub fn verify(disk: &Drive) -> Result<(), String> {
    if disks::discover()?.iter().any(|d| d.same_snapshot(disk)) {
        Ok(())
    } else {
        Err(CHANGED.into())
    }
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Extent {
    pub start: u64,
    pub len: u64,
}

pub struct Segment {
    pub part: Option<usize>,
    pub range: Extent,
}

impl Segment {
    pub fn proportions(&self, capacity: u64) -> (f32, f32) {
        let fraction = |bytes| (bytes as f64 / capacity.max(1) as f64) as f32;
        (fraction(self.range.start), fraction(self.range.len))
    }
}

#[derive(Default)]
pub struct Layout {
    pub segments: Vec<Segment>,
    pub free: u64,
}

impl Layout {
    pub fn new(disk: &Drive) -> Option<Self> {
        let mut layout = Self::default();
        if disk.size == 0 || disk.fstype.is_some() || disk.children.iter().any(|p| p.kind != "part")
        {
            return None;
        }
        let mut parts = disk.partitions().enumerate().collect::<Vec<_>>();
        parts.sort_by_key(|(_, p)| p.start);
        // START is in kernel sectors (512 bytes), including on 4Kn disks.
        // Leave space for the protective MBR, GPT headers and standard entry arrays.
        let sector = disk.sector.unwrap_or(512).max(512);
        let (mut cursor, limit) = match disk.pttype.as_deref() {
            Some("gpt") => {
                let backup = sector.checked_add(16384u64.checked_next_multiple_of(sector)?)?;
                (backup.checked_add(sector)?, disk.size.checked_sub(backup)?)
            }
            Some("dos") => (sector, disk.size),
            _ => (0, disk.size),
        };
        for (index, p) in parts {
            let start = p.start?.checked_mul(512)?;
            if start < cursor || p.size == 0 {
                return None;
            }
            layout.gap(cursor, start)?;
            cursor = start.checked_add(p.size)?;
            if cursor > limit {
                return None;
            }
            layout.segments.push(Segment {
                part: Some(index),
                range: Extent { start, len: p.size },
            });
        }
        layout.gap(cursor, limit)?;
        Some(layout)
    }

    // Only show space that can hold whole, aligned MiB. Alignment padding
    // stays visible as the background track and is never offered for creation.
    fn gap(&mut self, from: u64, to: u64) -> Option<()> {
        let start = from.checked_next_multiple_of(MIB)?.max(MIB);
        let len = to.saturating_sub(start) / MIB * MIB;
        if len >= MIN_GAP {
            self.segments.push(Segment {
                part: None,
                range: Extent { start, len },
            });
            self.free += len;
        }
        Some(())
    }

    // Dialog indices count only usable gaps, in physical disk order.
    pub fn gaps(&self) -> impl Iterator<Item = Extent> + '_ {
        self.segments
            .iter()
            .filter(|s| s.part.is_none())
            .map(|s| s.range)
    }

    pub fn region(&self, index: i32) -> Option<Extent> {
        self.gaps().nth(usize::try_from(index).ok()?)
    }

    pub fn largest_gap(&self) -> Option<usize> {
        self.gaps()
            .enumerate()
            .max_by_key(|(_, gap)| gap.len)
            .map(|(i, _)| i)
    }
}

impl Extent {
    pub fn use_gb(self) -> bool {
        self.len >= GB
    }

    // Preserve every byte so the displayed maximum also parses back exactly.
    pub fn decimal(self, gb: bool) -> String {
        let unit = if gb { GB } else { MB };
        let digits = unit.ilog10() as usize;
        format!("{},{:0digits$}", self.len / unit, self.len % unit)
            .trim_end_matches('0')
            .trim_end_matches(',')
            .to_owned()
    }

    pub fn label(self) -> String {
        let gb = self.use_gb();
        format!("{} {}", self.decimal(gb), if gb { "GB" } else { "MB" })
    }

    pub fn choice(self) -> String {
        format!(
            "{}–{} MiB · {}",
            self.start / MIB,
            (self.start + self.len) / MIB,
            self.label()
        )
    }

    pub fn sized(self, text: &str, gb: bool, fraction: f32) -> Option<Self> {
        let len = if (0.0..=1.0).contains(&fraction) {
            ((self.len / MIB) as f64 * fraction as f64).floor().max(1.) as u64 * MIB
        } else {
            let input = text.trim().replace(',', ".");
            if !input.bytes().all(|b| b.is_ascii_digit() || b == b'.') {
                return None;
            }
            let unit = if gb { GB } else { MB };
            let (whole, fraction) = input.split_once('.').unwrap_or((&input, ""));
            let fraction = fraction.trim_end_matches('0');
            let digits = unit.ilog10() as usize;
            if fraction.len() > digits {
                return None;
            }
            let bytes = format!("{whole}{fraction:0<digits$}").parse::<u64>().ok()?;
            if bytes > self.len {
                return None;
            }
            bytes / MIB * MIB
        };
        (len > 0 && len <= self.len).then_some(Self { len, ..self })
    }
}

// Parted reports inclusive byte endpoints. Never substitute another gap.
fn extent(output: &str, requested: Extent) -> Result<(u64, u64), String> {
    let bytes = |s: &str| s.strip_suffix('B')?.parse::<u64>().ok();
    let start = requested.start;
    let end = start.checked_add(requested.len).ok_or(CHANGED)?;
    if start < MIB || requested.len == 0 || !start.is_multiple_of(MIB) || !end.is_multiple_of(MIB) {
        return Err(CHANGED.into());
    }
    for line in output.lines() {
        let Some(row) = line.strip_suffix(":free;") else {
            continue;
        };
        let cols = row.split(':').collect::<Vec<_>>();
        if let [number, from, to, len] = cols.as_slice()
            && number.parse::<u32>().is_ok()
            && let (Some(from), Some(to), Some(len)) = (bytes(from), bytes(to), bytes(len))
            && to.checked_sub(from).and_then(|n| n.checked_add(1)) == Some(len)
            && from <= start
            && end - 1 <= to
        {
            return Ok((start, end - 1));
        }
    }
    Err("Seçilen boş alan doğrulanamadı. Diski yeniden tarayın.".into())
}

fn created<'a>(before: &Drive, after: &'a Drive, start: u64, end: u64) -> Option<&'a Drive> {
    let p = after
        .children
        .iter()
        .find(|p| !before.children.iter().any(|old| old.name == p.name))?;
    let mut previous = after.clone();
    previous.children.retain(|item| item.name != p.name);
    (after.children.len() == before.children.len() + 1
        && previous.same_snapshot(before)
        && after.idle()
        && after.can_format(p)
        && p.start == Some(start / 512)
        && p.size == end - start + 1
        && p.fstype.is_none()
        && p.pttype.is_none())
    .then_some(p)
}

fn create(disk: &Drive, req: &Request, stage: &mut impl FnMut(&str)) -> Result<(), String> {
    let allocation = req.allocation.ok_or(CHANGED)?;
    let format = Format::new(&req.filesystem, &req.label)?;
    let parted = tool("parted")?;
    let path = disk.path();
    let layout = run(&parted, &["-m", "-s", &path, "unit", "B", "print", "free"])?;
    let (start, end) = extent(&layout, allocation)?;
    verify(disk)?;
    stage("Bölüm tablosu güncelleniyor…");
    let output = run(
        &parted,
        &[
            "-s",
            &path,
            "unit",
            "B",
            "mkpart",
            "primary",
            format.hint,
            &format!("{start}B"),
            &format!("{end}B"),
        ],
    )?;
    stage(&command_summary("parted", &output));
    // Never guess the new partition number. Wait for kernel and udev metadata.
    stage("Yeni bölüm doğrulanıyor…");
    settle();
    let result = (|| {
        let list = disks::discover()?;
        let after = list.iter().find(|d| d.name == disk.name).ok_or(CHANGED)?;
        let new = created(disk, after, start, end).ok_or("Yeni bölüm doğrulanamadı.")?;
        stage("Dosya sistemi oluşturuluyor…");
        format.apply(after, new).map(|line| stage(&line))
    })();
    result.map_err(|e| format!("Bölüm oluşturuldu ancak biçimlendirme tamamlanamadı. {e}"))
}

pub fn settle() {
    let _ = run("/usr/bin/udevadm", &["settle", "--timeout=5"]);
}

pub fn udisks(disk: &Drive, req: &Request) -> Result<(), String> {
    verify(disk)?;
    let (verb, path) = match req.action.as_str() {
        "eject" if disk.can_eject() && req.target == disk.name => ("power-off", disk.path()),
        "mount" => {
            let p = disk
                .partitions()
                .find(|p| p.name == req.target && disk.can_mount(p))
                .ok_or(BLOCKED)?;
            (if p.mounted() { "unmount" } else { "mount" }, p.path())
        }
        _ => return Err(BLOCKED.into()),
    };
    run(&tool("udisksctl")?, &[verb, "-b", &path]).map(|_| ())
}

pub fn execute(disk: &Drive, req: &Request, mut stage: impl FnMut(&str)) -> Result<(), String> {
    let action = req.action.as_str();
    if !matches!(action, "create" | "format" | "delete") {
        return Err(BLOCKED.into());
    }
    if req.confirmation != req.target {
        return Err("Aygıt adı eşleşmiyor.".into());
    }
    verify(disk)?;
    if action == "create" && disk.can_create() && req.target == disk.name {
        return create(disk, req, &mut stage);
    }
    let p = disk
        .partitions()
        .find(|p| p.name == req.target)
        .ok_or(CHANGED)?;
    match action {
        "delete" if disk.can_delete(p) => {
            let number = p.partn.ok_or(BLOCKED)?.to_string();
            stage("Bölüm tablosu güncelleniyor…");
            let output = run(&tool("parted")?, &["-s", &disk.path(), "rm", &number])?;
            stage(&command_summary("parted", &output));
        }
        "format" if disk.can_format(p) => {
            stage("Dosya sistemi oluşturuluyor…");
            stage(&Format::new(&req.filesystem, &req.label)?.apply(disk, p)?)
        }
        _ => return Err(BLOCKED.into()),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn writes_require_exact_confirmation_before_discovery() {
        for action in ["create", "delete", "format"] {
            let request = Request {
                action: action.into(),
                target: "sda1".into(),
                confirmation: "sda".into(),
                filesystem: "ext4".into(),
                label: String::new(),
                allocation: None,
            };
            assert_eq!(
                execute(&Drive::default(), &request, |_| {}).unwrap_err(),
                "Aygıt adı eşleşmiyor."
            );
        }
    }

    fn part(start: u64, len: u64) -> Drive {
        Drive {
            kind: "part".into(),
            start: Some(start * MIB / 512),
            size: len * MIB,
            ..Default::default()
        }
    }

    #[test]
    fn mbr_alignment_padding_and_full_disks_have_no_choices() {
        let mut disk = Drive {
            size: 32 * MIB,
            pttype: Some("dos".into()),
            ..Default::default()
        };
        for parts in [
            vec![part(1, 31)],
            vec![part(2, 30)],
            vec![part(2, 10), part(15, 14)],
        ] {
            disk.children = parts;
            let layout = Layout::new(&disk).unwrap();
            assert_eq!(layout.free, 0);
            assert_eq!(layout.largest_gap(), None);
            assert_eq!(layout.region(0), None);
            assert!(layout.segments.iter().all(|s| s.part.is_some()));
        }
    }

    #[test]
    fn largest_gap_uses_picker_order_after_filtering() {
        let disk = Drive {
            size: 40 * MIB,
            pttype: Some("dos".into()),
            children: vec![part(30, 5), part(2, 4), part(10, 3)],
            ..Default::default()
        };
        let layout = Layout::new(&disk).unwrap();
        assert_eq!(layout.free, 26 * MIB);
        assert_eq!(layout.largest_gap(), Some(1));
        assert_eq!(layout.region(0).unwrap().choice(), "6–10 MiB · 4,194304 MB");
        assert_eq!(
            layout.region(1),
            Some(Extent {
                start: 13 * MIB,
                len: 17 * MIB
            })
        );
        assert_eq!(layout.region(2).unwrap().start, 35 * MIB);
        assert_eq!(layout.region(3), None);
    }

    #[test]
    fn gaps_are_physical_contiguous_and_exclude_gpt_padding() {
        let mut disk = Drive {
            size: 21 * MIB,
            pttype: Some("gpt".into()),
            sector: Some(4096),
            children: vec![part(12, 8), part(5, 3)],
            ..Default::default()
        };
        let layout = Layout::new(&disk).unwrap();
        assert_eq!(layout.free, 8 * MIB);
        assert_eq!(
            layout.region(0),
            Some(Extent {
                start: MIB,
                len: 4 * MIB
            })
        );
        assert_eq!(
            layout.region(1),
            Some(Extent {
                start: 8 * MIB,
                len: 4 * MIB
            })
        );
        assert_eq!(layout.region(2), None);
        assert_eq!(layout.segments[1].part, Some(1));
        disk.children = vec![part(1, 19)];
        assert_eq!(Layout::new(&disk).unwrap().free, 0);
        disk.children.clear();
        assert_eq!(Layout::new(&disk).unwrap().free, 19 * MIB);
    }

    #[test]
    fn proportions_use_disk_capacity_including_alignment_padding() {
        let disk = Drive {
            size: 16 * MIB,
            children: vec![part(5, 7)],
            ..Default::default()
        };
        let layout = Layout::new(&disk).unwrap();
        let fractions = layout
            .segments
            .iter()
            .map(|s| s.proportions(disk.size))
            .collect::<Vec<_>>();
        assert_eq!(fractions, [(0.0625, 0.25), (0.3125, 0.4375), (0.75, 0.25)]);
    }

    #[test]
    fn ambiguous_layouts_do_not_offer_free_space() {
        let mut disk = Drive {
            size: 16 * MIB,
            ..Default::default()
        };
        for children in [
            vec![part(1, 8), part(7, 2)],
            vec![part(12, 5)],
            vec![Drive {
                start: None,
                ..part(1, 2)
            }],
        ] {
            disk.children = children;
            assert!(Layout::new(&disk).is_none());
        }
        disk.children.clear();
        disk.fstype = Some("ext4".into());
        assert!(Layout::new(&disk).is_none());
    }

    #[test]
    fn allocation_is_aligned_and_contiguous() {
        let print = "BYT;\n1:17408B:2097151B:2079744B:free;\n1:2097152B:4194303B:2097152B:ext4::;\n2:4194304B:10485759B:6291456B:free;";
        let gap = Extent {
            start: 4 * MIB,
            len: 6 * MIB,
        };
        assert_eq!(extent(print, gap).unwrap(), (4 * MIB, 10 * MIB - 1));
        let small = gap.sized("0,005", true, -1.).unwrap();
        assert_eq!(extent(print, small).unwrap(), (4 * MIB, 8 * MIB - 1));
        assert_eq!(gap.sized("5", false, -1.), Some(small));
        assert_eq!(gap.sized("", true, 0.5).unwrap().len, 3 * MIB);
        assert_eq!(gap.sized("", true, 1.), Some(gap));
        for size in ["", "0", "-1", "NaN", "1", "abc"] {
            assert!(gap.sized(size, true, -1.).is_none())
        }
        assert!(
            extent(
                print,
                Extent {
                    start: MIB,
                    len: 2 * MIB
                }
            )
            .is_err()
        );
        assert_eq!(
            extent(
                print,
                Extent {
                    start: MIB,
                    len: MIB
                }
            )
            .unwrap(),
            (MIB, 2 * MIB - 1)
        );
        assert!(extent("1:0B:1024B:1025B:free;", gap).is_err());
    }
    #[test]
    fn only_format_a_verified_new_partition() {
        let d = Drive {
            name: "sdb".into(),
            sequence: Some(4),
            pttype: Some("gpt".into()),
            ..Default::default()
        };
        let mut after = d.clone();
        after.children.push(Drive {
            name: "sdb3".into(),
            partn: Some(3),
            kind: "part".into(),
            start: Some(2048),
            size: MIB,
            ..Default::default()
        });
        let valid = |a: &Drive| created(&d, a, MIB, 2 * MIB - 1).is_some();
        assert!(valid(&after));
        after.sequence = Some(5);
        assert!(!valid(&after));
        after.sequence = d.sequence;
        after.children[0].mountpoints.push(Some("/media".into()));
        assert!(!valid(&after));
        after.children[0].mountpoints.clear();
        after.children[0].start = Some(0);
        assert!(!valid(&after));
    }
}
