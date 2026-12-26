//! Flathub's REST API v2 (`https://flathub.org/api/v2`): what is popular,
//! search, the apps of a category, and the details of one app.
//!
//! Only reading. Nothing that identifies the user is sent. Answers are cached
//! for a few minutes (see `cache.rs`), and an old answer is used when the
//! network fails.

use serde::Deserialize;

use crate::cache::{Cache, Fetched, Fresh};
use crate::models::{AppEntry, AppSource};
use crate::net::{self, NetError};

pub const API: &str = "https://flathub.org/api/v2";

/// How many apps a collection call asks for.
pub const PAGE_SIZE: usize = 48;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum FlathubError {
    #[error(transparent)]
    Net(#[from] NetError),
    #[error("unexpected answer from Flathub: {0}")]
    Format(String),
}

/// A category of Flathub's `/collection/category/{id}`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Category {
    /// What the API calls it.
    pub id: &'static str,
    /// The key of its name in `strings.rs`.
    pub name_key: &'static str,
}

/// The main categories of Flathub, in the order the store shows them.
pub const CATEGORIES: [Category; 11] = [
    Category { id: "audiovideo", name_key: "cat.audiovideo" },
    Category { id: "graphics", name_key: "cat.graphics" },
    Category { id: "game", name_key: "cat.game" },
    Category { id: "development", name_key: "cat.development" },
    Category { id: "office", name_key: "cat.office" },
    Category { id: "network", name_key: "cat.network" },
    Category { id: "utility", name_key: "cat.utility" },
    Category { id: "education", name_key: "cat.education" },
    Category { id: "science", name_key: "cat.science" },
    Category { id: "system", name_key: "cat.system" },
    Category { id: "healthfitness", name_key: "cat.healthfitness" },
];

pub fn category(id: &str) -> Option<Category> {
    CATEGORIES.iter().copied().find(|c| c.id == id)
}

// --- wire types ---

/// One app of a collection or of search results. Every field is optional:
/// a missing one must not fail the whole answer.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Hit {
    pub app_id: Option<String>,
    pub name: Option<String>,
    pub summary: Option<String>,
    pub description: Option<String>,
    pub icon: Option<String>,
    pub project_license: Option<String>,
    pub developer_name: Option<String>,
    #[serde(deserialize_with = "one_or_many")]
    pub main_categories: Vec<String>,
    #[serde(deserialize_with = "one_or_many")]
    pub sub_categories: Vec<String>,
}

/// `"network"` or `["network", "utility"]` or `null`.
fn one_or_many<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Vec<String>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Shape {
        One(String),
        Many(Vec<Option<String>>),
        Nothing(()),
    }
    Ok(match Shape::deserialize(deserializer)? {
        Shape::One(one) => vec![one],
        Shape::Many(many) => many.into_iter().flatten().collect(),
        Shape::Nothing(()) => Vec::new(),
    })
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Collection {
    hits: Vec<Hit>,
}

impl Hit {
    /// `None` for a hit without an application id, which cannot be installed.
    pub fn into_entry(self) -> Option<AppEntry> {
        let id = self.app_id.filter(|id| crate::flatpak::is_valid_app_id(id))?;
        let name = self.name.filter(|n| !n.trim().is_empty()).unwrap_or_else(|| id.clone());
        let mut categories = self.main_categories;
        categories.extend(self.sub_categories);
        Some(AppEntry {
            source: Some(AppSource::Flathub),
            flatpak_id: Some(id.clone()),
            id,
            name,
            summary: self.summary.unwrap_or_default().trim().to_owned(),
            description: self.description.unwrap_or_default().trim().to_owned(),
            version: None,
            developer: self.developer_name.filter(|d| !d.is_empty()),
            license: self.project_license.map(|l| license_name(&l)).filter(|l| !l.is_empty()),
            icon_url: self.icon.filter(|u| net::is_https(u)),
            categories,
            ..AppEntry::default()
        })
    }
}

/// `LicenseRef-proprietary=https://…` becomes `Proprietary`; SPDX ids stay.
pub fn license_name(license: &str) -> String {
    let license = license.trim();
    match license.strip_prefix("LicenseRef-") {
        Some(rest) => {
            let name = rest.split('=').next().unwrap_or(rest);
            match name {
                "proprietary" => "Proprietary".to_owned(),
                "proprietary-license" => "Proprietary".to_owned(),
                other => other.replace('-', " "),
            }
        }
        None => license.to_owned(),
    }
}

/// Parses a collection or search answer into apps, without repeats.
pub fn parse_collection(json: &str) -> Result<Vec<AppEntry>, FlathubError> {
    let collection: Collection = serde_json::from_str(json).map_err(|e| FlathubError::Format(e.to_string()))?;
    Ok(crate::models::dedupe(collection.hits.into_iter().filter_map(Hit::into_entry).collect()))
}

// --- details (appstream) ---

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Appstream {
    id: Option<String>,
    name: Option<String>,
    summary: Option<String>,
    description: Option<String>,
    developer_name: Option<String>,
    icon: Option<String>,
    project_license: Option<String>,
    screenshots: Vec<WireScreenshot>,
    releases: Vec<WireRelease>,
    urls: WireUrls,
    categories: Vec<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct WireScreenshot {
    sizes: Vec<WireSize>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct WireSize {
    /// A number in a string.
    width: serde_json::Value,
    src: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct WireRelease {
    version: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct WireUrls {
    homepage: Option<String>,
}

fn width(size: &WireSize) -> u32 {
    match &size.width {
        serde_json::Value::String(s) => s.parse().unwrap_or(0),
        serde_json::Value::Number(n) => n.as_u64().and_then(|n| u32::try_from(n).ok()).unwrap_or(0),
        _ => 0,
    }
}

/// The size of a screenshot to show: the smallest one at least `wanted` wide,
/// else the widest.
fn pick_screenshot(sizes: &[WireSize], wanted: u32) -> Option<String> {
    let usable = sizes.iter().filter(|s| s.src.as_deref().is_some_and(net::is_https));
    let big_enough = usable.clone().filter(|s| width(s) >= wanted).min_by_key(|s| width(s));
    big_enough.or_else(|| usable.max_by_key(|s| width(s))).and_then(|s| s.src.clone())
}

/// Turns the HTML of an appstream description into plain text: paragraphs
/// become blank-line separated, list items become `•` lines, other tags go.
pub fn html_to_text(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(open) = rest.find('<') {
        out.push_str(&rest[..open]);
        let Some(close) = rest[open..].find('>') else {
            rest = "";
            break;
        };
        let tag = rest[open + 1..open + close].trim().to_ascii_lowercase();
        let name = tag.trim_start_matches('/').split([' ', '/']).next().unwrap_or("");
        match (tag.starts_with('/'), name) {
            (false, "li") => out.push_str("\n• "),
            (true, "p" | "ul" | "ol") => out.push_str("\n\n"),
            (false, "br") => out.push('\n'),
            _ => {}
        }
        rest = &rest[open + close + 1..];
    }
    out.push_str(rest);
    let decoded = out
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&nbsp;", " ");
    let mut lines: Vec<&str> = Vec::new();
    for line in decoded.lines().map(str::trim) {
        if !(line.is_empty() && lines.last().is_none_or(|l| l.is_empty())) {
            lines.push(line);
        }
    }
    lines.join("\n").trim().to_owned()
}

/// More than a list shows: what the detail page adds to an [`AppEntry`].
pub fn parse_details(json: &str, base: &AppEntry) -> Result<AppEntry, FlathubError> {
    let app: Appstream = serde_json::from_str(json).map_err(|e| FlathubError::Format(e.to_string()))?;
    let mut entry = base.clone();
    if app.id.is_some_and(|id| !id.eq_ignore_ascii_case(&base.id)) {
        return Err(FlathubError::Format("the details are for another app".into()));
    }
    if let Some(name) = app.name.filter(|n| !n.trim().is_empty()) {
        entry.name = name;
    }
    if let Some(summary) = app.summary.filter(|s| !s.trim().is_empty()) {
        entry.summary = summary.trim().to_owned();
    }
    if let Some(text) = app.description.map(|d| html_to_text(&d)).filter(|d| !d.is_empty()) {
        entry.description = text;
    }
    entry.developer = app.developer_name.filter(|d| !d.is_empty()).or(entry.developer);
    entry.license = app.project_license.map(|l| license_name(&l)).filter(|l| !l.is_empty()).or(entry.license);
    entry.icon_url = app.icon.filter(|u| net::is_https(u)).or(entry.icon_url);
    entry.version = app.releases.into_iter().find_map(|r| r.version).or(entry.version);
    entry.homepage = app.urls.homepage.filter(|u| net::is_https(u)).or(entry.homepage);
    if !app.categories.is_empty() {
        entry.categories = app.categories;
    }
    entry.screenshots = app.screenshots.iter().filter_map(|s| pick_screenshot(&s.sizes, 624)).collect();
    Ok(entry)
}

// --- requests ---

async fn through(
    cache: &Cache,
    key: &str,
    fresh: Fresh,
    request: impl Future<Output = Result<Vec<u8>, NetError>>,
) -> Result<Fetched, FlathubError> {
    Ok(cache.through(key, fresh, request).await?)
}

/// An answer's apps and whether it is an old saved one.
#[derive(Debug, Clone, PartialEq)]
pub struct Apps {
    pub apps: Vec<AppEntry>,
    pub stale: bool,
}

async fn collection(cache: &Cache, key: &str, fresh: Fresh, url: String) -> Result<Apps, FlathubError> {
    let fetched = through(cache, key, fresh, async move { net::get(&url, net::API_TIMEOUT).await }).await?;
    let mut apps = parse_collection(&String::from_utf8_lossy(&fetched.bytes))?;
    apps.truncate(PAGE_SIZE);
    Ok(Apps { apps, stale: fetched.stale })
}

/// The most popular apps.
pub async fn popular(cache: &Cache, fresh: Fresh) -> Result<Apps, FlathubError> {
    collection(cache, "flathub popular", fresh, format!("{API}/collection/popular?page=1&per_page={PAGE_SIZE}")).await
}

/// The apps of a category, most popular first.
pub async fn in_category(cache: &Cache, id: &str, fresh: Fresh) -> Result<Apps, FlathubError> {
    let Some(category) = category(id) else { return Err(FlathubError::Format(format!("unknown category {id}"))) };
    let url = format!("{API}/collection/category/{}?page=1&per_page={PAGE_SIZE}", category.id);
    collection(cache, &format!("flathub category {}", category.id), fresh, url).await
}

/// Search by keyword.
pub async fn search(cache: &Cache, query: &str, fresh: Fresh) -> Result<Apps, FlathubError> {
    let query = query.trim();
    let body = serde_json::json!({ "query": query, "filters": [] }).to_string();
    let url = format!("{API}/search");
    let key = format!("flathub search {}", query.to_lowercase());
    let fetched =
        through(cache, &key, fresh, async move { net::post_json(&url, &body, net::API_TIMEOUT).await }).await?;
    let mut apps = parse_collection(&String::from_utf8_lossy(&fetched.bytes))?;
    apps.truncate(PAGE_SIZE);
    Ok(Apps { apps, stale: fetched.stale })
}

/// The details of one app, added to what the list already knew.
pub async fn details(cache: &Cache, base: &AppEntry, fresh: Fresh) -> Result<AppEntry, FlathubError> {
    if !crate::flatpak::is_valid_app_id(&base.id) {
        return Err(FlathubError::Format("not an application id".into()));
    }
    let url = format!("{API}/appstream/{}", base.id);
    let key = format!("flathub appstream {}", base.id);
    let fetched = through(cache, &key, fresh, async move { net::get(&url, net::API_TIMEOUT).await }).await?;
    parse_details(&String::from_utf8_lossy(&fetched.bytes), base)
}

#[cfg(test)]
mod tests {
    use super::*;

    // Trimmed from a real answer of `/collection/popular`.
    const COLLECTION: &str = r#"{
        "hits": [
            {"name":"Firefox","keywords":["Browser"],"summary":"Fast, Private & Safe Web Browser",
             "description":"When it comes to your life online","id":"org_mozilla_firefox","type":"desktop-application",
             "project_license":"MPL-2.0","is_free_license":true,"app_id":"org.mozilla.firefox",
             "icon":"https://dl.flathub.org/media/icons/128x128/org.mozilla.firefox.png",
             "main_categories":"network","sub_categories":["WebBrowser"],"developer_name":"Mozilla",
             "installs_last_month":204032,"isMobileFriendly":true},
            {"name":"Spotify","keywords":null,"summary":"Online music streaming service","id":"com_spotify_Client",
             "project_license":"LicenseRef-proprietary=https://www.spotify.com/us/legal/end-user-agreement/",
             "app_id":"com.spotify.Client","icon":"http://insecure.example/i.png","main_categories":["audiovideo","network"],
             "sub_categories":null},
            {"name":"No id at all","summary":"cannot be installed"},
            {"app_id":"org.example.Bare"},
            {"app_id":"org.mozilla.firefox","name":"Firefox again"},
            {"app_id":"--evil","name":"Option injection"}
        ],
        "page":1,"totalPages":14,"totalHits":3431,"hitsPerPage":250
    }"#;

    #[test]
    fn a_collection_deserializes() {
        let apps = parse_collection(COLLECTION).expect("valid");
        let ids: Vec<_> = apps.iter().map(|a| a.id.as_str()).collect();
        // Hits without a usable id, repeats and ids that look like options are gone.
        assert_eq!(ids, ["org.mozilla.firefox", "com.spotify.Client", "org.example.Bare"]);

        let firefox = &apps[0];
        assert_eq!(firefox.source, Some(AppSource::Flathub));
        assert_eq!(firefox.name, "Firefox");
        assert_eq!(firefox.summary, "Fast, Private & Safe Web Browser");
        assert_eq!(firefox.license.as_deref(), Some("MPL-2.0"));
        assert_eq!(firefox.developer.as_deref(), Some("Mozilla"));
        assert_eq!(firefox.categories, ["network", "WebBrowser"]);
        assert_eq!(firefox.flatpak_id.as_deref(), Some("org.mozilla.firefox"));
        assert!(firefox.icon_url.as_deref().is_some_and(|u| u.starts_with("https://dl.flathub.org/")));

        let spotify = &apps[1];
        assert_eq!(spotify.license.as_deref(), Some("Proprietary"));
        assert_eq!(spotify.icon_url, None, "an insecure icon address is dropped");
        assert_eq!(spotify.categories, ["audiovideo", "network"]);

        // A bare hit falls back to its id as the name.
        assert_eq!(apps[2].name, "org.example.Bare");
    }

    #[test]
    fn broken_answers_are_errors_not_panics() {
        assert!(matches!(parse_collection("<html>502</html>"), Err(FlathubError::Format(_))));
        assert!(matches!(parse_collection(r#"{"hits": 3}"#), Err(FlathubError::Format(_))));
        // `{"detail": "Bad Request"}` is what the API returns for a bad request.
        assert_eq!(parse_collection(r#"{"detail":"Bad Request"}"#).expect("no hits"), Vec::new());
    }

    #[test]
    fn licenses_are_made_readable() {
        assert_eq!(license_name("GPL-3.0-or-later"), "GPL-3.0-or-later");
        assert_eq!(license_name("LicenseRef-proprietary=https://x"), "Proprietary");
        assert_eq!(license_name("LicenseRef-custom-eula"), "custom eula");
    }

    const APPSTREAM: &str = r#"{
        "type":"desktop","id":"org.mozilla.firefox","name":"Firefox","summary":"Fast, Private & Safe Web Browser",
        "description":"<p>When it comes to <em>your</em> life online, you have a choice.</p><p>Features:</p><ul><li>Private &amp; fast</li><li>Open</li></ul>",
        "developer_name":"Mozilla","icon":"https://dl.flathub.org/media/icons/128x128/org.mozilla.firefox.png",
        "screenshots":[
            {"sizes":[{"width":"112","height":"63","src":"https://dl.flathub.org/s/112.png"},
                      {"width":"752","height":"423","src":"https://dl.flathub.org/s/752.png"},
                      {"width":"624","height":"351","src":"https://dl.flathub.org/s/624.png"},
                      {"width":"1504","height":"846","src":"https://dl.flathub.org/s/1504.png"}]},
            {"sizes":[{"width":"200","height":"100","src":"https://dl.flathub.org/t/200.png"},{"width":"90","src":"http://insecure/x.png"}]},
            {"sizes":[]}
        ],
        "releases":[{"timestamp":"1797206400","version":"162.0.1","type":"stable"}],
        "urls":{"homepage":"https://www.mozilla.org/firefox/"},
        "categories":["Network","WebBrowser"],"project_license":"MPL-2.0","is_eol":false
    }"#;

    fn base() -> AppEntry {
        AppEntry {
            id: "org.mozilla.firefox".into(),
            source: Some(AppSource::Flathub),
            name: "Firefox (list)".into(),
            ..AppEntry::default()
        }
    }

    #[test]
    fn details_complete_an_app() {
        let app = parse_details(APPSTREAM, &base()).expect("valid");
        assert_eq!(app.name, "Firefox");
        assert_eq!(app.version.as_deref(), Some("162.0.1"));
        assert_eq!(app.homepage.as_deref(), Some("https://www.mozilla.org/firefox/"));
        assert_eq!(app.license.as_deref(), Some("MPL-2.0"));
        assert_eq!(app.categories, ["Network", "WebBrowser"]);
        // 624 is the smallest size that is wide enough; the second screenshot has only a small one.
        assert_eq!(app.screenshots, ["https://dl.flathub.org/s/624.png", "https://dl.flathub.org/t/200.png"]);
        assert_eq!(
            app.description,
            "When it comes to your life online, you have a choice.\n\nFeatures:\n\n• Private & fast\n• Open"
        );
    }

    #[test]
    fn details_of_another_app_are_refused() {
        let other = AppEntry { id: "org.other.App".into(), ..base() };
        assert!(matches!(parse_details(APPSTREAM, &other), Err(FlathubError::Format(_))));
        assert!(matches!(parse_details("nope", &base()), Err(FlathubError::Format(_))));
        // Missing everything: the list's data stays.
        let kept = parse_details("{}", &base()).expect("empty details are fine");
        assert_eq!(kept.name, "Firefox (list)");
    }

    #[test]
    fn html_becomes_plain_text() {
        assert_eq!(html_to_text("<p>One</p><p>Two &lt;3</p>"), "One\n\nTwo <3");
        assert_eq!(html_to_text("plain"), "plain");
        assert_eq!(html_to_text("a<br/>b"), "a\nb");
        assert_eq!(html_to_text("broken <p"), "broken");
        assert_eq!(html_to_text(""), "");
    }

    #[test]
    fn categories_are_known() {
        assert_eq!(category("audiovideo").map(|c| c.name_key), Some("cat.audiovideo"));
        assert!(category("nonsense").is_none());
        let mut ids: Vec<_> = CATEGORIES.iter().map(|c| c.id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), CATEGORIES.len());
    }
}
