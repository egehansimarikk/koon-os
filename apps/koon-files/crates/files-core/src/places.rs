use std::path::PathBuf;

use crate::trash::trash_files_dir;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlaceKind {
    Home,
    Desktop,
    Documents,
    Downloads,
    Music,
    Pictures,
    Videos,
    Trash,
}

/// A quick-access location.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    pub kind: PlaceKind,
    pub label: &'static str,
    pub path: PathBuf,
}

/// `$HOME`, or `/` where there is none.
pub fn home_dir() -> PathBuf {
    dirs::home_dir().unwrap_or_else(|| PathBuf::from("/"))
}

/// The sidebar's places, from `user-dirs.dirs`. A folder that does not exist
/// or is set to the home folder (the XDG way to switch one off) is left out.
/// The trash is always there; its folder appears with the first deleted file.
pub fn places() -> Vec<Place> {
    let home = home_dir();
    let mut places = vec![Place { kind: PlaceKind::Home, label: "Home", path: home.clone() }];
    let user = [
        (PlaceKind::Desktop, "Desktop", dirs::desktop_dir()),
        (PlaceKind::Documents, "Documents", dirs::document_dir()),
        (PlaceKind::Downloads, "Downloads", dirs::download_dir()),
        (PlaceKind::Music, "Music", dirs::audio_dir()),
        (PlaceKind::Pictures, "Pictures", dirs::picture_dir()),
        (PlaceKind::Videos, "Videos", dirs::video_dir()),
    ];
    places.extend(user.into_iter().filter_map(|(kind, label, path)| {
        let path = path.filter(|p| *p != home && p.is_dir())?;
        Some(Place { kind, label, path })
    }));
    if let Some(path) = trash_files_dir() {
        places.push(Place { kind: PlaceKind::Trash, label: "Trash", path });
    }
    places
}
