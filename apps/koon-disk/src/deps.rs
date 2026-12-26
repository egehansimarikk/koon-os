use std::os::unix::fs::PermissionsExt;

const TOOLS: [(&str, &str); 8] = [
    ("smartctl", "smartmontools"),
    ("parted", "parted"),
    ("udisksctl", "udisks2"),
    ("mkfs.ext4", "e2fsprogs"),
    ("mkfs.exfat", "exfatprogs"),
    ("mkfs.vfat", "dosfstools"),
    ("mkfs.ntfs", "ntfs-3g"),
    ("mkfs.btrfs", "btrfs-progs"),
];

// The privileged helper must never resolve tools via a caller-controlled PATH.
pub fn tool(name: &str) -> Result<String, String> {
    ["/usr/sbin", "/usr/bin", "/sbin", "/bin"]
        .iter()
        .map(|dir| format!("{dir}/{name}"))
        .find(|p| {
            std::fs::metadata(p).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
        })
        .ok_or_else(|| format!("{name} bulunamadı."))
}

fn installer(release: &str) -> Option<&'static str> {
    for key in ["ID=", "ID_LIKE="] {
        if let Some(value) = release
            .lines()
            .find_map(|line| line.trim().strip_prefix(key))
        {
            for id in value.trim_matches(['"', '\'']).split_whitespace() {
                match id.to_lowercase().as_str() {
                    "arch" | "cachyos" => return Some("sudo pacman -S --needed"),
                    "debian" | "ubuntu" | "pika" | "pikaos" | "mint" | "linuxmint" => {
                        return Some("sudo apt install");
                    }
                    // Kōon OS uses bootc. Do not fall back to ID_LIKE=fedora.
                    "koon" | "koon-os" | "koonos" | "kōon" | "kōonos" | "kōon-os" => {
                        return None;
                    }
                    "fedora" => return Some("sudo dnf install"),
                    _ => {}
                }
            }
        }
    }
    None
}

fn check(release: &str, available: impl Fn(&str) -> bool) -> (String, String) {
    let prefix = installer(release);
    let mut missing = Vec::new();
    let mut packages = Vec::new();
    for (name, mut package) in TOOLS {
        if !available(name) {
            if name == "mkfs.ntfs" && prefix == Some("sudo dnf install") {
                package = "ntfsprogs";
            }
            missing.push(format!("{name} ({package})"));
            packages.push(package);
        }
    }
    if missing.is_empty() {
        return Default::default();
    }
    let command = prefix
        .map(|p| format!("{p} {}", packages.join(" ")))
        .unwrap_or_default();
    (format!("Eksik araçlar: {}", missing.join(", ")), command)
}

pub fn refresh(ui: &crate::MainWindow) {
    let release = std::fs::read_to_string("/etc/os-release").unwrap_or_default();
    let (message, command) = check(&release, |name| tool(name).is_ok());
    ui.set_missing(message.into());
    ui.set_install_command(command.into());
}

// Optional tools are reported on the affected partition only.
pub fn resize_tools(fs: &str) -> Result<(), String> {
    let (names, package): (&[&str], _) = match fs {
        "ext4" => (&["e2fsck", "resize2fs", "dumpe2fs"], "e2fsprogs"),
        "ntfs" => (&["ntfsresize"], "ntfs-3g"),
        "fat32" => (&["fatresize", "fsck.fat"], "fatresize, dosfstools"),
        "btrfs" => (
            &["btrfs", "mount", "umount", "unshare", "mktemp", "rmdir"],
            "btrfs-progs, util-linux, coreutils",
        ),
        _ => return Err("Bu dosya sistemi desteklenmiyor.".into()),
    };
    tool("parted")?;
    for name in names {
        tool(name).map_err(|_| format!("{name} bulunamadı ({package})."))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_missing_packages() {
        assert_eq!(check("ID=arch", |_| true), Default::default());
        assert_eq!(
            check("ID=pika", |t| !matches!(t, "smartctl" | "mkfs.vfat")),
            (
                "Eksik araçlar: smartctl (smartmontools), mkfs.vfat (dosfstools)".into(),
                "sudo apt install smartmontools dosfstools".into()
            )
        );
        assert_eq!(
            check("ID=fedora", |t| t != "mkfs.ntfs").1,
            "sudo dnf install ntfsprogs"
        );
        let (message, command) = check("", |_| false);
        assert_eq!(message.matches('(').count(), 8);
        assert!(command.is_empty());
    }

    #[test]
    fn distribution_and_family() {
        for id in ["arch", "cachyos"] {
            assert_eq!(
                installer(&format!("ID={id}")),
                Some("sudo pacman -S --needed")
            );
        }
        for id in ["debian", "ubuntu", "pika", "pikaos", "linuxmint"] {
            assert_eq!(installer(&format!("ID='{id}'")), Some("sudo apt install"));
        }
        for id in ["koon", "koon-os", "koonos", "kōon", "kōonos", "kōon-os"] {
            let release = format!("ID_LIKE=fedora\nID={id}");
            let (message, command) = check(&release, |name| name != "smartctl");
            assert!(message.contains("smartctl"));
            assert!(command.is_empty());
        }
        assert_eq!(
            installer("ID=other\nID_LIKE=\"rhel fedora\""),
            Some("sudo dnf install")
        );
    }
}
