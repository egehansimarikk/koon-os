//! Blocking desktop service adapters. Run only on worker threads.
use crate::impulse::Options;
use serde_json::Value;
use std::io;
use std::time::Duration;

pub fn encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// What [`encode`] was given.
pub fn decode(text: &str) -> String {
    let mut bytes = Vec::new();
    let mut rest = text.as_bytes();
    while let [first, after @ ..] = rest {
        let hex = after.get(..2).and_then(|hex| std::str::from_utf8(hex).ok());
        match hex.and_then(|hex| u8::from_str_radix(hex, 16).ok()) {
            Some(byte) if *first == b'%' => {
                bytes.push(byte);
                rest = &after[2..];
            }
            _ => {
                bytes.push(*first);
                rest = after;
            }
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

/// How programs of the shell introduce themselves to web pages. Zerochan wants
/// to know who asks, if the user has told that in the options.
fn introduction(o: &Options, url: &str) -> String {
    let name = o.text("networking.userAgent");
    let user = o.text("sidebar.booru.zerochan.username");
    if url.starts_with("https://www.zerochan.net/") && !["", "[unset]"].contains(&user) {
        return format!("{name} picture viewer - {user}");
    }
    name.to_owned()
}

fn agent(o: &Options) -> ureq::Agent {
    agent_for(o, "")
}

fn agent_for(o: &Options, url: &str) -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(15)))
        .user_agent(introduction(o, url))
        .max_redirects(0)
        .build()
        .into()
}

/// The text at `url`, of at most `limit` bytes.
pub(crate) fn get(o: &Options, url: &str, limit: u64) -> Result<String, String> {
    let mut answer = agent(o).get(url).call().map_err(|e| e.to_string())?;
    let body = answer.body_mut().with_config().limit(limit);
    body.read_to_string().map_err(|e| e.to_string())
}

/// Languages of the translator: code and name. `auto` recognises the source, and
/// stands for the language of the desktop as the target.
pub const LANGUAGES: [(&str, &str); 48] = [
    ("auto", "Auto"),
    ("af", "Afrikaans"),
    ("sq", "Shqip"),
    ("ar", "العربية"),
    ("hy", "Հայերեն"),
    ("az", "Azərbaycanca"),
    ("eu", "Euskara"),
    ("be", "Беларуская"),
    ("bn", "বাংলা"),
    ("bs", "Bosanski"),
    ("bg", "Български"),
    ("ca", "Català"),
    ("zh-CN", "简体中文"),
    ("zh-TW", "繁體中文"),
    ("hr", "Hrvatski"),
    ("cs", "Čeština"),
    ("da", "Dansk"),
    ("nl", "Nederlands"),
    ("en", "English"),
    ("et", "Eesti"),
    ("fi", "Suomi"),
    ("fr", "Français"),
    ("ka", "ქართული"),
    ("de", "Deutsch"),
    ("el", "Ελληνικά"),
    ("he", "עברית"),
    ("hi", "हिन्दी"),
    ("hu", "Magyar"),
    ("is", "Íslenska"),
    ("id", "Indonesia"),
    ("ga", "Gaeilge"),
    ("it", "Italiano"),
    ("ja", "日本語"),
    ("kk", "Қазақша"),
    ("ko", "한국어"),
    ("ku", "Kurdî"),
    ("lv", "Latviešu"),
    ("lt", "Lietuvių"),
    ("no", "Norsk"),
    ("fa", "فارسی"),
    ("pl", "Polski"),
    ("pt", "Português"),
    ("ro", "Română"),
    ("ru", "Русский"),
    ("es", "Español"),
    ("sv", "Svenska"),
    ("tr", "Türkçe"),
    ("uk", "Українська"),
];

pub fn translate(o: &Options, input: &str) -> Result<String, String> {
    if !o.enabled("sidebar.translator.enable") {
        let off = "The translator is off in the settings";
        return Err(crate::locale::text(off, "Çevirici ayarlarda kapalı").into());
    }
    let to = match o.text("language.translator.targetLanguage") {
        "auto" | "" => crate::locale::text("en", "tr"),
        to => to,
    };
    let from = match o.text("language.translator.sourceLanguage") {
        "" => "auto",
        from => from,
    };
    let my_memory = o.text("language.translator.engine") == "mymemory";
    let url = if my_memory {
        let from = if from == "auto" { "Autodetect" } else { from };
        let pair = encode(&format!("{from}|{to}"));
        let input = encode(input);
        format!("https://api.mymemory.translated.net/get?langpair={pair}&q={input}")
    } else {
        format!(
            "https://translate.googleapis.com/translate_a/single?client=gtx&sl={}&tl={}&dt=t&q={}",
            encode(from),
            encode(to),
            encode(input)
        )
    };
    let answer = json_from(o, &url)?;
    let none = crate::locale::text("No translation", "Çeviri yok");
    if my_memory {
        let translated = answer["responseData"]["translatedText"].as_str();
        return translated.map(str::to_owned).ok_or_else(|| none.into());
    }
    let lines = answer[0].as_array().ok_or(none)?;
    Ok(lines.iter().filter_map(|line| line[0].as_str()).collect())
}

/// What a page has to say, as JSON.
pub(crate) fn json_from(o: &Options, url: &str) -> Result<Value, String> {
    let agent = agent_for(o, url);
    let mut answer = agent.get(url).call().map_err(|err| err.to_string())?;
    let body = answer.body_mut().with_config().limit(4 * 1024 * 1024);
    let body = body.read_to_string().map_err(|err| err.to_string())?;
    // Alcy sends a list of addresses.
    Ok(serde_json::from_str(&body).unwrap_or(Value::String(body)))
}

pub(crate) fn bytes_from(o: &Options, url: &str) -> Result<Vec<u8>, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(60)))
        .user_agent(o.text("networking.userAgent"))
        .https_only(true)
        .max_redirects(3)
        .build()
        .into();
    let mut answer = agent.get(url).call().map_err(|err| err.to_string())?;
    let body = answer.body_mut().with_config().limit(48 * 1024 * 1024);
    body.read_to_vec().map_err(|err| err.to_string())
}

/// Something to do, as in the file.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(from = "TodoFile")]
pub struct Todo {
    pub content: String,
    pub done: bool,
}

/// Older lists have only the texts.
#[derive(serde::Deserialize)]
#[serde(untagged)]
enum TodoFile {
    Text(String),
    Full {
        content: String,
        #[serde(default)]
        done: bool,
    },
}

impl From<TodoFile> for Todo {
    fn from(file: TodoFile) -> Self {
        let (content, done) = match file {
            TodoFile::Text(content) => (content, false),
            TodoFile::Full { content, done } => (content, done),
        };
        Self { content, done }
    }
}

fn todo_path() -> std::path::PathBuf {
    crate::config::config_home().join("koon/todo.json")
}

pub fn todos() -> io::Result<Vec<Todo>> {
    match std::fs::read_to_string(todo_path()) {
        Ok(list) => Ok(serde_json::from_str(&list)?),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(err) => Err(err),
    }
}

/// Changes the list in the file, which something else may have changed too.
pub fn edit_todos(change: impl FnOnce(&mut Vec<Todo>)) -> io::Result<Vec<Todo>> {
    let mut list = Vec::new();
    crate::atomic::edit(
        &todo_path(),
        |old| {
            list = serde_json::from_str(old.unwrap_or("[]"))?;
            change(&mut list);
            Ok(serde_json::to_string_pretty(&list)?)
        },
        || Ok(()),
    )?;
    Ok(list)
}

/// The screens stay on and unlocked while this file is there. The session
/// removes it at login (`start-koon-desktop`).
fn awake_path() -> Option<std::path::PathBuf> {
    let folder = std::env::var_os("XDG_RUNTIME_DIR")?;
    Some(std::path::PathBuf::from(folder).join("koon-keep-awake"))
}

pub fn kept_awake() -> bool {
    awake_path().is_some_and(|path| path.exists())
}

pub fn keep_awake(on: bool) -> io::Result<()> {
    let path = awake_path().ok_or(io::ErrorKind::NotFound)?;
    if on {
        return std::fs::write(path, "");
    }
    match std::fs::remove_file(path) {
        Err(err) if err.kind() != io::ErrorKind::NotFound => Err(err),
        _ => Ok(()),
    }
}

pub fn resources(o: Options) -> impl futures::Stream<Item = String> {
    use futures::SinkExt;
    crate::stream::channel(1, async move |mut tx| {
        let mut last = None;
        let delay =
            Duration::from_millis(o.number("resources.updateInterval").clamp(1000., 60000.) as u64);
        loop {
            let stat = tokio::fs::read_to_string("/proc/stat")
                .await
                .unwrap_or_default();
            let counters: Vec<u64> = stat
                .lines()
                .next()
                .unwrap_or("")
                .split_whitespace()
                .skip(1)
                .take(8)
                .filter_map(|v| v.parse().ok())
                .collect();
            if counters.len() >= 5 {
                let total = counters.iter().sum::<u64>();
                let idle = counters[3] + counters[4];
                if let Some((previous, rest)) = last.replace((total, idle)) {
                    let cpu = 100u64.saturating_sub(
                        idle.saturating_sub(rest) * 100 / total.saturating_sub(previous).max(1),
                    );
                    let mem = tokio::fs::read_to_string("/proc/meminfo")
                        .await
                        .unwrap_or_default();
                    let kb = |key: &str| {
                        mem.lines()
                            .find_map(|line| {
                                line.strip_prefix(key)?
                                    .split_whitespace()
                                    .next()?
                                    .parse::<u64>()
                                    .ok()
                            })
                            .unwrap_or(0)
                    };
                    let ram =
                        100u64.saturating_sub(kb("MemAvailable:") * 100 / kb("MemTotal:").max(1));
                    let swap = kb("SwapTotal:");
                    let alert = if ram as f64 >= o.number("bar.resources.memoryWarningThreshold") {
                        "!"
                    } else {
                        ""
                    };
                    let mut parts = vec![format!("RAM {ram}%{alert}")];
                    if o.enabled("bar.resources.alwaysShowCpu")
                        || cpu as f64 >= o.number("bar.resources.cpuWarningThreshold")
                    {
                        parts.push(format!("CPU {cpu}%"));
                    }
                    if let Some(free) = kb("SwapFree:").saturating_mul(100).checked_div(swap) {
                        let used = 100u64.saturating_sub(free);
                        if o.enabled("bar.resources.alwaysShowSwap")
                            || used as f64 >= o.number("bar.resources.swapWarningThreshold")
                        {
                            parts.push(format!("SWP {used}%"));
                        }
                    }
                    if tx.send(parts.join(" · ")).await.is_err() {
                        return;
                    }
                }
            }
            tokio::time::sleep(delay).await;
        }
    })
}

/// User-selected region only. OCR stays local until the user explicitly asks
/// to translate the recognised text.
pub async fn screen_text(color: bool) -> Result<String, String> {
    use tokio::process::Command;
    let shot = Command::new("koon-capture")
        .args(["--region", "--no-clipboard"])
        .kill_on_drop(true)
        .output()
        .await
        .map_err(|e| e.to_string())?;
    if !shot.status.success() {
        return Err("Selection cancelled".into());
    }
    let path = String::from_utf8(shot.stdout).map_err(|e| e.to_string())?;
    let path = std::path::Path::new(path.trim_end());
    if !path.is_absolute() || !path.is_file() {
        return Err("No screenshot returned".into());
    }
    if color {
        let file = path.to_owned();
        return tokio::task::spawn_blocking(move || {
            let img = crate::pictures::read(&file)
                .ok_or("Invalid image")?
                .to_rgb8();
            let [r, g, b] = img
                .get_pixel_checked(img.width() / 2, img.height() / 2)
                .ok_or("Empty selection")?
                .0;
            Ok(format!("#{r:02X}{g:02X}{b:02X}"))
        })
        .await
        .map_err(|e| e.to_string())?;
    }
    let output = Command::new("tesseract")
        .arg(path)
        .args(["stdout", "-l", "eng+tur"])
        .kill_on_drop(true)
        .output()
        .await
        .map_err(|e| e.to_string())?;
    if !output.status.success() {
        return Err("Could not read screenshot".into());
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

/// The engine of Kōon DSP.
pub const DSP_UNIT: &str = "koondsp-daemon.service";

async fn done(program: &str, args: &[&str]) -> Result<(), String> {
    let run = tokio::process::Command::new(program)
        .args(args)
        .kill_on_drop(true)
        .output();
    let output = run.await.map_err(|err| format!("{program}: {err}"))?;
    if output.status.success() {
        return Ok(());
    }
    Err(String::from_utf8_lossy(&output.stderr).trim().to_owned())
}

/// Listens to what plays and asks Shazam, through SongRec, what it is.
pub async fn recognise(options: Options) -> Result<String, String> {
    use tokio::io::{AsyncBufReadExt, BufReader};
    let sink = tokio::process::Command::new("pactl")
        .arg("get-default-sink")
        .output()
        .await
        .map_err(|err| format!("pactl: {err}"))?;
    let source = format!("{}.monitor", String::from_utf8_lossy(&sink.stdout).trim());
    let interval = options.number("musicRecognition.interval").clamp(1., 60.);
    let timeout = options.number("musicRecognition.timeout").clamp(4., 120.);
    let mut songrec = tokio::process::Command::new("songrec")
        .args([
            "listen",
            "--json",
            "--disable-mpris",
            "--audio-device",
            &source,
        ])
        .args(["--request-interval", &interval.to_string()])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .map_err(|err| format!("songrec: {err}"))?;
    let output = songrec.stdout.take().ok_or("songrec has no output")?;
    let mut lines = BufReader::new(output).lines();
    let song = async {
        while let Ok(Some(line)) = lines.next_line().await {
            if let Some(song) = song(&line) {
                return Some(song);
            }
        }
        None
    };
    let song = tokio::time::timeout(Duration::from_secs_f64(timeout), song).await;
    let unknown = crate::locale::text("Nothing was found", "Bir şey bulunamadı");
    song.ok().flatten().ok_or_else(|| unknown.to_owned())
}

/// Title and artist in an answer of SongRec.
fn song(answer: &str) -> Option<String> {
    let answer: Value = serde_json::from_str(answer).ok()?;
    let track = &answer["track"];
    let title = track["title"].as_str()?;
    Some(match track["subtitle"].as_str() {
        Some(artist) if !artist.is_empty() => format!("{title} — {artist}"),
        _ => title.to_owned(),
    })
}

/// Dark or light colours, here and in the apps.
pub async fn set_dark(dark: bool) -> Result<(), String> {
    crate::setup::set_prefers_dark(dark).await?;
    tokio::task::spawn_blocking(move || {
        let path = koon_theme::file::folder().join(koon_theme::file::FILE);
        crate::atomic::edit(
            &path,
            |old| {
                let mut doc = old
                    .unwrap_or_default()
                    .parse::<toml_edit::DocumentMut>()
                    .map_err(io::Error::other)?;
                doc["mode"] = toml_edit::value(if dark { "dark" } else { "light" });
                Ok(doc.to_string())
            },
            || Ok(()),
        )
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

pub async fn toggle(name: &str, opts: Options) -> Result<(), String> {
    use crate::dbus::{bluetooth, network, notify_center, power_profiles};
    match name {
        "network" => {
            network::set_wifi_enabled(!network::wifi_enabled().await.ok_or("No Wi-Fi adapter")?)
                .await
        }
        "bluetooth" => {
            let state = bluetooth::state().await;
            bluetooth::set_powered(&state.adapter.ok_or("No adapter")?, !state.powered).await
        }
        "powerProfile" => {
            let state = power_profiles::state().await.ok_or("No power profiles")?;
            power_profiles::set(state.active.next(&state.available)).await
        }
        "notifications" => notify_center::toggle_dnd().await.map(|_| ()),
        "mic" => {
            crate::audio::toggle_input_mute().await;
            Ok(())
        }
        "audio" => {
            crate::audio::toggle_mute().await;
            Ok(())
        }
        "nightLight" => {
            let on = crate::night_light::read().await.enabled;
            crate::night_light::apply(crate::night_light::NightLight::of(&opts, !on)).await
        }
        "darkMode" => {
            let dark = !crate::setup::prefers_dark().await.unwrap_or(true);
            set_dark(dark).await
        }
        "gameMode" => {
            tokio::task::spawn_blocking(|| {
                let next = !crate::config::Config::load().appearance.performance_mode;
                crate::config::save_patch(&[crate::config::ConfigEdit::new(
                    "appearance",
                    "performance_mode",
                    next,
                )])
            })
            .await
            .map_err(|e| e.to_string())??;
            crate::dbus::shell::emit_reload().await
        }
        "easyEffects" => {
            let is_active = ["--user", "is-active", "--quiet", DSP_UNIT];
            let command = match done("systemctl", &is_active).await {
                Ok(()) => "stop",
                Err(_) => "start",
            };
            done("systemctl", &["--user", command, DSP_UNIT]).await
        }
        "cloudflareWarp" => {
            let status = tokio::process::Command::new("warp-cli")
                .arg("status")
                .output();
            let status = status.await.map_err(|err| format!("warp-cli: {err}"))?;
            let status = String::from_utf8_lossy(&status.stdout).into_owned();
            let on = status
                .lines()
                .any(|line| line.trim().ends_with("Connected"));
            done("warp-cli", &[if on { "disconnect" } else { "connect" }]).await
        }
        "idleInhibitor" => tokio::task::spawn_blocking(|| keep_awake(!kept_awake()))
            .await
            .map_err(|e| e.to_string())?
            .map_err(|e| e.to_string()),
        _ => Err(format!("Unavailable action {name}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn query_text_cannot_add_parameters() {
        assert_eq!(encode("a&b=? +"), "a%26b%3D%3F%20%2B");
        assert!(translate(&Options::default(), "test").is_err());
    }

    #[test]
    fn songs_have_a_title_and_perhaps_an_artist() {
        let answer = r#"{"matches": [1], "track": {"title": "Aja", "subtitle": "Steely Dan"}}"#;
        assert_eq!(song(answer).as_deref(), Some("Aja — Steely Dan"));
        assert_eq!(song(r#"{"matches": []}"#), None);
    }

    #[test]
    fn lists_from_before_are_still_read() {
        let list: Vec<Todo> =
            serde_json::from_str(r#"["Tea", {"content": "Bread", "done": true}]"#).unwrap();
        let expected = [("Tea", false), ("Bread", true)];
        let list: Vec<_> = list.iter().map(|t| (t.content.as_str(), t.done)).collect();
        assert_eq!(list, expected);
    }
}
