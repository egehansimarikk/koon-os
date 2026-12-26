//! The one app model both sources are turned into, and the helpers that
//! search, merge and compare apps. No I/O and no GUI types live here.

use std::cmp::Ordering;
use std::collections::HashSet;
use std::fmt;

/// Where an app comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AppSource {
    /// The Kōon ecosystem, listed in `apps-manifest.json`.
    Koon,
    Flathub,
}

impl AppSource {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Koon => "koon",
            Self::Flathub => "flathub",
        }
    }
}

/// Identifies an app across the whole program: the source and the app's id in
/// it. Its text form (`koon:prism`, `flathub:org.mozilla.firefox`) is what the
/// window passes back when a card is clicked.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct AppKey {
    pub source: AppSource,
    pub id: String,
}

impl AppKey {
    pub fn new(source: AppSource, id: impl Into<String>) -> Self {
        Self { source, id: id.into() }
    }

    pub fn parse(text: &str) -> Option<Self> {
        let (source, id) = text.split_once(':')?;
        let source = match source {
            "koon" => AppSource::Koon,
            "flathub" => AppSource::Flathub,
            _ => return None,
        };
        (!id.is_empty()).then(|| Self::new(source, id))
    }
}

impl fmt::Display for AppKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}", self.source.as_str(), self.id)
    }
}

/// The kinds of download a Kōon app can offer, best first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum AssetKind {
    AppImage,
    TarGz,
    /// A system package. Never installed by the store (see `install.rs`).
    Rpm,
}

impl AssetKind {
    /// The kind a file name or a manifest's `type` field means.
    pub fn from_name(name: &str) -> Option<Self> {
        let name = name.trim().to_ascii_lowercase();
        let name = name.split(['?', '#']).next().unwrap_or("");
        if name.ends_with(".appimage") || name == "appimage" {
            Some(Self::AppImage)
        } else if name.ends_with(".tar.gz") || name.ends_with(".tgz") || matches!(name, "tar.gz" | "tgz" | "targz") {
            Some(Self::TarGz)
        } else if name.ends_with(".rpm") || name == "rpm" {
            Some(Self::Rpm)
        } else {
            None
        }
    }
}

/// One download of a Kōon app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asset {
    pub kind: AssetKind,
    /// `x86_64`, `aarch64`, or `any`.
    pub arch: String,
    /// Always `https://`.
    pub url: String,
    pub size: Option<u64>,
    /// Lower-case hex, when the manifest gives one.
    pub sha256: Option<String>,
    /// For a `.tar.gz`: the program inside it, relative to the extracted folder.
    pub exec: Option<String>,
}

/// An app of either source.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct AppEntry {
    /// The manifest's id, or the Flatpak application id.
    pub id: String,
    pub source: Option<AppSource>,
    pub name: String,
    pub summary: String,
    pub description: String,
    pub version: Option<String>,
    pub developer: Option<String>,
    pub license: Option<String>,
    pub icon_url: Option<String>,
    pub homepage: Option<String>,
    pub repo_url: Option<String>,
    pub categories: Vec<String>,
    pub screenshots: Vec<String>,
    /// The Flathub id: for Flathub apps the same as `id`; for a Kōon app that
    /// is also on Flathub, where it can be found.
    pub flatpak_id: Option<String>,
    /// Kōon apps only.
    pub assets: Vec<Asset>,
}

impl AppEntry {
    pub fn source(&self) -> AppSource {
        self.source.unwrap_or(AppSource::Flathub)
    }

    pub fn key(&self) -> AppKey {
        AppKey::new(self.source(), self.id.clone())
    }

    /// The asset to download on `arch`: the best kind among those built for
    /// it (or for any architecture). A system package is picked only when
    /// nothing else is offered.
    pub fn pick_asset(&self, arch: &str) -> Option<&Asset> {
        self.assets.iter().filter(|a| a.arch == arch || a.arch == "any").min_by_key(|a| (a.kind, a.arch == "any"))
    }
}

// --- search ---

fn fold(text: &str) -> String {
    text.chars()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'ō' | 'ö' => 'o',
            'ı' => 'i',
            'ü' => 'u',
            'ş' => 's',
            'ç' => 'c',
            'ğ' => 'g',
            other => other,
        })
        .collect()
}

/// How well `entry` answers `query`; `None` when it does not. Every word of
/// the query must occur somewhere; a hit in the name counts most.
pub fn score(entry: &AppEntry, query: &str) -> Option<u32> {
    let query = fold(query);
    let words: Vec<&str> = query.split_whitespace().collect();
    if words.is_empty() {
        return None;
    }
    let (name, id) = (fold(&entry.name), fold(&entry.id));
    let (summary, description) = (fold(&entry.summary), fold(&entry.description));
    let categories = fold(&entry.categories.join(" "));
    let mut total = 0;
    for word in words {
        let best = if name == word {
            100
        } else if name.starts_with(word) {
            80
        } else if name.split(|c: char| !c.is_alphanumeric()).any(|w| w.starts_with(word)) {
            60
        } else if name.contains(word) {
            45
        } else if id.contains(word) {
            30
        } else if categories.contains(word) {
            20
        } else if summary.contains(word) {
            15
        } else if description.contains(word) {
            5
        } else {
            return None;
        };
        total += best;
    }
    Some(total)
}

/// The entries that answer `query`, best first; equal scores keep their order.
pub fn search(entries: &[AppEntry], query: &str) -> Vec<AppEntry> {
    let mut hits: Vec<(u32, &AppEntry)> = entries.iter().filter_map(|e| score(e, query).map(|s| (s, e))).collect();
    // Best score first; on a tie a Kōon app comes before a Flathub one.
    hits.sort_by_key(|(score, entry)| (std::cmp::Reverse(*score), entry.source() == AppSource::Flathub));
    hits.into_iter().map(|(_, e)| e.clone()).collect()
}

/// Removes later entries with an id (compared without case) already seen.
pub fn dedupe(entries: Vec<AppEntry>) -> Vec<AppEntry> {
    let mut seen = HashSet::new();
    entries.into_iter().filter(|e| seen.insert((e.source(), e.id.to_ascii_lowercase()))).collect()
}

/// Kōon apps first, then Flathub's, without an app twice. A Flathub app is a
/// duplicate when a Kōon app has its id, either as its own id or as its
/// `flatpak_id`: the Kōon entry stays, since it carries the Kōon badge.
pub fn merge_sources(koon: Vec<AppEntry>, flathub: Vec<AppEntry>) -> Vec<AppEntry> {
    let koon = dedupe(koon);
    let taken: HashSet<String> = koon
        .iter()
        .flat_map(|e| std::iter::once(e.id.as_str()).chain(e.flatpak_id.as_deref()))
        .map(str::to_ascii_lowercase)
        .collect();
    let flathub = dedupe(flathub).into_iter().filter(|e| !taken.contains(&e.id.to_ascii_lowercase()));
    koon.into_iter().chain(flathub).collect()
}

/// What the unified search shows: the manifest's apps that match, then the
/// Flathub results, merged.
pub fn unified_search(query: &str, koon: &[AppEntry], flathub: Vec<AppEntry>) -> Vec<AppEntry> {
    merge_sources(search(koon, query), flathub)
}

// --- versions ---

fn version_parts(version: &str) -> Vec<u64> {
    let version = version.trim().trim_start_matches(['v', 'V']);
    let release = version.split(['-', '+', '~']).next().unwrap_or("");
    release
        .split('.')
        .map(|p| p.chars().take_while(char::is_ascii_digit).collect::<String>().parse().unwrap_or(0))
        .collect()
}

/// Orders two version strings by their numeric parts (`1.10 > 1.9`); a
/// leading `v` and anything after `-`, `+` or `~` is ignored.
pub fn compare_versions(a: &str, b: &str) -> Ordering {
    let (a, b) = (version_parts(a), version_parts(b));
    for i in 0..a.len().max(b.len()) {
        let ord = a.get(i).unwrap_or(&0).cmp(b.get(i).unwrap_or(&0));
        if ord != Ordering::Equal {
            return ord;
        }
    }
    Ordering::Equal
}

// --- state of an app on this machine ---

/// What the machine knows about an app.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct InstalledInfo {
    pub version: Option<String>,
    /// A newer version, when one is known.
    pub update: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallState {
    NotInstalled,
    Installed,
    UpdateAvailable,
}

/// The state of a Kōon app: `available` is the manifest's version.
pub fn koon_state(installed: Option<&InstalledInfo>, available: Option<&str>) -> InstallState {
    let Some(installed) = installed else { return InstallState::NotInstalled };
    match (installed.version.as_deref(), available) {
        (Some(have), Some(new)) if compare_versions(new, have) == Ordering::Greater => InstallState::UpdateAvailable,
        _ => InstallState::Installed,
    }
}

// --- tasks ---

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskKind {
    Install,
    Update,
    Uninstall,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskPhase {
    Queued,
    Running,
    Done,
    Failed,
    Cancelled,
}

/// One install, update or removal, from the moment it is asked for.
#[derive(Debug, Clone, PartialEq)]
pub struct TaskStatus {
    pub id: u64,
    pub key: AppKey,
    pub name: String,
    pub kind: TaskKind,
    pub phase: TaskPhase,
    /// 0 to 1; `None` when nothing is known about how far it is.
    pub progress: Option<f32>,
    /// The step it is at, or what went wrong.
    pub detail: String,
}

impl TaskStatus {
    /// Queued or running.
    pub fn is_active(&self) -> bool {
        matches!(self.phase, TaskPhase::Queued | TaskPhase::Running)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(crate) fn entry(source: AppSource, id: &str, name: &str, summary: &str) -> AppEntry {
        AppEntry {
            id: id.into(),
            source: Some(source),
            name: name.into(),
            summary: summary.into(),
            ..AppEntry::default()
        }
    }

    fn koon(id: &str, name: &str, summary: &str) -> AppEntry {
        entry(AppSource::Koon, id, name, summary)
    }

    fn flathub(id: &str, name: &str, summary: &str) -> AppEntry {
        entry(AppSource::Flathub, id, name, summary)
    }

    #[test]
    fn keys_round_trip() {
        let key = AppKey::new(AppSource::Flathub, "org.mozilla.firefox");
        assert_eq!(key.to_string(), "flathub:org.mozilla.firefox");
        assert_eq!(AppKey::parse("flathub:org.mozilla.firefox"), Some(key));
        assert_eq!(AppKey::parse("koon:prism"), Some(AppKey::new(AppSource::Koon, "prism")));
        assert_eq!(AppKey::parse("snap:x"), None);
        assert_eq!(AppKey::parse("koon:"), None);
        assert_eq!(AppKey::parse("nonsense"), None);
    }

    #[test]
    fn asset_kinds_from_names() {
        assert_eq!(AssetKind::from_name("Prism-1.0-x86_64.AppImage"), Some(AssetKind::AppImage));
        assert_eq!(AssetKind::from_name("https://x/y.tar.gz?token=1"), Some(AssetKind::TarGz));
        assert_eq!(AssetKind::from_name("tgz"), Some(AssetKind::TarGz));
        assert_eq!(AssetKind::from_name("prism.rpm"), Some(AssetKind::Rpm));
        assert_eq!(AssetKind::from_name("prism.zip"), None);
    }

    #[test]
    fn the_best_asset_for_the_architecture_is_picked() {
        let asset = |kind, arch: &str| Asset {
            kind,
            arch: arch.into(),
            url: format!("https://x/{arch}/{kind:?}"),
            size: None,
            sha256: None,
            exec: None,
        };
        let mut app = koon("a", "A", "");
        app.assets = vec![
            asset(AssetKind::Rpm, "x86_64"),
            asset(AssetKind::TarGz, "x86_64"),
            asset(AssetKind::AppImage, "aarch64"),
            asset(AssetKind::AppImage, "any"),
        ];
        // An AppImage for any architecture beats a tarball built for this one.
        assert_eq!(app.pick_asset("x86_64").map(|a| a.kind), Some(AssetKind::AppImage));
        assert_eq!(app.pick_asset("aarch64").map(|a| a.arch.as_str()), Some("aarch64"));
        app.assets.retain(|a| a.kind == AssetKind::Rpm);
        assert_eq!(app.pick_asset("x86_64").map(|a| a.kind), Some(AssetKind::Rpm));
        assert!(app.pick_asset("riscv64").is_none());
    }

    #[test]
    fn search_needs_every_word_and_ranks_the_name_first() {
        let apps = vec![
            flathub("org.a.Notes", "Quick Notes", "Write things down"),
            koon("notes", "Kōon Notes", "Markdown notes"),
            flathub("org.b.Draw", "Draw", "Sketch your notes"),
            flathub("org.c.Other", "Other", "Nothing"),
        ];
        let found: Vec<_> = search(&apps, "notes").into_iter().map(|e| e.id).collect();
        // Name hits first (the Kōon one has "Notes" as a word of its name), then the summary hit.
        assert_eq!(found, ["notes", "org.a.Notes", "org.b.Draw"]);
        assert!(search(&apps, "notes markdown").iter().all(|e| e.id == "notes"));
        assert!(search(&apps, "   ").is_empty());
        assert!(search(&apps, "zzz").is_empty());
    }

    #[test]
    fn search_ignores_case_and_diacritics() {
        let apps = vec![koon("dsp", "Kōon DSP", "Sound"), flathub("x.Y", "Çalışma", "")];
        assert_eq!(search(&apps, "KOON").len(), 1);
        assert_eq!(search(&apps, "calisma").len(), 1);
    }

    #[test]
    fn duplicates_are_removed_without_regard_to_case() {
        let apps = vec![flathub("org.A.App", "A", ""), flathub("org.a.app", "A again", ""), koon("org.a.app", "K", "")];
        let kept = dedupe(apps);
        assert_eq!(kept.len(), 2);
        assert_eq!(kept[0].name, "A");
        assert_eq!(kept[1].source(), AppSource::Koon);
    }

    #[test]
    fn a_koon_app_hides_its_flathub_twin() {
        let mut neiro = koon("neiro", "Neiro", "Music");
        neiro.flatpak_id = Some("io.github.egehansimarikk.Neiro".into());
        let merged = merge_sources(
            vec![neiro, koon("prism", "Prism", "Browser")],
            vec![
                flathub("io.github.EgehanSimarikk.Neiro", "Neiro", "Music (Flathub)"),
                flathub("org.mozilla.firefox", "Firefox", ""),
                flathub("prism", "Prism Launcher", "Another app that happens to share the id"),
            ],
        );
        let ids: Vec<_> = merged.iter().map(|e| (e.source(), e.id.as_str())).collect();
        assert_eq!(
            ids,
            [(AppSource::Koon, "neiro"), (AppSource::Koon, "prism"), (AppSource::Flathub, "org.mozilla.firefox")]
        );
    }

    #[test]
    fn unified_search_puts_koon_first() {
        let koon_apps = vec![koon("notes", "Kōon Notes", "Markdown notes")];
        let hits = vec![flathub("org.a.Notes", "Notes", "")];
        let found = unified_search("notes", &koon_apps, hits);
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].source(), AppSource::Koon);
    }

    #[test]
    fn versions_compare_by_number() {
        use Ordering::{Equal, Greater, Less};
        assert_eq!(compare_versions("1.10.0", "1.9.9"), Greater);
        assert_eq!(compare_versions("v2.0", "2.0.0"), Equal);
        assert_eq!(compare_versions("0.9", "0.10"), Less);
        assert_eq!(compare_versions("1.2.3-beta", "1.2.3"), Equal);
        assert_eq!(compare_versions("garbage", "0"), Equal);
    }

    #[test]
    fn koon_state_follows_the_versions() {
        let have = |v: Option<&str>| InstalledInfo { version: v.map(Into::into), update: None };
        assert_eq!(koon_state(None, Some("1.0")), InstallState::NotInstalled);
        assert_eq!(koon_state(Some(&have(Some("1.0"))), Some("1.0")), InstallState::Installed);
        assert_eq!(koon_state(Some(&have(Some("1.0"))), Some("1.1")), InstallState::UpdateAvailable);
        // Without versions there is nothing to compare: stay quiet.
        assert_eq!(koon_state(Some(&have(None)), Some("1.1")), InstallState::Installed);
        assert_eq!(koon_state(Some(&have(Some("1.0"))), None), InstallState::Installed);
    }

    #[test]
    fn tasks_know_whether_they_are_active() {
        let mut task = TaskStatus {
            id: 1,
            key: AppKey::new(AppSource::Koon, "x"),
            name: "X".into(),
            kind: TaskKind::Install,
            phase: TaskPhase::Queued,
            progress: None,
            detail: String::new(),
        };
        assert!(task.is_active());
        task.phase = TaskPhase::Running;
        assert!(task.is_active());
        for phase in [TaskPhase::Done, TaskPhase::Failed, TaskPhase::Cancelled] {
            task.phase = phase;
            assert!(!task.is_active());
        }
    }
}
