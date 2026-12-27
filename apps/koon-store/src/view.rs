//! The window: connects its callbacks to messages, and brings its properties
//! up to date from the state after every batch of messages.

use std::rc::Rc;

use koon_m3::{Dispatch, Kind, sync_model};
use slint::{ComponentHandle, Image, ModelRc, SharedString, VecModel};

use crate::app::{App, Confirm, FailKind, Failure, Load, Message, Page, UpdateSlot};
use crate::flathub::CATEGORIES;
use crate::flatpak::{Availability, Scope, add_flathub_command};
use crate::models::{AppEntry, AppKey, AppSource, AssetKind, InstallState, TaskKind, TaskPhase, TaskStatus};
use crate::self_update::{self, Apply, Method, Notice, Status, Step};
use crate::settings::{Accent, ThemeMode};
use crate::{
    AccentRow, AppRow, CategoryRow, Detail, InstalledRow, Store, StoreWindow, Strings, TaskRow, bind_shared,
    sync_shared,
};

/// The list models of the window. They change in place, so rows keep their
/// state and only what differs is drawn again.
#[derive(Default)]
pub struct Models {
    featured: Rc<VecModel<AppRow>>,
    popular: Rc<VecModel<AppRow>>,
    koon: Rc<VecModel<AppRow>>,
    categories: Rc<VecModel<CategoryRow>>,
    category_apps: Rc<VecModel<AppRow>>,
    installed: Rc<VecModel<InstalledRow>>,
    search: Rc<VecModel<AppRow>>,
    tasks: Rc<VecModel<TaskRow>>,
    accents: Rc<VecModel<AccentRow>>,
    shots: Rc<VecModel<Image>>,
}

/// How many Kōon apps the Discover page features.
const FEATURED: usize = 4;

/// Makes the window and connects its callbacks to `dispatch`.
pub fn window(app: &App, dispatch: Dispatch<Message>) -> Result<StoreWindow, slint::PlatformError> {
    let ui = StoreWindow::new()?;
    let lang = app.shared.lang.clone();
    ui.global::<Strings>().on_lookup(move |key, _| crate::strings::tr(lang.get(), &key).into());

    let store = ui.global::<Store>();
    let m = &app.models;
    store.set_featured_koon(ModelRc::from(m.featured.clone()));
    store.set_popular(ModelRc::from(m.popular.clone()));
    store.set_koon_apps(ModelRc::from(m.koon.clone()));
    store.set_categories(ModelRc::from(m.categories.clone()));
    store.set_category_apps(ModelRc::from(m.category_apps.clone()));
    store.set_installed(ModelRc::from(m.installed.clone()));
    store.set_search_results(ModelRc::from(m.search.clone()));
    store.set_tasks(ModelRc::from(m.tasks.clone()));
    store.set_accents(ModelRc::from(m.accents.clone()));
    store.set_shots(ModelRc::from(m.shots.clone()));
    store.set_manifest_url(app.settings.manifest_url.as_str().into());

    let send = |message: fn() -> Message| {
        let dispatch = dispatch.clone();
        move || dispatch.send(message())
    };
    let send_text = |message: fn(String) -> Message| {
        let dispatch = dispatch.clone();
        move |text: SharedString| dispatch.send(message(text.to_string()))
    };
    let send_int = |message: fn(i32) -> Message| {
        let dispatch = dispatch.clone();
        move |value: i32| dispatch.send(message(value))
    };
    store.on_navigate(send_int(Message::Navigate));
    store.on_search_edited(send_text(Message::SearchEdited));
    store.on_open_app(send_text(Message::OpenApp));
    store.on_close_detail(send(|| Message::CloseDetail));
    store.on_app_action(send_text(Message::AppAction));
    store.on_detail_primary(send(|| Message::DetailPrimary));
    store.on_detail_open_app(send(|| Message::DetailOpenApp));
    store.on_detail_uninstall(send(|| Message::DetailUninstall));
    store.on_detail_cancel(send(|| Message::DetailCancel));
    store.on_detail_website(send(|| Message::DetailWebsite));
    store.on_cancel_task(send_int(Message::CancelTask));
    store.on_clear_finished(send(|| Message::ClearFinished));
    store.on_select_category(send_text(Message::SelectCategory));
    store.on_update_all(send(|| Message::UpdateAll));
    store.on_update_app(send_text(Message::UpdateApp));
    store.on_open_installed(send_text(Message::OpenInstalled));
    store.on_uninstall_app(send_text(Message::UninstallApp));
    store.on_refresh(send(|| Message::Refresh));
    store.on_set_theme(send_int(Message::SetTheme));
    store.on_set_accent(send_int(Message::SetAccent));
    store.on_set_scope(send_int(Message::SetScope));
    store.on_clear_cache(send(|| Message::ClearCache));
    store.on_reset_manifest(send(|| Message::ResetManifest));
    store.on_confirm_accepted(send(|| Message::ConfirmAccepted));
    store.on_confirm_dismissed(send(|| Message::ConfirmDismissed));
    store.on_dismiss_toast(send(|| Message::DismissToast));
    store.on_dismiss_update(send(|| Message::DismissUpdate));
    store.on_check_updates(send(|| Message::CheckUpdates));
    {
        let dispatch = dispatch.clone();
        store.on_set_check_updates(move |on| dispatch.send(Message::SetCheckUpdates(on)));
    }
    {
        let dispatch = dispatch.clone();
        store.on_update_press(move |slot| {
            let slot = match slot {
                0 => UpdateSlot::Main,
                1 => UpdateSlot::Second,
                _ => UpdateSlot::Settings,
            };
            dispatch.send(Message::UpdatePress(slot));
        });
    }
    {
        // The manifest address is what the text field holds when "Apply" is pressed.
        let (weak, dispatch) = (ui.as_weak(), dispatch.clone());
        store.on_apply_manifest(move || {
            if let Some(ui) = weak.upgrade() {
                dispatch.send(Message::ApplyManifest(ui.global::<Store>().get_manifest_url().to_string()));
            }
        });
    }

    let appearance = dispatch.clone();
    bind_shared(&ui, &app.shared, |_| {}, move || appearance.send(Message::NextAppearance));
    Ok(ui)
}

fn initial(name: &str) -> SharedString {
    name.chars().find(|c| c.is_alphanumeric()).map(|c| c.to_uppercase().collect::<String>()).unwrap_or_default().into()
}

impl App {
    /// The icon of `entry`, from the downloaded ones, the installed app's own, or none.
    fn icon_of(&self, entry: &AppEntry) -> Image {
        entry
            .icon_url
            .as_ref()
            .and_then(|url| self.icons.get(url))
            .or_else(|| self.icons.get(&format!("local:{}", entry.id)))
            .or_else(|| entry.flatpak_id.as_ref().and_then(|id| self.icons.get(&format!("local:{id}"))))
            .cloned()
            .unwrap_or_default()
    }

    fn source_index(entry: &AppEntry) -> i32 {
        i32::from(entry.source() == AppSource::Flathub)
    }

    /// What a card shows under the summary: the version, else the developer.
    fn meta_of(&self, entry: &AppEntry) -> String {
        if let Some(app) = self.system_copy(entry) {
            return self.system_meta(app.version.as_deref());
        }
        match (&entry.version, &entry.developer) {
            (Some(version), _) => format!("v{}", version.trim_start_matches(['v', 'V'])),
            (None, Some(developer)) => developer.clone(),
            (None, None) => String::new(),
        }
    }

    /// `System · v1.2`, or `System` when the version is not known.
    fn system_meta(&self, version: Option<&str>) -> String {
        let label = self.t("app.system");
        match version {
            Some(version) => format!("{label} · v{}", version.trim_start_matches(['v', 'V'])),
            None => label,
        }
    }

    /// The label of the quick action for a state, and its kind:
    /// 0 get, 1 installed, 2 update, 3 working, 4 not available, 5 open (a
    /// system copy).
    fn action_of(&self, entry: &AppEntry) -> (i32, String, Option<&TaskStatus>) {
        if let Some(job) = self.active_job(&entry.key()) {
            let label = match (job.phase, job.kind) {
                (TaskPhase::Queued, _) => "action.waiting",
                (_, TaskKind::Install) => "action.installing",
                (_, TaskKind::Update) => "action.updating",
                (_, TaskKind::Uninstall) => "action.removing",
            };
            return (3, self.t(label), Some(job));
        }
        if self.system_copy(entry).is_some() && !self.updates_system_copy(entry) {
            return (5, self.t("action.open"), None);
        }
        match self.install_state(entry).0 {
            InstallState::Installed => (1, self.t("action.installed"), None),
            InstallState::UpdateAvailable => (2, self.t("action.update"), None),
            InstallState::NotInstalled if self.install_route(entry).is_err_and(|key| key == "toast.no_asset") => {
                (4, self.t("action.unavailable"), None)
            }
            InstallState::NotInstalled => (0, self.t("action.install"), None),
        }
    }

    fn app_row(&self, entry: &AppEntry) -> AppRow {
        let (action, label, job) = self.action_of(entry);
        AppRow {
            key: entry.key().to_string().into(),
            name: entry.name.as_str().into(),
            initial: initial(&entry.name),
            summary: entry.summary.as_str().into(),
            meta: self.meta_of(entry).into(),
            source: Self::source_index(entry),
            icon: self.icon_of(entry),
            action,
            label: label.into(),
            progress: job.and_then(|j| j.progress).unwrap_or(0.0),
            indeterminate: job.is_some_and(|j| j.progress.is_none()),
        }
    }

    fn app_rows<'a>(&self, entries: impl IntoIterator<Item = &'a AppEntry>) -> Vec<AppRow> {
        entries.into_iter().map(|e| self.app_row(e)).collect()
    }

    fn installed_rows(&self) -> Vec<InstalledRow> {
        let mut rows: Vec<InstalledRow> = Vec::new();
        let mut push = |entry: AppEntry, installed_version: Option<String>, can_open: bool, update: Option<String>| {
            let job = self.active_job(&entry.key());
            let meta = match (&installed_version, &update) {
                (Some(have), Some(new)) => format!("{have} → {new}"),
                _ if self.system_copy(&entry).is_some() => self.system_meta(installed_version.as_deref()),
                (Some(have), None) => format!("v{}", have.trim_start_matches(['v', 'V'])),
                (None, _) => String::new(),
            };
            rows.push(InstalledRow {
                key: entry.key().to_string().into(),
                name: entry.name.as_str().into(),
                initial: initial(&entry.name),
                meta: meta.into(),
                source: Self::source_index(&entry),
                icon: self.icon_of(&entry),
                can_update: self.install_state(&entry).0 == InstallState::UpdateAvailable,
                can_open,
                can_uninstall: self.removal_route(&entry).is_some(),
                busy: job.is_some(),
                progress: job.and_then(|j| j.progress).unwrap_or(0.0),
                indeterminate: job.is_some_and(|j| j.progress.is_none()),
                status: job.map_or_else(String::new, |j| self.job_label(j)).into(),
            });
        };
        for app in self.flatpak_installed.items() {
            let key = AppKey::new(AppSource::Flathub, app.id.clone());
            if let Some(entry) = self.find_entry(&key) {
                let update = self
                    .flatpak_updates
                    .iter()
                    .find(|u| u.id == app.id)
                    .map(|u| u.version.clone().unwrap_or_else(|| "?".into()));
                push(entry, app.version.clone(), true, update);
            }
        }
        for app in &self.registry.apps {
            let key = AppKey::new(AppSource::Koon, app.id.clone());
            if let Some(entry) = self.find_entry(&key) {
                let (state, _) = self.install_state(&entry);
                let update =
                    (state == InstallState::UpdateAvailable).then(|| entry.version.clone().unwrap_or_default());
                push(entry, app.version.clone(), app.can_launch(), update);
            }
        }
        for spec in &crate::builtin::APPS {
            let key = AppKey::new(AppSource::Koon, spec.id);
            if let Some(entry) = self.find_entry(&key)
                && let Some(app) = self.system_copy(&entry)
            {
                let version = app.version.clone();
                let update = self.updates_system_copy(&entry).then(|| entry.version.clone().unwrap_or_default());
                push(entry, version, true, update);
            }
        }
        rows.sort_by_key(|r| r.name.to_lowercase());
        rows
    }

    fn job_label(&self, job: &TaskStatus) -> String {
        match (job.phase, job.kind) {
            (TaskPhase::Queued, _) => self.t("action.waiting"),
            (_, TaskKind::Install) => self.t("action.installing"),
            (_, TaskKind::Update) => self.t("action.updating"),
            (_, TaskKind::Uninstall) => self.t("action.removing"),
        }
    }

    fn task_rows(&self) -> Vec<TaskRow> {
        self.statuses()
            .map(|s| {
                let kind_key = match s.kind {
                    TaskKind::Install => "task.kind.install",
                    TaskKind::Update => "task.kind.update",
                    TaskKind::Uninstall => "task.kind.uninstall",
                };
                let icon = self.find_entry(&s.key).map(|e| self.icon_of(&e)).unwrap_or_default();
                TaskRow {
                    id: i32::try_from(s.id).unwrap_or(0),
                    name: self.tf(kind_key, &[("name", &s.name)]).into(),
                    detail: s.detail.as_str().into(),
                    state: match s.phase {
                        TaskPhase::Queued => 0,
                        TaskPhase::Running => 1,
                        TaskPhase::Done => 2,
                        TaskPhase::Failed => 3,
                        TaskPhase::Cancelled => 4,
                    },
                    progress: s.progress.unwrap_or(0.0),
                    indeterminate: s.progress.is_none(),
                    icon,
                }
            })
            .collect()
    }

    fn category_rows(&self) -> Vec<CategoryRow> {
        let selected = self.category.as_ref().map(|(id, _)| id.as_str());
        CATEGORIES
            .iter()
            .map(|c| CategoryRow { id: c.id.into(), name: self.t(c.name_key).into(), selected: selected == Some(c.id) })
            .collect()
    }

    fn accent_rows(&self) -> Vec<AccentRow> {
        Accent::ALL
            .iter()
            .map(|accent| {
                let colors = accent.palette(&self.wallpaper);
                AccentRow {
                    name: self.t(accent.name_key()).into(),
                    dark: colors.dark.primary,
                    on_dark: colors.dark.on_primary,
                    light: colors.light.primary,
                    on_light: colors.light.on_primary,
                    selected: *accent == self.settings.accent,
                }
            })
            .collect()
    }

    fn scope_name(&self, scope: Scope) -> String {
        self.t(match scope {
            Scope::User => "flatpak.scope.user",
            Scope::System => "flatpak.scope.system",
        })
    }

    /// The window's banner about Flatpak, and the line in Settings.
    fn flatpak_texts(&self) -> (i32, String, String) {
        let scope = self.scope_name(self.scope);
        match &self.availability {
            None => (0, String::new(), self.t("flatpak.checking")),
            Some(Availability::Ready) => (0, String::new(), self.tf("flatpak.ready", &[("scope", &scope)])),
            Some(Availability::Missing) => {
                let text = self.t("flatpak.missing");
                (1, text.clone(), text)
            }
            Some(Availability::NoFlathub) => {
                let other = match self.scope {
                    Scope::User => Scope::System,
                    Scope::System => Scope::User,
                };
                // Set up in the other installation: say so, rather than that it is missing.
                let key = if self.flathub.is_some_and(|f| f.has(other)) {
                    "flatpak.flathub_elsewhere"
                } else {
                    "flatpak.no_flathub"
                };
                let text = self.tf(
                    key,
                    &[
                        ("scope", &scope),
                        ("other", &self.scope_name(other)),
                        ("command", &add_flathub_command(self.scope)),
                    ],
                );
                (2, text.clone(), text)
            }
        }
    }

    fn detail_view(&self) -> Detail {
        let Some((entry, loading)) = self.detail_entry() else { return Detail::default() };
        let (action, label, job) = self.action_of(entry);
        let (state, installed_version) = self.install_state(entry);
        let installed = state != InstallState::NotInstalled;
        let system = self.system_copy(entry).is_some();
        let route = self.install_route(entry);
        let package = matches!(&route, Ok(crate::app::Backend::Koon(Some(a))) if a.kind == AssetKind::Rpm);
        let (notice, notice_kind) = match (&route, installed) {
            _ if self.updates_system_copy(entry) => (self.t("notice.system_update"), Kind::Info),
            _ if system => (self.t("notice.system_app"), Kind::Info),
            (Err("toast.no_asset"), _) => (self.tf("notice.no_asset", &[("arch", self.env.arch)]), Kind::Warn),
            (Err("toast.no_flatpak"), false) => (self.t("notice.no_flatpak"), Kind::Warn),
            (Err("toast.no_flathub"), false) => {
                (self.tf("notice.no_flathub", &[("scope", &self.scope_name(self.scope))]), Kind::Warn)
            }
            (Ok(_), false) if package => (self.t("notice.package"), Kind::Info),
            _ => (String::new(), Kind::Idle),
        };
        let can_open = installed
            && match self.registry.get(&entry.id) {
                Some(app) if entry.source() == AppSource::Koon => app.can_launch(),
                _ => true,
            };
        let version = match (&installed_version, &entry.version) {
            (Some(have), Some(new)) if state == InstallState::UpdateAvailable => format!("{have} → {new}"),
            (Some(have), _) => format!("v{}", have.trim_start_matches(['v', 'V'])),
            // The list's version is not the one a system copy has.
            (None, Some(new)) if !system => format!("v{}", new.trim_start_matches(['v', 'V'])),
            (None, _) => String::new(),
        };
        let label = if action == 0 && package { self.t("action.download_package") } else { label };
        Detail {
            key: entry.key().to_string().into(),
            name: entry.name.as_str().into(),
            initial: initial(&entry.name),
            icon: self.icon_of(entry),
            summary: entry.summary.as_str().into(),
            description: if entry.description == entry.summary { String::new() } else { entry.description.clone() }
                .into(),
            source: Self::source_index(entry),
            developer: entry.developer.clone().unwrap_or_default().into(),
            version: version.into(),
            license: entry.license.clone().unwrap_or_default().into(),
            action,
            label: label.into(),
            busy: job.is_some(),
            progress: job.and_then(|j| j.progress).unwrap_or(0.0),
            indeterminate: job.is_some_and(|j| j.progress.is_none()),
            status: job.map(|j| j.detail.clone()).unwrap_or_default().into(),
            can_open,
            can_uninstall: self.removal_route(entry).is_some(),
            system,
            can_cancel: job.is_some(),
            has_website: entry.homepage.is_some(),
            notice: notice.into(),
            notice_kind: notice_kind.into(),
            loading,
        }
    }

    /// The text above the installed list: how many updates there are.
    fn updates_text(&self, count: usize) -> String {
        match count {
            0 => self.t("updates.none"),
            1 => self.t("updates.one"),
            n => self.tf("updates.many", &[("n", &n.to_string())]),
        }
    }

    /// The state of the list of installed apps: loading, failed, empty, shown.
    fn installed_state(&self, rows: usize) -> i32 {
        match &self.flatpak_installed {
            Load::Loading if rows == 0 => 1,
            Load::Failed(Failure { .. }) if rows == 0 => 4,
            _ if rows == 0 => 5,
            _ => 0,
        }
    }

    /// The state of the search page: results, or why there are none.
    fn search_state(&self, results: usize) -> i32 {
        let Some(search) = &self.search else { return 5 };
        if results > 0 {
            return 0;
        }
        match &search.flathub {
            Load::Loading => 1,
            Load::Failed(Failure { kind: FailKind::Offline, .. }) => 3,
            Load::Failed(_) => 4,
            Load::Ready { .. } => 5,
        }
    }

    /// Whether what the current page shows was saved earlier because the network failed.
    fn shows_saved_answers(&self) -> bool {
        if self.search.as_ref().is_some_and(|s| s.flathub.is_stale()) {
            return true;
        }
        match self.page {
            Page::Discover => self.popular.is_stale() || self.koon.is_stale(),
            Page::Koon => self.koon.is_stale(),
            Page::Categories => self.category.as_ref().is_some_and(|(_, load)| load.is_stale()),
            Page::Installed | Page::Settings => false,
        }
    }

    fn failure_detail<T>(load: &Load<Vec<T>>) -> String {
        match load {
            Load::Failed(Failure { kind: FailKind::Other, detail }) => detail.clone(),
            _ => String::new(),
        }
    }

    /// The notice about a new Kōon Store and the card in Settings.
    fn sync_updates(&self, store: &Store<'_>) {
        let state = &self.updater;
        let current = self_update::current().to_string();
        let label = |button: Option<self_update::Button>| button.map_or_else(String::new, |b| self.t(b.label_key()));
        let (main, second) = state.buttons();
        let method = state.method.map(|m| self.t(m.name_key()));

        let (mut text, mut kind, mut busy, mut progress, mut indeterminate) =
            (String::new(), Kind::Info, false, 0.0_f32, false);
        match state.notice() {
            Notice::Hidden => {}
            Notice::Available(release) => {
                let latest = release.version.to_string();
                let key = match state.method {
                    _ if state.can_update() => "update.banner.available",
                    Some(Method::Immutable) => "update.banner.immutable",
                    Some(Method::Dev) => "update.banner.dev",
                    _ => "update.banner.other",
                };
                let method = method.clone().unwrap_or_default();
                text = self.tf(key, &[("current", &current), ("latest", &latest), ("method", &method)]);
            }
            Notice::Working { release, step, done, total } => {
                let key = match step {
                    Step::Downloading => "update.banner.downloading",
                    Step::Verifying => "update.banner.verifying",
                    Step::Installing => "update.banner.installing",
                };
                text = self.tf(key, &[("latest", &release.version.to_string())]);
                busy = true;
                match total.filter(|t| *t > 0) {
                    Some(total) if step == Step::Downloading => {
                        // A fraction of a download is far below 2^24: exact in an f32.
                        progress = (done.min(total) as f64 / total as f64) as f32;
                    }
                    _ => indeterminate = true,
                }
            }
            Notice::Restart(release) => {
                text = self.tf("update.banner.restart", &[("latest", &release.version.to_string())]);
                kind = Kind::Ok;
            }
            Notice::Failed { release, failure } => {
                let error = self.tf(failure.key(), &[("detail", failure.detail())]);
                text = self.tf("update.banner.failed", &[("latest", &release.version.to_string()), ("error", &error)]);
                kind = Kind::Warn;
            }
        }
        store.set_update_visible(!text.is_empty());
        store.set_update_text(text.into());
        store.set_update_kind(kind.into());
        store.set_update_main(label(main).into());
        store.set_update_second(label(second).into());
        store.set_update_busy(busy);
        store.set_update_progress(progress);
        store.set_update_indeterminate(indeterminate);
        store.set_update_dismissable(state.dismissable());

        // Settings.
        store.set_update_auto(self.settings.check_updates);
        store.set_update_checking(state.checking);
        let status = if state.checking {
            self.t("update.status.checking")
        } else {
            match &state.status {
                Status::Unchecked => self.t("update.status.unchecked"),
                Status::UpToDate => self.tf("update.status.up_to_date", &[("version", &current)]),
                Status::Available(release) => self
                    .tf("update.status.available", &[("latest", &release.version.to_string()), ("current", &current)]),
                Status::Failed(error) => self.check_error_text(error),
            }
        };
        store.set_update_status(status.into());
        let installed_as = method.map(|m| self.tf("update.installed_as", &[("method", &m)])).unwrap_or_default();
        store.set_update_method(installed_as.into());
        let in_progress = matches!(state.apply, Apply::Working { .. });
        let action = if in_progress { None } else { state.settings_button() };
        store.set_update_settings_action(label(action).into());
    }

    /// Brings every property of the window up to date.
    pub fn sync_window(&self, ui: &StoreWindow) {
        sync_shared(ui, &self.shared);
        let store = ui.global::<Store>();
        let m = &self.models;
        let detail_open = self.detail_key().is_some();
        store.set_page(self.page.index());
        store.set_detail_open(detail_open);
        if store.get_search_text() != self.search_text.as_str() {
            store.set_search_text(self.search_text.as_str().into());
        }
        store.set_search_active(self.search.is_some());

        // Lists: only what is on screen is built.
        let koon_state = self.koon.code();
        store.set_koon_state(koon_state);
        store.set_koon_detail(Self::failure_detail(&self.koon).into());
        store.set_flathub_state(self.popular.code());
        store.set_flathub_detail(Self::failure_detail(&self.popular).into());
        match self.page {
            Page::Discover => {
                sync_model(&m.featured, self.app_rows(self.koon.items().iter().take(FEATURED)));
                sync_model(&m.popular, self.app_rows(self.popular.items()));
            }
            Page::Koon => sync_model(&m.koon, self.app_rows(self.koon.items())),
            Page::Categories => {
                sync_model(&m.categories, self.category_rows());
                match &self.category {
                    Some((id, load)) => {
                        let name = crate::flathub::category(id).map_or(String::new(), |c| self.t(c.name_key));
                        store.set_category_title(name.into());
                        store.set_category_state(load.code());
                        sync_model(&m.category_apps, self.app_rows(load.items()));
                    }
                    None => store.set_category_title("".into()),
                }
            }
            Page::Installed => {
                let rows = self.installed_rows();
                store.set_installed_state(self.installed_state(rows.len()));
                sync_model(&m.installed, rows);
            }
            Page::Settings => {}
        }
        if self.search.is_some() {
            let results = self.search_results();
            store.set_search_state(self.search_state(results.len()));
            store.set_search_title(
                self.tf("search.title", &[("query", self.search.as_ref().map_or("", |s| s.query.as_str()))]).into(),
            );
            sync_model(&m.search, self.app_rows(results.iter()));
        }

        let updates = self.pending_updates().len();
        store.set_updates_count(i32::try_from(updates).unwrap_or(0));
        store.set_updates_text(self.updates_text(updates).into());

        // Banners.
        let (flatpak_state, banner, status) = self.flatpak_texts();
        store.set_flatpak_state(flatpak_state);
        store.set_flatpak_text(if flatpak_state == 0 { status.clone() } else { banner }.into());
        store.set_stale(self.shows_saved_answers());

        // Tasks.
        let tasks = self.task_rows();
        let active = self.statuses().filter(|s| s.is_active()).count();
        store.set_active_tasks(i32::try_from(active).unwrap_or(0));
        store.set_has_finished(self.statuses().any(|s| !s.is_active()));
        sync_model(&m.tasks, tasks);

        // The detail page.
        store.set_detail(self.detail_view());
        sync_model(&m.shots, self.detail_shots());

        // Settings.
        store.set_theme_index(match self.settings.mode {
            ThemeMode::System => 0,
            ThemeMode::Light => 1,
            ThemeMode::Dark => 2,
        });
        store.set_scope_index(i32::from(self.scope == Scope::System));
        let detected_system = self.settings.scope.is_none() && self.scope == Scope::System;
        store.set_scope_note(if detected_system { self.t("flatpak.auto_system") } else { String::new() }.into());
        store.set_manifest_custom(!self.settings.manifest_url.is_empty());
        if self.page == Page::Settings {
            sync_model(&m.accents, self.accent_rows());
        }
        store.set_cache_text(
            match self.cache_size {
                Some(0) | None => self.t("settings.cache_empty"),
                Some(size) => {
                    self.tf("settings.cache_size", &[("size", &crate::app::format_size(self.shared.lang(), size))])
                }
            }
            .into(),
        );
        store.set_about_text(self.tf("settings.about_text", &[("version", env!("CARGO_PKG_VERSION"))]).into());
        store.set_settings_note("".into());
        self.sync_updates(&store);

        // Dialogs and messages.
        match &self.confirm {
            Some(confirm) => {
                let key = match confirm {
                    Confirm::Uninstall(key) | Confirm::Package(key) => key,
                };
                let name = self.find_entry(key).map_or_else(|| key.id.clone(), |e| e.name);
                let (title, text, accept, danger) = match confirm {
                    Confirm::Uninstall(_) => (
                        self.tf("confirm.uninstall.title", &[("name", &name)]),
                        self.t("confirm.uninstall.text"),
                        self.t("confirm.uninstall.accept"),
                        true,
                    ),
                    Confirm::Package(_) => (
                        self.tf("confirm.package.title", &[("name", &name)]),
                        self.tf(
                            "confirm.package.text",
                            &[("name", &name), ("folder", &self.env.dirs.downloads.display().to_string())],
                        ),
                        self.t("confirm.package.accept"),
                        false,
                    ),
                };
                store.set_confirm_title(title.into());
                store.set_confirm_text(text.into());
                store.set_confirm_accept(accept.into());
                store.set_confirm_danger(danger);
                store.set_confirm_open(true);
            }
            None => store.set_confirm_open(false),
        }
        match &self.toast {
            Some(toast) => {
                store.set_toast_text(toast.text.as_str().into());
                store.set_toast_kind(toast.kind.into());
                store.set_toast_visible(true);
            }
            None => store.set_toast_visible(false),
        }
    }
}
