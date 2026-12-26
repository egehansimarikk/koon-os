use serde::Deserialize;
use std::{path::Path, process::Command};

#[derive(serde::Serialize, Deserialize, Debug, Clone, Default, PartialEq, Eq)]
pub struct Drive {
    #[serde(rename = "type")]
    pub kind: String,
    pub fstype: Option<String>,
    pub fsver: Option<String>,
    pub label: Option<String>,
    pub pttype: Option<String>,
    pub parttype: Option<String>,
    pub partuuid: Option<String>,
    pub uuid: Option<String>,
    pub serial: Option<String>,
    #[serde(rename = "log-sec")]
    pub sector: Option<u64>,
    #[serde(default, deserialize_with = "optional_bytes")]
    pub fsused: Option<u64>,
    #[serde(default, deserialize_with = "optional_bytes")]
    pub fssize: Option<u64>,
    pub start: Option<u64>,
    pub partn: Option<u32>,
    #[serde(rename = "disk-seq")]
    pub sequence: Option<u64>,
    pub ro: bool,
    pub mountpoints: Vec<Option<String>>,
    #[serde(default)]
    pub children: Vec<Drive>,
    pub name: String,
    pub kname: Option<String>,
    pub model: Option<String>,
    pub tran: Option<String>,
    #[serde(deserialize_with = "byte_count")]
    pub size: u64,
}

// Some util-linux versions quote byte counts in JSON.
fn byte_count<'de, D: serde::Deserializer<'de>>(input: D) -> Result<u64, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Bytes {
        Number(u64),
        Text(String),
    }
    match Bytes::deserialize(input)? {
        Bytes::Number(n) => Ok(n),
        Bytes::Text(s) => s.parse().map_err(serde::de::Error::custom),
    }
}

fn optional_bytes<'de, D: serde::Deserializer<'de>>(input: D) -> Result<Option<u64>, D::Error> {
    #[derive(Deserialize)]
    struct Count(#[serde(deserialize_with = "byte_count")] u64);
    Ok(Option::<Count>::deserialize(input)?.map(|c| c.0))
}

impl Drive {
    // Filesystem counters can change between discovery and authorization.
    pub fn same_snapshot(&self, other: &Self) -> bool {
        fn stable(mut drive: Drive) -> Drive {
            drive.fsused = None;
            drive.fssize = None;
            drive.children = drive.children.into_iter().map(stable).collect();
            drive
        }
        self.name == other.name && stable(self.clone()) == stable(other.clone())
    }

    pub fn path(&self) -> String {
        format!("/dev/{}", self.name)
    }
    pub fn title(&self) -> &str {
        self.model
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&self.name)
    }
    pub fn bus(&self) -> &str {
        match self.tran.as_deref() {
            Some("nvme") => "NVMe",
            Some("usb") => "USB",
            Some("sata" | "ata") => "SATA",
            Some(other) => other,
            None => "Disk",
        }
    }
}

pub fn discover() -> Result<Vec<Drive>, String> {
    const COLUMNS: &str = "NAME,KNAME,MODEL,TRAN,SIZE,FSTYPE,FSVER,LABEL,MOUNTPOINTS,TYPE,PTTYPE,PARTTYPE,PARTUUID,UUID,SERIAL,START,RO,LOG-SEC,FSUSED,FSSIZE";
    let query = |cols: &str| {
        Command::new("/usr/bin/lsblk")
            .args(["-J", "-b", "-o", cols])
            .output()
            .map_err(|_| "lsblk çalıştırılamadı.")
    };
    let mut output = query(&format!("{COLUMNS},PARTN,DISK-SEQ"))?;
    // Older util-linux releases expose these two values only via sysfs.
    if !output.status.success() {
        output = query(COLUMNS)?;
    }
    if !output.status.success() {
        return Err(format!(
            "Diskler listelenemedi. {}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    let mut disks = devices(&output.stdout)?;
    let swaps =
        std::fs::read_to_string("/proc/swaps").map_err(|_| "Etkin takas alanları okunamadı.")?;
    let mounts =
        std::fs::read_to_string("/proc/mounts").map_err(|_| "Bağlı dosya sistemleri okunamadı.")?;
    let root = root_device(&mounts);
    for disk in &mut disks {
        if let Some(name) = &root {
            disk.mark_root(name);
        }
        let base = Path::new("/sys/block").join(&disk.name);
        if disk.sequence.is_none() {
            disk.sequence = std::fs::read_to_string(base.join("diskseq"))
                .ok()
                .and_then(|v| v.trim().parse().ok());
        }
        for p in &mut disk.children {
            if p.kind == "part" && p.partn.is_none() && valid_name(&p.name) {
                p.partn = std::fs::read_to_string(base.join(&p.name).join("partition"))
                    .ok()
                    .and_then(|v| v.trim().parse().ok());
            }
        }
        disk.mark_swap(&swaps);
    }
    Ok(disks)
}

// Btrfs subvolumes can have a different mount device number from the
// underlying block device. Resolve the mount source, including mapper links.
fn root_device(mounts: &str) -> Option<String> {
    let source = mounts.lines().find_map(|line| {
        let mut fields = line.split_whitespace();
        let source = fields.next()?;
        (fields.next()? == "/" && source.starts_with("/dev/")).then_some(source)
    })?;
    let path = std::fs::canonicalize(source).unwrap_or_else(|_| source.into());
    path.strip_prefix("/dev/").ok()?.to_str().map(str::to_owned)
}

fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

fn devices(data: &[u8]) -> Result<Vec<Drive>, String> {
    #[derive(Deserialize)]
    struct List {
        blockdevices: Vec<Drive>,
    }
    let list: List = serde_json::from_slice(data).map_err(|_| "lsblk çıktısı okunamadı.")?;
    Ok(list
        .blockdevices
        .into_iter()
        .filter(|d| {
            d.kind == "disk"
                && valid_name(&d.name)
                && !["loop", "ram", "zram", "sr", "dm-"]
                    .iter()
                    .any(|prefix| d.name.starts_with(prefix))
        })
        .collect())
}

impl Drive {
    fn mark_root(&mut self, name: &str) {
        if self.kname.as_deref().unwrap_or(&self.name) == name && !self.mounts().any(|m| m == "/") {
            self.mountpoints.push(Some("/".into()));
        }
        for child in &mut self.children {
            child.mark_root(name);
        }
    }

    // lsblk reports active swap partitions as [SWAP], but not swap files.
    fn mark_swap(&mut self, swaps: &str) {
        for line in swaps.lines().skip(1) {
            let mut fields = line.split_whitespace();
            let Some(path) = fields.next() else { continue };
            let path = path.replace(r"\040", " ").replace(r"\134", "\\");
            let active = match fields.next() {
                Some("file") => self.mounts().any(|m| Path::new(&path).starts_with(m)),
                Some("partition") => path == self.path(),
                _ => false,
            };
            if active && !self.mounts().any(|m| m == "[SWAP]") {
                self.mountpoints.push(Some("[SWAP]".into()));
                break;
            }
        }
        for child in &mut self.children {
            child.mark_swap(swaps);
        }
    }

    pub fn mounts(&self) -> impl Iterator<Item = &str> {
        self.mountpoints
            .iter()
            .flatten()
            .map(String::as_str)
            .filter(|s| !s.is_empty())
    }
    pub fn mounted(&self) -> bool {
        self.mounts().next().is_some()
    }
    pub fn system(&self) -> bool {
        self.mounts()
            .any(|m| matches!(m, "/" | "/boot" | "/boot/efi" | "/efi" | "[SWAP]"))
            || self.children.iter().any(Self::system)
    }
    fn hosts_home(&self) -> bool {
        self.mounts().any(|m| m == "/home") || self.children.iter().any(Self::hosts_home)
    }
    pub fn partitions(&self) -> impl Iterator<Item = &Self> {
        self.children.iter().filter(|p| p.kind == "part")
    }
    pub fn badge(&self) -> &str {
        match (self.fstype.as_deref(), self.fsver.as_deref()) {
            (Some("vfat"), Some("FAT32")) => "fat32",
            (Some(fs), _) => fs,
            _ => "—",
        }
    }
    pub fn idle(&self) -> bool {
        !self.mounted()
            && self
                .children
                .iter()
                .all(|p| p.kind == "part" && p.children.is_empty() && !p.mounted())
    }
    pub fn writable(&self) -> bool {
        !self.ro
            && self.sequence.is_some()
            && !self.system()
            && !self.hosts_home()
            && !self.mounted()
            && self.fstype.is_none()
    }
    pub fn simple_table(&self) -> bool {
        match self.pttype.as_deref() {
            Some("gpt") => true,
            Some("dos") => self.partitions().all(|p| {
                matches!(p.partn, Some(1..=4))
                    && !matches!(
                        p.parttype.as_deref(),
                        None | Some("0x5" | "0x05" | "0xf" | "0x0f" | "0x85")
                    )
            }),
            _ => false,
        }
    }
    pub fn can_create(&self) -> bool {
        self.can_create_with_count(self.children.len())
    }
    pub fn can_create_with_count(&self, count: usize) -> bool {
        self.writable()
            && self.idle()
            && self.simple_table()
            && (self.pttype.as_deref() != Some("dos") || count < 4)
    }
    pub fn valid_child(&self, p: &Self) -> bool {
        let sep = if self.name.ends_with(|c: char| c.is_ascii_digit()) {
            "p"
        } else {
            ""
        };
        p.kind == "part"
            && p.partn
                .is_some_and(|n| n > 0 && p.name == format!("{}{sep}{n}", self.name))
    }
    pub fn can_mount(&self, p: &Self) -> bool {
        self.valid_child(p)
            && !p.system()
            && !p.hosts_home()
            && p.children.is_empty()
            && (p.mounted() || !matches!(p.fstype.as_deref(), None | Some("swap")))
    }
    pub fn can_format(&self, p: &Self) -> bool {
        self.valid_child(p)
            && self.writable()
            && !p.ro
            && !p.mounted()
            && p.children.is_empty()
            && !matches!(
                p.parttype.as_deref(),
                Some("0x5" | "0x05" | "0xf" | "0x0f" | "0x85")
            )
    }
    pub fn can_delete(&self, p: &Self) -> bool {
        self.can_format(p) && self.idle() && self.simple_table()
    }
    pub fn can_eject(&self) -> bool {
        self.tran.as_deref() == Some("usb") && self.idle()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mounted_read_only_and_foreign_targets_are_blocked() {
        let mut d = Drive {
            name: "sda".into(),
            sequence: Some(1),
            tran: Some("usb".into()),
            pttype: Some("gpt".into()),
            ..Default::default()
        };
        let mut p = Drive {
            kind: "part".into(),
            name: "sda1".into(),
            partn: Some(1),
            fstype: Some("ext4".into()),
            ..Default::default()
        };
        d.children.push(p.clone());
        assert!(d.can_create() && d.can_delete(&p) && d.can_format(&p) && d.can_eject());
        p.mountpoints.push(Some("/media/data".into()));
        d.children[0] = p.clone();
        assert!(d.can_mount(&p));
        assert!(!d.can_create() && !d.can_delete(&p) && !d.can_format(&p) && !d.can_eject());
        p.mountpoints.clear();
        d.children[0] = p.clone();
        d.ro = true;
        assert!(!d.can_create() && !d.can_format(&p) && !d.can_delete(&p));
        d.ro = false;
        p.name = "sdb1".into();
        assert!(!d.can_mount(&p) && !d.can_format(&p) && !d.can_delete(&p));
    }

    #[test]
    fn swap_files_protect_the_containing_disk() {
        let mut disk = Drive {
            sequence: Some(5),
            children: vec![Drive {
                mountpoints: vec![Some("/mnt/data set".into())],
                ..Default::default()
            }],
            ..Default::default()
        };
        disk.mark_swap("Filename Type\n/mnt/data\\040set2/swap file");
        assert!(!disk.system());
        disk.mark_swap("Filename Type\n/mnt/data\\040set/swap file");
        assert!(disk.system());
        assert!(!disk.writable());
    }
    #[test]
    fn usage_is_optional_and_does_not_change_device_identity() {
        let mut d = devices(br#"{"blockdevices":[{"name":"sda","size":300,"type":"disk","ro":false,"mountpoints":[null],"children":[{"name":"sda1","size":200,"type":"part","ro":false,"mountpoints":["/data"],"fsused":"12","fssize":180}]}]}"#).unwrap().remove(0);
        assert_eq!(d.children[0].fsused, Some(12));
        assert_eq!(d.children[0].fssize, Some(180));
        let before = d.clone();
        d.children[0].fsused = Some(15);
        assert!(d.same_snapshot(&before));
        d.children[0].mountpoints.clear();
        assert!(!d.same_snapshot(&before));
    }

    #[test]
    fn partition_fields_and_nested_system_mounts() {
        let json = r#"{"blockdevices":[{"name":"nvme0n1","size":"4000000000","type":"disk","ro":false,"disk-seq":42,"mountpoints":[null],"pttype":"gpt","children":[
        {"name":"nvme0n1p1","size":2000000000,"type":"part","partn":1,"ro":false,"mountpoints":[null],"fstype":"vfat","fsver":"FAT32","label":"DATA"},
        {"name":"nvme0n1p2","size":1000000000,"type":"part","partn":2,"ro":false,"mountpoints":[],"children":[{"name":"vg-data","size":900000000,"type":"lvm","ro":false,"mountpoints":["/data",null,"TARGET"]}]}]}]}"#;
        for mount in [
            "/",
            "/boot",
            "/boot/efi",
            "/efi",
            "/home",
            "[SWAP]",
            "/home2",
        ] {
            let list = devices(json.replace("TARGET", mount).as_bytes()).unwrap();
            let d = &list[0];
            assert_eq!(d.partitions().count(), 2);
            let p = &d.children[0];
            assert_eq!(p.badge(), "fat32");
            assert_eq!(p.label.as_deref(), Some("DATA"));
            assert_eq!(p.size, 2_000_000_000);
            assert!(d.can_mount(p));
            assert_eq!(d.system(), !matches!(mount, "/home" | "/home2"));
            assert_eq!(d.can_format(p), mount == "/home2");
            assert!(!d.can_create());
            assert!(!d.can_delete(p));
        }
    }
    #[test]
    fn proc_root_reaches_the_disk_through_a_mapper() {
        let mut disk = Drive {
            children: vec![Drive {
                name: "vg-root".into(),
                kname: Some("dm-98765".into()),
                ..Default::default()
            }],
            ..Default::default()
        };
        let root =
            root_device("/dev/other /data ext4 rw 0 0\n/dev/dm-98765 / btrfs rw,subvol=/root 0 0")
                .unwrap();
        disk.mark_root(&root);
        assert!(disk.system());
        assert_eq!(disk.children[0].mounts().collect::<Vec<_>>(), ["/"]);
    }

    #[test]
    fn filters_virtual_and_invalid_names() {
        let list = devices(
            br#"{"blockdevices":[{"name":"sda","model":null,"ro":false,"mountpoints":[null],"type":"disk","size":1000000000000,"tran":"usb"},
        {"name":"zram0","ro":false,"mountpoints":[null],"type":"disk","size":"1000000000"},{"name":"../x","ro":false,"mountpoints":[null],"type":"disk","size":0}]}"#,
        )
        .unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].bus(), "USB");
    }
}
