//! Who draws the frame of a window: the title bar with its buttons.

/// On the Kōon Desktop the apps do. Its compositor's title bar would only
/// repeat the header that they have.
pub fn is_ours() -> bool {
    std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|names| is_koon(&names))
}

fn is_koon(names: &str) -> bool {
    names.split(':').any(|name| name.eq_ignore_ascii_case("koon"))
}

/// What the buttons are called: minimize, maximize, restore, close.
pub fn labels() -> [&'static str; 4] {
    let set = |name| std::env::var(name).ok().filter(|v| !v.is_empty());
    let locale = ["LC_ALL", "LC_MESSAGES", "LANG"].into_iter().find_map(set);
    if locale.is_some_and(|l| l.starts_with("tr")) {
        ["Küçült", "Ekranı kapla", "Geri yükle", "Kapat"]
    } else {
        ["Minimize", "Maximize", "Restore", "Close"]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_koon_desktop_leaves_the_frame_to_the_apps() {
        assert!(is_koon("Koon") && is_koon("Koon:wlroots"));
        for other in ["", "KDE", "GNOME", "COSMIC", "KoonX", "ubuntu:GNOME"] {
            assert!(!is_koon(other), "{other}");
        }
    }
}
