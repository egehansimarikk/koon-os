//! Run with isolated XDG roots. The icon resolver caches paths per process.
use koon_core::{desktop, icons};
use std::fs;

#[test]
fn steam_icons() {
    let root = std::env::temp_dir().join(format!("koon-icons-{}", std::process::id()));
    if std::env::var_os("KOON_ICON_FIXTURE").is_none() {
        fs::create_dir(&root).unwrap();
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .env("KOON_ICON_FIXTURE", &root)
            .env("HOME", &root)
            .env("XDG_DATA_HOME", root.join(".local/share"))
            .env("XDG_DATA_DIRS", root.join("usr/share"))
            .status()
            .unwrap();
        fs::remove_dir_all(root).unwrap();
        assert!(status.success());
        return;
    }
    let user = desktop::data_home();
    let system = desktop::data_dirs().remove(0);
    let fixture = std::path::PathBuf::from(std::env::var_os("KOON_ICON_FIXTURE").unwrap());
    assert_eq!(user, fixture.join(".local/share"));
    assert_eq!(system, fixture.join("usr/share"));
    for (dir, name, icon) in [
        (&user, "Beam Eye Tracker", r"Beam\sEye\sTracker"),
        (&system, "Game", "steam_icon_42.png"),
    ] {
        fs::create_dir_all(dir.join("applications")).unwrap();
        fs::write(dir.join(format!("applications/{name}.desktop")),format!("[Desktop Entry]\nType=Application\nName={name}\nExec=steam steam://rungameid/42\nIcon={icon}\n")).unwrap();
    }
    let entries = desktop::load_all();
    let icon = |name: &str| {
        entries
            .iter()
            .find(|e| e.name == name)
            .unwrap()
            .icon
            .as_deref()
            .unwrap()
    };
    assert_eq!(icon("Beam Eye Tracker"), "Beam Eye Tracker");
    assert!(icons::lookup(icon("Beam Eye Tracker"), 48).is_none());
    for (name, path) in [
        (
            "Beam Eye Tracker",
            user.join("icons/hicolor/96x96/apps/Beam Eye Tracker.png"),
        ),
        (
            "Game",
            system.join("icons/hicolor/192x192/apps/steam_icon_42.png"),
        ),
        ("Fallback", system.join("pixmaps/Fallback.png")),
    ] {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        image::RgbaImage::new(16, 16).save(&path).unwrap();
        let key = if name == "Fallback" { name } else { icon(name) };
        assert_eq!(icons::lookup(key, 48).as_ref(), Some(&path));
        assert_eq!(icons::lookup_status(key, 22).as_ref(), Some(&path));
    }
}
