use std::io;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;

use crate::error::{FileManagerError, Result};

/// Opens a file with the user's default application (`xdg-open`).
///
/// The application gets its own process group and no terminal, so it does not
/// share our signals and outlives us. `on_error` runs on a background thread
/// if `xdg-open` later reports that it could not open the file.
pub fn open(path: &Path, on_error: impl FnOnce(FileManagerError) + Send + 'static) -> Result<()> {
    open_with("xdg-open", path, on_error)
}

fn open_with(
    program: &str,
    path: &Path,
    on_error: impl FnOnce(FileManagerError) + Send + 'static,
) -> Result<()> {
    // Follows links: a broken one is reported here instead of by a dialog of
    // whatever application comes up.
    if let Err(e) = std::fs::metadata(path) {
        return Err(FileManagerError::io(path, e));
    }
    let path: PathBuf = path.to_owned();
    let failed = |path: &Path, message: &str| FileManagerError::Open {
        path: path.to_owned(),
        message: message.to_owned(),
    };
    let mut child = Command::new(program)
        .arg(&path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
        .map_err(|e| match e.kind() {
            io::ErrorKind::NotFound => failed(&path, &format!("{program} is not installed")),
            _ => FileManagerError::io(&path, e),
        })?;
    // Somebody has to wait for the child, or it stays behind as a zombie.
    let reaper = thread::Builder::new().name("xdg-open".into()).spawn(move || {
        // Exit codes of xdg-open: 3 = no application, 4 = the action failed.
        // Others may be the application's own and are none of our business.
        if let Ok(status) = child.wait() {
            match status.code() {
                Some(3) => on_error(failed(&path, "no application is set for this type")),
                Some(4) => on_error(failed(&path, "the application reported an error")),
                _ => {}
            }
        }
    });
    reaper.map(drop).map_err(|e| FileManagerError::Worker(e.to_string()))
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;
    use std::sync::mpsc;
    use std::time::Duration;

    use super::*;

    #[test]
    fn missing_files_and_programs_are_errors() {
        let dir = tempfile::tempdir().unwrap();
        let missing = open(&dir.path().join("nope"), |_| {});
        assert!(matches!(missing, Err(FileManagerError::NotFound { .. })));
        let no_program = open_with("/nonexistent/xdg-open", dir.path(), |_| {});
        assert!(matches!(no_program, Err(FileManagerError::Open { .. })));
    }

    #[test]
    fn exit_code_3_is_reported() {
        let dir = tempfile::tempdir().unwrap();
        let fake = dir.path().join("fake-open");
        std::fs::write(&fake, "#!/bin/sh\nexit 3\n").unwrap();
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
        let (tx, rx) = mpsc::channel();
        open_with(fake.to_str().unwrap(), dir.path(), move |e| tx.send(e).unwrap()).unwrap();
        let error = rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(error.to_string().contains("no application"));
    }
}
