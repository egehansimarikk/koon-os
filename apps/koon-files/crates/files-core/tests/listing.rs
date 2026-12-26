// Helpers outside of #[test] functions may panic too.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::fs::{self, File, FileTimes};
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::Path;
use std::time::{Duration, SystemTime};

use files_core::{
    Category, FileManagerError, Listing, SortBy, SortOrder, ViewOptions, arrange, list_directory,
};

fn file(dir: &Path, name: &str, size: usize, age_days: u64) {
    let path = dir.join(name);
    fs::write(&path, vec![0; size]).unwrap();
    let time = SystemTime::now() - Duration::from_secs(age_days * 86_400);
    File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_times(FileTimes::new().set_modified(time))
        .unwrap();
}

/// Two folders, four files (one hidden).
fn fixture() -> (tempfile::TempDir, Listing) {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir(dir.path().join("Zeta")).unwrap();
    fs::create_dir(dir.path().join("alpha")).unwrap();
    file(dir.path(), "file10.txt", 10, 3);
    file(dir.path(), "File2.txt", 300, 1);
    file(dir.path(), "beta.png", 20, 2);
    file(dir.path(), ".hidden", 1, 0);
    let listing = list_directory(dir.path()).unwrap();
    (dir, listing)
}

fn shown(listing: &Listing, options: &ViewOptions) -> Vec<String> {
    arrange(&listing.entries, options)
        .into_iter()
        .map(|i| listing.entries[i].name.clone())
        .collect()
}

#[test]
fn sorts_with_folders_first_in_every_order() {
    let (_dir, listing) = fixture();
    let sort =
        |sort_by, order| shown(&listing, &ViewOptions { sort_by, order, ..ViewOptions::default() });
    use SortBy::*;
    use SortOrder::*;
    assert_eq!(sort(Name, Ascending), ["alpha", "Zeta", "beta.png", "File2.txt", "file10.txt"]);
    assert_eq!(sort(Name, Descending), ["Zeta", "alpha", "file10.txt", "File2.txt", "beta.png"]);
    assert_eq!(sort(Size, Ascending), ["alpha", "Zeta", "file10.txt", "beta.png", "File2.txt"]);
    assert_eq!(sort(Size, Descending), ["alpha", "Zeta", "File2.txt", "beta.png", "file10.txt"]);
    assert_eq!(sort(Modified, Ascending)[2..], ["file10.txt", "beta.png", "File2.txt"]);
    assert_eq!(sort(Modified, Descending)[2..], ["File2.txt", "beta.png", "file10.txt"]);
    for order in [Ascending, Descending] {
        let mut folders = sort(Modified, order)[..2].to_vec();
        folders.sort();
        assert_eq!(folders, ["Zeta", "alpha"]);
    }
}

#[test]
fn hidden_files_and_the_filter() {
    let (_dir, listing) = fixture();
    let hidden = ViewOptions { show_hidden: true, ..ViewOptions::default() };
    assert!(!shown(&listing, &ViewOptions::default()).contains(&".hidden".to_owned()));
    assert!(shown(&listing, &hidden).contains(&".hidden".to_owned()));
    let filter = |filter: &str| {
        shown(&listing, &ViewOptions { filter: filter.into(), ..ViewOptions::default() })
    };
    assert_eq!(filter("FILE"), ["File2.txt", "file10.txt"]);
    assert_eq!(filter("  "), shown(&listing, &ViewOptions::default()));
    assert!(filter("nothing like it").is_empty());
    // A filter doesn't reveal hidden files.
    assert!(filter("hidden").is_empty());
}

#[test]
fn metadata() {
    let (_dir, listing) = fixture();
    let entry = |name: &str| listing.entries.iter().find(|e| e.name == name).unwrap();
    let image = entry("beta.png");
    assert_eq!((image.size, image.is_dir, image.is_symlink), (20, false, false));
    assert_eq!((image.mime.as_str(), image.category), ("image/png", Category::Image));
    assert_eq!(image.type_label(), "PNG image");
    assert!(image.modified.is_some());
    assert_eq!(entry("alpha").type_label(), "Folder");
    assert!(entry(".hidden").hidden);
}

#[test]
fn symlinks_and_broken_symlinks() {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir(dir.path().join("real")).unwrap();
    symlink("real", dir.path().join("to-folder")).unwrap();
    symlink("missing", dir.path().join("broken")).unwrap();
    symlink("loop", dir.path().join("loop")).unwrap();
    let listing = list_directory(dir.path()).unwrap();
    assert_eq!(listing.entries.len(), 4);
    let entry = |name: &str| listing.entries.iter().find(|e| e.name == name).unwrap();
    assert!(entry("to-folder").is_dir && entry("to-folder").is_symlink);
    for name in ["broken", "loop"] {
        assert_eq!(entry(name).category, Category::BrokenLink, "{name}");
        assert!(entry(name).is_symlink && !entry(name).is_dir);
    }
}

#[test]
fn directories_that_cannot_be_read() {
    let dir = tempfile::tempdir().unwrap();
    let missing = list_directory(&dir.path().join("missing"));
    assert!(matches!(missing, Err(FileManagerError::NotFound { .. })));
    file(dir.path(), "file", 1, 0);
    let not_a_folder = list_directory(&dir.path().join("file"));
    assert!(matches!(not_a_folder, Err(FileManagerError::NotADirectory { .. })));

    let locked = dir.path().join("locked");
    fs::create_dir(&locked).unwrap();
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();
    // Root may read everything.
    if fs::read_dir(&locked).is_err() {
        let denied = list_directory(&locked);
        assert!(matches!(denied, Err(FileManagerError::PermissionDenied { .. })));
    }
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o700)).unwrap();
}
