//! File operations on worker threads.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::thread::{self, JoinHandle};

use crate::conflict::ConflictStrategy;
use crate::engine::Engine;
use crate::error::{FileManagerError, Result};

/// A file operation.
#[derive(Debug, Clone)]
pub enum JobRequest {
    Copy {
        sources: Vec<PathBuf>,
        dest_dir: PathBuf,
        on_conflict: ConflictStrategy,
    },
    Move {
        sources: Vec<PathBuf>,
        dest_dir: PathBuf,
        on_conflict: ConflictStrategy,
    },
    Rename {
        path: PathBuf,
        new_name: String,
    },
    /// Creates `name`, or `name (1)` if that is taken.
    CreateFolder {
        parent: PathBuf,
        name: String,
    },
    Trash {
        paths: Vec<PathBuf>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JobKind {
    Copy,
    Move,
    Rename,
    CreateFolder,
    Trash,
}

impl JobRequest {
    pub fn kind(&self) -> JobKind {
        match self {
            Self::Copy { .. } => JobKind::Copy,
            Self::Move { .. } => JobKind::Move,
            Self::Rename { .. } => JobKind::Rename,
            Self::CreateFolder { .. } => JobKind::CreateFolder,
            Self::Trash { .. } => JobKind::Trash,
        }
    }
}

/// How far a job is. The totals grow while a move turns out to need copying.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Progress {
    pub kind: JobKind,
    /// The item being worked on.
    pub current: Option<PathBuf>,
    pub items_done: u64,
    pub items_total: u64,
    pub bytes_done: u64,
    pub bytes_total: u64,
}

impl Progress {
    /// 0.0–1.0, by bytes where there are any, else by items.
    pub fn fraction(&self) -> f32 {
        let (done, total) = if self.bytes_total > 0 {
            (self.bytes_done, self.bytes_total)
        } else {
            (self.items_done, self.items_total)
        };
        if total == 0 { 0.0 } else { (done as f64 / total as f64).min(1.0) as f32 }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JobStatus {
    /// Ran to the end. Some items may have failed ([`JobReport::failures`]).
    Completed,
    /// Stopped by [`CancelToken::cancel`].
    Cancelled,
    /// Given up because of an error that would hit every other item too, such
    /// as a full disk.
    Aborted,
}

/// What a job did.
#[derive(Debug)]
pub struct JobReport {
    pub kind: JobKind,
    pub status: JobStatus,
    /// Where the finished top-level items are now.
    pub created: Vec<PathBuf>,
    /// Existing items kept because of [`ConflictStrategy::Skip`].
    pub skipped: Vec<PathBuf>,
    pub failures: Vec<FileManagerError>,
}

#[derive(Debug)]
pub enum JobEvent {
    Progress(Progress),
    /// Always the last event, and always sent.
    Finished(JobReport),
}

/// Asks a job to stop. Clones refer to the same job.
#[derive(Debug, Clone, Default)]
pub struct CancelToken(Arc<AtomicBool>);

impl CancelToken {
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }

    pub(crate) fn check(&self) -> Result<()> {
        if self.is_cancelled() { Err(FileManagerError::Cancelled) } else { Ok(()) }
    }
}

/// A running job. Dropping it lets the job go on.
#[derive(Debug)]
pub struct JobHandle {
    pub cancel: CancelToken,
    thread: JoinHandle<()>,
}

impl JobHandle {
    /// Cancels the job and waits until it has cleaned up. For the end of the
    /// program, which would otherwise leave temporary files behind.
    pub fn stop(self) {
        self.cancel.cancel();
        // An error means that `sink` panicked. The job is over either way.
        let _ = self.thread.join();
    }
}

/// Starts a job and returns a channel with its events.
pub fn spawn_job(request: JobRequest) -> Result<(JobHandle, Receiver<JobEvent>)> {
    let (tx, events) = mpsc::channel();
    // Fails when nobody listens any more, which is fine.
    let job = spawn_job_with(request, move |event| drop(tx.send(event)))?;
    Ok((job, events))
}

/// Starts a job and hands its events to `sink`, on the worker thread. For
/// event loops that can be woken from another thread, so that no thread has
/// to wait on a channel.
pub fn spawn_job_with(
    request: JobRequest,
    mut sink: impl FnMut(JobEvent) + Send + 'static,
) -> Result<JobHandle> {
    let cancel = CancelToken::default();
    let token = cancel.clone();
    let thread = thread::Builder::new()
        .name("file-operation".into())
        .spawn(move || {
            let kind = request.kind();
            // A bug in here must not leave a progress card that never ends.
            let report = catch_unwind(AssertUnwindSafe(|| {
                Engine::new(kind, &token, &mut |p| sink(JobEvent::Progress(p))).run(request)
            }))
            .unwrap_or_else(|_| JobReport {
                kind,
                status: JobStatus::Aborted,
                created: Vec::new(),
                skipped: Vec::new(),
                failures: vec![FileManagerError::Worker("internal error".into())],
            });
            sink(JobEvent::Finished(report));
        })
        .map_err(|e| FileManagerError::Worker(e.to_string()))?;
    Ok(JobHandle { cancel, thread })
}
