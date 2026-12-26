use std::path::Path;

use crate::error::{At, Result};

/// Space on the file system that holds a path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DiskSpace {
    /// Free for this user (without the blocks reserved for root).
    pub available: u64,
    pub total: u64,
}

pub fn disk_space(path: &Path) -> Result<DiskSpace> {
    let stat = rustix::fs::statvfs(path).at(path)?;
    Ok(DiskSpace {
        available: stat.f_bavail.saturating_mul(stat.f_frsize),
        total: stat.f_blocks.saturating_mul(stat.f_frsize),
    })
}
