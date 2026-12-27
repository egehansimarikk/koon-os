//! The Kōon apps the store knows without being told anything.
//!
//! Nothing has to be configured for the Kōon Apps page to be filled. The list
//! is chosen in this order:
//!
//! 1. an address the user typed in Settings (or `KOON_STORE_MANIFEST_URL`):
//!    used alone, and its errors are shown as they are;
//! 2. the project's hosted manifest, [`DEFAULT_MANIFEST_URL`], if it answers
//!    with at least one app. For an app of the registry below it gives the
//!    version and downloads; an app it leaves out is asked of GitHub;
//! 3. the registry alone, whose versions and downloads come from the latest
//!    GitHub release of each repository. Also used instead of an old saved
//!    copy of the manifest, when the server is down and GitHub answers.
//!
//! Every answer is cached by [`Cache`] (15 minutes), so opening the store a
//! few times, or pressing refresh, does not spend GitHub's anonymous rate limit
//! (60 requests an hour). If GitHub cannot be asked, an older saved answer is
//! shown, marked as old.

use futures::future::join_all;
use koon_i18n::Lang;
use serde_json::{Value, json};

use crate::cache::{Cache, Fresh};
use crate::install::file_name_from_url;
use crate::koon_manifest::{self, Loaded, Manifest, ManifestError, parse_asset, safe_relative};
use crate::models::{AppEntry, AppSource, Asset, AssetKind};
use crate::net::{self, NetError};
use crate::strings::tr;

/// The `apps-manifest.json` the project hosts, tried before GitHub so that a
/// refresh does not spend GitHub's anonymous rate limit.
pub const DEFAULT_MANIFEST_URL: &str = "https://koon-os.duckdns.org/apps-manifest.json";

/// The GitHub account all built-in apps live under.
const OWNER: &str = "egehansimarikk";

/// The "address" of a built-in logo: `bundled:<id>`. It is not fetched; see
/// [`bundled_icon`].
pub const BUNDLED: &str = "bundled:";

/// The PNG behind a `bundled:<id>` icon address.
pub fn bundled_icon(url: &str) -> Option<&'static [u8]> {
    let id = url.strip_prefix(BUNDLED)?;
    APPS.iter().find(|app| app.id == id).map(|app| app.icon)
}

/// Where the program of a `.tar.gz` release is, once it is unpacked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Exec {
    /// `<name of the archive without .tar.gz>/<file>`: the archive holds one
    /// folder named after itself, and its name carries the version.
    InFolder(&'static str),
    /// The same path in every release.
    Path(&'static str),
}

/// One app of the registry: what does not change from release to release.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Builtin {
    pub id: &'static str,
    pub name: &'static str,
    /// The repository, under [`OWNER`]. GitHub's names are case-insensitive
    /// but this is the spelling the repository has.
    pub repo: &'static str,
    pub license: &'static str,
    pub categories: &'static [&'static str],
    /// The logo, a PNG built into the program (`assets/apps/`), so it shows
    /// at once and without a network.
    pub icon: &'static [u8],
    pub exec: Exec,
    /// The programs a system-wide copy puts on `PATH` (see `system_apps.rs`).
    pub commands: &'static [&'static str],
    /// The `rpm` packages that may own them; empty: any.
    pub packages: &'static [&'static str],
    /// Whether a newer release may be installed in the home folder over the
    /// system's copy. For an app that is released on its own and must not wait
    /// for the next system update; the others belong to the system they are in.
    pub over_system: bool,
}

/// The Kōon apps, in the order the store lists them.
pub const APPS: [Builtin; 6] = [
    Builtin {
        id: "prism",
        name: "Prism",
        repo: "Prism",
        license: "GPL-3.0-only",
        categories: &["Network", "WebBrowser"],
        icon: include_bytes!("../assets/apps/prism.png"),
        exec: Exec::InFolder("prism"),
        commands: &["prism"],
        packages: &["prism"],
        // A browser: its Chromium brings security fixes.
        over_system: true,
    },
    Builtin {
        id: "neiro",
        name: "Neiro",
        repo: "Neiro",
        license: "GPL-3.0-only",
        categories: &["AudioVideo", "Music"],
        icon: include_bytes!("../assets/apps/neiro.png"),
        exec: Exec::InFolder("neiro"),
        commands: &["neiro"],
        packages: &["neiro"],
        over_system: false,
    },
    Builtin {
        id: "nocturne",
        name: "Nocturne",
        repo: "Nocturne",
        license: "GPL-3.0-or-later",
        categories: &["AudioVideo", "Music"],
        icon: include_bytes!("../assets/apps/nocturne.png"),
        // The launcher the project's own desktop file starts.
        exec: Exec::InFolder("nocturne-deezer"),
        commands: &["nocturne-deezer"],
        packages: &["nocturne-deezer"],
        over_system: false,
    },
    Builtin {
        id: "koondsp",
        name: "Kōon DSP",
        repo: "koondsp",
        license: "GPL-3.0-or-later",
        categories: &["AudioVideo", "Audio"],
        icon: include_bytes!("../assets/apps/koondsp.png"),
        // Its tarball is a `/usr` tree, not a folder of its own.
        exec: Exec::Path("usr/bin/koondsp-ui"),
        commands: &["koondsp-ui"],
        packages: &["koondsp"],
        over_system: false,
    },
    Builtin {
        id: "koon-notes",
        name: "Kōon Notes",
        repo: "Koon_Notes",
        license: "GPL-3.0-or-later",
        categories: &["Office"],
        icon: include_bytes!("../assets/apps/koon-notes.png"),
        exec: Exec::InFolder("koon-notes"),
        commands: &["koon-notes"],
        packages: &["koon-notes"],
        over_system: false,
    },
    Builtin {
        id: "koon-apps",
        name: "Kōon Suite",
        repo: "koon-apps",
        license: "GPL-3.0-or-later",
        categories: &["Utility"],
        icon: include_bytes!("../assets/apps/koon-apps.png"),
        // The suite's hub; the other programs sit next to it in `bin/`.
        exec: Exec::InFolder("bin/koon-hub"),
        commands: &["koon-hub"],
        packages: &[],
        over_system: false,
    },
];

impl Builtin {
    /// Whether a manifest's `id` means this app: the hosted manifest keys its
    /// apps by repository name.
    fn is_called(&self, id: &str) -> bool {
        id.eq_ignore_ascii_case(self.id) || id.eq_ignore_ascii_case(self.repo)
    }

    fn summary_key(&self) -> String {
        format!("builtin.{}.summary", self.id)
    }

    fn repo_page(&self) -> String {
        format!("https://github.com/{OWNER}/{}", self.repo)
    }

    fn api_url(&self) -> String {
        format!("https://api.github.com/repos/{OWNER}/{}/releases/latest", self.repo)
    }

    fn cache_key(&self) -> String {
        format!("github {OWNER}/{}", self.repo)
    }

    /// The program inside the unpacked archive called `file`.
    fn exec_in(&self, file: &str) -> Option<String> {
        let path = match self.exec {
            Exec::Path(path) => path.to_owned(),
            Exec::InFolder(program) => {
                let lower = file.to_ascii_lowercase();
                let stem = [".tar.gz", ".tgz"]
                    .iter()
                    .find(|ext| lower.ends_with(**ext))
                    .map_or(file, |ext| &file[..file.len() - ext.len()]);
                format!("{stem}/{program}")
            }
        };
        safe_relative(&path).then_some(path)
    }
}

/// The built-in app a manifest's `id` means, if any.
pub fn find(id: &str) -> Option<&'static Builtin> {
    APPS.iter().find(|app| app.is_called(id))
}

/// The entry of a built-in app when no list has it: no version, no downloads.
pub fn offline_entry(spec: &Builtin, lang: Lang) -> AppEntry {
    entry(spec, lang, None)
}

// --- one release ---

/// The latest release of a repository, as far as the store needs it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Release {
    version: String,
    assets: Vec<Asset>,
}

/// Reads the answer of `GET /repos/{owner}/{repo}/releases/latest`.
///
/// `Ok(None)`: the repository has no usable release (a draft or a
/// pre-release). Assets of a kind the store cannot install (`.deb`, `.zst`,
/// Windows installers, checksum files) are left out.
fn parse_release(json: &str, spec: &Builtin) -> Result<Option<Release>, ManifestError> {
    let root: Value = serde_json::from_str(json).map_err(|e| ManifestError::Malformed(e.to_string()))?;
    let flag = |key: &str| root.get(key).and_then(Value::as_bool).unwrap_or(false);
    if flag("draft") || flag("prerelease") {
        return Ok(None);
    }
    let tag = root
        .get("tag_name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .ok_or_else(|| ManifestError::Malformed("the release has no tag".into()))?;
    let version = tag.trim_start_matches(['v', 'V']).to_owned();
    let assets = root
        .get("assets")
        .and_then(Value::as_array)
        .map(|items| items.iter().filter_map(|item| release_asset(item, spec)).collect())
        .unwrap_or_default();
    Ok(Some(Release { version, assets }))
}

fn release_asset(item: &Value, spec: &Builtin) -> Option<Asset> {
    let name = item.get("name").and_then(Value::as_str)?;
    let url = item.get("browser_download_url").and_then(Value::as_str)?;
    // `digest` is "sha256:<hex>"; the manifest parser takes it as it is.
    let value = json!({ "url": url, "size": item.get("size"), "sha256": item.get("digest") });
    // The file name tells the architecture; the address is the fallback.
    let mut asset = parse_asset(&value, Some(name))?;
    if asset.kind == AssetKind::TarGz {
        asset.exec = spec.exec_in(name);
    }
    Some(asset)
}

/// The store's entry for `spec`, with the downloads of `release` if there is one.
fn entry(spec: &Builtin, lang: Lang, release: Option<&Release>) -> AppEntry {
    let summary = tr(lang, &spec.summary_key());
    AppEntry {
        id: spec.id.to_owned(),
        source: Some(AppSource::Koon),
        name: spec.name.to_owned(),
        description: summary.clone(),
        summary,
        version: release.map(|r| r.version.clone()),
        developer: Some("Kōon".to_owned()),
        license: Some(spec.license.to_owned()),
        icon_url: Some(format!("{BUNDLED}{}", spec.id)),
        homepage: Some(spec.repo_page()),
        repo_url: Some(spec.repo_page()),
        categories: spec.categories.iter().map(|c| (*c).to_owned()).collect(),
        screenshots: Vec::new(),
        flatpak_id: None,
        assets: release.map(|r| r.assets.clone()).unwrap_or_default(),
    }
}

// --- all of them ---

/// What asking about one repository came to.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Outcome {
    Release {
        release: Release,
        stale: bool,
    },
    /// The repository answered, and has no release (yet).
    NoRelease,
    Failed(ManifestError),
}

async fn fetch(spec: &Builtin, cache: &Cache, fresh: Fresh) -> Outcome {
    let url = spec.api_url();
    let request = net::get(&url, net::API_TIMEOUT);
    match cache.through(&spec.cache_key(), fresh, request).await {
        Ok(answer) => match parse_release(&String::from_utf8_lossy(&answer.bytes), spec) {
            Ok(Some(release)) => Outcome::Release { release, stale: answer.stale },
            Ok(None) => Outcome::NoRelease,
            Err(err) => Outcome::Failed(err),
        },
        // "Not found" is GitHub saying the repository has no release; the rate
        // limit and server errors are failures.
        Err(NetError::Http(message)) if message.contains("404") => Outcome::NoRelease,
        Err(err) => Outcome::Failed(ManifestError::Net(err)),
    }
}

/// Puts the answers together. An app whose answer failed is still listed (with
/// no downloads), and the list is marked old; only when *every* question
/// failed is there nothing to show, and the first error is passed on.
fn assemble(outcomes: Vec<Outcome>, lang: Lang) -> Result<Loaded, ManifestError> {
    if outcomes.iter().all(|o| matches!(o, Outcome::Failed(_))) {
        if let Some(Outcome::Failed(err)) = outcomes.into_iter().next() {
            return Err(err);
        }
        return Err(ManifestError::NoApps);
    }
    let mut stale = false;
    let apps = APPS.iter().zip(outcomes).map(|(spec, outcome)| answered(spec, lang, outcome, &mut stale)).collect();
    Ok(Loaded { manifest: Manifest { apps, skipped: 0 }, stale })
}

/// The entry for what GitHub said about `spec`; sets `stale` if that is not
/// up to date.
fn answered(spec: &Builtin, lang: Lang, outcome: Outcome, stale: &mut bool) -> AppEntry {
    match outcome {
        Outcome::Release { release, stale: old } => {
            *stale |= old;
            entry(spec, lang, Some(&release))
        }
        Outcome::NoRelease => entry(spec, lang, None),
        Outcome::Failed(err) => {
            tracing::warn!("no release information for {}: {err}", spec.repo);
            *stale = true;
            entry(spec, lang, None)
        }
    }
}

// --- the hosted manifest ---

/// The entry for an app of the registry that the hosted manifest lists: the
/// release is the manifest's, everything that does not change is the store's.
fn hosted(spec: &Builtin, lang: Lang, listed: AppEntry) -> AppEntry {
    let mut assets = listed.assets;
    for asset in assets.iter_mut().filter(|a| a.kind == AssetKind::TarGz && a.exec.is_none()) {
        asset.exec = spec.exec_in(&file_name_from_url(&asset.url));
    }
    AppEntry {
        version: listed.version,
        screenshots: listed.screenshots,
        flatpak_id: listed.flatpak_id,
        assets,
        ..entry(spec, lang, None)
    }
}

/// The hosted manifest's apps, completed from the registry. The registry's apps
/// come first, in its order; one that the manifest leaves out, or lists without
/// a version, is asked of GitHub. Apps only the manifest knows follow.
async fn complete(loaded: Loaded, cache: &Cache, fresh: Fresh, lang: Lang) -> Loaded {
    let Loaded { manifest: Manifest { apps: mut others, skipped }, mut stale } = loaded;
    let listed: Vec<Option<AppEntry>> = APPS
        .iter()
        .map(|spec| others.iter().position(|app| spec.is_called(&app.id)).map(|at| others.remove(at)))
        .map(|app| app.filter(|a| a.version.is_some()))
        .collect();
    let asked = join_all(APPS.iter().zip(&listed).map(|(spec, listed)| async move {
        match listed {
            Some(_) => None,
            None => Some(fetch(spec, cache, fresh).await),
        }
    }))
    .await;
    let mut apps: Vec<AppEntry> = APPS
        .iter()
        .zip(listed.into_iter().zip(asked))
        .filter_map(|(spec, answer)| match answer {
            (Some(listed), _) => Some(hosted(spec, lang, listed)),
            (None, outcome) => outcome.map(|outcome| answered(spec, lang, outcome, &mut stale)),
        })
        .collect();
    apps.append(&mut others);
    Loaded { manifest: Manifest { apps, skipped }, stale }
}

/// What to show when the hosted manifest gave apps. A stale answer means the
/// server could not be reached: GitHub, if it answers in full, knows better
/// than the saved copy.
async fn from_hosted(loaded: Loaded, cache: &Cache, fresh: Fresh, lang: Lang) -> Loaded {
    if loaded.stale
        && let Ok(builtin) = load_builtin(cache, fresh, lang).await
        && !builtin.stale
    {
        return builtin;
    }
    complete(loaded, cache, fresh, lang).await
}

/// The built-in apps with their latest releases from GitHub.
pub async fn load_builtin(cache: &Cache, fresh: Fresh, lang: Lang) -> Result<Loaded, ManifestError> {
    let outcomes = join_all(APPS.iter().map(|spec| fetch(spec, cache, fresh))).await;
    assemble(outcomes, lang)
}

/// The Kōon apps to show. `custom` is the address the user set, or empty.
pub async fn load(custom: &str, cache: &Cache, fresh: Fresh, lang: Lang) -> Result<Loaded, ManifestError> {
    load_from(DEFAULT_MANIFEST_URL, custom, cache, fresh, lang).await
}

async fn load_from(
    default_url: &str,
    custom: &str,
    cache: &Cache,
    fresh: Fresh,
    lang: Lang,
) -> Result<Loaded, ManifestError> {
    // What the user asked for is never replaced by something else.
    if !custom.trim().is_empty() {
        return koon_manifest::load(custom, cache, fresh).await;
    }
    if !default_url.trim().is_empty() {
        match koon_manifest::load(default_url, cache, fresh).await {
            Ok(loaded) if !loaded.manifest.apps.is_empty() => {
                return Ok(from_hosted(loaded, cache, fresh, lang).await);
            }
            Ok(_) => tracing::info!("the default manifest lists no apps; using the built-in list"),
            Err(err) => tracing::info!("the default manifest cannot be used ({err}); using the built-in list"),
        }
    }
    load_builtin(cache, fresh, lang).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cache::testutil::TempDir;

    /// What GitHub answers for Prism (shortened).
    const PRISM: &str = r#"{
        "tag_name": "v0.1.4", "name": "v0.1.4", "draft": false, "prerelease": false,
        "assets": [
            {"name": "PKGBUILD", "size": 1402, "digest": "sha256:784a2799214f8ba707a4f0fdeea4038fae1064c6cb8e5128c23076b53aab3df8",
             "browser_download_url": "https://github.com/egehansimarikk/Prism/releases/download/v0.1.4/PKGBUILD"},
            {"name": "prism-0.1.4-1-x86_64.pkg.tar.zst", "size": 177818627,
             "browser_download_url": "https://github.com/egehansimarikk/Prism/releases/download/v0.1.4/prism-0.1.4-1-x86_64.pkg.tar.zst"},
            {"name": "prism-0.1.4-1.x86_64.rpm", "size": 136783869, "digest": "sha256:375ce423f81b880e8242c988db88924b40c4842a7a1f6e12311dab724ba8b558",
             "browser_download_url": "https://github.com/egehansimarikk/Prism/releases/download/v0.1.4/prism-0.1.4-1.x86_64.rpm"},
            {"name": "prism-0.1.4-linux-x86_64.tar.gz", "size": 183001111,
             "digest": "sha256:ba33496325ffeff5ac6fbccba8d14a602c4ffbf275eedb8e0c37bef1e08bcb4a",
             "browser_download_url": "https://github.com/egehansimarikk/Prism/releases/download/v0.1.4/prism-0.1.4-linux-x86_64.tar.gz"},
            {"name": "prism_0.1.4_amd64.deb", "size": 137781780,
             "browser_download_url": "https://github.com/egehansimarikk/Prism/releases/download/v0.1.4/prism_0.1.4_amd64.deb"},
            {"name": "SHA256SUMS.txt", "size": 451,
             "browser_download_url": "https://github.com/egehansimarikk/Prism/releases/download/v0.1.4/SHA256SUMS.txt"}
        ]
    }"#;

    const ONE_RELEASE: &str = r#"{"tag_name":"v1.2.3","assets":[]}"#;

    fn spec(id: &str) -> &'static Builtin {
        APPS.iter().find(|a| a.id == id).expect("a built-in app")
    }

    #[test]
    fn the_registry_is_sound() {
        let mut ids: Vec<_> = APPS.iter().map(|a| a.id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), APPS.len(), "ids repeat");
        for app in &APPS {
            assert!(koon_manifest::is_safe_id(app.id), "{}", app.id);
            assert!(net::is_https(&app.api_url()) && net::is_https(&app.repo_page()), "{}", app.id);
            // Every logo decodes, and is a usable size.
            let logo = crate::images::decode(app.icon, crate::images::ICON_SIDE)
                .unwrap_or_else(|| panic!("{} has no logo", app.id));
            assert!(logo.width() >= 64 && logo.height() >= 64, "{} logo is tiny", app.id);
            assert_eq!(bundled_icon(&format!("{BUNDLED}{}", app.id)), Some(app.icon));
            // Every app has a summary, in both languages (the string tables are
            // checked for the same keys elsewhere).
            let key = app.summary_key();
            assert_ne!(tr(Lang::En, &key), key, "no English summary for {}", app.id);
            assert_ne!(tr(Lang::Tr, &key), tr(Lang::En, &key), "no Turkish summary for {}", app.id);
            let (Exec::InFolder(program) | Exec::Path(program)) = app.exec;
            assert!(safe_relative(program), "{program}");
        }
        for wanted in ["prism", "neiro", "nocturne", "koondsp", "koon-notes"] {
            assert!(APPS.iter().any(|a| a.id == wanted), "{wanted} is missing");
        }
        assert!(net::is_https(DEFAULT_MANIFEST_URL));
    }

    #[tokio::test]
    async fn every_logo_loads_through_the_image_path_without_a_network() {
        let tmp = TempDir::new();
        let cache = Cache::new(tmp.path().join("cache"));
        for app in &APPS {
            let url = entry(app, Lang::En, None).icon_url.expect("an icon address");
            assert!(url.starts_with(BUNDLED), "{url}");
            assert!(crate::images::load(&cache, &url, crate::images::ICON_SIDE).await.is_some(), "{}", app.id);
        }
        // Nothing was fetched or saved for them.
        assert_eq!(cache.size().await, 0);
        assert_eq!(bundled_icon("bundled:nope"), None);
        assert_eq!(bundled_icon("https://example.org/a.png"), None);
    }

    #[test]
    fn a_github_release_becomes_downloads_the_store_can_install() {
        let release = parse_release(PRISM, spec("prism")).expect("valid").expect("a release");
        assert_eq!(release.version, "0.1.4", "the leading v of the tag goes");
        // The package scripts, `.deb`, `.zst` and checksum files are not offered.
        let kinds: Vec<_> = release.assets.iter().map(|a| a.kind).collect();
        assert_eq!(kinds, [AssetKind::Rpm, AssetKind::TarGz]);
        let tar = &release.assets[1];
        assert_eq!(tar.arch, "x86_64");
        assert_eq!(tar.size, Some(183_001_111));
        assert_eq!(
            tar.sha256.as_deref(),
            Some("ba33496325ffeff5ac6fbccba8d14a602c4ffbf275eedb8e0c37bef1e08bcb4a"),
            "GitHub's digest is checked after the download"
        );
        assert_eq!(tar.exec.as_deref(), Some("prism-0.1.4-linux-x86_64/prism"));
        assert_eq!(release.assets[0].exec, None, "only an archive needs a program");

        let app = entry(spec("prism"), Lang::En, Some(&release));
        // The archive is preferred over the system package.
        assert_eq!(app.pick_asset("x86_64").map(|a| a.kind), Some(AssetKind::TarGz));
        assert_eq!(app.pick_asset("aarch64"), None);
        assert_eq!((app.id.as_str(), app.source), ("prism", Some(AppSource::Koon)));
        assert_eq!(app.version.as_deref(), Some("0.1.4"));
        assert!(!app.summary.is_empty());
    }

    #[test]
    fn programs_are_found_inside_each_kind_of_archive() {
        let exec = |id: &str, file: &str| spec(id).exec_in(file);
        assert_eq!(exec("neiro", "neiro-0.1.6-x86_64.tar.gz").as_deref(), Some("neiro-0.1.6-x86_64/neiro"));
        assert_eq!(
            exec("nocturne", "nocturne-linux-x86_64.tar.gz").as_deref(),
            Some("nocturne-linux-x86_64/nocturne-deezer")
        );
        assert_eq!(
            exec("koon-notes", "koon-notes-0.1.0-x86_64-linux.tar.gz").as_deref(),
            Some("koon-notes-0.1.0-x86_64-linux/koon-notes")
        );
        assert_eq!(exec("koondsp", "koondsp-0.1.1-x86_64.tar.gz").as_deref(), Some("usr/bin/koondsp-ui"));
        assert_eq!(
            exec("koon-apps", "koon-apps-linux-x86_64.TGZ").as_deref(),
            Some("koon-apps-linux-x86_64/bin/koon-hub")
        );
        // A name that would climb out of the folder gives no program at all.
        assert_eq!(exec("neiro", "../x.tar.gz"), None);
    }

    #[test]
    fn drafts_prereleases_and_nonsense_give_no_release() {
        let p = spec("neiro");
        assert_eq!(parse_release(r#"{"tag_name":"v2","draft":true}"#, p), Ok(None));
        assert_eq!(parse_release(r#"{"tag_name":"v2","prerelease":true}"#, p), Ok(None));
        assert!(matches!(parse_release("<html>rate limited</html>", p), Err(ManifestError::Malformed(_))));
        assert!(matches!(parse_release(r#"{"message":"Not Found"}"#, p), Err(ManifestError::Malformed(_))));
        // No assets is fine: the app is listed, but cannot be installed.
        let bare = parse_release(ONE_RELEASE, p).expect("valid").expect("release");
        assert_eq!((bare.version.as_str(), bare.assets.len()), ("1.2.3", 0));
    }

    #[test]
    fn a_partly_failed_list_is_shown_marked_old_and_a_wholly_failed_one_is_an_error() {
        let release = || Release { version: "1".into(), assets: vec![] };
        let mut outcomes: Vec<Outcome> =
            APPS.iter().map(|_| Outcome::Release { release: release(), stale: false }).collect();
        let loaded = assemble(outcomes.clone(), Lang::En).expect("all good");
        assert_eq!(loaded.manifest.apps.len(), APPS.len());
        assert!(!loaded.stale);
        let names: Vec<_> = loaded.manifest.apps.iter().map(|a| a.name.as_str()).collect();
        assert_eq!(names, ["Prism", "Neiro", "Nocturne", "Kōon DSP", "Kōon Notes", "Kōon Suite"]);

        // A repository with no release yet is not a failure.
        outcomes[4] = Outcome::NoRelease;
        let loaded = assemble(outcomes.clone(), Lang::En).expect("no release is fine");
        assert!(!loaded.stale);
        assert_eq!(loaded.manifest.apps[4].version, None);

        outcomes[1] = Outcome::Failed(ManifestError::Net(NetError::Timeout));
        let loaded = assemble(outcomes, Lang::En).expect("one failure keeps the rest");
        assert!(loaded.stale);
        assert_eq!(loaded.manifest.apps.len(), APPS.len());
        assert_eq!(loaded.manifest.apps[0].version.as_deref(), Some("1"));

        let all_failed = APPS.iter().map(|_| Outcome::Failed(ManifestError::Net(NetError::Offline))).collect();
        assert_eq!(assemble(all_failed, Lang::En), Err(ManifestError::Net(NetError::Offline)));
    }

    /// A cache that already holds an answer for every repository, so that
    /// nothing is fetched.
    async fn seeded(tmp: &TempDir) -> Cache {
        let cache = Cache::new(tmp.path().join("cache"));
        for app in &APPS {
            let body = if app.id == "prism" { PRISM } else { ONE_RELEASE };
            cache.store(&app.cache_key(), body.as_bytes()).await;
        }
        cache
    }

    #[tokio::test]
    async fn fresh_saved_answers_fill_the_list_without_the_network() {
        let tmp = TempDir::new();
        let cache = seeded(&tmp).await;
        let loaded = load_builtin(&cache, Fresh::Use, Lang::En).await.expect("loads");
        assert_eq!(loaded.manifest.apps.len(), APPS.len());
        assert!(!loaded.stale);
        let prism = &loaded.manifest.apps[0];
        assert_eq!(prism.version.as_deref(), Some("0.1.4"));
        assert_eq!(prism.assets.len(), 2);
        // The same entries in Turkish differ only in their text.
        let turkish = load_builtin(&cache, Fresh::Use, Lang::Tr).await.expect("loads");
        assert_ne!(turkish.manifest.apps[0].summary, prism.summary);
        assert_eq!(turkish.manifest.apps[0].assets, prism.assets);
    }

    /// The hosted manifest as `parse` reads it: repository names for ids, and
    /// no program named for the archive.
    fn listing() -> Loaded {
        let json = r#"{"apps":{
            "Prism": {"tag_name": "v9.0.0", "assets": [
                {"platform": "linux", "download_url": "https://example.org/prism-9.0.0-linux-x86_64.tar.gz"}]},
            "koondsp": {"assets": []},
            "Newcomer": {"tag_name": "v1.0.0"}
        }}"#;
        Loaded { manifest: koon_manifest::parse(json).expect("valid"), stale: false }
    }

    #[tokio::test]
    async fn the_hosted_manifest_is_completed_from_the_registry() {
        let tmp = TempDir::new();
        let cache = seeded(&tmp).await;
        let loaded = from_hosted(listing(), &cache, Fresh::Use, Lang::En).await;
        let apps = &loaded.manifest.apps;
        let ids: Vec<_> = apps.iter().map(|a| a.id.as_str()).collect();
        assert_eq!(ids, ["prism", "neiro", "nocturne", "koondsp", "koon-notes", "koon-apps", "Newcomer"]);
        assert!(!loaded.stale);

        // Listed: the manifest's release under the store's identity.
        let prism = &apps[0];
        assert_eq!((prism.name.as_str(), prism.version.as_deref()), ("Prism", Some("9.0.0")));
        assert!(!prism.summary.is_empty() && prism.icon_url.is_some());
        assert_eq!(prism.assets[0].exec.as_deref(), Some("prism-9.0.0-linux-x86_64/prism"));
        // Left out, or listed without a version: GitHub's (here the saved answer).
        assert_eq!(apps[3].version.as_deref(), Some("1.2.3"), "koondsp");
        assert_eq!(apps[4].version.as_deref(), Some("1.2.3"), "koon-notes");
    }

    #[tokio::test]
    async fn an_old_saved_manifest_gives_way_to_github() {
        let tmp = TempDir::new();
        let cache = seeded(&tmp).await;
        let old = Loaded { stale: true, ..listing() };
        let loaded = from_hosted(old, &cache, Fresh::Use, Lang::En).await;
        assert!(!loaded.stale);
        assert_eq!(loaded.manifest.apps.len(), APPS.len());
        assert_eq!(loaded.manifest.apps[0].version.as_deref(), Some("0.1.4"));
    }

    #[tokio::test]
    async fn the_order_is_custom_then_default_then_built_in() {
        let tmp = TempDir::new();
        let cache = seeded(&tmp).await;
        let write = |name: &str, json: &str| {
            let file = tmp.path().join(name);
            std::fs::write(&file, json).expect("write");
            file.to_str().expect("utf-8 path").to_owned()
        };
        let custom = write("custom.json", r#"{"apps":[{"id":"mine","name":"Mine"}]}"#);
        let default = write("default.json", r#"{"apps":[{"id":"theirs","name":"Theirs"}]}"#);
        let empty = write("empty.json", r#"{"apps":[]}"#);
        let missing = tmp.path().join("missing.json").to_str().expect("utf-8 path").to_owned();
        let ids = |loaded: Loaded| loaded.manifest.apps.into_iter().map(|a| a.id).collect::<Vec<_>>();

        // The user's address wins, and its failure is not hidden by the built-in list.
        let loaded = load_from(&default, &custom, &cache, Fresh::Use, Lang::En).await.expect("custom");
        assert_eq!(ids(loaded), ["mine"]);
        let failed = load_from(&default, &missing, &cache, Fresh::Use, Lang::En).await;
        assert!(matches!(failed, Err(ManifestError::File { .. })), "{failed:?}");

        // Without one, the default manifest is used when it answers with apps...
        let loaded = load_from(&default, "  ", &cache, Fresh::Use, Lang::En).await.expect("default");
        assert_eq!(ids(loaded).last().map(String::as_str), Some("theirs"));
        // ...and otherwise (unreachable, empty, or not configured) the built-in list.
        for unusable in [missing.as_str(), empty.as_str(), ""] {
            let loaded = load_from(unusable, "", &cache, Fresh::Use, Lang::En).await.expect("built in");
            assert_eq!(ids(loaded).len(), APPS.len(), "{unusable:?}");
        }
    }
}
