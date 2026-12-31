//! The frame limit of games that MangoHud runs in. MangoHud reads its file
//! again when it changes.

use std::path::{Path, PathBuf};
use std::{fs, io};

const KEY: &str = "fps_limit";

fn path() -> PathBuf {
    crate::config::config_home().join("MangoHud/MangoHud.conf")
}

/// Sets the line, or adds it; all others stay.
fn with_limit(conf: &str, limit: u32) -> String {
    let is_limit = |line: &str| {
        let key = line.split_once('=').map_or(line, |(key, _)| key);
        key.trim() == KEY
    };
    let new = format!("{KEY}={limit}");
    let mut found = false;
    let mut lines: Vec<&str> = Vec::new();
    for line in conf.lines() {
        if !is_limit(line) {
            lines.push(line);
        } else if !std::mem::replace(&mut found, true) {
            lines.push(&new);
        }
    }
    if !found {
        lines.push(&new);
    }
    lines.join("\n") + "\n"
}

/// 0 is no limit. Blocks.
pub fn set_fps_limit(limit: u32) -> io::Result<()> {
    set_in(&path(), limit)
}

fn set_in(path: &Path, limit: u32) -> io::Result<()> {
    // Someone's own file may lie elsewhere, behind a link.
    let path = fs::canonicalize(path).unwrap_or_else(|_| path.into());
    crate::atomic::edit(
        &path,
        |old| Ok(with_limit(old.unwrap_or_default(), limit)),
        || Ok(()),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_limit_changes() {
        assert_eq!(with_limit("", 60), "fps_limit=60\n");
        let conf = "# mine\nfps_limit = 30,60\nfps_limit_method=late\nfps_limit\ngpu_stats\n";
        let new = "# mine\nfps_limit=144\nfps_limit_method=late\ngpu_stats\n";
        assert_eq!(with_limit(conf, 144), new);
        assert_eq!(
            with_limit("#fps_limit=1\n", 0),
            "#fps_limit=1\nfps_limit=0\n"
        );
    }
}
