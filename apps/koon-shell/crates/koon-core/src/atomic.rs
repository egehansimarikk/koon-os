//! Serialize the complete read/modify/apply transaction on a stable sidecar.
//! Never follow a symlink or truncate an existing file in place.
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

fn replace(path: &Path, data: &str) -> io::Result<()> {
    let dir = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(format!(".{}.new", std::process::id()));
    let mut file = OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(&tmp)?;
    let result = (|| {
        file.write_all(data.as_bytes())?;
        if let Ok(meta) = path.symlink_metadata() {
            if !meta.is_file() {
                return Err(io::Error::other(format!(
                    "Not a regular file: {}",
                    path.display()
                )));
            }
            file.set_permissions(meta.permissions())?;
        }
        file.sync_all()?;
        fs::rename(&tmp, path)?;
        File::open(dir)?.sync_all()
    })();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}

pub fn edit(
    path: &Path,
    change: impl FnOnce(Option<&str>) -> io::Result<String>,
    apply: impl FnOnce() -> io::Result<()>,
) -> io::Result<()> {
    let dir = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    fs::create_dir_all(dir)?;
    let sidecar = |suffix: &str| {
        dir.join(format!(
            ".{}.koon-{suffix}",
            path.file_name().unwrap().to_string_lossy()
        ))
    };
    let lock = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(sidecar("lock"))?;
    lock.lock()?;
    let old = match path.symlink_metadata() {
        Ok(m) if m.is_file() => Some(fs::read_to_string(path)?),
        Ok(_) => {
            return Err(io::Error::other(format!(
                "Refusing to replace {}",
                path.display()
            )));
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Err(e) => return Err(e),
    };
    let new = change(old.as_deref())?;
    if old.as_ref() == Some(&new) {
        return Ok(());
    }
    if let Some(text) = &old {
        let original = sidecar("original");
        if !original.try_exists()? {
            replace(&original, text)?;
        }
        replace(&sidecar("previous"), text)?;
    }
    replace(path, &new)?;
    if let Err(e) = apply() {
        if let Some(text) = &old {
            replace(path, text)?;
        } else {
            fs::remove_file(path)?;
        }
        return Err(e);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn failed_apply_preserves_original_and_comments() {
        let dir = std::env::temp_dir().join(format!("koon-atomic-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("session.ini");
        fs::write(&path, "# mine").unwrap();
        assert!(
            edit(
                &path,
                |_| Ok("bad".into()),
                || Err(io::Error::other("reload"))
            )
            .is_err()
        );
        assert_eq!(fs::read_to_string(&path).unwrap(), "# mine");
        assert_eq!(
            fs::read_to_string(dir.join(".session.ini.koon-original")).unwrap(),
            "# mine"
        );
        std::os::unix::fs::symlink(&path, dir.join("link")).unwrap();
        assert!(edit(&dir.join("link"), |_| Ok("bad".into()), || Ok(())).is_err());
        fs::remove_dir_all(dir).unwrap();
    }
}
