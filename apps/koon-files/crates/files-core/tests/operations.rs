// Helpers outside of #[test] functions may panic too.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
use std::path::{Path, PathBuf};

use files_core::{
    ConflictStrategy, FileManagerError, JobEvent, JobReport, JobRequest, JobStatus, NameProblem,
    Progress, conflicts, spawn_job,
};
use tempfile::TempDir;

fn run(request: JobRequest) -> (Vec<Progress>, JobReport) {
    let (_job, events) = spawn_job(request).unwrap();
    let mut progress = Vec::new();
    for event in events {
        match event {
            JobEvent::Progress(p) => progress.push(p),
            JobEvent::Finished(report) => return (progress, report),
        }
    }
    panic!("the job ended without a report");
}

fn copy(sources: &[PathBuf], dest: &Path, on_conflict: ConflictStrategy) -> JobReport {
    let request = JobRequest::Copy { sources: sources.into(), dest_dir: dest.into(), on_conflict };
    run(request).1
}

fn move_to(sources: &[PathBuf], dest: &Path, on_conflict: ConflictStrategy) -> JobReport {
    let request = JobRequest::Move { sources: sources.into(), dest_dir: dest.into(), on_conflict };
    run(request).1
}

/// `from/tree` with nested files, a link and an empty folder; and `to`.
fn fixture() -> (TempDir, PathBuf, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let tree = dir.path().join("from/tree");
    let to = dir.path().join("to");
    fs::create_dir_all(tree.join("a/b")).unwrap();
    fs::create_dir(tree.join("empty")).unwrap();
    fs::create_dir(&to).unwrap();
    fs::write(tree.join("root.txt"), "root").unwrap();
    fs::write(tree.join("a/b/deep.txt"), "deep").unwrap();
    fs::set_permissions(tree.join("root.txt"), fs::Permissions::from_mode(0o750)).unwrap();
    symlink("nowhere", tree.join("broken")).unwrap();
    (dir, tree, to)
}

fn assert_tree(tree: &Path) {
    assert_eq!(fs::read_to_string(tree.join("root.txt")).unwrap(), "root");
    assert_eq!(fs::read_to_string(tree.join("a/b/deep.txt")).unwrap(), "deep");
    assert_eq!(fs::read_link(tree.join("broken")).unwrap(), Path::new("nowhere"));
    assert!(tree.join("empty").is_dir());
    assert_eq!(fs::metadata(tree.join("root.txt")).unwrap().mode() & 0o777, 0o750);
}

fn read(path: PathBuf) -> String {
    fs::read_to_string(path).unwrap()
}

/// Nothing temporary may be left anywhere.
fn assert_no_leftovers(dir: &Path) {
    for item in fs::read_dir(dir).unwrap() {
        let path = item.unwrap().path();
        assert!(!path.to_string_lossy().ends_with(".part"), "{path:?}");
        if path.is_dir() && !path.is_symlink() {
            assert_no_leftovers(&path);
        }
    }
}

#[test]
fn copies_a_folder_recursively() {
    let (dir, tree, to) = fixture();
    let request = JobRequest::Copy {
        sources: vec![tree.clone()],
        dest_dir: to.clone(),
        on_conflict: ConflictStrategy::Skip,
    };
    let (progress, report) = run(request);
    assert_eq!(report.status, JobStatus::Completed);
    assert!(report.failures.is_empty(), "{:?}", report.failures);
    assert_eq!(report.created, [to.join("tree")]);
    assert_tree(&tree);
    assert_tree(&to.join("tree"));
    assert_no_leftovers(dir.path());
    let last = progress.last().unwrap();
    // tree, a, b, empty, root.txt, deep.txt, broken
    assert_eq!((last.items_done, last.items_total), (7, 7));
    assert_eq!((last.bytes_done, last.bytes_total), (8, 8));
    assert_eq!(last.fraction(), 1.0);
}

#[test]
fn moves_a_folder() {
    let (_dir, tree, to) = fixture();
    let report = move_to(std::slice::from_ref(&tree), &to, ConflictStrategy::Skip);
    assert_eq!(report.status, JobStatus::Completed);
    assert_eq!(report.created, [to.join("tree")]);
    assert!(!tree.exists());
    assert_tree(&to.join("tree"));
}

/// `from/x.txt` = new, `to/x.txt` = old.
fn conflict() -> (TempDir, PathBuf, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let (from, to) = (dir.path().join("from"), dir.path().join("to"));
    fs::create_dir(&from).unwrap();
    fs::create_dir(&to).unwrap();
    fs::write(from.join("x.txt"), "new").unwrap();
    fs::write(to.join("x.txt"), "old").unwrap();
    (dir, from.join("x.txt"), to)
}

#[test]
fn conflict_skip() {
    let (_dir, x, to) = conflict();
    assert_eq!(conflicts(std::slice::from_ref(&x), &to), [to.join("x.txt")]);
    for run in [copy, move_to] {
        let report = run(std::slice::from_ref(&x), &to, ConflictStrategy::Skip);
        assert_eq!(report.status, JobStatus::Completed);
        assert_eq!(report.skipped, [to.join("x.txt")]);
        assert!(report.created.is_empty());
        assert_eq!((read(to.join("x.txt")), read(x.clone())), ("old".into(), "new".into()));
    }
}

#[test]
fn conflict_overwrite() {
    let (dir, x, to) = conflict();
    copy(std::slice::from_ref(&x), &to, ConflictStrategy::Overwrite);
    assert_eq!((read(to.join("x.txt")), read(x.clone())), ("new".into(), "new".into()));
    fs::write(&x, "newer").unwrap();
    move_to(std::slice::from_ref(&x), &to, ConflictStrategy::Overwrite);
    assert_eq!(read(to.join("x.txt")), "newer");
    assert!(!x.exists());
    assert_no_leftovers(dir.path());
}

#[test]
fn conflict_auto_rename() {
    let (_dir, x, to) = conflict();
    let report = copy(std::slice::from_ref(&x), &to, ConflictStrategy::AutoRename);
    assert_eq!(report.created, [to.join("x (1).txt")]);
    let report = move_to(&[x], &to, ConflictStrategy::AutoRename);
    assert_eq!(report.created, [to.join("x (2).txt")]);
    assert_eq!(read(to.join("x.txt")), "old");
    assert_eq!(read(to.join("x (1).txt")), "new");
    assert_eq!(read(to.join("x (2).txt")), "new");
}

#[test]
fn overwriting_a_folder_merges_it() {
    for run in [copy, move_to] {
        let (_dir, tree, to) = fixture();
        fs::create_dir_all(to.join("tree/a")).unwrap();
        fs::write(to.join("tree/root.txt"), "old").unwrap();
        fs::write(to.join("tree/a/kept.txt"), "kept").unwrap();
        let report = run(std::slice::from_ref(&tree), &to, ConflictStrategy::Overwrite);
        assert!(report.failures.is_empty(), "{:?}", report.failures);
        assert_tree(&to.join("tree"));
        assert_eq!(read(to.join("tree/a/kept.txt")), "kept");
    }
}

#[test]
fn a_file_never_replaces_a_folder() {
    let (_dir, x, to) = conflict();
    fs::remove_file(to.join("x.txt")).unwrap();
    fs::create_dir(to.join("x.txt")).unwrap();
    fs::write(to.join("x.txt/precious"), "!").unwrap();
    for run in [copy, move_to] {
        let report = run(std::slice::from_ref(&x), &to, ConflictStrategy::Overwrite);
        assert!(matches!(report.failures[..], [FileManagerError::TypeMismatch { .. }]));
        assert_eq!(read(to.join("x.txt/precious")), "!");
        assert!(x.exists());
    }
}

#[test]
fn duplicating_in_place_and_moving_to_the_same_folder() {
    let (_dir, x, to) = conflict();
    let from = x.parent().unwrap();
    // The item itself is no conflict, so no question is needed.
    assert!(conflicts(std::slice::from_ref(&x), from).is_empty());
    let report = copy(std::slice::from_ref(&x), from, ConflictStrategy::AutoRename);
    assert_eq!(report.created, [from.join("x (1).txt")]);
    let report = move_to(std::slice::from_ref(&x), from, ConflictStrategy::Overwrite);
    assert!(report.failures.is_empty() && report.created.is_empty());
    assert_eq!(read(x.clone()), "new");
    // Overwriting a file with itself must not empty it.
    let report = copy(std::slice::from_ref(&x), from, ConflictStrategy::Overwrite);
    assert!(matches!(report.failures[..], [FileManagerError::SameFile { .. }]));
    assert_eq!(read(x), "new");
    assert_eq!(read(to.join("x.txt")), "old");
}

#[test]
fn a_folder_cannot_go_into_itself() {
    let (_dir, tree, _to) = fixture();
    for run in [copy, move_to] {
        for dest in [tree.clone(), tree.join("a/b")] {
            let report = run(std::slice::from_ref(&tree), &dest, ConflictStrategy::AutoRename);
            assert!(matches!(report.failures[..], [FileManagerError::IntoItself { .. }]));
        }
    }
    assert_tree(&tree);
}

#[test]
fn missing_sources_are_reported_and_the_rest_is_done() {
    let (_dir, tree, to) = fixture();
    let sources = [tree.join("missing"), tree.join("broken"), tree.join("root.txt")];
    let report = copy(&sources, &to, ConflictStrategy::Skip);
    assert_eq!(report.status, JobStatus::Completed);
    assert!(matches!(report.failures[..], [FileManagerError::NotFound { .. }]));
    assert_eq!(report.created, [to.join("broken"), to.join("root.txt")]);
    // The link itself was copied, broken as it is.
    assert!(to.join("broken").is_symlink());
}

#[test]
fn unreadable_files_do_not_stop_a_copy() {
    let (_dir, tree, to) = fixture();
    let locked = tree.join("a/locked");
    fs::write(&locked, "secret").unwrap();
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();
    if fs::read(&locked).is_ok() {
        return; // Root may read everything.
    }
    let report = copy(&[tree], &to, ConflictStrategy::Skip);
    assert!(matches!(report.failures[..], [FileManagerError::PermissionDenied { .. }]));
    assert_tree(&to.join("tree"));
    assert!(!to.join("tree/a/locked").exists());
}

#[test]
fn a_cancelled_job_still_reports() {
    let (_dir, tree, to) = fixture();
    for i in 0..500 {
        fs::write(tree.join(format!("{i}")), "x").unwrap();
    }
    let (job, events) = spawn_job(JobRequest::Copy {
        sources: vec![tree],
        dest_dir: to.clone(),
        on_conflict: ConflictStrategy::Skip,
    })
    .unwrap();
    job.stop();
    let Some(JobEvent::Finished(report)) = events.iter().last() else {
        panic!("no report");
    };
    // Whichever came first: everything or nothing.
    assert_eq!(report.status == JobStatus::Cancelled, !to.join("tree").exists());
}

#[test]
fn renames_and_refuses_to_replace() {
    let (_dir, x, _to) = conflict();
    let rename = |path: &Path, new_name: &str| {
        run(JobRequest::Rename { path: path.into(), new_name: new_name.into() }).1
    };
    let y = x.with_file_name("y.txt");
    assert_eq!(rename(&x, "y.txt").created, std::slice::from_ref(&y));
    fs::write(&x, "other").unwrap();
    let report = rename(&y, "x.txt");
    assert!(matches!(report.failures[..], [FileManagerError::AlreadyExists { .. }]));
    assert_eq!((read(x.clone()), read(y)), ("other".into(), "new".into()));
    for (name, problem) in
        [("", NameProblem::Empty), ("..", NameProblem::Reserved), ("a/b", NameProblem::Slash)]
    {
        let failures = rename(&x, name).failures;
        assert!(matches!(failures[..], [FileManagerError::InvalidName(p)] if p == problem));
    }
    let failures = rename(&x.with_file_name("missing"), "z").failures;
    assert!(matches!(failures[..], [FileManagerError::NotFound { .. }]));
}

#[test]
fn new_folders_get_a_free_name() {
    let (_dir, _x, to) = conflict();
    let create = || {
        run(JobRequest::CreateFolder { parent: to.clone(), name: "New Folder".into() }).1.created
    };
    assert_eq!(create(), [to.join("New Folder")]);
    assert_eq!(create(), [to.join("New Folder (1)")]);
}
