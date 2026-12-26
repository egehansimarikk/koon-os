use std::io;
use std::path::{Path, PathBuf};

use thiserror::Error;

pub type Result<T, E = FileManagerError> = std::result::Result<T, E>;

/// Why a name typed by the user cannot be used.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum NameProblem {
    #[error("Enter a name")]
    Empty,
    #[error("“.” and “..” are reserved names")]
    Reserved,
    #[error("A name can’t contain “/”")]
    Slash,
    #[error("The name contains an invalid character")]
    Nul,
    #[error("The name is too long")]
    TooLong,
}

/// Everything that can go wrong. The messages are written for the user and
/// name the item, not the system call.
#[derive(Debug, Error)]
pub enum FileManagerError {
    #[error("“{}” no longer exists", label(.path))]
    NotFound { path: PathBuf },
    #[error("You don’t have permission to access “{}”", label(.path))]
    PermissionDenied { path: PathBuf },
    #[error("“{}” already exists", label(.path))]
    AlreadyExists { path: PathBuf },
    #[error("“{}” is not a folder", label(.path))]
    NotADirectory { path: PathBuf },
    #[error("{0}")]
    InvalidName(NameProblem),
    #[error("“{}” can’t be placed inside itself", label(.path))]
    IntoItself { path: PathBuf },
    #[error("“{}” is already here", label(.path))]
    SameFile { path: PathBuf },
    /// A folder would replace a file or the other way round. Refused, because
    /// replacing a folder would delete everything in it.
    #[error("“{}” exists as a different kind of item and was not replaced", label(.path))]
    TypeMismatch { path: PathBuf },
    #[error("“{}” is a device, pipe or socket and can’t be copied", label(.path))]
    Unsupported { path: PathBuf },
    #[error("There isn’t enough free space for “{}”", label(.path))]
    NoSpace { path: PathBuf },
    #[error("“{}” is on a read-only disk", label(.path))]
    ReadOnly { path: PathBuf },
    #[error("The copy of “{}” doesn’t match the original, which was kept", label(.path))]
    VerificationFailed { path: PathBuf },
    #[error("“{}” is a system or home folder and can’t be moved to the trash", label(.path))]
    Protected { path: PathBuf },
    #[error("“{}” is already in the trash", label(.path))]
    AlreadyInTrash { path: PathBuf },
    #[error("“{}” couldn’t be moved to the trash: {message}", label(.path))]
    Trash { path: PathBuf, message: String },
    #[error("“{}” couldn’t be opened: {message}", label(.path))]
    Open { path: PathBuf, message: String },
    /// A file is open on the device, or a program works in one of its folders.
    #[error("“{device}” is in use. Close the files and programs that use it, then try again")]
    DeviceBusy { device: String },
    /// The password prompt was closed without an answer.
    #[error("“{device}” was left as it is, because the password prompt was cancelled")]
    AuthorizationCancelled { device: String },
    #[error("You don’t have permission to use “{device}”")]
    DeviceDenied { device: String },
    #[error("“{device}” is encrypted and has to be unlocked first")]
    DeviceLocked { device: String },
    #[error("“{device}” is no longer connected")]
    DeviceGone { device: String },
    #[error("“{device}”: {message}")]
    Device { device: String, message: String },
    /// UDisks2 is not installed or does not answer.
    #[error("Devices aren’t available: {message}")]
    DevicesUnavailable { message: String },
    #[error("Cancelled")]
    Cancelled,
    /// A worker thread could not be started or stopped unexpectedly.
    #[error("The operation stopped unexpectedly: {0}")]
    Worker(String),
    #[error("“{}”: {source}", label(.path))]
    Io { path: PathBuf, source: io::Error },
}

/// The last component of a path, or the whole path for `/`.
fn label(path: &Path) -> String {
    path.file_name().map_or_else(|| path.to_string_lossy(), |n| n.to_string_lossy()).into_owned()
}

impl FileManagerError {
    /// Classifies an I/O error that happened on `path`.
    pub fn io(path: impl Into<PathBuf>, source: io::Error) -> Self {
        use io::ErrorKind as K;
        let path = path.into();
        match source.kind() {
            K::NotFound => Self::NotFound { path },
            K::PermissionDenied => Self::PermissionDenied { path },
            K::AlreadyExists => Self::AlreadyExists { path },
            K::NotADirectory => Self::NotADirectory { path },
            K::StorageFull | K::QuotaExceeded => Self::NoSpace { path },
            K::ReadOnlyFilesystem => Self::ReadOnly { path },
            _ => Self::Io { path, source },
        }
    }

    /// Whether going on with the next item is pointless.
    pub(crate) fn stops_job(&self) -> bool {
        matches!(self, Self::Cancelled | Self::NoSpace { .. } | Self::ReadOnly { .. })
    }
}

/// `result.at(path)`: attach the path to an I/O error.
pub(crate) trait At<T> {
    fn at(self, path: &Path) -> Result<T>;
}

impl<T> At<T> for io::Result<T> {
    fn at(self, path: &Path) -> Result<T> {
        self.map_err(|e| FileManagerError::io(path, e))
    }
}

impl<T> At<T> for rustix::io::Result<T> {
    fn at(self, path: &Path) -> Result<T> {
        self.map_err(|e| FileManagerError::io(path, e.into()))
    }
}

/// Checks a file name typed by the user.
pub fn check_name(name: &str) -> Result<()> {
    let problem = match name {
        n if n.trim().is_empty() => NameProblem::Empty,
        "." | ".." => NameProblem::Reserved,
        n if n.contains('/') => NameProblem::Slash,
        n if n.contains('\0') => NameProblem::Nul,
        n if n.len() > 255 => NameProblem::TooLong,
        _ => return Ok(()),
    };
    Err(FileManagerError::InvalidName(problem))
}
