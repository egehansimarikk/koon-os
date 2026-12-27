// SPDX-License-Identifier: GPL-3.0-or-later
//! Shell scripts that stand in for other programs in the tests.

use std::{path::Path, process::Command};

/// Writes an executable script.
///
/// Another process writes it, because the tests run in parallel: a program that another test
/// starts meanwhile would inherit a file open for writing here, and until it has closed it,
/// starting the script fails with "Text file busy".
pub fn write(path: &Path, script: &str) {
    let status = Command::new("/bin/sh")
        .args(["-c", r#"printf %s "$2" > "$1" && chmod 755 "$1""#, "sh"])
        .arg(path)
        .arg(script)
        .status()
        .unwrap();
    assert!(status.success(), "cannot write {}", path.display());
}
