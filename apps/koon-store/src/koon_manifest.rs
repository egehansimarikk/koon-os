//! The Kōon ecosystem's apps, from an `apps-manifest.json`: one the user points
//! the store at, or one the project hosts (see `builtin.rs`, which also
//! covers the case where there is none).
//!
//! The parser is forgiving on purpose: it accepts the documented shape and a
//! few obvious variants, skips an entry it cannot use instead of failing the
//! whole file, and only refuses a file that is not JSON. See `README.md` for
//! the schema. The hosted manifest (`apps` keyed by repository, GitHub's
//! `tag_name` and `download_url`) is one of those shapes.

use std::path::PathBuf;

use serde_json::Value;

use crate::cache::{Cache, Fresh};
use crate::models::{AppEntry, AppSource, Asset, AssetKind};
use crate::net::{self, NetError};

/// What the manifest gave.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Manifest {
    pub apps: Vec<AppEntry>,
    /// Entries left out because they had no usable id or name.
    pub skipped: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ManifestError {
    /// No address is set.
    #[error("no manifest address is set")]
    Unconfigured,
    #[error("the manifest is not valid JSON: {0}")]
    Malformed(String),
    #[error("the manifest has no list of apps")]
    NoApps,
    #[error("{0}")]
    Net(NetError),
    #[error("cannot read {path}: {message}")]
    File { path: String, message: String },
}

// --- parsing ---

fn text(value: &Value, keys: &[&str]) -> Option<String> {
    keys.iter().find_map(|key| match value.get(*key)? {
        Value::String(s) => Some(s.trim().to_owned()).filter(|s| !s.is_empty()),
        // `"version": 1.2` is a mistake worth forgiving.
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    })
}

/// The first of `keys` that holds an `https://` address. A key with something
/// else in it (`"repo": "Prism"`) does not hide a later one.
fn https(value: &Value, keys: &[&str]) -> Option<String> {
    keys.iter().find_map(|key| text(value, &[key]).filter(|url| net::is_https(url)))
}

fn list(value: &Value, keys: &[&str]) -> Vec<String> {
    let Some(found) = keys.iter().find_map(|key| value.get(*key)) else { return Vec::new() };
    match found {
        Value::String(s) => vec![s.trim().to_owned()],
        Value::Array(items) => items
            .iter()
            .filter_map(|item| match item {
                Value::String(s) => Some(s.trim().to_owned()),
                Value::Object(_) => text(item, &["url", "src"]),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
    .into_iter()
    .filter(|s| !s.is_empty())
    .collect()
}

/// `Prism Player` -> `prism-player`.
fn slug(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars().flat_map(char::to_lowercase) {
        let c = match c {
            'ō' | 'ö' => 'o',
            'ı' => 'i',
            'ü' => 'u',
            'ş' => 's',
            'ç' => 'c',
            'ğ' => 'g',
            other => other,
        };
        if c.is_ascii_alphanumeric() {
            out.push(c);
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    out.trim_end_matches('-').to_owned()
}

/// A file name that can safely be a folder name: letters, digits, `.`, `_`, `-`.
pub fn is_safe_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && !id.starts_with(['.', '-'])
        && id.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
}

fn arch_from(text: &str) -> Option<&'static str> {
    let text = text.to_ascii_lowercase();
    if text.contains("x86_64") || text.contains("amd64") || text.contains("x64") {
        Some("x86_64")
    } else if text.contains("aarch64") || text.contains("arm64") {
        Some("aarch64")
    } else if text == "any" || text == "all" || text == "noarch" {
        Some("any")
    } else {
        None
    }
}

pub(crate) fn parse_asset(value: &Value, arch_hint: Option<&str>) -> Option<Asset> {
    // A bare address is an asset too.
    let url = match value {
        Value::String(s) => Some(s.trim().to_owned()),
        _ => text(value, &["url", "download_url", "browser_download_url"]),
    }
    .filter(|u| net::is_https(u))?;
    // A download for another system is of no use, whatever its kind.
    let elsewhere = text(value, &["platform"])
        .map(|p| p.to_ascii_lowercase())
        .is_some_and(|p| !p.starts_with("linux") && p != "any" && p != "all");
    if elsewhere {
        return None;
    }
    let declared = text(value, &["type", "kind", "format"]);
    let kind = declared.as_deref().and_then(AssetKind::from_name).or_else(|| AssetKind::from_name(&url))?;
    let arch = text(value, &["arch", "architecture"])
        .as_deref()
        .and_then(arch_from)
        .or_else(|| arch_hint.and_then(arch_from))
        .or_else(|| arch_from(&url))
        .unwrap_or("any");
    let sha256 = text(value, &["sha256", "checksum", "digest"])
        .map(|s| s.trim_start_matches("sha256:").to_ascii_lowercase())
        .filter(|s| s.len() == 64 && s.chars().all(|c| c.is_ascii_hexdigit()));
    let size = value.get("size").and_then(Value::as_u64);
    let exec = text(value, &["exec", "binary", "entry"]).filter(|e| safe_relative(e));
    Some(Asset { kind, arch: arch.to_owned(), url, size, sha256, exec })
}

/// A path inside an extracted folder: relative, with no `..`.
pub fn safe_relative(path: &str) -> bool {
    !path.is_empty()
        && !path.starts_with('/')
        && !path.contains('\0')
        && path.split('/').all(|part| part != ".." && !part.is_empty())
}

fn parse_assets(value: &Value) -> Vec<Asset> {
    match value.get("assets").or_else(|| value.get("downloads")) {
        Some(Value::Array(items)) => items.iter().filter_map(|a| parse_asset(a, None)).collect(),
        // `{"x86_64": [..]}` or `{"x86_64": {"url": ..}}`: the key names the architecture.
        Some(Value::Object(by_arch)) => by_arch
            .iter()
            .flat_map(|(arch, entry)| match entry {
                Value::Array(items) => items.iter().filter_map(|a| parse_asset(a, Some(arch))).collect::<Vec<Asset>>(),
                other => parse_asset(other, Some(arch)).into_iter().collect(),
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// The first sentence or line of `description`, short enough for a card.
fn first_sentence(description: &str) -> String {
    let line = description.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("");
    let end = line.find(". ").map_or(line.len(), |i| i + 1);
    let sentence = &line[..end];
    if sentence.chars().count() <= 140 {
        sentence.to_owned()
    } else {
        let cut: String = sentence.chars().take(139).collect();
        format!("{}…", cut.trim_end())
    }
}

fn parse_app(value: &Value, key: Option<&str>) -> Option<AppEntry> {
    if !value.is_object() {
        return None;
    }
    let name = text(value, &["name", "title", "display_name"]);
    let id = text(value, &["id", "app_id", "appid", "slug"])
        .or_else(|| key.map(str::to_owned))
        .or_else(|| name.as_deref().map(slug))
        .filter(|id| is_safe_id(id))?;
    let name = name.unwrap_or_else(|| id.clone());
    let description = text(value, &["description", "long_description", "about"]).unwrap_or_default();
    let summary =
        text(value, &["summary", "tagline", "short_description"]).unwrap_or_else(|| first_sentence(&description));
    let description = if description.is_empty() { summary.clone() } else { description };
    Some(AppEntry {
        id,
        source: Some(AppSource::Koon),
        name,
        summary,
        description,
        version: text(value, &["version", "latest_version", "latest"])
            .or_else(|| text(value, &["tag_name"]).map(|tag| tag.trim_start_matches(['v', 'V']).to_owned())),
        developer: text(value, &["developer", "author", "publisher"]),
        license: text(value, &["license", "licence"]),
        icon_url: https(value, &["icon", "icon_url", "icon_uri"]),
        homepage: https(value, &["homepage", "website", "url"]),
        repo_url: https(value, &["repo", "repo_url", "repository", "source"]),
        categories: list(value, &["categories", "category"]),
        screenshots: list(value, &["screenshots"]).into_iter().filter(|u| net::is_https(u)).collect(),
        flatpak_id: text(value, &["flatpak_id", "flathub_id", "flatpak"]).filter(|id| is_safe_id(id)),
        assets: parse_assets(value),
    })
}

/// Parses the text of an `apps-manifest.json`.
///
/// Accepted: `{"apps": [..]}`, `{"apps": {"<id>": {..}}}` and a bare `[..]`.
/// An entry without a usable id and name is counted in `skipped`; a second
/// entry with the same id is dropped.
pub fn parse(json: &str) -> Result<Manifest, ManifestError> {
    let root: Value = serde_json::from_str(json).map_err(|e| ManifestError::Malformed(e.to_string()))?;
    let entries: Vec<(Option<&str>, &Value)> = match &root {
        Value::Array(items) => items.iter().map(|v| (None, v)).collect(),
        Value::Object(map) => match map.get("apps").or_else(|| map.get("applications")) {
            Some(Value::Array(items)) => items.iter().map(|v| (None, v)).collect(),
            Some(Value::Object(by_id)) => by_id.iter().map(|(k, v)| (Some(k.as_str()), v)).collect(),
            _ => return Err(ManifestError::NoApps),
        },
        _ => return Err(ManifestError::NoApps),
    };
    let mut manifest = Manifest::default();
    for (key, value) in entries {
        match parse_app(value, key) {
            Some(app) if manifest.apps.iter().all(|a| !a.id.eq_ignore_ascii_case(&app.id)) => manifest.apps.push(app),
            Some(_) => {}
            None => manifest.skipped += 1,
        }
    }
    Ok(manifest)
}

// --- fetching ---

/// Where the manifest is read from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Location {
    Https(String),
    /// A local file, for testing a manifest before it is published.
    File(PathBuf),
}

/// `https://…`, `file:///…` or an absolute path.
pub fn locate(address: &str) -> Result<Location, ManifestError> {
    let address = address.trim();
    if address.is_empty() {
        Err(ManifestError::Unconfigured)
    } else if net::is_https(address) {
        Ok(Location::Https(address.to_owned()))
    } else if let Some(path) = address.strip_prefix("file://") {
        Ok(Location::File(PathBuf::from(path)))
    } else if address.starts_with('/') {
        Ok(Location::File(PathBuf::from(address)))
    } else {
        Err(ManifestError::Net(NetError::Insecure(address.to_owned())))
    }
}

/// What a load gave: the manifest, and whether it is an old saved copy
/// because the network failed.
#[derive(Debug, Clone, PartialEq)]
pub struct Loaded {
    pub manifest: Manifest,
    pub stale: bool,
}

pub async fn load(address: &str, cache: &Cache, fresh: Fresh) -> Result<Loaded, ManifestError> {
    match locate(address)? {
        Location::File(path) => {
            let text = tokio::fs::read_to_string(&path)
                .await
                .map_err(|e| ManifestError::File { path: path.display().to_string(), message: e.to_string() })?;
            Ok(Loaded { manifest: parse(&text)?, stale: false })
        }
        Location::Https(url) => {
            let key = format!("manifest {url}");
            let fetched =
                cache.through(&key, fresh, net::get(&url, net::API_TIMEOUT)).await.map_err(ManifestError::Net)?;
            let manifest = parse(&String::from_utf8_lossy(&fetched.bytes))?;
            Ok(Loaded { manifest, stale: fetched.stale })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FULL: &str = r##"{
        "schema": 1,
        "apps": [
            {
                "id": "prism",
                "name": "Prism",
                "summary": "The Kōon browser",
                "description": "A fast browser.\nWith more lines.",
                "version": "1.4.2",
                "icon": "https://example.org/prism.png",
                "repo": "https://github.com/egehansimarikk/Prism",
                "homepage": "https://example.org/prism",
                "license": "GPL-3.0-or-later",
                "developer": "Kōon",
                "categories": ["Network", "WebBrowser"],
                "flatpak_id": "org.koon.Prism",
                "screenshots": ["https://example.org/1.png", "http://example.org/insecure.png"],
                "assets": [
                    {"arch": "x86_64", "type": "appimage", "url": "https://example.org/Prism-1.4.2-x86_64.AppImage",
                     "sha256": "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA", "size": 1048576},
                    {"url": "https://example.org/prism-1.4.2-aarch64.tar.gz", "exec": "prism/bin/prism"},
                    {"arch": "x86_64", "url": "https://example.org/prism-1.4.2.x86_64.rpm"}
                ]
            }
        ]
    }"##;

    #[test]
    fn a_complete_manifest_parses() {
        let manifest = parse(FULL).expect("valid");
        assert_eq!(manifest.skipped, 0);
        let [app] = manifest.apps.as_slice() else { panic!("one app expected") };
        assert_eq!((app.id.as_str(), app.name.as_str()), ("prism", "Prism"));
        assert_eq!(app.source, Some(AppSource::Koon));
        assert_eq!(app.version.as_deref(), Some("1.4.2"));
        assert_eq!(app.categories, ["Network", "WebBrowser"]);
        assert_eq!(app.flatpak_id.as_deref(), Some("org.koon.Prism"));
        // Insecure screenshot addresses are dropped.
        assert_eq!(app.screenshots, ["https://example.org/1.png"]);
        assert_eq!(app.assets.len(), 3);
        let image = &app.assets[0];
        assert_eq!((image.kind, image.arch.as_str(), image.size), (AssetKind::AppImage, "x86_64", Some(1_048_576)));
        // The digest is normalised to lower case.
        assert_eq!(image.sha256.as_deref(), Some("a".repeat(64).as_str()));
        // Kind and architecture come from the file name when not given.
        let tar = &app.assets[1];
        assert_eq!((tar.kind, tar.arch.as_str()), (AssetKind::TarGz, "aarch64"));
        assert_eq!(tar.exec.as_deref(), Some("prism/bin/prism"));
        assert_eq!(app.assets[2].kind, AssetKind::Rpm);
    }

    /// What the hosted manifest looks like (shortened).
    const HOSTED: &str = r###"{
        "generated_at": "2026-12-19T10:30:02Z",
        "owner": "egehansimarikk",
        "apps": {
            "Nocturne": {
                "repo": "Nocturne",
                "repo_url": "https://github.com/egehansimarikk/Nocturne",
                "release_url": "https://github.com/egehansimarikk/Nocturne/releases/tag/v0.2.7",
                "tag_name": "v0.2.7",
                "published_at": "2026-12-13T10:19:40Z",
                "body": "## Release notes",
                "fetched_at": "2026-12-19T10:30:02Z",
                "stale": false,
                "assets": [
                    {"name": "nocturne-deezer_0.2.7_amd64.deb", "format": "deb", "platform": "linux", "size": 13863010,
                     "size_human": "13.2 MB", "download_url": "https://example.org/nocturne-deezer_0.2.7_amd64.deb"},
                    {"name": "nocturne-linux-x86_64.tar.gz", "format": "tar.gz", "platform": "linux", "size": 18928027,
                     "size_human": "18.1 MB", "download_url": "https://example.org/nocturne-linux-x86_64.tar.gz"},
                    {"name": "Nocturne-Setup-v0.2.7-win64.exe", "format": "exe", "platform": "windows", "size": 8803450,
                     "size_human": "8.4 MB", "download_url": "https://example.org/Nocturne-Setup-v0.2.7-win64.exe"}
                ]
            }
        }
    }"###;

    #[test]
    fn the_hosted_manifest_parses() {
        let manifest = parse(HOSTED).expect("valid");
        assert_eq!(manifest.skipped, 0);
        let [app] = manifest.apps.as_slice() else { panic!("one app expected") };
        assert_eq!(app.id, "Nocturne");
        assert_eq!(app.version.as_deref(), Some("0.2.7"), "from the tag");
        // `repo` is only a name; the address is in `repo_url`.
        assert_eq!(app.repo_url.as_deref(), Some("https://github.com/egehansimarikk/Nocturne"));
        // Release notes are not a description of the app.
        assert_eq!(app.description, "");
        let [tar] = app.assets.as_slice() else { panic!("only the archive can be installed") };
        assert_eq!((tar.kind, tar.arch.as_str(), tar.size), (AssetKind::TarGz, "x86_64", Some(18_928_027)));
        assert_eq!(tar.sha256, None);
    }

    #[test]
    fn downloads_for_other_systems_are_left_out_and_github_digests_are_read() {
        let manifest = parse(&format!(
            r#"[{{"id":"a","assets":[
                {{"url":"https://x/a-win.tar.gz","platform":"windows"}},
                {{"url":"https://x/a.tar.gz","platform":"Linux","digest":"sha256:{}"}}]}}]"#,
            "b".repeat(64)
        ))
        .expect("valid");
        let [asset] = manifest.apps[0].assets.as_slice() else { panic!("one asset expected") };
        assert_eq!(asset.url, "https://x/a.tar.gz");
        assert_eq!(asset.sha256, Some("b".repeat(64)));
    }

    #[test]
    fn missing_fields_get_sensible_defaults() {
        let manifest =
            parse(r#"{"apps":[{"name":"Kōon Notes"}, {"id":"neiro","description":"Music player. It plays."}]}"#)
                .expect("valid");
        let [notes, neiro] = manifest.apps.as_slice() else { panic!("two apps expected") };
        assert_eq!(notes.id, "koon-notes");
        assert_eq!(notes.name, "Kōon Notes");
        assert!(notes.assets.is_empty());
        assert_eq!(notes.version, None);
        assert_eq!(neiro.name, "neiro");
        assert_eq!(neiro.summary, "Music player.");
        assert_eq!(neiro.description, "Music player. It plays.");
    }

    #[test]
    fn unusable_entries_are_skipped_not_fatal() {
        let manifest = parse(
            r#"{"apps":[42, {}, {"name":"../../etc"}, {"id":"ok"}, {"id":"OK","name":"Again"}, {"id":"good-one","version":2.5}]}"#,
        )
        .expect("valid");
        let ids: Vec<_> = manifest.apps.iter().map(|a| a.id.as_str()).collect();
        // `../../etc` slugs to `etc`, which is fine; the id `OK` repeats `ok`.
        assert_eq!(ids, ["etc", "ok", "good-one"]);
        assert_eq!(manifest.skipped, 2);
        assert_eq!(manifest.apps[2].version.as_deref(), Some("2.5"));
    }

    #[test]
    fn dangerous_ids_and_urls_are_refused() {
        let manifest = parse(
            r#"[{"id":"../evil","name":"Evil"},
                {"id":"fine","icon":"http://x/i.png","assets":[{"url":"http://x/a.AppImage"},{"url":"https://x/a.zip"},
                 {"url":"https://x/b.AppImage","exec":"../../bin/sh"}]}]"#,
        )
        .expect("valid");
        // `../evil` is not a safe id and, having an id, is not renamed after its name.
        assert_eq!(manifest.skipped, 1);
        let app = &manifest.apps[0];
        assert_eq!(app.icon_url, None);
        // Not https, and not a kind we know: only the third survives, without its unsafe exec path.
        assert_eq!(app.assets.len(), 1);
        assert_eq!(app.assets[0].exec, None);
    }

    #[test]
    fn other_shapes_are_accepted() {
        let keyed = parse(r#"{"apps":{"prism":{"name":"Prism"},"neiro":{"version":"1"}}}"#).expect("keyed");
        let mut ids: Vec<_> = keyed.apps.iter().map(|a| a.id.clone()).collect();
        ids.sort();
        assert_eq!(ids, ["neiro", "prism"]);

        let bare = parse(r#"[{"id":"a"}]"#).expect("bare list");
        assert_eq!(bare.apps.len(), 1);

        let by_arch = parse(
            r#"{"apps":[{"id":"a","assets":{"x86_64":"https://x/a.AppImage","aarch64":[{"url":"https://x/a-arm.tar.gz"}]}}]}"#,
        )
        .expect("assets by architecture");
        let arches: Vec<_> = by_arch.apps[0].assets.iter().map(|a| (a.arch.as_str(), a.kind)).collect();
        assert_eq!(arches, [("aarch64", AssetKind::TarGz), ("x86_64", AssetKind::AppImage)]);
    }

    #[test]
    fn malformed_input_is_an_error_not_a_panic() {
        assert!(matches!(parse("not json"), Err(ManifestError::Malformed(_))));
        assert!(matches!(parse(""), Err(ManifestError::Malformed(_))));
        assert!(matches!(parse("{\"apps\": [ {\"id\": "), Err(ManifestError::Malformed(_))));
        assert_eq!(parse("42"), Err(ManifestError::NoApps));
        assert_eq!(parse(r#"{"version":1}"#), Err(ManifestError::NoApps));
        // An empty list is a valid, empty manifest.
        assert_eq!(parse(r#"{"apps":[]}"#), Ok(Manifest::default()));
    }

    #[test]
    fn addresses_are_classified() {
        assert_eq!(locate(""), Err(ManifestError::Unconfigured));
        assert_eq!(locate("   "), Err(ManifestError::Unconfigured));
        assert_eq!(
            locate("https://example.org/apps-manifest.json"),
            Ok(Location::Https("https://example.org/apps-manifest.json".into()))
        );
        assert_eq!(locate("file:///tmp/m.json"), Ok(Location::File("/tmp/m.json".into())));
        assert_eq!(locate("/tmp/m.json"), Ok(Location::File("/tmp/m.json".into())));
        assert!(matches!(locate("http://example.org/m.json"), Err(ManifestError::Net(NetError::Insecure(_)))));
        assert!(matches!(locate("example.org/m.json"), Err(ManifestError::Net(NetError::Insecure(_)))));
    }

    #[tokio::test]
    async fn a_local_file_loads_and_a_missing_one_fails_cleanly() {
        let tmp = crate::cache::testutil::TempDir::new();
        let cache = Cache::new(tmp.path().join("cache"));
        let file = tmp.path().join("apps-manifest.json");
        std::fs::write(&file, FULL).expect("write");
        let loaded = load(file.to_str().expect("utf-8 path"), &cache, Fresh::Use).await.expect("loads");
        assert_eq!(loaded.manifest.apps.len(), 1);
        assert!(!loaded.stale);

        let missing = tmp.path().join("nope.json");
        let err = load(missing.to_str().expect("utf-8 path"), &cache, Fresh::Use).await.unwrap_err();
        assert!(matches!(err, ManifestError::File { .. }));
        assert_eq!(load("", &cache, Fresh::Use).await, Err(ManifestError::Unconfigured));
    }

    #[test]
    fn long_descriptions_make_short_summaries() {
        let long = "word ".repeat(100);
        let summary = first_sentence(&long);
        assert!(summary.chars().count() <= 140);
        assert!(summary.ends_with('…'));
        assert_eq!(first_sentence(""), "");
    }

    #[test]
    fn safe_ids_and_paths() {
        assert!(is_safe_id("koon-notes"));
        assert!(is_safe_id("org.koon.Prism"));
        assert!(!is_safe_id(""));
        assert!(!is_safe_id(".hidden"));
        assert!(!is_safe_id("-rf"));
        assert!(!is_safe_id("a/b"));
        assert!(safe_relative("bin/prism"));
        assert!(!safe_relative("/bin/prism"));
        assert!(!safe_relative("../prism"));
        assert!(!safe_relative("a//b"));
    }
}
