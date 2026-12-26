//! Follows `theme.toml` while a program runs.

use std::io;
use std::mem::MaybeUninit;
use std::os::fd::OwnedFd;
use std::path::{Path, PathBuf};
use std::thread;

use rustix::fs::inotify::{self, CreateFlags, WatchFlags};

use crate::file::{FILE, LEGACY_FILE, ThemeFile, folder};
use crate::{Mode, Palette};

/// Calls `changed` with the new theme whenever it changes, from a thread of its
/// own that sleeps in between. `false` ends it.
pub fn watch(changed: impl FnMut(ThemeFile) -> bool + Send + 'static) {
    watch_folder(folder(), changed);
}

pub fn watch_folder(folder: PathBuf, mut changed: impl FnMut(ThemeFile) -> bool + Send + 'static) {
    // Read before the thread starts: nothing that changes from now on is lost.
    let mut last = ThemeFile::load_from(&folder);
    let run = move || {
        let result = open(&folder).and_then(|events| {
            loop {
                // The first time, for a change before the watch began.
                let theme = ThemeFile::load_from(&folder);
                if theme != last {
                    last = theme.clone();
                    if !changed(theme) {
                        return Ok(());
                    }
                }
                wait(&events)?;
            }
        });
        if let Err(e) = result {
            eprintln!("colours no longer follow {}: {e}", folder.display());
        }
    };
    if let Err(e) = thread::Builder::new().name("koon-theme".into()).spawn(run) {
        eprintln!("colours do not follow the wallpaper: {e}");
    }
}

/// Watches the folder: programs replace the file, which would end a watch on
/// the file itself.
fn open(folder: &Path) -> io::Result<OwnedFd> {
    std::fs::create_dir_all(folder)?;
    let events = inotify::init(CreateFlags::CLOEXEC)?;
    let kinds = WatchFlags::CLOSE_WRITE | WatchFlags::MOVED_TO | WatchFlags::DELETE;
    inotify::add_watch(&events, folder, kinds | WatchFlags::ONLYDIR)?;
    Ok(events)
}

/// Sleeps until one of the theme files changed.
fn wait(events: &OwnedFd) -> io::Result<()> {
    let mut buffer = [MaybeUninit::uninit(); 4096];
    let mut events = inotify::Reader::new(events, &mut buffer);
    loop {
        match events.next() {
            Ok(event) => {
                let name = event.file_name().map(|name| name.to_bytes());
                if [FILE, LEGACY_FILE].iter().any(|file| Some(file.as_bytes()) == name) {
                    return Ok(());
                }
            }
            Err(rustix::io::Errno::INTR) => {}
            Err(e) => return Err(e.into()),
        }
    }
}

/// Gives a window its colours and keeps them up to date. `apply` is the
/// `apply_theme` of [`theme_bindings!`](crate::theme_bindings).
///
/// Call it before the window is shown, or it opens in the fallback colours.
pub fn start<W: slint::ComponentHandle + 'static>(ui: &W, apply: fn(&W, &Palette, Mode)) {
    let theme = ThemeFile::load();
    apply(ui, &theme.palette(), theme.mode());
    let ui = ui.as_weak();
    watch(move |theme| {
        let palette = theme.palette();
        ui.upgrade_in_event_loop(move |ui| apply(&ui, &palette, theme.mode())).is_ok()
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Seed;
    use std::sync::mpsc::channel;
    use std::time::Duration;

    #[test]
    fn reports_each_change_once() {
        let folder = tempfile::tempdir().unwrap();
        // The first login: the folder does not exist yet.
        let folder = folder.path().join("koon");
        let (tx, themes) = channel();
        watch_folder(folder.clone(), move |theme| tx.send(theme).is_ok());
        let next = || themes.recv_timeout(Duration::from_secs(5)).unwrap().seed;

        let orange = Some(Seed::new(0xf9_7316));
        let green = Some(Seed::new(0x22_c55e));
        let save = |seed| ThemeFile { seed, ..Default::default() }.save_to(&folder).unwrap();
        save(orange);
        assert_eq!(next(), orange);
        // Neither another file nor the same content is a change.
        std::fs::write(folder.join("shell.toml"), "").unwrap();
        save(orange);
        save(green);
        assert_eq!(next(), green);
        std::fs::remove_file(folder.join(FILE)).unwrap();
        assert_eq!(next(), None);
    }
}
