//! Only the authenticated helper probes filesystems and executes these plans.
use super::{BLOCKED, CHANGED, Drive, Extent, Layout, MIB, settle, tool, verify};
use serde::{Deserialize, Serialize};
use std::{
    io::Write,
    os::unix::fs::OpenOptionsExt,
    process::{Command, Stdio},
};

#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ResizePartition {
    pub target: String,
    pub confirmation: String,
    pub extent: Extent,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Bounds {
    pub min_bytes: u64,
    pub max_bytes: u64,
    pub current: Extent,
}

pub fn eligible(d: &Drive, p: &Drive) -> Result<(), String> {
    if d.system() {
        return Err("Sistem veya önyükleme diski korumalı.".into());
    }
    if d.children
        .iter()
        .any(|c| c.kind != "part" || !c.children.is_empty())
    {
        return Err("Diskte katmanlı aygıtlar var.".into());
    }
    if !d.idle() {
        return Err("Önce diskteki tüm bölümleri ayırın.".into());
    }
    if d.ro || p.ro {
        return Err("Disk veya bölüm salt okunur.".into());
    }
    if d.sequence.is_none() {
        return Err("Disk sıra numarası okunamadı.".into());
    }
    if d.fstype.is_some() {
        return Err("Diskin tamamında dosya sistemi algılandı.".into());
    }
    if !d.valid_child(p) {
        return Err("Bölüm adı veya numarası doğrulanamadı.".into());
    }
    if !d.simple_table() {
        return Err("Yalnızca GPT ve basit MBR tabloları desteklenir.".into());
    }
    if !d.can_delete(p) {
        return Err("Genişletilmiş veya kullanımda olan bölüm değiştirilemez.".into());
    }
    // lsblk can report the parent table type on every partition.
    if p.pttype.is_some() && p.pttype != d.pttype {
        return Err("Bölümün tablo türü diskinkiyle uyuşmuyor.".into());
    }
    if !matches!(d.sector, Some(512 | 4096)) {
        return Err("Mantıksal sektör boyutu 512 veya 4096 bayt olmalı.".into());
    }
    if !matches!(p.badge(), "ext4" | "btrfs" | "ntfs" | "fat32") {
        return Err(format!("Desteklenmeyen dosya sistemi: {}.", p.badge()));
    }
    if Layout::new(d).is_none() {
        return Err("Bölüm başlangıçları ve boyutları doğrulanamadı.".into());
    }
    Ok(())
}

// Match the live on-disk entry to the kernel snapshot. Only the immediately
// adjacent free row counts, including on GPTs with nonstandard entry arrays.
fn geometry(d: &Drive, p: &Drive, table: &str) -> Result<(Extent, u64), String> {
    let start = p.start.and_then(|s| s.checked_mul(512)).ok_or(CHANGED)?;
    let current = Extent { start, len: p.size };
    let end = start.checked_add(p.size).ok_or(CHANGED)?;
    let number = p.partn.ok_or(CHANGED)?.to_string();
    let mut lines = table.lines();
    let row = lines
        .find(|l| l.split(':').next() == Some(&number) && !l.ends_with(":free;"))
        .ok_or(CHANGED)?;
    if !row.starts_with(&format!(
        "{number}:{start}B:{}B:{}B:",
        end.checked_sub(1).ok_or(CHANGED)?,
        p.size
    )) {
        return Err(CHANGED.into());
    }
    let mut limit = end;
    if let Some(free) = lines.next().and_then(|l| l.strip_suffix(":free;")) {
        let bytes = |s: &str| {
            s.strip_suffix('B')
                .and_then(|n| n.parse::<u64>().ok())
                .ok_or(CHANGED)
        };
        let cols = free.split(':').collect::<Vec<_>>();
        let [_, from, to, len] = cols.as_slice() else {
            return Err(CHANGED.into());
        };
        limit = bytes(to)?.checked_add(1).ok_or(CHANGED)?;
        if bytes(from)? != end || end.checked_add(bytes(len)?) != Some(limit) {
            return Err(CHANGED.into());
        }
    }
    let next = d
        .partitions()
        .filter_map(|c| c.start?.checked_mul(512))
        .filter(|&s| s > start)
        .min()
        .unwrap_or(d.size);
    if limit > next {
        return Err(CHANGED.into());
    }
    Ok((current, limit - start))
}

impl Bounds {
    fn new(current: Extent, available: u64, used: u64, floor: u64) -> Result<Self, String> {
        if used > current.len || available < current.len {
            return Err(CHANGED.into());
        }
        let min_bytes = used
            .saturating_add((used / 10).max(64 * MIB))
            .max(floor)
            .checked_next_multiple_of(MIB)
            .ok_or("En küçük bölüm boyutu hesaplanamadı.")?
            .min(current.len);
        let max_bytes = (available / MIB * MIB).max(current.len);
        if min_bytes >= max_bytes {
            return Err(
                "Güvenli alt sınıra ulaşıldı. Bölümün sonunda büyütmek için yeterli boş alan yok."
                    .into(),
            );
        }
        Ok(Self {
            current,
            min_bytes,
            max_bytes,
        })
    }

    pub fn accepts(self, extent: Extent) -> bool {
        extent.start == self.current.start
            && extent.len != self.current.len
            && extent.len.is_multiple_of(MIB)
            && (self.min_bytes..=self.max_bytes).contains(&extent.len)
    }
}

const UNKNOWN: &str = "Dosya sistemi boyutu doğrulanamadı.";
fn field(s: &str, key: &str) -> Result<u64, String> {
    s.lines()
        .find_map(|l| {
            l.trim_start()
                .strip_prefix(key)?
                .split_whitespace()
                .next()?
                .parse()
                .ok()
        })
        .ok_or_else(|| UNKNOWN.into())
}

struct Usage {
    used: u64,
    size: u64,
    floor: u64,
}
fn usage(fs: &str, s: &str) -> Result<Usage, String> {
    let mul = |a: u64, b: u64| a.checked_mul(b).ok_or(UNKNOWN);
    let (used, size, floor) = match fs {
        "ext4" => {
            let blocks = field(s, "Block count:")?;
            let block = field(s, "Block size:")?;
            (
                mul(
                    blocks
                        .checked_sub(field(s, "Free blocks:")?)
                        .ok_or(UNKNOWN)?,
                    block,
                )?,
                mul(blocks, block)?,
                0,
            )
        }
        "ntfs" => {
            let size = field(s, "Current volume size:")?;
            let min =
                field(s, "You might resize at ").or_else(|_| field(s, "You could resize at "))?;
            (min, size, 0)
        }
        "btrfs" => {
            if field(s, "num_devices")? != 1 || field(s, "dev_item.devid")? != 1 {
                return Err("Yalnızca tek aygıtlı Btrfs desteklenir.".into());
            }
            // Allocated chunks include metadata and duplicates. This is a
            // conservative upper bound on actual usage without mounting.
            (
                field(s, "dev_item.bytes_used")?,
                field(s, "dev_item.total_bytes")?,
                256 * MIB,
            )
        }
        "fat32" => {
            let suffix = |key: &str| {
                s.lines()
                    .find_map(|l| l.trim().strip_suffix(key)?.parse::<u64>().ok())
                    .ok_or(UNKNOWN)
            };
            let size = mul(
                suffix(" sectors total")?,
                suffix(" bytes per logical sector")?,
            )?;
            let clusters = s
                .lines()
                .last()
                .and_then(|l| l.strip_suffix(" clusters"))
                .and_then(|l| l.split_whitespace().next_back())
                .and_then(|v| v.split_once('/'))
                .ok_or(UNKNOWN)?;
            let count = |v: &str| v.parse::<u64>().map_err(|_| UNKNOWN);
            let free = count(clusters.1)?
                .checked_sub(count(clusters.0)?)
                .ok_or(UNKNOWN)?;
            (
                size.checked_sub(mul(free, suffix(" bytes per cluster")?)?)
                    .ok_or(UNKNOWN)?,
                size,
                512 * MIB,
            )
        }
        _ => return Err(BLOCKED.into()),
    };
    if size == 0 || used > size {
        return Err(UNKNOWN.into());
    }
    Ok(Usage { used, size, floor })
}

fn command(name: &str, args: &[&str], confirm_shrink: bool) -> Result<String, String> {
    let mut child = Command::new(tool(name)?)
        .args(args)
        .env("LC_ALL", "C")
        .stdin(if confirm_shrink {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    // Script mode refuses shrink. Supply just one answer on a private pipe,
    // never the helper's protocol stdin. Do not retry failed changes.
    if let Some(mut input) = child.stdin.take() {
        let _ = input.write_all(b"Yes\n");
    }
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    if !out.status.success() && !(name == "e2fsck" && out.status.code() == Some(1))
        || (name == "parted" && args.contains(&"print") && !out.stderr.is_empty())
    {
        let msg = if out.stderr.is_empty() {
            &out.stdout
        } else {
            &out.stderr
        };
        return Err(format!(
            "{name} başarısız. {}",
            String::from_utf8_lossy(msg)
                .trim()
                .chars()
                .take(240)
                .collect::<String>()
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

// lsblk only sees mounts in our namespace. Ask the kernel whether the
// partition can be claimed, then release it for the filesystem tool.
fn verify_idle(d: &Drive, p: &Drive) -> Result<(), String> {
    verify(d)?;
    std::fs::File::options()
        .read(true)
        .custom_flags(libc::O_EXCL)
        .open(p.path())
        .map_err(|e| format!("Bölüme özel erişim sağlanamadı. {e}"))?;
    Ok(())
}

fn table(d: &Drive) -> Result<String, String> {
    command(
        "parted",
        &["-m", "-s", &d.path(), "unit", "B", "print", "free"],
        false,
    )
}

fn measure(p: &Drive, after: bool) -> Result<Usage, String> {
    let path = p.path();
    let s = match p.badge() {
        "ext4" => command("dumpe2fs", &["-h", &path], false)?,
        "ntfs" if after => command("ntfsresize", &["-f", "--info", &path], false)?,
        "ntfs" => command("ntfsresize", &["--info", &path], false)?,
        "fat32" => command("fsck.fat", &["-n", "-v", &path], false)?,
        "btrfs" => command("btrfs", &["inspect-internal", "dump-super", &path], false)?,
        _ => return Err(BLOCKED.into()),
    };
    usage(p.badge(), &s).map_err(|e| format!("{} kullanılan alanı okunamadı. {e}", p.badge()))
}

fn partition<'a>(d: &'a Drive, name: &str) -> Result<&'a Drive, String> {
    let p = d.partitions().find(|p| p.name == name).ok_or(CHANGED)?;
    eligible(d, p)?;
    Ok(p)
}

// Verify the partition fatresize actually resolved, including on names
// with a numeric disk suffix. Reject implementations with unknown output.
fn fat_minimum(probe: &str, current: Extent, sector: u64) -> Result<u64, String> {
    let start = current.start / sector;
    let len = current.len / sector;
    let end = start
        .checked_add(len)
        .and_then(|e| e.checked_sub(1))
        .ok_or(CHANGED)?;
    let expected = format!("part(start={start}, end={end}, length={len})");
    if !probe.lines().any(|l| l.trim() == expected)
        || !probe.lines().any(|l| l.trim() == "FAT: fat32")
    {
        return Err("fatresize bölüm konumunu doğrulayamadı.".into());
    }
    field(probe, "Min size:")
}

pub fn bounds(d: &Drive, name: &str) -> Result<Bounds, String> {
    let p = partition(d, name)?;
    verify_idle(d, p)?;
    crate::deps::resize_tools(p.badge())?;
    let (current, available) = geometry(d, p, &table(d)?)?;
    let mut info = measure(p, false)?;
    if p.badge() == "fat32" {
        let probe = command(
            "fatresize",
            &["-i", &p.path(), "-n", &p.partn.ok_or(CHANGED)?.to_string()],
            false,
        )?;
        let sector = d.sector.ok_or(CHANGED)?;
        info.floor = info.floor.max(fat_minimum(&probe, current, sector)?);
    }
    if info.size > current.len {
        return Err("Dosya sistemi bölümden daha büyük görünüyor.".into());
    }
    verify(d)?;
    Bounds::new(current, available, info.used, info.floor)
}

#[derive(Debug, PartialEq)]
enum Step {
    Table,
    CheckExt,
    CheckBtrfs,
    DryNtfs,
    Ext,
    Btrfs,
    Ntfs,
    Fat,
    Validate,
}

pub fn stage_count(fs: &str, shrink: bool) -> usize {
    1 + plan(fs, shrink).map_or(0, |steps| steps.len())
}

fn plan(fs: &str, shrink: bool) -> Result<Vec<Step>, String> {
    use Step::*;
    let mut steps = match fs {
        "ext4" => vec![CheckExt, Ext],
        "btrfs" => vec![CheckBtrfs, Btrfs],
        "ntfs" if shrink => vec![DryNtfs, Ntfs],
        "ntfs" => vec![Ntfs],
        "fat32" => vec![Fat],
        _ => return Err(BLOCKED.into()),
    };
    steps.push(Validate);
    if shrink {
        steps.push(Table)
    } else {
        steps.insert(0, Table)
    }
    Ok(steps)
}

// All substitutions are positional parameters. Propagation is private to this
// short-lived child. Even a failed umount destroys the mount on namespace exit.
const BTRFS_RESIZE: &str = r#"
dir=$("$1" -d /run/koon-disk.XXXXXXXX)
trap '"$2" "$dir"' EXIT
"$3" -i -t btrfs -o nodev,nosuid,noexec,subvolid=5 "$6" "$dir"
trap '"$4" -i "$dir" && "$2" "$dir"' EXIT
"$5" filesystem resize "$7" "$dir"
"$4" -i "$dir"
trap - EXIT
"$2" "$dir"
"#;

fn resize_btrfs(path: &str, size: &str) -> Result<String, String> {
    command(
        "unshare",
        &[
            "--mount",
            "--propagation",
            "private",
            "/bin/sh",
            "-ec",
            BTRFS_RESIZE,
            "koon-disk",
            &tool("mktemp")?,
            &tool("rmdir")?,
            &tool("mount")?,
            &tool("umount")?,
            &tool("btrfs")?,
            path,
            size,
        ],
        false,
    )
}

fn resize_table(d: &Drive, p: &Drive, target: Extent, shrink: bool) -> Result<String, String> {
    let (current, available) = geometry(d, p, &table(d)?)?;
    if current.start != target.start || target.len > available {
        return Err(CHANGED.into());
    }
    let end = target
        .start
        .checked_add(target.len)
        .and_then(|v| v.checked_sub(1))
        .ok_or(CHANGED)?;
    verify_idle(d, p)?;
    command(
        "parted",
        &[
            if shrink { "---pretend-input-tty" } else { "-s" },
            &d.path(),
            "resizepart",
            &p.partn.ok_or(CHANGED)?.to_string(),
            &format!("{end}B"),
        ],
        shrink,
    )
}

pub fn execute(
    d: &Drive,
    req: &ResizePartition,
    mut stage: impl FnMut(&str),
) -> Result<(), String> {
    if req.target != req.confirmation {
        return Err("Aygıt adı eşleşmiyor.".into());
    }
    stage("Boyut sınırları doğrulanıyor…");
    let p = partition(d, &req.target)?;
    let target = req.extent;
    if !bounds(d, &req.target)?.accepts(target) {
        return Err(CHANGED.into());
    }
    let mut after = d.clone();
    after
        .children
        .iter_mut()
        .find(|c| c.name == p.name)
        .ok_or(CHANGED)?
        .size = target.len;
    let path = p.path();
    let bytes = target.len.to_string();
    let shrink = target.len < p.size;
    let mut expected = d;
    run_plan(p.badge(), shrink, |step| {
        use Step::*;
        stage(match step {
            Table => "Bölüm tablosu güncelleniyor…",
            CheckExt | CheckBtrfs | DryNtfs => "Dosya sistemi kontrol ediliyor…",
            Validate => "Yeni boyut doğrulanıyor…",
            _ if shrink => "Dosya sistemi küçültülüyor…",
            _ => "Dosya sistemi büyütülüyor…",
        });
        verify_idle(expected, p)?;
        let mut logged = |name: &str, args: &[&str], confirm| -> Result<(), String> {
            let output = command(name, args, confirm)?;
            stage(&super::command_summary(name, &output));
            Ok(())
        };
        match step {
            Table => {
                if expected.same_snapshot(&after) {
                    return Ok(());
                }
                stage(&super::command_summary(
                    "parted",
                    &resize_table(d, p, target, shrink)?,
                ));
                settle();
                expected = &after;
                verify_idle(expected, p)?;
                geometry(expected, partition(expected, &p.name)?, &table(expected)?)?;
            }
            CheckExt => {
                logged("e2fsck", &["-f", "-p", &path], false)?;
            }
            Ext if shrink => {
                logged(
                    "resize2fs",
                    &[&path, &format!("{}M", target.len / MIB)],
                    false,
                )?;
            }
            Ext => {
                logged("resize2fs", &[&path], false)?;
            }
            CheckBtrfs => {
                logged("btrfs", &["check", "--readonly", &path], false)?;
            }
            Btrfs => stage(&super::command_summary(
                "btrfs",
                &resize_btrfs(&path, if shrink { &bytes } else { "max" })?,
            )),
            DryNtfs => {
                logged(
                    "ntfsresize",
                    &["--no-action", "--size", &bytes, &path],
                    false,
                )?;
            }
            Ntfs if shrink => {
                logged("ntfsresize", &["-f", "--size", &bytes, &path], false)?;
            }
            Ntfs => {
                logged("ntfsresize", &["-f", &path], false)?;
            }
            Fat => {
                // fatresize uses an inclusive end (start + size / sector)
                // and can commit the table itself. Pin the partition number.
                logged(
                    "fatresize",
                    &[
                        "-s",
                        &(target.len - 1).to_string(),
                        &path,
                        "-n",
                        &p.partn.ok_or(CHANGED)?.to_string(),
                    ],
                    false,
                )?;
                settle();
                if shrink && verify(&after).is_ok() {
                    geometry(&after, partition(&after, &p.name)?, &table(&after)?)?;
                    expected = &after;
                }
            }
            Validate => {
                let actual = measure(p, true)?.size;
                stage(&format!("✓ Dosya sistemi boyutu: {} bayt", actual));
                if actual > target.len || target.len - actual > MIB {
                    return Err(UNKNOWN.into());
                }
            }
        }
        Ok(())
    })?;
    verify(&after)
}

fn run_plan(
    fs: &str,
    shrink: bool,
    mut apply: impl FnMut(Step) -> Result<(), String>,
) -> Result<(), String> {
    let mut may_have_written = false;
    for step in plan(fs, shrink)? {
        may_have_written |= !matches!(step, Step::DryNtfs | Step::CheckBtrfs);
        if let Err(e) = apply(step) {
            return Err(if may_have_written {
                format!(
                    "İşlem kısmen uygulanmış olabilir. Yeniden denemeden önce bölümü denetleyin. {e}"
                )
            } else {
                e
            });
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn disk() -> Drive {
        Drive {
            name: "sdb".into(),
            kind: "disk".into(),
            size: 4096 * MIB,
            sequence: Some(1),
            sector: Some(512),
            pttype: Some("gpt".into()),
            children: vec![
                Drive {
                    name: "sdb1".into(),
                    kind: "part".into(),
                    partn: Some(1),
                    start: Some(2048),
                    size: 1024 * MIB,
                    fstype: Some("ext4".into()),
                    ..Default::default()
                },
                Drive {
                    name: "sdb2".into(),
                    kind: "part".into(),
                    partn: Some(2),
                    start: Some(2048 * 2048),
                    size: 512 * MIB,
                    fstype: Some("ntfs".into()),
                    ..Default::default()
                },
            ],
            ..Default::default()
        }
    }
    #[test]
    fn adjacent_gap_only_and_mib_margin() {
        let d = disk();
        let row = "1:1048576B:1074790399B:1073741824B:ext4::;\n";
        let free = "1:1074790400B:2147483647B:1072693248B:free;\n";
        let p = &d.children[0];
        let (current, available) = geometry(&d, p, &format!("{row}{free}2:...\n{free}")).unwrap();
        assert_eq!(available, 2047 * MIB);
        assert_eq!(
            geometry(&d, p, &format!("{row}2:...\n{free}")).unwrap().1,
            p.size
        );
        assert!(
            geometry(
                &d,
                p,
                &format!("{row}{}", free.replace("1074790400", "1074790401"))
            )
            .is_err()
        );
        assert!(geometry(&d, p, &row.replace("1048576", "1048577")).is_err());
        let b = Bounds::new(current, available - 512, 128 * MIB + 1, 0).unwrap();
        assert_eq!((b.min_bytes, b.max_bytes), (193 * MIB, 2046 * MIB));
        assert_eq!(
            Bounds::new(current, available, 800 * MIB, 0)
                .unwrap()
                .min_bytes,
            880 * MIB
        );
        assert!(Bounds::new(current, p.size, p.size, 0).is_err());
        assert!(Bounds::new(current, available, p.size + 1, 0).is_err());
        for len in [b.min_bytes, b.max_bytes] {
            assert!(b.accepts(Extent { len, ..current }));
            assert!(!b.accepts(Extent {
                len,
                start: current.start + 512
            }));
        }
        for len in [
            0,
            b.min_bytes - MIB,
            b.min_bytes + 1,
            p.size,
            b.max_bytes + MIB,
            u64::MAX,
        ] {
            assert!(!b.accepts(Extent { len, ..current }));
        }
    }

    #[test]
    fn inherited_gpt_without_trailing_gap_allows_shrink_only() {
        let mut d = disk();
        d.children[1].start = Some(1025 * 2048);
        let table =
            "1:1048576B:1074790399B:1073741824B:::;\n2:1074790400B:1611661311B:536870912B:::;";
        for fs in ["vfat", "ext4", "btrfs"] {
            let p = &mut d.children[0];
            p.pttype = d.pttype.clone();
            p.fstype = Some(fs.into());
            p.fsver = (fs == "vfat").then(|| "FAT32".into());
            let p = partition(&d, "sdb1").unwrap();
            let (current, available) = geometry(&d, p, table).unwrap();
            let bounds = Bounds::new(current, available, 128 * MIB, 512 * MIB).unwrap();
            assert_eq!(bounds.max_bytes, current.len);
            assert!(bounds.accepts(Extent {
                len: current.len - MIB,
                ..current
            }));
            assert!(!bounds.accepts(Extent {
                len: current.len + MIB,
                ..current
            }));
        }
        d.children[0].pttype = Some("dos".into());
        assert!(partition(&d, "sdb1").unwrap_err().contains("tablo türü"));
    }

    #[test]
    fn offline_usb_installation_allows_each_partition() {
        let mut d = disk();
        d.tran = Some("usb".into());
        d.children[0].parttype = Some("C12A7328-F81F-11D2-BA4B-00A0C93EC93B".into());
        d.children[0].fstype = Some("vfat".into());
        d.children[0].fsver = Some("FAT32".into());
        d.children[1].fstype = Some("ext4".into());
        d.children.push(Drive {
            name: "sdb3".into(),
            kind: "part".into(),
            partn: Some(3),
            start: Some(3072 * 2048),
            size: 1000 * MIB,
            fstype: Some("btrfs".into()),
            label: Some("ko_fedora".into()),
            ..Default::default()
        });
        assert!(!d.system());
        for p in d.partitions() {
            assert_eq!(eligible(&d, p), Ok(()));
            assert_eq!(partition(&d, &p.name), Ok(p));
        }
    }

    #[test]
    fn nvme_protection_follows_active_mounts() {
        let mut d = disk();
        d.name = "nvme0n1".into();
        for p in &mut d.children {
            p.name = format!("nvme0n1p{}", p.partn.unwrap());
        }
        assert!(partition(&d, "nvme0n1p1").is_ok());
        for m in ["/", "/boot", "/efi", "/boot/efi", "[SWAP]"] {
            d.children[1].mountpoints = vec![Some(m.into())];
            assert!(d.system());
            assert!(!d.writable());
            for p in d.partitions() {
                assert_eq!(
                    partition(&d, &p.name).unwrap_err(),
                    "Sistem veya önyükleme diski korumalı."
                );
            }
        }
    }

    #[test]
    fn reject_mounted_and_unsupported_without_system_notice() {
        let mut d = disk();
        for m in ["/media/data", "/home"] {
            d.children[1].mountpoints = vec![Some(m.into())];
            assert_eq!(
                partition(&d, "sdb1").unwrap_err(),
                "Önce diskteki tüm bölümleri ayırın."
            );
        }
        d.children[1].mountpoints.clear();
        d.children[0].fstype = Some("exfat".into());
        assert!(partition(&d, "sdb1").is_err());
        assert!(partition(&d, "sdb3").is_err());
    }

    #[test]
    fn filesystem_precedes_shrink_and_follows_grow() {
        use Step::*;
        for (fs, shrink, grow) in [
            (
                "ext4",
                vec![CheckExt, Ext, Validate, Table],
                vec![Table, CheckExt, Ext, Validate],
            ),
            (
                "btrfs",
                vec![CheckBtrfs, Btrfs, Validate, Table],
                vec![Table, CheckBtrfs, Btrfs, Validate],
            ),
            (
                "ntfs",
                vec![DryNtfs, Ntfs, Validate, Table],
                vec![Table, Ntfs, Validate],
            ),
            (
                "fat32",
                vec![Fat, Validate, Table],
                vec![Table, Fat, Validate],
            ),
        ] {
            assert_eq!(plan(fs, true).unwrap(), shrink);
            assert_eq!(plan(fs, false).unwrap(), grow);
        }
        assert!(plan("exfat", true).is_err());
        assert!(BTRFS_RESIZE.contains("filesystem resize"));
        assert!(BTRFS_RESIZE.contains("trap "));
    }

    #[test]
    fn failures_stop_without_retry_or_truncation() {
        use Step::*;
        for (fs, shrink, fail) in [
            ("ext4", true, Ext),
            ("ntfs", true, DryNtfs),
            ("btrfs", true, Btrfs),
            ("fat32", true, Validate),
            ("ntfs", false, Table),
        ] {
            let mut visited = Vec::new();
            let err = run_plan(fs, shrink, |step| {
                let failed = step == fail;
                visited.push(step);
                if failed { Err("dur".into()) } else { Ok(()) }
            })
            .unwrap_err();
            assert_eq!(visited.last(), Some(&fail));
            assert_eq!(visited.iter().filter(|s| **s == fail).count(), 1);
            if shrink {
                assert!(!visited.contains(&Table))
            }
            assert_eq!(err.contains("kısmen"), fail != DryNtfs);
        }
    }

    #[test]
    fn fatresize_must_resolve_the_right_partition() {
        let output = "part(start=2048, end=4095, length=2048)\nFAT: fat32\nMin size: 524288";
        let current = Extent {
            start: MIB,
            len: MIB,
        };
        assert_eq!(fat_minimum(output, current, 512).unwrap(), MIB / 2);
        assert!(fat_minimum(output, current, 4096).is_err());
        assert!(fat_minimum(&output.replace("2048,", "2049,"), current, 512).is_err());
    }

    #[test]
    fn offline_usage_fixtures_fail_closed() {
        let ext = "Block count: 1024\nFree blocks: 256\nBlock size: 4096";
        assert_eq!(usage("ext4", ext).unwrap().used, 3 * MIB);
        assert!(usage("ext4", &ext.replace("256", "1025")).is_err());
        let b = "num_devices 1\ndev_item.devid 1\ndev_item.total_bytes 536870912\ndev_item.bytes_used 92274688";
        assert_eq!(usage("btrfs", b).unwrap().used, 88 * MIB);
        assert!(usage("btrfs", &b.replace("devices 1", "devices 2")).is_err());
        let ntfs =
            "Current volume size: 536867328 bytes\nYou might resize at 3162112 bytes or 4 MB.";
        assert_eq!(usage("ntfs", ntfs).unwrap().used, 3162112);
        let fat = "  512 bytes per logical sector\n    4096 bytes per cluster\n 1048572 sectors total\nfixture: 0 files, 1/130811 clusters\n";
        assert_eq!(
            usage("fat32", fat).unwrap().used,
            1048572 * 512 - 130810 * 4096
        );
        for fs in ["ext4", "btrfs", "ntfs", "fat32"] {
            assert!(usage(fs, "").is_err());
        }
    }
}
