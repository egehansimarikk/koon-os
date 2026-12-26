//! Copying, moving and the other operations of a job.
//!
//! What it guarantees:
//! - A file appears under its final name only once it is complete. It is
//!   written to a hidden temporary file next to it and then renamed.
//! - Nothing is replaced unless [`ConflictStrategy::Overwrite`] says so, even
//!   if another program creates the file at the last moment
//!   (`RENAME_NOREPLACE`).
//! - Cancelling or running out of space removes what was created for the
//!   current top-level item. Items that were already done stay.
//! - A move to another file system deletes a source only after every file in
//!   it was copied, flushed and read back.

use std::ffi::OsString;
use std::fs::{self, DirBuilder, File, FileTimes, Metadata, OpenOptions, Permissions};
use std::io::{self, Read, Write};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use rustix::fs::{CWD, RenameFlags};
use rustix::io::Errno;

use crate::conflict::{ConflictStrategy, exists, unique_path};
use crate::error::{At, FileManagerError as Error, Result, check_name};
use crate::jobs::{CancelToken, JobKind, JobReport, JobRequest, JobStatus, Progress};
use crate::trash::move_to_trash;

/// A cancelled copy stops within one of these.
const CHUNK: usize = 1 << 20;
/// Progress events are at least this far apart.
const EMIT_INTERVAL: Duration = Duration::from_millis(50);

pub(crate) struct Engine<'a> {
    cancel: &'a CancelToken,
    emit: &'a mut dyn FnMut(Progress),
    last_emit: Option<Instant>,
    emit_interval: Duration,
    progress: Progress,
    created: Vec<PathBuf>,
    skipped: Vec<PathBuf>,
    failures: Vec<Error>,
    buffer: Vec<u8>,
}

/// What was done for one top-level item, to undo it or to finish a move.
#[derive(Default)]
struct Journal {
    /// New files, links and folders, parents first.
    created: Vec<PathBuf>,
    /// Copied sources (`true` = folder), parents first.
    copied: Vec<(PathBuf, bool)>,
}

impl Journal {
    /// Removes what was created. Folders go only when empty, so files that
    /// somebody else put there meanwhile survive.
    fn roll_back(self) {
        for path in self.created.iter().rev() {
            let is_dir = fs::symlink_metadata(path).is_ok_and(|m| m.is_dir());
            // Best effort: the error that led here is the one to report.
            let _ = if is_dir { fs::remove_dir(path) } else { fs::remove_file(path) };
        }
    }

    /// Deletes exactly the sources that were copied, never “the folder and
    /// whatever is in it now”.
    fn remove_sources(self) -> Result<()> {
        for (path, is_dir) in self.copied.iter().rev() {
            if *is_dir { fs::remove_dir(path) } else { fs::remove_file(path) }.at(path)?;
        }
        Ok(())
    }
}

/// A temporary file that is deleted unless it is renamed into place.
struct TempFile {
    path: PathBuf,
    armed: bool,
}

impl TempFile {
    fn next_to(target: &Path) -> Self {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let name = format!(".koon-files-{}-{n}.part", std::process::id());
        Self { path: target.with_file_name(name), armed: true }
    }

    /// Gives the file its final name.
    fn commit(mut self, target: &Path, replace: bool) -> Result<()> {
        if replace {
            fs::rename(&self.path, target).at(target)?;
        } else {
            rename_new(&self.path, target).at(target)?;
        }
        self.armed = false;
        Ok(())
    }
}

impl Drop for TempFile {
    fn drop(&mut self) {
        if self.armed {
            let _ = fs::remove_file(&self.path);
        }
    }
}

/// Renames without replacing anything.
fn rename_new(from: &Path, to: &Path) -> rustix::io::Result<()> {
    match rustix::fs::renameat_with(CWD, from, CWD, to, RenameFlags::NOREPLACE) {
        // Not supported by this file system: look first, the best there is.
        Err(Errno::INVAL | Errno::NOSYS | Errno::NOTSUP) => {
            if exists(to) {
                return Err(Errno::EXIST);
            }
            rustix::fs::rename(from, to)
        }
        result => result,
    }
}

fn same_file(a: &Metadata, b: &Metadata) -> bool {
    a.dev() == b.dev() && a.ino() == b.ino()
}

/// Whether `dest_dir` is `source` or inside it.
fn is_inside(source: &Path, dest_dir: &Path) -> bool {
    if !fs::symlink_metadata(source).is_ok_and(|m| m.is_dir()) {
        return false;
    }
    match (source.canonicalize(), dest_dir.canonicalize()) {
        (Ok(source), Ok(dest)) => dest.starts_with(source),
        _ => false,
    }
}

fn child_names(dir: &Path) -> Result<Vec<OsString>> {
    fs::read_dir(dir).at(dir)?.map(|item| Ok(item.at(dir)?.file_name())).collect()
}

impl<'a> Engine<'a> {
    pub fn new(kind: JobKind, cancel: &'a CancelToken, emit: &'a mut dyn FnMut(Progress)) -> Self {
        Self {
            cancel,
            emit,
            last_emit: None,
            emit_interval: EMIT_INTERVAL,
            progress: Progress {
                kind,
                current: None,
                items_done: 0,
                items_total: 0,
                bytes_done: 0,
                bytes_total: 0,
            },
            created: Vec::new(),
            skipped: Vec::new(),
            failures: Vec::new(),
            buffer: Vec::new(),
        }
    }

    pub fn run(mut self, request: JobRequest) -> JobReport {
        let kind = request.kind();
        let result = match request {
            JobRequest::Copy { sources, dest_dir, on_conflict } => {
                self.copy_all(&sources, &dest_dir, on_conflict)
            }
            JobRequest::Move { sources, dest_dir, on_conflict } => {
                self.move_all(&sources, &dest_dir, on_conflict)
            }
            JobRequest::Trash { paths } => self.trash_all(&paths),
            JobRequest::Rename { path, new_name } => self.rename(&path, &new_name),
            JobRequest::CreateFolder { parent, name } => self.create_folder(&parent, &name),
        };
        let status = match result {
            Ok(()) => JobStatus::Completed,
            Err(Error::Cancelled) => JobStatus::Cancelled,
            Err(error) => {
                self.failures.push(error);
                JobStatus::Aborted
            }
        };
        self.emit_now();
        JobReport {
            kind,
            status,
            created: self.created,
            skipped: self.skipped,
            failures: self.failures,
        }
    }

    // --- progress ---

    fn emit_now(&mut self) {
        self.last_emit = Some(Instant::now());
        (self.emit)(self.progress.clone());
    }

    fn emit_throttled(&mut self) {
        if self.last_emit.is_none_or(|t| t.elapsed() >= self.emit_interval) {
            self.emit_now();
        }
    }

    fn start_item(&mut self, path: &Path) -> Result<()> {
        self.cancel.check()?;
        self.progress.current = Some(path.to_owned());
        self.emit_throttled();
        Ok(())
    }

    /// Adds up the items and bytes of a tree. What cannot be read is counted
    /// as far as possible; copying it will report the error.
    fn measure(&self, path: &Path) -> Result<(u64, u64)> {
        self.cancel.check()?;
        let Ok(meta) = fs::symlink_metadata(path) else { return Ok((1, 0)) };
        let mut sum = (1, if meta.is_file() { meta.len() } else { 0 });
        if meta.is_dir() {
            for name in child_names(path).unwrap_or_default() {
                let (items, bytes) = self.measure(&path.join(name))?;
                sum = (sum.0 + items, sum.1 + bytes);
            }
        }
        Ok(sum)
    }

    /// Records a failure and goes on, or returns it if the job has to stop.
    fn note(&mut self, error: Error) -> Result<()> {
        if error.stops_job() {
            return Err(error);
        }
        self.failures.push(error);
        Ok(())
    }

    // --- copy and move ---

    fn copy_all(
        &mut self,
        sources: &[PathBuf],
        dest_dir: &Path,
        strategy: ConflictStrategy,
    ) -> Result<()> {
        let mut sizes = Vec::with_capacity(sources.len());
        for source in sources {
            let (items, bytes) = self.measure(source)?;
            self.progress.items_total += items;
            self.progress.bytes_total += bytes;
            sizes.push((items, bytes));
        }
        self.emit_now();
        for (source, (items, bytes)) in sources.iter().zip(sizes) {
            let (items_before, bytes_before) = (self.progress.items_done, self.progress.bytes_done);
            let done = self.place(source, dest_dir, strategy, |engine, target| {
                engine.copy_item(source, target, strategy)
            });
            if let Err(error) = done {
                self.note(error)?;
            }
            // Whatever was skipped or failed counts as dealt with.
            self.progress.items_done = items_before + items;
            self.progress.bytes_done = bytes_before + bytes;
        }
        Ok(())
    }

    fn move_all(
        &mut self,
        sources: &[PathBuf],
        dest_dir: &Path,
        strategy: ConflictStrategy,
    ) -> Result<()> {
        self.progress.items_total = sources.len() as u64;
        self.emit_now();
        for source in sources {
            // Moving something to where it is: nothing to do.
            if source.parent() != Some(dest_dir) {
                let done = self.place(source, dest_dir, strategy, |engine, target| {
                    engine.move_item(source, target, strategy)
                });
                if let Err(error) = done {
                    self.note(error)?;
                }
            }
        }
        Ok(())
    }

    /// Finds the target path for a top-level item and runs `action` on it.
    /// `action` returns whether the item was placed there (not skipped).
    fn place(
        &mut self,
        source: &Path,
        dest_dir: &Path,
        strategy: ConflictStrategy,
        mut action: impl FnMut(&mut Self, &Path) -> Result<bool>,
    ) -> Result<()> {
        fs::symlink_metadata(source).at(source)?;
        let name =
            source.file_name().ok_or_else(|| Error::Unsupported { path: source.to_owned() })?;
        if is_inside(source, dest_dir) {
            return Err(Error::IntoItself { path: source.to_owned() });
        }
        let wanted = dest_dir.join(name);
        let mut attempts = 0;
        loop {
            let target = match strategy {
                ConflictStrategy::AutoRename => unique_path(&wanted),
                _ => wanted.clone(),
            };
            match action(self, &target) {
                // Another program took the name in between: use the next one.
                Err(Error::AlreadyExists { .. })
                    if strategy == ConflictStrategy::AutoRename && attempts < 16 =>
                {
                    attempts += 1;
                }
                Ok(placed) => {
                    if placed {
                        self.created.push(target);
                    }
                    return Ok(());
                }
                Err(error) => return Err(error),
            }
        }
    }

    /// Copies a top-level item, or leaves nothing behind.
    fn copy_item(
        &mut self,
        source: &Path,
        target: &Path,
        strategy: ConflictStrategy,
    ) -> Result<bool> {
        let mut journal = Journal::default();
        match self.copy_tree(source, target, strategy, false, &mut journal) {
            // Some files of a folder failed and were noted; the others are
            // worth keeping.
            Ok(outcome) => Ok(outcome != Copied::Skipped),
            Err(error) => {
                journal.roll_back();
                Err(error)
            }
        }
    }

    fn move_item(
        &mut self,
        source: &Path,
        target: &Path,
        strategy: ConflictStrategy,
    ) -> Result<bool> {
        self.start_item(source)?;
        let meta = fs::symlink_metadata(source).at(source)?;
        let existing = fs::symlink_metadata(target).ok();
        let renamed = match &existing {
            None => rename_new(source, target),
            Some(old) if same_file(&meta, old) => {
                return Err(Error::SameFile { path: source.to_owned() });
            }
            Some(_) if strategy == ConflictStrategy::Skip => {
                self.skipped.push(target.to_owned());
                self.progress.items_done += 1;
                return Ok(false);
            }
            Some(_) if strategy == ConflictStrategy::AutoRename => {
                return Err(Error::AlreadyExists { path: target.to_owned() });
            }
            Some(old) if meta.is_dir() && old.is_dir() => {
                return self.merge_into(source, target);
            }
            Some(old) if meta.is_dir() || old.is_dir() => {
                return Err(Error::TypeMismatch { path: target.to_owned() });
            }
            Some(_) => rustix::fs::rename(source, target),
        };
        match renamed {
            Ok(()) => {
                self.progress.items_done += 1;
                Ok(true)
            }
            Err(Errno::XDEV) => self.move_across(source, target, strategy),
            // Which of the two paths it was is only known for this one.
            Err(Errno::EXIST) => Err(Error::AlreadyExists { path: target.to_owned() }),
            Err(error) => Err(Error::io(source, error.into())),
        }
    }

    /// Moves the contents of a folder into an existing one.
    fn merge_into(&mut self, source: &Path, target: &Path) -> Result<bool> {
        let names = child_names(source)?;
        self.progress.items_total += names.len() as u64;
        let failures_before = self.failures.len();
        for name in names {
            let moved = self.move_item(
                &source.join(&name),
                &target.join(&name),
                ConflictStrategy::Overwrite,
            );
            if let Err(error) = moved {
                self.note(error)?;
            }
        }
        if self.failures.len() == failures_before {
            fs::remove_dir(source).at(source)?;
        }
        self.progress.items_done += 1;
        Ok(true)
    }

    /// Moves to another file system: copy, verify, then delete the source.
    fn move_across(
        &mut self,
        source: &Path,
        target: &Path,
        strategy: ConflictStrategy,
    ) -> Result<bool> {
        let (items, bytes) = self.measure(source)?;
        self.progress.items_total += items - 1;
        self.progress.bytes_total += bytes;
        let mut journal = Journal::default();
        match self.copy_tree(source, target, strategy, true, &mut journal) {
            // From here on cancelling would leave two half-complete copies,
            // so the token is not looked at any more.
            Ok(Copied::All) => journal.remove_sources().map(|()| true),
            // Something in it can't be copied (already noted): all or nothing.
            Ok(Copied::Partly) => {
                journal.roll_back();
                Ok(false)
            }
            Ok(Copied::Skipped) => Ok(false),
            Err(error) => {
                journal.roll_back();
                Err(error)
            }
        }
    }

    /// Copies a file, link or folder. Errors inside a folder are noted and
    /// the rest is still copied ([`Copied::Partly`]).
    fn copy_tree(
        &mut self,
        source: &Path,
        target: &Path,
        strategy: ConflictStrategy,
        verify: bool,
        journal: &mut Journal,
    ) -> Result<Copied> {
        self.start_item(source)?;
        let meta = fs::symlink_metadata(source).at(source)?;
        let existing = fs::symlink_metadata(target).ok();
        if let Some(old) = &existing {
            if same_file(&meta, old) {
                return Err(Error::SameFile { path: source.to_owned() });
            }
            match strategy {
                ConflictStrategy::Skip => {
                    self.skipped.push(target.to_owned());
                    return Ok(Copied::Skipped);
                }
                ConflictStrategy::AutoRename => {
                    return Err(Error::AlreadyExists { path: target.to_owned() });
                }
                ConflictStrategy::Overwrite if meta.is_dir() != old.is_dir() => {
                    return Err(Error::TypeMismatch { path: target.to_owned() });
                }
                ConflictStrategy::Overwrite => {}
            }
        }

        let mut outcome = Copied::All;
        if meta.is_dir() {
            if existing.is_none() {
                // Private until the contents are in, and writable for us even
                // if the original is not.
                let mut builder = DirBuilder::new();
                std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
                builder.create(target).at(target)?;
                journal.created.push(target.to_owned());
            }
            journal.copied.push((source.to_owned(), true));
            for name in child_names(source)? {
                let (from, to) = (source.join(&name), target.join(&name));
                match self.copy_tree(&from, &to, strategy, verify, journal) {
                    Ok(Copied::All) => {}
                    Ok(_) => outcome = Copied::Partly,
                    Err(error) => {
                        self.note(error)?;
                        outcome = Copied::Partly;
                    }
                }
            }
            if existing.is_none() {
                // Best effort: FAT, for one, has no permissions.
                let _ = File::open(target).and_then(|dir| dir.set_times(times(&meta)));
                let _ = fs::set_permissions(target, permissions(&meta));
            }
        } else if meta.is_symlink() {
            let link = fs::read_link(source).at(source)?;
            let temp = TempFile::next_to(target);
            symlink(link, &temp.path).at(target)?;
            temp.commit(target, existing.is_some())?;
        } else if meta.is_file() {
            self.copy_file(source, target, &meta, existing.is_some(), verify)?;
        } else {
            return Err(Error::Unsupported { path: source.to_owned() });
        }
        if !meta.is_dir() {
            journal.copied.push((source.to_owned(), false));
            if existing.is_none() {
                journal.created.push(target.to_owned());
            }
        }
        self.progress.items_done += 1;
        self.emit_throttled();
        Ok(outcome)
    }

    fn copy_file(
        &mut self,
        source: &Path,
        target: &Path,
        meta: &Metadata,
        replace: bool,
        verify: bool,
    ) -> Result<()> {
        let mut input = File::open(source).at(source)?;
        let temp = TempFile::next_to(target);
        let mut output = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&temp.path)
            .at(target)?;

        // On Btrfs and XFS a copy on the same disk can share its blocks.
        if !verify && meta.len() > 0 && rustix::fs::ioctl_ficlone(&output, &input).is_ok() {
            self.progress.bytes_done += meta.len();
        } else {
            let checksum = self.stream(source, &mut input, target, &mut output)?;
            if verify {
                output.sync_all().at(target)?;
                self.verify(source, meta, &temp.path, target, checksum)?;
            }
        }
        // Best effort, as for folders.
        let _ = output.set_times(times(meta));
        let _ = output.set_permissions(permissions(meta));
        drop(output);
        temp.commit(target, replace)
    }

    /// Copies the contents and returns their CRC-32.
    fn stream(
        &mut self,
        source: &Path,
        input: &mut File,
        target: &Path,
        output: &mut File,
    ) -> Result<u32> {
        let mut hasher = crc32fast::Hasher::new();
        let mut buffer = std::mem::take(&mut self.buffer);
        buffer.resize(CHUNK, 0);
        let result = loop {
            if let Err(error) = self.cancel.check() {
                break Err(error);
            }
            match input.read(&mut buffer) {
                Ok(0) => break Ok(hasher.finalize()),
                Ok(n) => {
                    if let Err(error) = output.write_all(&buffer[..n]) {
                        break Err(Error::io(target, error));
                    }
                    hasher.update(&buffer[..n]);
                    self.progress.bytes_done += n as u64;
                    self.emit_throttled();
                }
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) => break Err(Error::io(source, error)),
            }
        };
        self.buffer = buffer;
        result
    }

    /// Reads the copy back, and checks that the source did not change while
    /// it was read.
    fn verify(
        &mut self,
        source: &Path,
        before: &Metadata,
        copy: &Path,
        target: &Path,
        checksum: u32,
    ) -> Result<()> {
        let now = fs::symlink_metadata(source).at(source)?;
        let unchanged = now.len() == before.len()
            && (now.mtime(), now.mtime_nsec()) == (before.mtime(), before.mtime_nsec());
        let mut file = File::open(copy).at(target)?;
        // Forget the cached pages, so that this reads from the disk.
        let _ = rustix::fs::fadvise(&file, 0, None, rustix::fs::Advice::DontNeed);
        let mut hasher = crc32fast::Hasher::new();
        let mut length = 0;
        self.buffer.resize(CHUNK, 0);
        loop {
            self.cancel.check()?;
            match file.read(&mut self.buffer) {
                Ok(0) => break,
                Ok(n) => {
                    hasher.update(&self.buffer[..n]);
                    length += n as u64;
                }
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) => return Err(Error::io(target, error)),
            }
        }
        if unchanged && length == before.len() && hasher.finalize() == checksum {
            Ok(())
        } else {
            Err(Error::VerificationFailed { path: source.to_owned() })
        }
    }

    // --- the small ones ---

    fn trash_all(&mut self, paths: &[PathBuf]) -> Result<()> {
        self.progress.items_total = paths.len() as u64;
        for path in paths {
            self.start_item(path)?;
            if let Err(error) = move_to_trash(path) {
                self.note(error)?;
            }
            self.progress.items_done += 1;
        }
        Ok(())
    }

    fn rename(&mut self, path: &Path, new_name: &str) -> Result<()> {
        check_name(new_name)?;
        self.progress.items_total = 1;
        self.start_item(path)?;
        let meta = fs::symlink_metadata(path).at(path)?;
        let target = path.with_file_name(new_name);
        match fs::symlink_metadata(&target) {
            // `readme` to `README` where case doesn't matter.
            Ok(old) if same_file(&meta, &old) => fs::rename(path, &target).at(path)?,
            Ok(_) => return Err(Error::AlreadyExists { path: target }),
            Err(_) => rename_new(path, &target).map_err(|e| match e {
                Errno::EXIST => Error::AlreadyExists { path: target.clone() },
                e => Error::io(path, e.into()),
            })?,
        }
        self.progress.items_done = 1;
        self.created.push(target);
        Ok(())
    }

    fn create_folder(&mut self, parent: &Path, name: &str) -> Result<()> {
        check_name(name)?;
        self.progress.items_total = 1;
        let wanted = parent.join(name);
        loop {
            let target = unique_path(&wanted);
            match fs::create_dir(&target) {
                Ok(()) => {
                    self.progress.items_done = 1;
                    self.created.push(target);
                    return Ok(());
                }
                // Taken since `unique_path` looked.
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => self.cancel.check()?,
                Err(e) => return Err(Error::io(parent, e)),
            }
        }
    }
}

/// How much of a tree was copied.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Copied {
    All,
    Partly,
    Skipped,
}

fn times(meta: &Metadata) -> FileTimes {
    let mut times = FileTimes::new();
    if let Ok(modified) = meta.modified() {
        times = times.set_modified(modified);
    }
    if let Ok(accessed) = meta.accessed() {
        times = times.set_accessed(accessed);
    }
    times
}

/// The permissions without setuid, setgid and sticky, as `cp` does it.
fn permissions(meta: &Metadata) -> Permissions {
    Permissions::from_mode(meta.mode() & 0o777)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs `request`, cancelling it as soon as `when` is true for a progress
    /// event. No throttling, so every chunk is seen.
    fn run_until(request: JobRequest, when: impl Fn(&Progress) -> bool) -> JobReport {
        let token = CancelToken::default();
        let canceller = token.clone();
        let mut emit = move |p: Progress| {
            if when(&p) {
                canceller.cancel();
            }
        };
        let mut engine = Engine::new(request.kind(), &token, &mut emit);
        engine.emit_interval = Duration::ZERO;
        engine.run(request)
    }

    fn names(dir: &Path) -> Vec<String> {
        let mut names: Vec<_> =
            child_names(dir).unwrap().iter().map(|n| n.to_string_lossy().into_owned()).collect();
        names.sort();
        names
    }

    /// `done.bin` and a folder with a file of eight chunks.
    fn sources(dir: &Path) -> Vec<PathBuf> {
        let done = dir.join("done.bin");
        let folder = dir.join("folder");
        fs::write(&done, vec![1; 100]).unwrap();
        fs::create_dir_all(folder.join("sub")).unwrap();
        fs::write(folder.join("a.txt"), "a").unwrap();
        fs::write(folder.join("sub/big.bin"), vec![7; 8 * CHUNK]).unwrap();
        vec![done, folder]
    }

    /// Two directories on different file systems, or `None` where the machine
    /// has only one.
    fn two_disks() -> Option<(tempfile::TempDir, tempfile::TempDir)> {
        let a = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).ok()?;
        let b = tempfile::tempdir_in("/dev/shm").ok()?;
        let dev = |d: &tempfile::TempDir| fs::metadata(d.path()).unwrap().dev();
        if dev(&a) == dev(&b) {
            eprintln!("skipped: only one file system");
            return None;
        }
        Some((a, b))
    }

    #[test]
    fn cancelling_a_copy_removes_the_partial_item_and_keeps_finished_ones() {
        // tmpfs has no reflinks, so the big file is really streamed.
        let dir = tempfile::tempdir_in("/dev/shm").unwrap();
        let (from, to) = (dir.path().join("from"), dir.path().join("to"));
        fs::create_dir(&from).unwrap();
        fs::create_dir(&to).unwrap();
        let request = JobRequest::Copy {
            sources: sources(&from),
            dest_dir: to.clone(),
            on_conflict: ConflictStrategy::AutoRename,
        };
        let report = run_until(request, |p| {
            p.current.as_ref().is_some_and(|c| c.ends_with("big.bin"))
                && p.bytes_done >= 2 * CHUNK as u64
        });
        assert_eq!(report.status, JobStatus::Cancelled);
        assert_eq!(report.created, [to.join("done.bin")]);
        // No `folder`, no `.part` file.
        assert_eq!(names(&to), ["done.bin"]);
        assert_eq!(names(&from), ["done.bin", "folder"]);
        assert_eq!(fs::metadata(from.join("folder/sub/big.bin")).unwrap().len(), 8 << 20);
    }

    #[test]
    fn cancelling_a_cross_device_move_loses_nothing() {
        let Some((a, b)) = two_disks() else { return };
        let request = JobRequest::Move {
            sources: vec![sources(a.path()).remove(1)],
            dest_dir: b.path().to_owned(),
            on_conflict: ConflictStrategy::Overwrite,
        };
        let report = run_until(request, |p| p.bytes_done >= 3 * CHUNK as u64);
        assert_eq!(report.status, JobStatus::Cancelled);
        assert!(names(b.path()).is_empty());
        assert_eq!(names(&a.path().join("folder")), ["a.txt", "sub"]);
        assert_eq!(fs::metadata(a.path().join("folder/sub/big.bin")).unwrap().len(), 8 << 20);
    }

    #[test]
    fn cross_device_move_copies_verifies_and_removes_the_source() {
        let Some((a, b)) = two_disks() else { return };
        let folder = sources(a.path()).remove(1);
        symlink("a.txt", folder.join("link")).unwrap();
        fs::set_permissions(folder.join("a.txt"), Permissions::from_mode(0o640)).unwrap();
        let modified = fs::metadata(folder.join("a.txt")).unwrap().modified().unwrap();
        let request = JobRequest::Move {
            sources: vec![folder.clone()],
            dest_dir: b.path().to_owned(),
            on_conflict: ConflictStrategy::Skip,
        };
        let report = run_until(request, |_| false);
        assert_eq!(report.status, JobStatus::Completed);
        assert!(report.failures.is_empty(), "{:?}", report.failures);
        assert!(!exists(&folder));
        let moved = b.path().join("folder");
        assert_eq!(fs::read(moved.join("sub/big.bin")).unwrap(), vec![7; 8 * CHUNK]);
        assert_eq!(fs::read_link(moved.join("link")).unwrap(), Path::new("a.txt"));
        let meta = fs::metadata(moved.join("a.txt")).unwrap();
        assert_eq!(meta.mode() & 0o777, 0o640);
        assert_eq!(meta.modified().unwrap(), modified);
    }

    #[test]
    fn cross_device_move_that_fails_partly_keeps_the_source_whole() {
        let Some((a, b)) = two_disks() else { return };
        let folder = sources(a.path()).remove(1);
        // A socket cannot be copied.
        let _socket = std::os::unix::net::UnixListener::bind(folder.join("socket")).unwrap();
        let request = JobRequest::Move {
            sources: vec![folder.clone()],
            dest_dir: b.path().to_owned(),
            on_conflict: ConflictStrategy::AutoRename,
        };
        let report = run_until(request, |_| false);
        assert!(matches!(report.failures[..], [Error::Unsupported { .. }]));
        assert!(report.created.is_empty());
        assert!(names(b.path()).is_empty());
        assert_eq!(names(&folder), ["a.txt", "socket", "sub"]);
    }

    #[test]
    fn a_source_that_changes_while_it_is_read_fails_verification() {
        let dir = tempfile::tempdir().unwrap();
        let (source, copy) = (dir.path().join("a"), dir.path().join("b"));
        fs::write(&source, "before").unwrap();
        fs::write(&copy, "before").unwrap();
        let meta = fs::symlink_metadata(&source).unwrap();
        let token = CancelToken::default();
        let mut emit = |_: Progress| {};
        let mut engine = Engine::new(JobKind::Move, &token, &mut emit);
        let good = crc32fast::hash(b"before");
        assert!(engine.verify(&source, &meta, &copy, &copy, good).is_ok());
        assert!(engine.verify(&source, &meta, &copy, &copy, good ^ 1).is_err());
        fs::write(&source, "longer than before").unwrap();
        assert!(engine.verify(&source, &meta, &copy, &copy, good).is_err());
    }
}
