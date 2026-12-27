//! Kōon apps that are already part of the system: preinstalled in an OS image
//! such as Kōon OS, or installed system-wide by a package manager.
//!
//! The store only shows and starts these. It never updates or removes them,
//! and offers no second copy in the home folder, except a newer release of an
//! app marked `over_system` (Prism).
//!
//! [`Lookup::find`] looks for each app's program in the system's folders and in
//! `PATH`, leaving out everything in the home folder (those are the user's own
//! copies). [`identify`] then asks `rpm`, where there is one, which package
//! owns each program: that gives the installed version, and tells a Kōon app
//! from another program of the same name. A program no package owns counts too,
//! since an image may copy files in without one.

use std::collections::HashMap;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::builtin::{self, Builtin};

/// Looked in before `PATH`, which a desktop session may have changed.
const SYSTEM_DIRS: [&str; 3] = ["/usr/bin", "/usr/local/bin", "/bin"];
const RPM_TIMEOUT: Duration = Duration::from_secs(20);

/// A copy of a Kōon app that belongs to the system.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SystemApp {
    /// The program to start.
    pub exec: PathBuf,
    /// The package's version, when a package owns the program.
    pub version: Option<String>,
}

/// By the id of the app in [`builtin::APPS`].
pub type SystemApps = HashMap<&'static str, SystemApp>;

/// Where to look; tests give it temporary folders.
#[derive(Debug, Clone)]
pub struct Lookup {
    dirs: Vec<PathBuf>,
    /// Folders whose programs are not the system's.
    private: Vec<PathBuf>,
}

impl Lookup {
    pub fn new(dirs: impl IntoIterator<Item = PathBuf>, private: impl IntoIterator<Item = PathBuf>) -> Self {
        // A home of `/` would hide every program.
        let private = private.into_iter().filter(|p| p.parent().is_some());
        // Also under their real names: on Fedora Atomic `/home` is `/var/home`.
        let private = private.flat_map(|p| [std::fs::canonicalize(&p).ok(), Some(p)]).flatten().collect();
        Self { dirs: dirs.into_iter().filter(|d| d.is_absolute()).collect(), private }
    }

    /// The system's folders and `PATH`, without the home folder and `store_data`.
    pub fn standard(store_data: &Path) -> Self {
        let path = std::env::var_os("PATH").unwrap_or_default();
        let dirs = SYSTEM_DIRS.iter().map(PathBuf::from).chain(std::env::split_paths(&path));
        Self::new(dirs, [koon_sys::home_dir(), store_data.to_owned()])
    }

    fn is_private(&self, path: &Path) -> bool {
        self.private.iter().any(|p| path.starts_with(p))
    }

    /// Whether `path` is a program of the system.
    fn is_system_program(&self, path: &Path) -> bool {
        let Ok(real) = std::fs::canonicalize(path) else { return false };
        !self.is_private(path)
            && !self.is_private(&real)
            && real.metadata().is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
    }

    /// The apps whose program is there. Only looks at files, so it is quick.
    pub fn find(&self) -> SystemApps {
        builtin::APPS
            .iter()
            .filter_map(|spec| {
                let exec = self
                    .dirs
                    .iter()
                    .flat_map(|dir| spec.commands.iter().map(move |name| dir.join(name)))
                    .find(|path| self.is_system_program(path))?;
                Some((spec.id, SystemApp { exec, version: None }))
            })
            .collect()
    }
}

/// `app` in the light of what `rpm -qf` said owns its program, as
/// `name<TAB>version`. `None`: the package is not one of this app's, so the
/// program is something else with the same name.
fn owned_by(spec: &Builtin, mut app: SystemApp, answer: &str) -> Option<SystemApp> {
    let Some((name, version)) = answer.lines().next().and_then(|line| line.split_once('\t')) else {
        return Some(app);
    };
    if !spec.packages.is_empty() && !spec.packages.contains(&name) {
        return None;
    }
    app.version = Some(version.trim().to_owned()).filter(|v| !v.is_empty());
    Some(app)
}

/// Completes what [`Lookup::find`] gave with what `rpm` knows. Without `rpm`,
/// or for a program no package owns, the app is kept as it is.
pub async fn identify(found: SystemApps) -> SystemApps {
    if koon_sys::which("rpm").is_none() {
        return found;
    }
    let mut identified = SystemApps::new();
    for (id, app) in found {
        let Some(spec) = builtin::find(id) else { continue };
        let path = app.exec.to_string_lossy().into_owned();
        let args = ["-qf", "--queryformat", "%{NAME}\\t%{VERSION}\\n", path.as_str()];
        let app = match koon_sys::run("rpm", &args, RPM_TIMEOUT).await {
            Ok(out) if out.success() => owned_by(spec, app, &out.stdout),
            _ => Some(app),
        };
        if let Some(app) = app {
            identified.insert(id, app);
        }
    }
    identified
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cache::testutil::TempDir;

    fn program(path: &Path, mode: u32) {
        std::fs::create_dir_all(path.parent().expect("a folder")).expect("mkdir");
        std::fs::write(path, b"#!/bin/sh\n").expect("write");
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).expect("chmod");
    }

    #[test]
    fn programs_in_system_folders_are_found_and_the_users_own_are_not() {
        let tmp = TempDir::new();
        let (usr, home) = (tmp.path().join("usr/bin"), tmp.path().join("home/u"));
        program(&usr.join("prism"), 0o755);
        program(&usr.join("koondsp-ui"), 0o755);
        program(&usr.join("koon-hub"), 0o755);
        // Not a program, and a folder with the right name.
        program(&usr.join("koon-notes"), 0o644);
        std::fs::create_dir_all(usr.join("neiro")).expect("mkdir");
        // In the home folder: the user's own copy, also when a system folder links to it.
        program(&home.join(".local/bin/nocturne-deezer"), 0o755);

        let lookup = Lookup::new([home.join(".local/bin"), usr.clone()], [home.clone()]);
        let found = lookup.find();
        let mut ids: Vec<_> = found.keys().copied().collect();
        ids.sort_unstable();
        assert_eq!(ids, ["koon-apps", "koondsp", "prism"]);
        assert_eq!(found["prism"], SystemApp { exec: usr.join("prism"), version: None });
        assert_eq!(found["koon-apps"].exec, usr.join("koon-hub"));

        std::os::unix::fs::symlink(home.join(".local/bin/nocturne-deezer"), usr.join("nocturne-deezer")).expect("link");
        assert!(!lookup.find().contains_key("nocturne"), "a link into the home folder is not the system's");
    }

    #[test]
    fn nothing_is_found_in_empty_or_relative_folders() {
        let tmp = TempDir::new();
        assert!(Lookup::new([tmp.path().join("nope"), PathBuf::from("bin")], []).find().is_empty());
    }

    #[test]
    fn a_home_of_the_root_folder_hides_nothing() {
        let tmp = TempDir::new();
        program(&tmp.path().join("prism"), 0o755);
        let lookup = Lookup::new([tmp.path().to_owned()], [PathBuf::from("/")]);
        assert!(lookup.find().contains_key("prism"));
    }

    #[test]
    fn the_owning_package_gives_the_version_and_unmasks_strangers() {
        let spec = |id: &str| builtin::find(id).expect("built in");
        let app = SystemApp { exec: "/usr/bin/prism".into(), version: None };
        let prism = owned_by(spec("prism"), app.clone(), "prism\t0.1.4\n").expect("ours");
        assert_eq!(prism.version.as_deref(), Some("0.1.4"));
        assert_eq!(owned_by(spec("prism"), app.clone(), "prism-model-checker\t4.8\n"), None);
        // An unreadable answer changes nothing.
        assert_eq!(owned_by(spec("prism"), app.clone(), ""), Some(app.clone()));
        // The suite has no package of its own: any owner will do.
        let suite = owned_by(spec("koon-apps"), app, "koon-hub\t0.2.1\n").expect("kept");
        assert_eq!(suite.version.as_deref(), Some("0.2.1"));
    }
}
