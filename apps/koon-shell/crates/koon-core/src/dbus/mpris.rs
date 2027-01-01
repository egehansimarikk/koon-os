//! MPRIS2 media players (`org.mpris.MediaPlayer2.*` on the session bus).
//!
//! [`current`] picks the most relevant player (playing beats paused beats
//! stopped) and reads its track metadata; [`command`] sends transport
//! commands to it; [`stream`] follows it. Players come and go, so nothing
//! is cached between calls.

use std::collections::HashMap;
use std::ffi::OsString;
use std::os::unix::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use futures::stream::{self, BoxStream};
use futures::{Stream, StreamExt};
use zbus::zvariant::{OwnedValue, Value};
use zbus::{MatchRule, MessageStream};

use super::{follow, proxy, session_bus, static_path};

const PREFIX: &str = "org.mpris.MediaPlayer2.";
const PATH: &str = "/org/mpris/MediaPlayer2";
const ROOT: &str = "org.mpris.MediaPlayer2";
const PLAYER: &str = "org.mpris.MediaPlayer2.Player";
/// A player that takes longer to describe itself is left out.
const PLAYER_TIMEOUT: Duration = Duration::from_secs(2);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum PlaybackStatus {
    Playing,
    Paused,
    Stopped,
}

impl PlaybackStatus {
    fn parse(s: &str) -> Self {
        match s {
            "Playing" => PlaybackStatus::Playing,
            "Paused" => PlaybackStatus::Paused,
            _ => PlaybackStatus::Stopped,
        }
    }
}

/// Where the album art of a track is (`mpris:artUrl`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ArtUrl {
    File(PathBuf),
    /// `http://` or `https://`.
    Remote(String),
}

impl ArtUrl {
    fn parse(url: &str) -> Option<Self> {
        let url = url.trim();
        let scheme = url.split_once("://").map(|(s, _)| s.to_ascii_lowercase());
        match scheme.as_deref() {
            Some("http" | "https") => Some(Self::Remote(url.to_string())),
            Some(_) => file_url_to_path(url).map(Self::File),
            // Against the specification, but some players send a plain path.
            None => Some(PathBuf::from(url))
                .filter(|p| p.is_absolute())
                .map(Self::File),
        }
    }
}

/// What the active player is doing.
#[derive(Debug, Clone, PartialEq)]
pub struct MediaInfo {
    /// Bus name, e.g. `org.mpris.MediaPlayer2.spotify`.
    pub player: String,
    /// Human-readable player name (`Identity`), e.g. "Spotify".
    pub identity: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub art: Option<ArtUrl>,
    pub status: PlaybackStatus,
    pub can_go_previous: bool,
    pub can_go_next: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaCommand {
    Previous,
    PlayPause,
    Next,
}

impl MediaCommand {
    fn method(self) -> &'static str {
        match self {
            MediaCommand::Previous => "Previous",
            MediaCommand::PlayPause => "PlayPause",
            MediaCommand::Next => "Next",
        }
    }
}

/// Bus names of all running MPRIS players.
pub async fn players() -> Vec<String> {
    let Ok(conn) = session_bus().await else {
        return Vec::new();
    };
    let Ok(dbus) = zbus::fdo::DBusProxy::new(conn).await else {
        return Vec::new();
    };
    dbus.list_names()
        .await
        .map(|names| {
            names
                .into_iter()
                .map(|n| n.to_string())
                .filter(|n| n.starts_with(PREFIX))
                .collect()
        })
        .unwrap_or_default()
}

/// The most relevant player and its track, or `None` if nothing is playing
/// or paused.
pub async fn current() -> Option<MediaInfo> {
    let mut best: Option<MediaInfo> = None;
    let players = players().await;
    let queries = players
        .iter()
        .map(|player| tokio::time::timeout(PLAYER_TIMEOUT, query(player)));
    for info in futures::future::join_all(queries).await {
        // A frozen player doesn't hide the others.
        let Ok(Some(info)) = info else {
            continue;
        };
        if info.status == PlaybackStatus::Stopped {
            continue;
        }
        if best.as_ref().is_none_or(|b| info.status < b.status) {
            best = Some(info);
        }
    }
    best
}

/// A player, and where it is in what it plays.
#[derive(Debug, Clone, PartialEq)]
pub struct Player {
    pub info: MediaInfo,
    /// Object path of the track, which [`seek`] needs.
    track: Option<String>,
    pub length: Duration,
    pub position: Duration,
    pub can_seek: bool,
}

impl Player {
    pub fn new(info: MediaInfo, length: Duration, position: Duration) -> Self {
        Self {
            info,
            track: Some("/track".into()),
            length,
            position,
            can_seek: true,
        }
    }
}

/// Every player, those that play first.
pub async fn all() -> Vec<Player> {
    let names = players().await;
    let queries = names
        .iter()
        .map(|player| tokio::time::timeout(PLAYER_TIMEOUT, describe(player)));
    let found = futures::future::join_all(queries).await;
    let mut found: Vec<Player> = found.into_iter().filter_map(|p| p.ok()?).collect();
    found.sort_by(|a, b| (a.info.status, &a.info.player).cmp(&(b.info.status, &b.info.player)));
    found
}

/// Leaves those out that only report what another one plays (a browser and its
/// integration, for example); if possible, one with a picture stays.
pub fn without_duplicates(players: Vec<Player>) -> Vec<Player> {
    let same = |a: &Player, b: &Player| {
        let (one, other) = (&a.info.title, &b.info.title);
        let named = !one.is_empty() && !other.is_empty();
        let near = |a: Duration, b: Duration| a.abs_diff(b) <= Duration::from_secs(2);
        named && (one.contains(other) || other.contains(one))
            || !a.length.is_zero() && near(a.length, b.length) && near(a.position, b.position)
    };
    let mut kept: Vec<Player> = Vec::new();
    for player in players {
        match kept.iter_mut().find(|other| same(other, &player)) {
            Some(other) if other.info.art.is_none() && player.info.art.is_some() => *other = player,
            Some(_) => {}
            None => kept.push(player),
        }
    }
    kept
}

/// [`all`] now, when something changes, and every `refresh`, as no player says
/// how far it is.
pub fn all_stream(refresh: Duration) -> impl Stream<Item = Vec<Player>> {
    let settle = Duration::from_millis(100);
    let changed = follow("media players", changes(), settle, all, |a, b| a == b);
    let ticks = stream::unfold((), move |()| async move {
        tokio::time::sleep(refresh.max(Duration::from_secs(1))).await;
        Some((all().await, ()))
    });
    stream::select(changed, ticks)
}

/// The player that plays, else one that waits: now, when something changes and,
/// while it plays, every `refresh`, as no player says how far it is.
pub fn first_stream(refresh: Duration) -> impl Stream<Item = Option<Player>> {
    async fn first() -> Option<Player> {
        let players = all().await.into_iter();
        let mut players = players.filter(|p| p.info.status != PlaybackStatus::Stopped);
        players.next()
    }
    let refresh = refresh.max(Duration::from_secs(1));
    crate::stream::channel(1, async move |mut output| {
        use futures::SinkExt;
        let settle = Duration::from_millis(100);
        let changed = follow("the media player", changes(), settle, first, |a, b| a == b);
        let mut changed = std::pin::pin!(changed);
        let mut plays = false;
        loop {
            let limit = if plays { refresh } else { Duration::MAX };
            let player = match tokio::time::timeout(limit, changed.next()).await {
                Ok(Some(player)) => player,
                Ok(None) => return,
                Err(_) => first().await,
            };
            plays = (player.as_ref()).is_some_and(|p| p.info.status == PlaybackStatus::Playing);
            if output.send(player).await.is_err() {
                return;
            }
        }
    })
}

/// Goes to `position` of the track that `player` had when it was asked.
pub async fn seek(player: Player, position: Duration) -> Result<(), String> {
    let track = player.track.ok_or("the player does not name its track")?;
    let track = zbus::zvariant::ObjectPath::try_from(track).map_err(|e| e.to_string())?;
    let conn = session_bus().await.map_err(|e| e.to_string())?;
    proxy(conn, &player.info.player, static_path(PATH), PLAYER)
        .await
        .map_err(|e| e.to_string())?
        .call_method("SetPosition", &(track, position.as_micros() as i64))
        .await
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// [`current`] now and whenever it changes.
pub fn stream() -> impl Stream<Item = Option<MediaInfo>> {
    // A track change comes as several signals.
    let settle = Duration::from_millis(100);
    follow("media players", changes(), settle, current, |a, b| a == b)
}

/// Players appearing, leaving and changing their properties.
async fn changes() -> zbus::Result<BoxStream<'static, ()>> {
    let conn = session_bus().await?;
    let signal = || MatchRule::builder().msg_type(zbus::message::Type::Signal);
    let players = signal()
        .interface("org.freedesktop.DBus")?
        .member("NameOwnerChanged")?
        .arg0ns(ROOT)?
        .build();
    let properties = signal()
        .interface("org.freedesktop.DBus.Properties")?
        .member("PropertiesChanged")?
        .path(PATH)?
        .build();
    let players = MessageStream::for_match_rule(players, conn, Some(8)).await?;
    let properties = MessageStream::for_match_rule(properties, conn, Some(32)).await?;
    Ok(stream::select(players, properties).map(|_| ()).boxed())
}

async fn query(player: &str) -> Option<MediaInfo> {
    Some(ask(player).await?.0)
}

async fn describe(player: &str) -> Option<Player> {
    let (info, metadata) = ask(player).await?;
    let conn = session_bus().await.ok()?;
    let p = proxy(conn, player, static_path(PATH), PLAYER).await.ok()?;
    let position: i64 = p.get_property("Position").await.unwrap_or(0);
    let can_seek: bool = p.get_property("CanSeek").await.unwrap_or(false);
    let time = |micros: i64| Duration::from_micros(micros.max(0).cast_unsigned());
    let track = match metadata.get("mpris:trackid").map(|v| &**v) {
        Some(Value::ObjectPath(path)) => Some(path.to_string()),
        // Against the specification, but common.
        Some(Value::Str(path)) => Some(path.to_string()),
        _ => None,
    };
    let length = match metadata.get("mpris:length").map(|v| &**v) {
        Some(Value::I64(length)) => time(*length),
        Some(Value::U64(length)) => Duration::from_micros(*length),
        _ => Duration::ZERO,
    };
    Some(Player {
        info,
        can_seek: can_seek && track.is_some() && !length.is_zero(),
        track,
        length,
        position: time(position),
    })
}

async fn ask(player: &str) -> Option<(MediaInfo, HashMap<String, OwnedValue>)> {
    let conn = session_bus().await.ok()?;
    let p = proxy(conn, player, static_path(PATH), PLAYER).await.ok()?;
    let status: String = p.get_property("PlaybackStatus").await.ok()?;
    let metadata: HashMap<String, OwnedValue> =
        p.get_property("Metadata").await.unwrap_or_default();
    let can_go_previous: bool = p.get_property("CanGoPrevious").await.unwrap_or(false);
    let can_go_next: bool = p.get_property("CanGoNext").await.unwrap_or(false);
    let identity: String = match proxy(conn, player, static_path(PATH), ROOT).await {
        Ok(root) => root.get_property("Identity").await.unwrap_or_default(),
        Err(_) => String::new(),
    };
    let meta = Metadata::from_map(&metadata);
    let art = match meta.art_url.as_deref().and_then(ArtUrl::parse) {
        Some(ArtUrl::File(path)) => Some(ArtUrl::File(outside(conn, player, path).await)),
        art => art,
    };
    let info = MediaInfo {
        player: player.to_string(),
        identity: if identity.is_empty() {
            player.trim_start_matches(PREFIX).to_string()
        } else {
            identity
        },
        title: meta.title,
        artist: meta.artist,
        album: meta.album,
        art,
        status: PlaybackStatus::parse(&status),
        can_go_previous,
        can_go_next,
    };
    Some((info, metadata))
}

/// The file that a player calls `path`. A Flatpak app has a `/tmp` of its own
/// (Chromium-based browsers put their covers there), and folders of its home
/// that are elsewhere outside of its sandbox.
async fn outside(conn: &zbus::Connection, player: &str, path: PathBuf) -> PathBuf {
    if tokio::fs::try_exists(&path).await.unwrap_or(false) {
        return path;
    }
    let find = async || {
        let dbus = zbus::fdo::DBusProxy::new(conn).await.ok()?;
        // Of its D-Bus proxy, which is in the same control group.
        let pid = dbus
            .get_connection_unix_process_id(player.try_into().ok()?)
            .await
            .ok()?;
        let cgroup = tokio::fs::read_to_string(format!("/proc/{pid}/cgroup")).await;
        let app = flatpak_app(&cgroup.ok()?)?;
        let runtime = PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR")?);
        let home = PathBuf::from(std::env::var_os("HOME")?);
        let real = outside_flatpak(&path, &app, &runtime, &home)?;
        tokio::fs::try_exists(&real).await.ok()?.then_some(real)
    };
    find().await.unwrap_or(path)
}

/// The Flatpak app of a process, from its `/proc/PID/cgroup`:
/// `…/app-flatpak-org.mozilla.firefox-1527959946.scope`.
fn flatpak_app(cgroup: &str) -> Option<String> {
    let scope = cgroup.trim_end().rsplit('/').next()?;
    let name = scope.strip_prefix("app-flatpak-")?.strip_suffix(".scope")?;
    let (app, _instance) = name.rsplit_once('-')?;
    let app = app.replace("\\x2d", "-");
    let valid = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_');
    (app.contains('.') && !app.contains("..") && app.chars().all(valid)).then_some(app)
}

fn outside_flatpak(path: &Path, app: &str, runtime: &Path, home: &Path) -> Option<PathBuf> {
    if let Ok(rest) = path.strip_prefix("/tmp") {
        return Some(runtime.join(".flatpak").join(app).join("tmp").join(rest));
    }
    let rest = path.strip_prefix(home).ok()?;
    Some(home.join(".var/app").join(app).join(rest))
}

/// Send a transport command to `player`.
pub async fn command(player: &str, cmd: MediaCommand) -> Result<(), String> {
    let conn = session_bus().await.map_err(|e| e.to_string())?;
    proxy(conn, player, static_path(PATH), PLAYER)
        .await
        .map_err(|e| e.to_string())?
        .call_method(cmd.method(), &())
        .await
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// The fields of `xesam`/`mpris` metadata the shell displays.
#[derive(Debug, Default, PartialEq)]
struct Metadata {
    title: String,
    artist: String,
    album: String,
    art_url: Option<String>,
}

impl Metadata {
    fn from_map(map: &HashMap<String, OwnedValue>) -> Self {
        let string = |key: &str| -> Option<String> {
            match map.get(key).map(|v| &**v) {
                Some(Value::Str(s)) => Some(s.to_string()),
                _ => None,
            }
        };
        let strings = |key: &str| -> Vec<String> {
            match map.get(key).map(|v| &**v) {
                Some(Value::Array(items)) => items
                    .iter()
                    .filter_map(|v| match v {
                        Value::Str(s) => Some(s.to_string()),
                        _ => None,
                    })
                    .collect(),
                // Some players wrongly send a plain string.
                Some(Value::Str(s)) => vec![s.to_string()],
                _ => Vec::new(),
            }
        };
        Metadata {
            title: string("xesam:title").unwrap_or_default(),
            artist: strings("xesam:artist").join(", "),
            album: string("xesam:album").unwrap_or_default(),
            art_url: string("mpris:artUrl").filter(|s| !s.is_empty()),
        }
    }
}

/// `file:///home/u/My%20Art.png` → `/home/u/My Art.png`. Other schemes
/// return `None`.
pub fn file_url_to_path(url: &str) -> Option<PathBuf> {
    let (scheme, rest) = url.split_once("://")?;
    if !scheme.eq_ignore_ascii_case("file") {
        return None;
    }
    let rest = rest.strip_prefix("localhost").unwrap_or(rest);
    let bytes = rest.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && let Some(hex) = rest.get(i + 1..i + 3)
            && let Ok(b) = u8::from_str_radix(hex, 16)
        {
            out.push(b);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    let path = PathBuf::from(OsString::from_vec(out));
    path.is_absolute().then_some(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use zbus::zvariant::Array;

    fn owned(v: Value<'_>) -> OwnedValue {
        OwnedValue::try_from(v).unwrap()
    }

    #[test]
    fn decodes_file_urls() {
        assert_eq!(
            file_url_to_path("file:///home/u/My%20Art.png"),
            Some(PathBuf::from("/home/u/My Art.png"))
        );
        assert_eq!(file_url_to_path("https://i.scdn.co/image/abc"), None);
        assert_eq!(file_url_to_path("file://relative"), None);
        let path = |url| file_url_to_path(url).unwrap();
        let art = Path::new("/home/u/Müzik/Kōon ♪ 100%.png");
        assert_eq!(
            path("file:///home/u/M%C3%BCzik/K%C5%8Don%20%E2%99%AA%20100%25.png"),
            art
        );
        assert_eq!(path("file:///home/u/Müzik/Kōon ♪ 100%.png"), art);
        assert_eq!(path("FILE://localhost/a%2Fb"), Path::new("/a/b"));
        assert_eq!(path("file:///a%"), Path::new("/a%"));
    }

    #[test]
    fn album_art_is_a_file_or_remote() {
        let file = |p: &str| Some(ArtUrl::File(p.into()));
        assert_eq!(ArtUrl::parse("file:///tmp/a%20b.png"), file("/tmp/a b.png"));
        assert_eq!(ArtUrl::parse("/tmp/a%20b.png"), file("/tmp/a%20b.png"));
        for url in ["https://i.scdn.co/image/abc", "HTTP://127.0.0.1:80/c?id=1"] {
            assert_eq!(ArtUrl::parse(url), Some(ArtUrl::Remote(url.into())));
        }
        for url in [
            "",
            " ",
            "cover.png",
            "ftp://a/b.png",
            "data:image/png;base64,AA",
        ] {
            assert_eq!(ArtUrl::parse(url), None, "{url}");
        }
    }

    #[test]
    fn the_files_of_a_flatpak_app_are_found() {
        let app = |scope: &str| flatpak_app(&format!("0::/user.slice/app.slice/{scope}\n"));
        assert_eq!(
            app("app-flatpak-org.mozilla.firefox-1527959946.scope").as_deref(),
            Some("org.mozilla.firefox")
        );
        assert_eq!(
            app("app-flatpak-io.github.a\\x2db.App-7.scope").as_deref(),
            Some("io.github.a-b.App")
        );
        assert_eq!(app("app-org.kde.elisa-7.scope"), None);
        assert_eq!(app("app-flatpak-..-7.scope"), None);
        let real = |path: &str| {
            let (runtime, home) = (Path::new("/run/user/1000"), Path::new("/home/u"));
            outside_flatpak(Path::new(path), "org.a.B", runtime, home)
        };
        assert_eq!(
            real("/tmp/.org.chromium.x/c.png"),
            Some("/run/user/1000/.flatpak/org.a.B/tmp/.org.chromium.x/c.png".into())
        );
        assert_eq!(
            real("/home/u/.cache/c.png"),
            Some("/home/u/.var/app/org.a.B/.cache/c.png".into())
        );
        assert_eq!(real("/usr/share/c.png"), None);
    }

    #[test]
    fn parses_metadata() {
        let mut map = HashMap::new();
        map.insert("xesam:title".to_string(), owned(Value::from("Song")));
        map.insert(
            "xesam:artist".to_string(),
            owned(Value::Array(Array::from(vec!["A", "B"]))),
        );
        map.insert("xesam:album".to_string(), owned(Value::from("LP")));
        map.insert(
            "mpris:artUrl".to_string(),
            owned(Value::from("file:///tmp/a.png")),
        );
        assert_eq!(
            Metadata::from_map(&map),
            Metadata {
                title: "Song".into(),
                artist: "A, B".into(),
                album: "LP".into(),
                art_url: Some("file:///tmp/a.png".into()),
            }
        );
    }

    #[test]
    fn a_browser_and_its_integration_are_one_player() {
        let player = |name: &str, title: &str, at: u64, art: Option<&str>| Player {
            info: MediaInfo {
                player: name.into(),
                identity: name.into(),
                title: title.into(),
                artist: String::new(),
                album: String::new(),
                art: art.map(|a| ArtUrl::File(a.into())),
                status: PlaybackStatus::Playing,
                can_go_previous: false,
                can_go_next: false,
            },
            track: None,
            length: Duration::from_secs(200),
            position: Duration::from_secs(at),
            can_seek: false,
        };
        let found = without_duplicates(vec![
            player("a", "Song", 10, None),
            player("b", "Song - Video site", 90, Some("/art.png")),
            player("c", "Other", 150, None),
            player("d", "", 151, None),
        ]);
        let names: Vec<&str> = found.iter().map(|p| p.info.player.as_str()).collect();
        assert_eq!(names, ["b", "c"]);
    }

    #[test]
    fn status_ordering_prefers_playing() {
        assert!(PlaybackStatus::Playing < PlaybackStatus::Paused);
        assert!(PlaybackStatus::Paused < PlaybackStatus::Stopped);
    }
}
