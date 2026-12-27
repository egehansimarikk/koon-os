//! The store as a user meets it: messages go in, and the window's state and
//! the task queue are checked. The window runs on Slint's testing backend, so
//! no display is needed; nothing here touches the network or runs `flatpak`
//! (the tasks the app returns are dropped, not run).

use koon_i18n::Lang;
use koon_m3::koon_theme::{Mode, Palette, Seed, ThemeFile};
use koon_m3::testing::Ui;
use slint::{ComponentHandle, Model};

use crate::app::{App, Env, Launch, Message};
use crate::cache::{Cache, testutil::TempDir};
use crate::flathub::Apps;
use crate::flatpak::{self, Flathub, InstalledApp, Scope, Update};
use crate::install::{self, Dirs, InstalledKoon};
use crate::koon_manifest::{Loaded, Manifest, ManifestError};
use crate::models::{AppEntry, AppSource, Asset, AssetKind, TaskPhase};
use crate::net::NetError;
use crate::settings::{Accent, Settings};
use crate::system_apps::Lookup;
use crate::{Scheme, Store, Theme, view};

struct Rig {
    ui: Ui<App>,
    _tmp: TempDir,
}

fn rig_with(settings: Settings) -> Rig {
    rig_on(TempDir::new(), settings)
}

/// A machine whose system has `programs` (links to `true`, so starting one does nothing).
fn rig_with_system(programs: &[&str]) -> Rig {
    let tmp = TempDir::new();
    let bin = tmp.path().join("usr/bin");
    std::fs::create_dir_all(&bin).expect("mkdir");
    for name in programs {
        std::os::unix::fs::symlink("/usr/bin/true", bin.join(name)).expect("link");
    }
    rig_on(tmp, Settings::default())
}

fn rig_on(tmp: TempDir, settings: Settings) -> Rig {
    let env = Env {
        settings_file: tmp.path().join("settings.json"),
        cache: Cache::new(tmp.path().join("cache")),
        dirs: Dirs {
            data: tmp.path().join("data"),
            downloads: tmp.path().join("downloads"),
            share: tmp.path().join("share"),
            system_share: Vec::new(),
            refresh_menu: false,
        },
        system: Lookup::new([tmp.path().join("usr/bin")], []),
        arch: "x86_64",
        update_dir: tmp.path().join("update"),
    };
    let (app, _boot) = App::new(Launch { env, settings, settings_problem: None, open: None });
    // The tests read English whatever the machine speaks.
    app.shared.lang.set(Lang::En);
    Rig { ui: Ui::new(app, view::window), _tmp: tmp }
}

fn rig() -> Rig {
    rig_with(Settings { accent: Accent::Violet, ..Settings::default() })
}

impl Rig {
    fn send(&mut self, message: Message) {
        self.ui.send(message);
    }

    fn store(&self) -> Store<'_> {
        self.ui.window.global::<Store>()
    }

    /// The window's colours in the dark theme.
    fn colors(&self) -> Scheme {
        self.ui.window.global::<Theme>().get_dark_scheme()
    }

    /// The names of the rows of a model.
    fn names(model: slint::ModelRc<crate::AppRow>) -> Vec<String> {
        model.iter().map(|r| r.name.to_string()).collect()
    }

    fn task(&self, id: u64) -> TaskPhase {
        self.ui.app.statuses().find(|s| s.id == id).map(|s| s.phase).expect("the task exists")
    }

    fn toast(&self) -> (bool, String) {
        let store = self.store();
        (store.get_toast_visible(), store.get_toast_text().to_string())
    }

    fn popular(&mut self, apps: Vec<AppEntry>) {
        self.send(Message::PopularLoaded(Ok(Apps { apps, stale: false })));
    }

    fn flatpak_ready(&mut self) {
        self.send(Message::FlatpakProbed(Flathub::Remotes { user: true, system: false }));
    }

    fn manifest(&mut self, apps: Vec<AppEntry>) {
        self.send(Message::ManifestLoaded(Ok(Loaded { manifest: Manifest { apps, skipped: 0 }, stale: false })));
    }

    /// The card of `key` among the popular apps.
    fn card(&self, key: &str) -> crate::AppRow {
        self.store().get_popular().iter().find(|r| r.key == key).unwrap_or_else(|| panic!("no card {key}"))
    }
}

fn flathub_app(id: &str, name: &str) -> AppEntry {
    AppEntry {
        id: id.into(),
        source: Some(AppSource::Flathub),
        name: name.into(),
        summary: format!("{name} does things"),
        flatpak_id: Some(id.into()),
        ..AppEntry::default()
    }
}

fn koon_app(id: &str, name: &str, assets: Vec<Asset>) -> AppEntry {
    AppEntry {
        id: id.into(),
        source: Some(AppSource::Koon),
        name: name.into(),
        summary: format!("{name} for Kōon"),
        version: Some("1.0.0".into()),
        assets,
        ..AppEntry::default()
    }
}

fn asset(kind: AssetKind) -> Asset {
    Asset { kind, arch: "x86_64".into(), url: "https://example.org/a".into(), size: None, sha256: None, exec: None }
}

fn installed(id: &str, name: &str) -> InstalledApp {
    InstalledApp {
        id: id.into(),
        name: name.into(),
        version: Some("1.0".into()),
        branch: "stable".into(),
        origin: "flathub".into(),
    }
}

#[test]
fn it_starts_with_both_sources_loading_and_needs_no_manifest_address() {
    let rig = rig();
    let store = rig.store();
    assert_eq!(store.get_page(), 0);
    assert_eq!(rig.ui.app.settings.manifest_url, "", "nothing is configured");
    assert_eq!(store.get_koon_state(), 1, "the Kōon apps load by themselves, as Flathub does");
    assert!(!store.get_manifest_custom());
    assert_eq!(store.get_flathub_state(), 1);
    assert_eq!(store.get_flatpak_state(), 0);
    assert!(!store.get_detail_open() && !store.get_search_active());
}

#[test]
fn both_sources_fill_their_lists() {
    let mut rig = rig();
    rig.manifest(vec![koon_app("prism", "Prism", vec![]), koon_app("neiro", "Neiro", vec![])]);
    rig.popular(vec![flathub_app("org.a.One", "One"), flathub_app("org.b.Two", "Two")]);
    let store = rig.store();
    assert_eq!((store.get_koon_state(), store.get_flathub_state()), (0, 0));
    assert_eq!(Rig::names(store.get_featured_koon()), ["Prism", "Neiro"]);
    assert_eq!(Rig::names(store.get_popular()), ["One", "Two"]);
    let prism = store.get_featured_koon().row_data(0).expect("a row");
    assert_eq!((prism.source, prism.key.as_str(), prism.initial.as_str()), (0, "koon:prism", "P"));
    assert_eq!(prism.meta, "v1.0.0");
    assert_eq!(rig.card("flathub:org.a.One").source, 1);
}

#[test]
fn offline_and_broken_sources_have_their_own_states() {
    let mut rig = rig();
    rig.send(Message::PopularLoaded(Err(crate::flathub::FlathubError::Net(NetError::Offline))));
    rig.send(Message::ManifestLoaded(Err(ManifestError::Malformed("eof".into()))));
    assert_eq!(rig.store().get_flathub_state(), 3);
    assert_eq!(rig.store().get_koon_state(), 4);
    assert!(rig.store().get_koon_detail().contains("eof"), "the reason is shown");

    rig.send(Message::ManifestLoaded(Ok(Loaded { manifest: Manifest::default(), stale: false })));
    assert_eq!(rig.store().get_koon_state(), 5, "valid but empty");

    // An old saved answer is shown, with a note.
    rig.send(Message::PopularLoaded(Ok(Apps { apps: vec![flathub_app("org.a.One", "One")], stale: true })));
    assert_eq!(rig.store().get_flathub_state(), 0);
    assert!(rig.store().get_stale());
    rig.popular(vec![flathub_app("org.a.One", "One")]);
    assert!(!rig.store().get_stale());
}

#[test]
fn flathub_stays_usable_when_the_manifest_fails() {
    let mut rig = rig();
    rig.send(Message::ManifestLoaded(Err(ManifestError::Net(NetError::Offline))));
    rig.popular(vec![flathub_app("org.a.One", "One")]);
    assert_eq!(rig.store().get_koon_state(), 3);
    assert_eq!(rig.store().get_flathub_state(), 0);
}

#[test]
fn search_answers_from_the_manifest_at_once_and_adds_flathub_later() {
    let mut rig = rig();
    rig.manifest(vec![koon_app("notes", "Kōon Notes", vec![]), koon_app("prism", "Prism", vec![])]);
    rig.send(Message::SearchEdited("notes".into()));
    let store = rig.store();
    assert!(store.get_search_active());
    assert_eq!(store.get_search_state(), 0, "the Kōon match is shown while Flathub is still loading");
    assert_eq!(Rig::names(store.get_search_results()), ["Kōon Notes"]);

    let generation = rig.ui.app.search_gen;
    rig.send(Message::SearchLoaded(
        generation,
        Ok(Apps { apps: vec![flathub_app("org.q.Notes", "Quick Notes")], stale: false }),
    ));
    assert_eq!(Rig::names(rig.store().get_search_results()), ["Kōon Notes", "Quick Notes"]);

    // An answer for an older query is ignored.
    rig.send(Message::SearchEdited("notes app".into()));
    rig.send(Message::SearchLoaded(
        generation,
        Ok(Apps { apps: vec![flathub_app("org.z.Z", "Zed notes app")], stale: false }),
    ));
    assert!(!Rig::names(rig.store().get_search_results()).contains(&"Zed notes app".to_owned()));

    rig.send(Message::SearchEdited("".into()));
    assert!(!rig.store().get_search_active());
}

#[test]
fn a_search_with_no_matches_or_no_network_says_so() {
    let mut rig = rig();
    rig.send(Message::SearchEdited("zzz".into()));
    assert_eq!(rig.store().get_search_state(), 1, "loading");
    let generation = rig.ui.app.search_gen;
    rig.send(Message::SearchLoaded(generation, Ok(Apps { apps: vec![], stale: false })));
    assert_eq!(rig.store().get_search_state(), 5);
    rig.send(Message::SearchLoaded(generation, Err(crate::flathub::FlathubError::Net(NetError::Timeout))));
    assert_eq!(rig.store().get_search_state(), 3);
    rig.send(Message::SearchLoaded(generation, Err(crate::flathub::FlathubError::Format("x".into()))));
    assert_eq!(rig.store().get_search_state(), 4);
}

#[test]
fn flatpak_operations_run_one_at_a_time_and_report_progress() {
    let mut rig = rig();
    rig.flatpak_ready();
    rig.popular(vec![flathub_app("org.a.One", "One"), flathub_app("org.b.Two", "Two")]);
    assert_eq!(rig.card("flathub:org.a.One").action, 0);

    rig.send(Message::AppAction("flathub:org.a.One".into()));
    rig.send(Message::AppAction("flathub:org.b.Two".into()));
    assert_eq!((rig.task(1), rig.task(2)), (TaskPhase::Running, TaskPhase::Queued));
    let (first, second) = (rig.card("flathub:org.a.One"), rig.card("flathub:org.b.Two"));
    assert_eq!((first.action, first.label.as_str()), (3, "Installing…"));
    assert_eq!((second.action, second.label.as_str()), (3, "Waiting…"));
    assert!(first.indeterminate, "flatpak gives no percentage on a pipe");
    assert_eq!(rig.store().get_active_tasks(), 2);

    // A step line, then one with numbers (as a terminal build prints them).
    let step = flatpak::parse_progress("Installing runtime/org.gnome.Platform/x86_64/48").expect("progress");
    rig.send(Message::FlatpakEvent(1, flatpak::Event::Progress(step)));
    let numbered = flatpak::parse_progress("Installing 1/2… 50%").expect("progress");
    rig.send(Message::FlatpakEvent(1, flatpak::Event::Progress(numbered)));
    let first = rig.card("flathub:org.a.One");
    assert!(!first.indeterminate);
    assert!((first.progress - 0.25).abs() < 1e-5, "{}", first.progress);

    rig.send(Message::FlatpakEvent(1, flatpak::Event::Done(0)));
    assert_eq!(rig.task(1), TaskPhase::Done);
    assert_eq!(rig.task(2), TaskPhase::Running, "the next one starts when the first is done");
    assert_eq!(rig.toast(), (true, "One installed".into()));

    rig.send(Message::InstalledLoaded(Scope::User, Ok(vec![installed("org.a.One", "One")])));
    assert_eq!(rig.card("flathub:org.a.One").action, 1);
    assert_eq!(rig.card("flathub:org.a.One").label, "Installed");
}

#[test]
fn a_failed_install_says_why_and_lets_the_next_one_go() {
    let mut rig = rig();
    rig.flatpak_ready();
    rig.popular(vec![flathub_app("org.a.One", "One"), flathub_app("org.b.Two", "Two")]);
    rig.send(Message::AppAction("flathub:org.a.One".into()));
    rig.send(Message::AppAction("flathub:org.b.Two".into()));
    rig.send(Message::FlatpakEvent(1, flatpak::Event::Line { text: "Looking for matches…".into(), error: false }));
    rig.send(Message::FlatpakEvent(
        1,
        flatpak::Event::Line { text: "error: No remote refs found for ‘org.a.One’".into(), error: true },
    ));
    rig.send(Message::FlatpakEvent(1, flatpak::Event::Done(1)));
    assert_eq!(rig.task(1), TaskPhase::Failed);
    assert_eq!(rig.task(2), TaskPhase::Running);
    let (visible, text) = rig.toast();
    assert!(visible && text == "One: No remote refs found for ‘org.a.One’", "{text}");
    assert_eq!(rig.card("flathub:org.a.One").action, 0, "it can be tried again");
    assert!(rig.store().get_has_finished());
}

#[test]
fn a_task_can_be_cancelled_while_running_or_waiting() {
    let mut rig = rig();
    rig.flatpak_ready();
    rig.popular(vec![
        flathub_app("org.a.One", "One"),
        flathub_app("org.b.Two", "Two"),
        flathub_app("org.c.Three", "Three"),
    ]);
    for id in ["org.a.One", "org.b.Two", "org.c.Three"] {
        rig.send(Message::AppAction(format!("flathub:{id}")));
    }
    rig.send(Message::CancelTask(2));
    assert_eq!(rig.task(2), TaskPhase::Cancelled);
    rig.send(Message::CancelTask(1));
    assert_eq!(rig.task(1), TaskPhase::Cancelled);
    assert_eq!(rig.task(3), TaskPhase::Running, "cancelling the running one frees the queue");
    // A late event of the cancelled process changes nothing.
    rig.send(Message::FlatpakEvent(1, flatpak::Event::Done(0)));
    assert_eq!(rig.task(1), TaskPhase::Cancelled);
    assert_eq!(rig.card("flathub:org.a.One").action, 0);
    // Cancelling something finished or unknown is harmless.
    rig.send(Message::CancelTask(99));
    rig.send(Message::CancelTask(-5));
}

#[test]
fn without_flatpak_nothing_is_queued_and_the_user_is_told() {
    let mut rig = rig();
    rig.send(Message::FlatpakProbed(Flathub::NoFlatpak));
    rig.popular(vec![flathub_app("org.a.One", "One")]);
    assert_eq!(rig.store().get_flatpak_state(), 1);
    assert!(rig.store().get_flatpak_text().contains("Flatpak is not installed"));
    // Browsing still works.
    assert_eq!(rig.store().get_flathub_state(), 0);

    rig.send(Message::AppAction("flathub:org.a.One".into()));
    assert_eq!(rig.ui.app.statuses().count(), 0);
    assert_eq!(rig.toast(), (true, "Flatpak is not installed.".into()));

    rig.send(Message::FlatpakProbed(Flathub::Remotes { user: false, system: false }));
    assert_eq!(rig.store().get_flatpak_state(), 2);
    assert!(rig.store().get_flatpak_text().contains("flatpak remote-add"));
}

#[test]
fn removing_an_app_asks_first() {
    let mut rig = rig();
    rig.flatpak_ready();
    rig.popular(vec![flathub_app("org.a.One", "One")]);
    rig.send(Message::InstalledLoaded(Scope::User, Ok(vec![installed("org.a.One", "One")])));

    rig.send(Message::UninstallApp("flathub:org.a.One".into()));
    assert!(rig.store().get_confirm_open());
    assert_eq!(rig.store().get_confirm_title(), "Uninstall One?");
    assert!(rig.store().get_confirm_danger());
    rig.send(Message::ConfirmDismissed);
    assert!(!rig.store().get_confirm_open());
    assert_eq!(rig.ui.app.statuses().count(), 0, "nothing happened");

    rig.send(Message::UninstallApp("flathub:org.a.One".into()));
    rig.send(Message::ConfirmAccepted);
    assert!(!rig.store().get_confirm_open());
    assert_eq!(rig.task(1), TaskPhase::Running);
    rig.send(Message::FlatpakEvent(1, flatpak::Event::Done(0)));
    assert_eq!(rig.toast(), (true, "One removed".into()));
}

#[test]
fn updates_are_counted_and_update_all_queues_each() {
    let mut rig = rig();
    rig.flatpak_ready();
    rig.send(Message::InstalledLoaded(
        Scope::User,
        Ok(vec![installed("org.a.One", "One"), installed("org.b.Two", "Two"), installed("org.c.Three", "Three")]),
    ));
    rig.send(Message::UpdatesLoaded(
        Scope::User,
        Ok(vec![
            Update { id: "org.a.One".into(), version: Some("2.0".into()), branch: "stable".into() },
            Update { id: "org.c.Three".into(), version: None, branch: "stable".into() },
        ]),
    ));
    rig.send(Message::Navigate(3));
    let store = rig.store();
    assert_eq!(store.get_updates_count(), 2);
    assert_eq!(store.get_updates_text(), "2 updates available");
    assert_eq!(store.get_installed_state(), 0);
    let rows: Vec<_> = store.get_installed().iter().collect();
    assert_eq!(rows.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), ["One", "Three", "Two"], "sorted by name");
    assert_eq!(rows.iter().map(|r| r.can_update).collect::<Vec<_>>(), [true, true, false]);
    assert_eq!(rows[0].meta, "1.0 → 2.0");

    rig.send(Message::UpdateAll);
    assert_eq!(rig.ui.app.statuses().count(), 2);
    assert_eq!((rig.task(1), rig.task(2)), (TaskPhase::Running, TaskPhase::Queued));
    // Updates for a scope that is no longer selected are ignored.
    rig.send(Message::UpdatesLoaded(Scope::System, Ok(vec![])));
    assert_eq!(rig.store().get_updates_count(), 2);
}

#[test]
fn nothing_installed_is_an_empty_state_not_a_blank_page() {
    let mut rig = rig();
    rig.send(Message::Navigate(3));
    assert_eq!(rig.store().get_installed_state(), 1, "still asking flatpak");
    rig.send(Message::InstalledLoaded(Scope::User, Ok(vec![])));
    assert_eq!(rig.store().get_installed_state(), 5);
    rig.send(Message::InstalledLoaded(Scope::User, Err(flatpak::FlatpakError::Failed("boom".into()))));
    assert_eq!(rig.store().get_installed_state(), 4);
    rig.send(Message::InstalledLoaded(Scope::User, Err(flatpak::FlatpakError::Missing)));
    assert_eq!(rig.store().get_installed_state(), 5, "no flatpak is just nothing installed");
}

#[test]
fn a_koon_app_is_downloaded_recorded_and_then_shows_as_installed() {
    let mut rig = rig();
    rig.manifest(vec![koon_app("prism", "Prism", vec![asset(AssetKind::AppImage)])]);
    rig.send(Message::AppAction("koon:prism".into()));
    assert_eq!(rig.task(1), TaskPhase::Running);

    rig.send(Message::KoonEvent(1, install::Event::Step(install::Step::Downloading)));
    rig.send(Message::KoonEvent(1, install::Event::Progress { done: 25_000_000, total: Some(50_000_000) }));
    let row = rig.store().get_featured_koon().row_data(0).expect("a row");
    assert_eq!(row.action, 3);
    assert!((row.progress - 0.5).abs() < 1e-5);
    let task = rig.store().get_tasks().row_data(0).expect("a task row");
    assert_eq!(task.detail, "Downloading 25.0 MB of 50.0 MB");
    assert_eq!(task.name, "Installing Prism");

    let app = InstalledKoon { id: "prism".into(), version: Some("1.0.0".into()), exec: None };
    rig.send(Message::KoonEvent(1, install::Event::Finished(install::Outcome::Installed(app))));
    assert_eq!(rig.task(1), TaskPhase::Done);
    assert_eq!(rig.toast(), (true, "Prism installed".into()));
    let row = rig.store().get_featured_koon().row_data(0).expect("a row");
    assert_eq!((row.action, row.label.as_str()), (1, "Installed"));
    assert!(rig.ui.app.registry.get("prism").is_some());
}

#[test]
fn a_koon_update_appears_when_the_manifest_has_a_newer_version() {
    let mut rig = rig();
    rig.ui.app.registry.upsert(InstalledKoon { id: "prism".into(), version: Some("0.9.0".into()), exec: None });
    rig.manifest(vec![koon_app("prism", "Prism", vec![asset(AssetKind::AppImage)])]);
    let row = rig.store().get_featured_koon().row_data(0).expect("a row");
    assert_eq!((row.action, row.label.as_str()), (2, "Update"));
    assert_eq!(rig.store().get_updates_count(), 1);
    rig.send(Message::UpdateAll);
    assert_eq!(rig.task(1), TaskPhase::Running);
}

#[test]
fn a_failed_download_leaves_the_app_not_installed() {
    let mut rig = rig();
    rig.manifest(vec![koon_app("prism", "Prism", vec![asset(AssetKind::AppImage)])]);
    rig.send(Message::AppAction("koon:prism".into()));
    rig.send(Message::KoonEvent(1, install::Event::Failed("the download does not match the checksum".into())));
    assert_eq!(rig.task(1), TaskPhase::Failed);
    assert!(rig.ui.app.registry.get("prism").is_none());
    assert!(rig.toast().1.contains("checksum"));
    assert_eq!(rig.store().get_featured_koon().row_data(0).expect("a row").action, 0);
}

#[test]
fn a_system_package_is_only_downloaded_after_the_user_agrees() {
    let mut rig = rig();
    rig.manifest(vec![koon_app("pkgonly", "Pkg Only", vec![asset(AssetKind::Rpm)])]);
    rig.send(Message::AppAction("koon:pkgonly".into()));
    assert_eq!(rig.ui.app.statuses().count(), 0, "nothing starts before the answer");
    assert!(rig.store().get_confirm_open());
    assert_eq!(rig.store().get_confirm_title(), "Download Pkg Only as a package?");
    assert!(rig.store().get_confirm_text().contains("never installs system packages"));
    assert!(!rig.store().get_confirm_danger());

    rig.send(Message::ConfirmDismissed);
    assert_eq!(rig.ui.app.statuses().count(), 0);

    rig.send(Message::AppAction("koon:pkgonly".into()));
    rig.send(Message::ConfirmAccepted);
    assert_eq!(rig.task(1), TaskPhase::Running);
    let downloaded = std::path::PathBuf::from("/tmp/x.rpm");
    rig.send(Message::KoonEvent(1, install::Event::Finished(install::Outcome::Downloaded(downloaded))));
    assert!(rig.toast().1.contains("Saved to /tmp/x.rpm"));
    assert!(rig.ui.app.registry.get("pkgonly").is_none(), "a package is never recorded as installed");
}

#[test]
fn a_koon_app_without_a_download_for_this_machine_is_not_installable() {
    let mut rig = rig();
    let mut elsewhere = asset(AssetKind::AppImage);
    elsewhere.arch = "riscv64".into();
    rig.manifest(vec![koon_app("far", "Far", vec![elsewhere])]);
    let row = rig.store().get_featured_koon().row_data(0).expect("a row");
    assert_eq!((row.action, row.label.as_str()), (4, "Not available"));
    rig.send(Message::AppAction("koon:far".into()));
    assert_eq!(rig.ui.app.statuses().count(), 0);
    rig.send(Message::OpenApp("koon:far".into()));
    assert!(rig.store().get_detail().notice.contains("architecture (x86_64)"));
}

#[test]
fn a_koon_app_that_is_also_on_flathub_installs_from_there_when_it_has_no_download() {
    let mut rig = rig();
    rig.flatpak_ready();
    let mut app = koon_app("neiro", "Neiro", vec![]);
    app.flatpak_id = Some("io.github.example.Neiro".into());
    rig.manifest(vec![app]);
    rig.send(Message::AppAction("koon:neiro".into()));
    assert_eq!(rig.task(1), TaskPhase::Running);
    rig.send(Message::FlatpakEvent(1, flatpak::Event::Done(0)));
    rig.send(Message::InstalledLoaded(Scope::User, Ok(vec![installed("io.github.example.Neiro", "Neiro")])));
    let row = rig.store().get_featured_koon().row_data(0).expect("a row");
    assert_eq!(row.action, 1, "the Kōon entry knows its Flatpak is installed");
}

#[test]
fn the_detail_page_opens_loads_more_and_closes() {
    let mut rig = rig();
    rig.flatpak_ready();
    rig.popular(vec![flathub_app("org.a.One", "One")]);
    rig.send(Message::OpenApp("flathub:org.a.One".into()));
    let store = rig.store();
    assert!(store.get_detail_open());
    assert_eq!(store.get_detail().name, "One");
    assert!(store.get_detail().loading);
    assert_eq!(store.get_detail().action, 0);

    let mut full = flathub_app("org.a.One", "One");
    full.description = "A long text.".into();
    full.license = Some("MIT".into());
    full.developer = Some("Someone".into());
    full.version = Some("2.1".into());
    rig.send(Message::DetailLoaded(full.key(), Box::new(Ok(full.clone()))));
    let detail = rig.store().get_detail();
    assert!(!detail.loading);
    assert_eq!(
        (detail.description.as_str(), detail.license.as_str(), detail.version.as_str()),
        ("A long text.", "MIT", "v2.1")
    );

    // The page's own button installs; Back returns.
    rig.ui.click("Install");
    assert_eq!(rig.task(1), TaskPhase::Running);
    let detail = rig.store().get_detail();
    assert!(detail.busy && detail.can_cancel);
    rig.ui.click("Back");
    assert!(!rig.store().get_detail_open());

    // Details of another app than the open one are ignored.
    rig.send(Message::OpenApp("flathub:org.a.One".into()));
    rig.send(Message::DetailLoaded(
        flathub_app("org.zzz.Other", "Other").key(),
        Box::new(Ok(flathub_app("org.zzz.Other", "Other"))),
    ));
    assert_eq!(rig.store().get_detail().name, "One");
}

#[test]
fn an_app_that_is_installed_offers_open_and_uninstall() {
    let mut rig = rig();
    rig.flatpak_ready();
    rig.popular(vec![flathub_app("org.a.One", "One")]);
    rig.send(Message::InstalledLoaded(Scope::User, Ok(vec![installed("org.a.One", "One")])));
    rig.send(Message::OpenApp("flathub:org.a.One".into()));
    let detail = rig.store().get_detail();
    assert_eq!((detail.action, detail.label.as_str()), (1, "Installed"));
    assert!(detail.can_open && detail.can_uninstall);
    rig.ui.click("Uninstall");
    assert!(rig.store().get_confirm_open());
}

#[test]
fn categories_load_on_demand() {
    let mut rig = rig();
    rig.send(Message::Navigate(2));
    assert_eq!(rig.store().get_categories().row_count(), 11);
    assert_eq!(rig.store().get_category_title(), "");
    rig.send(Message::SelectCategory("game".into()));
    assert_eq!(rig.store().get_category_title(), "Games");
    assert_eq!(rig.store().get_category_state(), 1);
    rig.send(Message::CategoryLoaded(
        "game".into(),
        Ok(Apps { apps: vec![flathub_app("org.g.Game", "Game")], stale: false }),
    ));
    assert_eq!(rig.store().get_category_state(), 0);
    assert_eq!(Rig::names(rig.store().get_category_apps()), ["Game"]);
    // A late answer for a category that is no longer selected is dropped.
    rig.send(Message::SelectCategory("office".into()));
    rig.send(Message::CategoryLoaded("game".into(), Err(crate::flathub::FlathubError::Format("x".into()))));
    assert_eq!(rig.store().get_category_state(), 1);
    // An unknown category is ignored.
    rig.send(Message::SelectCategory("../etc".into()));
    assert_eq!(rig.store().get_category_title(), "Office");
}

#[test]
fn the_rail_navigates() {
    let mut rig = rig();
    rig.ui.click("Settings");
    assert_eq!(rig.store().get_page(), 4);
    assert!(rig.ui.shows("Clear cache"));
    rig.ui.click("Kōon Apps");
    assert_eq!(rig.store().get_page(), 1);
    rig.ui.click("Installed");
    assert_eq!(rig.store().get_page(), 3);
    rig.ui.click("Discover");
    assert_eq!(rig.store().get_page(), 0);
    // Going to a page ends a search and closes a detail.
    rig.send(Message::SearchEdited("x".into()));
    rig.send(Message::Navigate(2));
    assert!(!rig.store().get_search_active());
    assert_eq!(rig.store().get_search_text(), "");
}

#[test]
fn the_accent_and_theme_are_chosen_in_settings_and_reach_the_window() {
    let mut rig = rig_with(Settings::default());
    rig.send(Message::Theme(ThemeFile::default()));
    rig.send(Message::Navigate(4));
    assert_eq!(rig.colors(), Palette::default().dark.into());

    let violet = Accent::ALL.iter().position(|a| *a == Accent::Violet).expect("listed");
    rig.send(Message::SetAccent(i32::try_from(violet).expect("small")));
    assert_eq!(rig.colors(), Accent::Violet.palette(&Palette::default()).dark.into());
    assert_ne!(rig.colors(), Palette::default().dark.into());
    assert_eq!(rig.ui.app.settings.accent, Accent::Violet);

    rig.send(Message::SetTheme(2));
    assert_eq!(rig.ui.window.global::<Theme>().get_appearance(), 2);
    assert_eq!(rig.store().get_theme_index(), 2);
    rig.send(Message::SetTheme(1));
    assert_eq!(rig.ui.window.global::<Theme>().get_appearance(), 1);
    // Out of range choices change nothing.
    rig.send(Message::SetTheme(9));
    rig.send(Message::SetAccent(-3));
    assert_eq!(rig.ui.window.global::<Theme>().get_appearance(), 1);
    assert_eq!(rig.ui.app.settings.accent, Accent::Violet);

    let selected: Vec<_> = rig.store().get_accents().iter().map(|a| a.selected).collect();
    assert_eq!(selected.iter().filter(|s| **s).count(), 1);
    assert!(selected[violet]);
    assert_eq!(rig.store().get_accents().row_count(), 8);
}

#[test]
fn the_store_follows_the_wallpaper_only_while_system_is_chosen() {
    let mut rig = rig_with(Settings::default());
    let theme = |rgb| ThemeFile { seed: Some(Seed::new(rgb)), ..ThemeFile::default() };
    rig.send(Message::Theme(theme(0xf9_7316)));
    assert_eq!(rig.colors(), theme(0xf9_7316).palette().dark.into());

    rig.send(Message::SetAccent(1));
    let blue = Scheme::from(Accent::Blue.palette(&Palette::default()).dark);
    assert_eq!(rig.colors(), blue);
    rig.send(Message::Theme(theme(0x22_aa55)));
    assert_eq!(rig.colors(), blue, "a preset ignores the wallpaper");
    rig.send(Message::SetAccent(0));
    assert_eq!(rig.colors(), theme(0x22_aa55).palette().dark.into(), "but the store remembers it");

    // Light or dark as in the other Kōon apps, until one is chosen here.
    let appearance = |rig: &Rig| rig.ui.window.global::<Theme>().get_appearance();
    assert_eq!(appearance(&rig), 0);
    rig.send(Message::Theme(ThemeFile { mode: Some(Mode::Light), ..ThemeFile::default() }));
    assert_eq!(appearance(&rig), 1);
    rig.send(Message::SetTheme(2));
    assert_eq!(appearance(&rig), 2);
}

#[test]
fn the_manifest_address_is_an_optional_override_that_can_be_reset() {
    let mut rig = rig();
    rig.manifest(vec![koon_app("prism", "Prism", vec![])]);
    rig.send(Message::ApplyManifest("http://insecure.example/m.json".into()));
    assert!(rig.toast().1.contains("https://"));
    assert_eq!(rig.ui.app.settings.manifest_url, "");
    assert_eq!(rig.store().get_koon_state(), 0, "a refused address changes nothing");
    assert!(!rig.store().get_manifest_custom());

    rig.send(Message::ApplyManifest("  https://example.org/apps-manifest.json ".into()));
    assert_eq!(rig.ui.app.settings.manifest_url, "https://example.org/apps-manifest.json");
    assert_eq!(rig.store().get_koon_state(), 1, "loading it");
    assert!(rig.store().get_manifest_custom());

    // Reset to Default, and an empty address, both go back to the default list.
    rig.send(Message::ResetManifest);
    assert_eq!(rig.ui.app.settings.manifest_url, "");
    assert_eq!(rig.store().get_koon_state(), 1, "loading the default list");
    assert!(!rig.store().get_manifest_custom());
    assert!(rig.toast().1.contains("default Kōon"), "{}", rig.toast().1);

    rig.send(Message::ApplyManifest("https://example.org/m.json".into()));
    rig.send(Message::ApplyManifest("   ".into()));
    assert_eq!(rig.ui.app.settings.manifest_url, "");
    assert!(!rig.store().get_manifest_custom());
}

#[test]
fn changing_the_flatpak_scope_asks_flatpak_again() {
    let mut rig = rig();
    rig.flatpak_ready();
    rig.send(Message::InstalledLoaded(Scope::User, Ok(vec![installed("org.a.One", "One")])));
    rig.send(Message::SetScope(1));
    assert_eq!(rig.ui.app.settings.scope, Some(Scope::System));
    assert_eq!(rig.store().get_scope_index(), 1);
    assert_eq!(rig.store().get_flatpak_text(), "Checking Flatpak…");
    // A late answer for the old scope is dropped.
    rig.send(Message::InstalledLoaded(Scope::User, Ok(vec![installed("org.a.One", "One")])));
    rig.send(Message::Navigate(3));
    assert_eq!(rig.store().get_installed_state(), 1);
}

const SYSTEM_ONLY: Flathub = Flathub::Remotes { user: false, system: true };

#[test]
fn system_wide_flathub_is_used_and_shown_when_nothing_was_chosen() {
    let mut rig = rig();
    rig.popular(vec![flathub_app("org.a.One", "One")]);
    // Before flatpak answers, the scope is not known: nothing is installed yet.
    rig.send(Message::AppAction("flathub:org.a.One".into()));
    assert_eq!(rig.ui.app.statuses().count(), 0);
    assert!(rig.toast().1.contains("Still checking"));

    rig.send(Message::FlatpakProbed(SYSTEM_ONLY));
    let store = rig.store();
    assert_eq!((store.get_scope_index(), store.get_flatpak_state()), (1, 0), "no warning");
    assert!(store.get_scope_note().contains("everyone"));
    assert_eq!(rig.ui.app.settings.scope, None, "detected, not saved");
    rig.send(Message::InstalledLoaded(Scope::System, Ok(vec![installed("org.a.One", "One")])));
    assert_eq!(rig.card("flathub:org.a.One").action, 1);

    // Choosing what was detected makes it the user's own choice.
    rig.send(Message::SetScope(1));
    assert_eq!(rig.ui.app.settings.scope, Some(Scope::System));
    assert_eq!(rig.store().get_scope_note(), "");
    assert_eq!(rig.card("flathub:org.a.One").action, 1, "nothing is reloaded");
}

#[test]
fn a_chosen_user_scope_stays_and_points_to_the_system_wide_flathub() {
    let mut rig = rig_with(Settings { scope: Some(Scope::User), ..Settings::default() });
    rig.send(Message::FlatpakProbed(SYSTEM_ONLY));
    let store = rig.store();
    assert_eq!((store.get_scope_index(), store.get_flatpak_state()), (0, 2));
    let text = store.get_flatpak_text();
    assert!(text.contains("set up for the system installation") && text.contains("Settings"), "{text}");
    assert_eq!(rig.ui.app.settings.scope, Some(Scope::User));
}

#[test]
fn a_system_copy_of_a_koon_app_is_opened_not_installed() {
    let mut rig = rig_with_system(&["prism"]);
    rig.manifest(vec![
        koon_app("prism", "Prism", vec![asset(AssetKind::AppImage)]),
        koon_app("neiro", "Neiro", vec![asset(AssetKind::AppImage)]),
    ]);
    let rows: Vec<_> = rig.store().get_featured_koon().iter().collect();
    assert_eq!((rows[0].action, rows[0].label.as_str(), rows[0].meta.as_str()), (5, "Open", "System"));
    assert_eq!(rows[1].action, 0, "the others can still be installed");

    // Its button starts it; nothing is downloaded.
    rig.send(Message::AppAction("koon:prism".into()));
    assert_eq!(rig.ui.app.statuses().count(), 0);
    assert!(!rig.toast().0, "{}", rig.toast().1);

    rig.send(Message::OpenApp("koon:prism".into()));
    let detail = rig.store().get_detail();
    assert!(detail.system && detail.can_open && !detail.can_uninstall);
    assert_eq!(detail.version, "", "the list's version is not the installed one");
    assert!(detail.notice.contains("system-wide"), "{}", detail.notice);
    rig.send(Message::DetailPrimary);
    rig.send(Message::UninstallApp("koon:prism".into()));
    rig.send(Message::ConfirmAccepted);
    rig.send(Message::UpdateApp("koon:prism".into()));
    assert_eq!(rig.ui.app.statuses().count(), 0, "never installed, updated or removed");
    assert_eq!(rig.store().get_updates_count(), 0);
}

#[test]
fn a_newer_prism_can_go_over_the_systems() {
    let mut rig = rig_with_system(&["prism", "koon-notes"]);
    let mut system = rig.ui.app.system.clone();
    for app in system.values_mut() {
        app.version = Some("0.1.4".into());
    }
    rig.send(Message::SystemApps(system));
    rig.manifest(vec![
        koon_app("prism", "Prism", vec![asset(AssetKind::TarGz), asset(AssetKind::Rpm)]),
        koon_app("koon-notes", "Kōon Notes", vec![asset(AssetKind::TarGz)]),
    ]);
    let rows: Vec<_> = rig.store().get_featured_koon().iter().collect();
    assert_eq!((rows[0].action, rows[0].label.as_str()), (2, "Update"));
    assert_eq!(rows[1].action, 5, "the others are the system's to update");
    assert_eq!(rig.store().get_updates_count(), 1);
    rig.send(Message::Navigate(3));
    let row = rig.store().get_installed().iter().find(|r| r.name == "Prism").expect("listed");
    assert!(row.can_update && row.can_open && !row.can_uninstall);
    assert_eq!(row.meta, "0.1.4 → 1.0.0");
    rig.send(Message::OpenApp("koon:prism".into()));
    assert!(rig.store().get_detail().notice.contains("home folder"));

    rig.send(Message::UpdateApp("koon:prism".into()));
    assert_eq!(rig.ui.app.statuses().count(), 1, "no package, so no question");

    // Only a package: there is nothing the store could put in the home folder.
    let mut rig = rig_with_system(&["prism"]);
    let mut system = rig.ui.app.system.clone();
    system.get_mut("prism").expect("found").version = Some("0.1.4".into());
    rig.send(Message::SystemApps(system));
    rig.manifest(vec![koon_app("prism", "Prism", vec![asset(AssetKind::Rpm)])]);
    assert_eq!(rig.store().get_updates_count(), 0);
}

#[test]
fn system_copies_are_listed_as_installed_even_without_the_app_list() {
    let mut rig = rig_with_system(&["koon-hub", "koondsp-ui"]);
    rig.send(Message::ManifestLoaded(Err(ManifestError::Net(NetError::Offline))));
    rig.send(Message::Navigate(3));
    let rows: Vec<_> = rig.store().get_installed().iter().collect();
    assert_eq!(rows.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), ["Kōon DSP", "Kōon Suite"]);
    assert!(rows.iter().all(|r| r.can_open && !r.can_uninstall && !r.can_update && r.meta == "System"));
}

#[test]
fn a_copy_the_store_installed_can_still_be_removed_beside_the_system_one() {
    let mut rig = rig_with_system(&["prism"]);
    rig.ui.app.registry.upsert(InstalledKoon { id: "prism".into(), version: Some("1.0.0".into()), exec: None });
    rig.manifest(vec![koon_app("prism", "Prism", vec![asset(AssetKind::AppImage)])]);
    rig.send(Message::Navigate(3));
    assert_eq!(rig.store().get_installed().row_count(), 1, "listed once");
    assert!(rig.store().get_installed().row_data(0).expect("a row").can_uninstall);

    // Once it is gone, the system's copy is what there is.
    rig.send(Message::UninstallApp("koon:prism".into()));
    rig.send(Message::ConfirmAccepted);
    rig.send(Message::KoonRemoved(1, Ok(())));
    let row = rig.store().get_installed().row_data(0).expect("a row");
    assert!(!row.can_uninstall && row.meta == "System");
}

#[test]
fn toasts_expire_and_can_be_dismissed() {
    let mut rig = rig();
    rig.send(Message::ApplyManifest("ftp://x".into()));
    assert!(rig.toast().0);
    rig.send(Message::DismissToast);
    assert!(!rig.toast().0);
    rig.send(Message::ApplyManifest("ftp://x".into()));
    // An expiry meant for an older toast does not remove the new one.
    rig.send(Message::ToastExpired(0));
    assert!(rig.toast().0);
    let generation = 2;
    rig.send(Message::ToastExpired(generation));
    assert!(!rig.toast().0);
}

#[test]
fn the_window_keeps_to_its_size_rules() {
    // The testing backend resizes the window, so the rules are read from the markup.
    let markup = include_str!("../ui/main.slint");
    for needle in ["preferred-width: 1120px", "preferred-height: 720px", "min-width: 720px", "min-height: 480px"] {
        assert!(markup.contains(needle), "{needle}");
    }
}

// --- updates of Kōon Store itself ---

mod store_updates {
    use super::*;
    use crate::cache::testutil::TempDir as Tmp;
    use crate::self_update::{
        Apply, CheckError, Checked, Event, Failure, Method, Release, Status, Step, Version, current,
    };

    fn newer(bump: &str) -> Release {
        let version = Version::parse(bump).expect("version");
        Release { tag: format!("v{version}"), version }
    }

    fn found(rig: &mut Rig, method: Option<Method>, release: &str) {
        if let Some(method) = method {
            rig.send(Message::InstallDetected(Some((method, "/home/u/.local/bin/koon-store".into()))));
        }
        rig.send(Message::UpdateChecked(false, Ok(Checked { latest: Some(newer(release)), stale: false })));
    }

    fn notice(rig: &Rig) -> (bool, String, String, String) {
        let store = rig.store();
        (
            store.get_update_visible(),
            store.get_update_text().to_string(),
            store.get_update_main().to_string(),
            store.get_update_second().to_string(),
        )
    }

    #[test]
    fn there_is_no_notice_until_a_newer_release_is_found() {
        let mut rig = rig();
        assert!(!notice(&rig).0);
        // The same version, and an older one, are not updates.
        let running = current().to_string();
        found(&mut rig, Some(Method::Portable), &running);
        assert!(!notice(&rig).0);
        found(&mut rig, None, "0.0.1");
        assert!(!notice(&rig).0);
        assert_eq!(rig.store().get_update_status().to_string(), format!("Kōon Store {running} is up to date."));
    }

    #[test]
    fn a_portable_copy_is_offered_the_update_with_both_versions_and_the_method() {
        let mut rig = rig();
        found(&mut rig, Some(Method::Portable), "9.8.7");
        let (visible, text, main, second) = notice(&rig);
        assert!(visible);
        assert_eq!(text, format!("Kōon Store update: {} → 9.8.7 · portable copy", current()));
        assert_eq!((main.as_str(), second.as_str()), ("Update now", "View release"));
        assert_eq!(rig.store().get_update_method().to_string(), "Installed as: portable copy");
        assert_eq!(rig.store().get_update_settings_action().to_string(), "Update now");
    }

    #[test]
    fn deb_and_rpm_installs_are_offered_the_update_too() {
        for (method, name) in [(Method::Deb, ".deb package"), (Method::Rpm, ".rpm package")] {
            let mut rig = rig();
            found(&mut rig, Some(method), "9.8.7");
            let (_, text, main, _) = notice(&rig);
            assert!(text.ends_with(name), "{text}");
            assert_eq!(main, "Update now");
        }
    }

    #[test]
    fn an_immutable_system_is_told_to_wait_for_the_os_and_can_look_at_the_release() {
        let mut rig = rig();
        found(&mut rig, Some(Method::Immutable), "9.8.7");
        let (_, text, main, second) = notice(&rig);
        assert!(text.contains("system image") && text.contains("9.8.7"), "{text}");
        assert_eq!((main.as_str(), second.as_str()), ("View release", "Check now"));
        // Nothing can start an update here, even if the button were forced.
        rig.send(Message::UpdatePress(crate::app::UpdateSlot::Main));
        assert_eq!(rig.ui.app.updater.apply, Apply::Idle);
    }

    #[test]
    fn a_development_build_only_gets_the_release_page() {
        let mut rig = rig();
        found(&mut rig, Some(Method::Dev), "9.8.7");
        let (_, text, main, second) = notice(&rig);
        assert!(text.contains("development build"), "{text}");
        assert_eq!((main.as_str(), second.as_str()), ("View release", ""));
        rig.send(Message::UpdatePress(crate::app::UpdateSlot::Settings));
        assert_eq!(rig.ui.app.updater.apply, Apply::Idle, "never replaced");
    }

    #[test]
    fn the_notice_can_be_closed_and_settings_still_has_it() {
        let mut rig = rig();
        found(&mut rig, Some(Method::Portable), "9.8.7");
        assert!(rig.store().get_update_dismissable());
        rig.send(Message::DismissUpdate);
        assert!(!notice(&rig).0);
        assert_eq!(rig.store().get_update_settings_action().to_string(), "Update now");
        assert!(rig.store().get_update_status().to_string().contains("9.8.7"));
    }

    #[test]
    fn an_update_shows_its_progress_and_then_asks_for_a_restart() {
        let mut rig = rig();
        found(&mut rig, Some(Method::Portable), "9.8.7");
        rig.ui.app.updater.apply = Apply::Working { step: Step::Downloading, done: 0, total: None };
        rig.send(Message::UpdateEvent(Event::Progress { done: 25, total: Some(100) }));
        let store = rig.store();
        assert!(store.get_update_busy());
        assert!((store.get_update_progress() - 0.25).abs() < 1e-6);
        assert!(!store.get_update_indeterminate());
        assert_eq!(notice(&rig).2, "", "no buttons while it works");
        assert!(!rig.store().get_update_dismissable());
        assert_eq!(rig.store().get_update_settings_action().to_string(), "");

        rig.send(Message::UpdateEvent(Event::Step(Step::Verifying)));
        assert!(rig.store().get_update_indeterminate());
        assert!(rig.store().get_update_text().to_string().contains("Checking the download"));

        rig.send(Message::UpdateEvent(Event::Finished("/home/u/.local/bin/koon-store".into())));
        let (visible, text, main, _) = notice(&rig);
        assert!(visible && text.contains("Restart to use it"), "{text}");
        assert_eq!(main, "Restart");
        assert!(!rig.store().get_update_busy());
    }

    #[test]
    fn a_refused_download_is_explained_and_can_be_tried_again() {
        let mut rig = rig();
        found(&mut rig, Some(Method::Deb), "9.8.7");
        rig.ui.app.updater.apply = Apply::Working { step: Step::Verifying, done: 5, total: Some(5) };
        rig.send(Message::UpdateEvent(Event::Failed(Failure::Mismatch)));
        let (visible, text, main, second) = notice(&rig);
        assert!(visible && text.contains("does not match the checksum"), "{text}");
        assert_eq!((main.as_str(), second.as_str()), ("Try again", "View release"));
        assert_eq!(rig.ui.app.updater.apply, Apply::Failed(Failure::Mismatch));
    }

    #[test]
    fn a_failed_check_is_quiet_unless_the_user_asked() {
        let mut rig = rig();
        rig.send(Message::UpdateChecked(false, Err(CheckError::Offline)));
        assert!(!rig.toast().0, "offline at start: no popup");
        assert!(!notice(&rig).0);
        rig.send(Message::UpdateChecked(false, Err(CheckError::RateLimited)));
        assert!(!rig.toast().0, "rate limited: no popup");
        assert_eq!(
            rig.store().get_update_status().to_string(),
            "GitHub is limiting requests for now. Try again later."
        );
        rig.send(Message::UpdateChecked(true, Err(CheckError::Offline)));
        let (shown, text) = rig.toast();
        assert!(shown && text.contains("Could not check") && text.contains("offline"), "{text}");
    }

    #[test]
    fn a_manual_check_says_when_all_is_current() {
        let mut rig = rig();
        rig.send(Message::UpdateChecked(
            true,
            Ok(Checked { latest: Some(newer(&current().to_string())), stale: false }),
        ));
        let (shown, text) = rig.toast();
        assert!(shown && text.contains("up to date"), "{text}");
        assert_eq!(rig.ui.app.updater.status, Status::UpToDate);
    }

    #[test]
    fn the_automatic_check_can_be_switched_off_and_on_and_is_saved() {
        let mut rig = rig();
        assert!(rig.store().get_update_auto(), "on by default");
        rig.send(Message::SetCheckUpdates(false));
        assert!(!rig.ui.app.settings.check_updates);
        assert!(!rig.store().get_update_auto());
        rig.send(Message::SetCheckUpdates(true));
        assert!(rig.ui.app.settings.check_updates);
        assert!(rig.ui.app.updater.checking, "switching it on looks at once");
    }

    #[test]
    fn a_check_runs_once_at_a_time() {
        let mut rig = rig();
        rig.send(Message::CheckUpdates);
        assert!(rig.ui.app.updater.checking);
        assert_eq!(rig.store().get_update_status().to_string(), "Checking…");
        assert!(rig.store().get_update_checking());
        rig.send(Message::UpdateChecked(true, Err(CheckError::Offline)));
        assert!(!rig.ui.app.updater.checking);
    }

    #[test]
    fn the_settings_choice_survives_a_restart() {
        let tmp = Tmp::new();
        let file = tmp.path().join("settings.json");
        let off = Settings { check_updates: false, ..Settings::default() };
        std::fs::write(&file, off.to_json()).expect("written");
        let (loaded, problem) = Settings::load(&file);
        assert!(problem.is_none() && !loaded.check_updates);
        let rig = rig_with(loaded);
        assert!(!rig.store().get_update_auto());
    }
}
