//! Runs in its own process with `$HOME` and `$XDG_DATA_HOME` pointing to a
//! temporary folder, so the real trash is never touched.

// Helpers outside of #[test] functions may panic too.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::fs;
use std::path::PathBuf;
use std::process::Command;

use files_core::{
    FileManagerError, JobEvent, JobRequest, PlaceKind, home_dir, is_in_trash, places, spawn_job,
    trash_files_dir,
};

const INNER: &str = "KOON_FILES_TRASH_TEST";

#[test]
fn trash_and_places() {
    if std::env::var_os(INNER).is_some() {
        return inner();
    }
    // Next to the crate rather than in /tmp: the home trash and the files
    // must be on one volume that is not a bare tmpfs mount.
    let home = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
    let status = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "trash_and_places", "--nocapture"])
        .env(INNER, "1")
        .env("HOME", home.path())
        .env("XDG_DATA_HOME", home.path().join("data"))
        .env("XDG_CONFIG_HOME", home.path().join("config"))
        .status()
        .unwrap();
    assert!(status.success());
}

fn trash(paths: Vec<PathBuf>) -> Vec<FileManagerError> {
    let (_job, events) = spawn_job(JobRequest::Trash { paths }).unwrap();
    match events.iter().last() {
        Some(JobEvent::Finished(report)) => report.failures,
        other => panic!("{other:?}"),
    }
}

fn inner() {
    let home = home_dir();
    let files = trash_files_dir().unwrap();
    assert_eq!(files, home.join("data/Trash/files"));

    let note = home.join("note.txt");
    let folder = home.join("folder");
    fs::write(&note, "note").unwrap();
    fs::create_dir(&folder).unwrap();
    fs::write(folder.join("inside"), "x").unwrap();
    std::os::unix::fs::symlink("nowhere", home.join("broken")).unwrap();
    let missing = home.join("missing");
    let failures = trash(vec![note.clone(), missing, folder.clone(), home.join("broken")]);
    assert!(matches!(failures[..], [FileManagerError::NotFound { .. }]), "{failures:?}");
    assert!(!note.exists() && !folder.exists() && !home.join("broken").is_symlink());
    assert_eq!(fs::read_to_string(files.join("note.txt")).unwrap(), "note");
    assert!(files.join("folder/inside").exists());
    let info = fs::read_to_string(home.join("data/Trash/info/note.txt.trashinfo")).unwrap();
    assert!(info.contains("DeletionDate="), "{info}");

    assert!(is_in_trash(&files.join("note.txt")));
    let failures = trash(vec![files.join("note.txt")]);
    assert!(matches!(failures[..], [FileManagerError::AlreadyInTrash { .. }]));
    for path in [home.clone(), home.parent().unwrap().to_owned(), "/".into()] {
        let failures = trash(vec![path]);
        assert!(matches!(failures[..], [FileManagerError::Protected { .. }]), "{failures:?}");
    }

    // Places: missing folders and those set to $HOME are left out.
    fs::create_dir_all(home.join("config")).unwrap();
    fs::create_dir(home.join("İndirilenler")).unwrap();
    fs::write(
        home.join("config/user-dirs.dirs"),
        "XDG_DOWNLOAD_DIR=\"$HOME/İndirilenler\"\nXDG_MUSIC_DIR=\"$HOME/\"\n\
         XDG_VIDEOS_DIR=\"$HOME/missing\"\n",
    )
    .unwrap();
    let kinds: Vec<_> = places().into_iter().map(|p| (p.kind, p.path)).collect();
    assert_eq!(
        kinds,
        [
            (PlaceKind::Home, home.clone()),
            (PlaceKind::Downloads, home.join("İndirilenler")),
            (PlaceKind::Trash, files),
        ]
    );
}
