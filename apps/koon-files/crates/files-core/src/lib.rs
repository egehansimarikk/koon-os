//! The backend of koon-files. Nothing here knows about a user interface:
//! directory listings, sorting and filtering, navigation history, places,
//! devices, free space, and file operations that run on worker threads.

mod conflict;
pub mod devices;
mod engine;
mod entry;
mod error;
pub mod format;
mod history;
mod jobs;
mod listing;
mod open;
mod places;
mod space;
mod trash;
mod view;

pub use conflict::{ConflictStrategy, conflicts, unique_path};
pub use entry::{Category, Entry};
pub use error::{FileManagerError, NameProblem, Result, check_name};
pub use history::History;
pub use jobs::{
    CancelToken, JobEvent, JobHandle, JobKind, JobReport, JobRequest, JobStatus, Progress,
    spawn_job, spawn_job_with,
};
pub use listing::{Listing, list_directory};
pub use open::open;
pub use places::{Place, PlaceKind, home_dir, places};
pub use space::{DiskSpace, disk_space};
pub use trash::{is_in_trash, move_to_trash, trash_files_dir};
pub use view::{SortBy, SortOrder, ViewOptions, arrange};
