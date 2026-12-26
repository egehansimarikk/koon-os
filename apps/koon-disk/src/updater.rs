use semver::Version;
use serde::Deserialize;
use std::{path::Path, process::Command, time::Duration};

const RELEASES: &str = "https://github.com/egehansimarikk/koon-disk/releases";

#[derive(Debug, PartialEq, Clone, Copy)]
enum Install {
    Immutable,
    Deb,
    Rpm,
    Arch,
    Portable,
}

fn detect(immutable: bool, owns: impl Fn(Install) -> bool) -> Install {
    if immutable {
        return Install::Immutable;
    }
    [Install::Deb, Install::Rpm, Install::Arch]
        .into_iter()
        .find(|&method| owns(method))
        .unwrap_or(Install::Portable)
}

fn installed() -> Install {
    let immutable = ["/run/ostree-booted", "/run/bootc"]
        .iter()
        .any(|p| Path::new(p).exists());
    let exe = std::env::current_exe().ok();
    detect(immutable, |method| {
        let Some(path) = &exe else { return false };
        let (program, args): (_, &[&str]) = match method {
            Install::Deb => ("/usr/bin/dpkg-query", &["-S"]),
            Install::Rpm => ("/usr/bin/rpm", &["-qf"]),
            Install::Arch => ("/usr/bin/pacman", &["-Qo"]),
            _ => return false,
        };
        Command::new(program)
            .args(args)
            .arg(path)
            .output()
            .is_ok_and(|o| o.status.success())
    })
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
}

fn newer(tag: &str, current: &str) -> Option<Version> {
    let version = Version::parse(tag.strip_prefix('v').unwrap_or(tag)).ok()?;
    version
        .cmp_precedence(&Version::parse(current).ok()?)
        .is_gt()
        .then_some(version)
}

fn notice(release: &Release, version: &Version, method: Install, arch: &str) -> (String, String) {
    let title = format!("Kōon Disk {version} yayımlandı.");
    let suffix = match method {
        Install::Immutable => {
            return (
                format!("{title} Güncellemeler işletim sistemi imajı veya mağaza üzerinden gelir."),
                String::new(),
            );
        }
        Install::Arch => {
            return (
                format!(
                    "{title} Depo paketini pacman ile güncelleyin. Yerel kurulum için yeni PKGBUILD dosyasını kullanın."
                ),
                "sudo pacman -Syu".into(),
            );
        }
        Install::Deb => "amd64.deb",
        Install::Rpm => "x86_64.rpm",
        Install::Portable => "x86_64.tar.gz",
    };
    // Construct links only for artifacts produced by our release workflow.
    let name = format!("koon-disk-{version}-{suffix}");
    if arch == "x86_64" && release.assets.iter().any(|a| a.name == name) {
        (
            format!("{title} Güncellemek için {name} dosyasını indirin."),
            format!("{RELEASES}/download/{}/{name}", release.tag_name),
        )
    } else {
        (
            format!("{title} Kurulumunuza uygun paketi sürüm sayfasından kontrol edin."),
            format!("{RELEASES}/tag/{}", release.tag_name),
        )
    }
}

fn latest() -> Result<Release, Box<dyn std::error::Error>> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(10)))
        .build()
        .into();
    let bytes = agent
        .get("https://api.github.com/repos/egehansimarikk/koon-disk/releases/latest")
        .header(
            "User-Agent",
            concat!("koon-disk/", env!("CARGO_PKG_VERSION")),
        )
        .call()?
        .body_mut()
        .with_config()
        .limit(1024 * 1024)
        .read_to_vec()?;
    Ok(serde_json::from_slice(&bytes)?)
}

pub fn start(weak: slint::Weak<crate::MainWindow>) {
    std::thread::spawn(move || {
        let Ok(release) = latest() else { return };
        let Some(version) = newer(&release.tag_name, env!("CARGO_PKG_VERSION")) else {
            return;
        };
        let (message, action) = notice(&release, &version, installed(), std::env::consts::ARCH);
        let _ = weak.upgrade_in_event_loop(move |ui| {
            ui.set_update_message(message.into());
            ui.set_update_action(action.into());
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn package_ownership_and_image_precedence() {
        assert_eq!(detect(true, |_| panic!()), Install::Immutable);
        for method in [Install::Deb, Install::Rpm, Install::Arch, Install::Portable] {
            assert_eq!(detect(false, |m| m == method), method);
        }
    }

    #[test]
    fn semantic_precedence() {
        for tag in ["0.1.1", "v0.1.2", "0.1.2+build", "v0.1.2-rc.1", "invalid"] {
            assert!(newer(tag, "0.1.2").is_none());
        }
        assert!(newer("v0.1.10", "0.1.2").is_some());
        assert!(newer("1.0.0", "0.1.2").is_some());
    }

    #[test]
    fn links_match_artifacts_and_architecture() {
        let version = Version::new(0, 1, 3);
        for (method, suffix) in [
            (Install::Deb, "amd64.deb"),
            (Install::Rpm, "x86_64.rpm"),
            (Install::Portable, "x86_64.tar.gz"),
        ] {
            let name = format!("koon-disk-0.1.3-{suffix}");
            let release = Release {
                tag_name: "v0.1.3".into(),
                assets: vec![Asset { name: name.clone() }],
            };
            assert_eq!(
                notice(&release, &version, method, "x86_64").1,
                format!("{RELEASES}/download/v0.1.3/{name}")
            );
            assert!(
                notice(&release, &version, method, "aarch64")
                    .1
                    .ends_with("/tag/v0.1.3")
            );
            assert!(
                notice(&release, &version, Install::Immutable, "x86_64")
                    .1
                    .is_empty()
            );
        }
    }
}
