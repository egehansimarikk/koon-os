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

/// The picture at a web address, or at a path; `None` if it is none.
pub fn picture(o: &Options, source: &str) -> Option<image::DynamicImage> {
    if !source.starts_with("https://") && !source.starts_with("http://") {
        let source = source.strip_prefix("file://").unwrap_or(source);
        let path = match source.strip_prefix("~/") {
            Some(rest) => crate::folders::home().join(rest),
            None => source.into(),
        };
        return crate::pictures::read(&path);
    }
    let read = || {
        let config = agent(o).get(source).config().max_redirects(4).build();
        let mut answer = config.call().map_err(|e| e.to_string())?;
        let body = answer.body_mut().with_config().limit(32 << 20);
        let bytes = body.read_to_vec().map_err(|e| e.to_string())?;
        image::load_from_memory(&bytes).map_err(|e| e.to_string())
    };
    read().map_err(|err| log::warn!("{source}: {err}")).ok()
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

/// What the bar writes about it.
pub fn resources(usage: &crate::usage::Usage, o: &Options) -> String {
    let over = |share: f32, key: &str| f64::from(share * 100.) >= o.number(key);
    let percent = |share: f32| (share * 100.).round();
    let warning = over(usage.memory, "bar.resources.memoryWarningThreshold");
    let mut parts = vec![format!(
        "RAM {}%{}",
        percent(usage.memory),
        if warning { "!" } else { "" }
    )];
    if o.enabled("bar.resources.alwaysShowCpu")
        || over(usage.cpu, "bar.resources.cpuWarningThreshold")
    {
        parts.push(format!("CPU {}%", percent(usage.cpu)));
    }
    if usage.swap_total > 0
        && (o.enabled("bar.resources.alwaysShowSwap")
            || over(usage.swap, "bar.resources.swapWarningThreshold"))
    {
        parts.push(format!("SWP {}%", percent(usage.swap)));
    }
    parts.join(" · ")
}

/// The region that the user selects, in a file that goes with the value.
/// `None` if they gave up.
async fn region(circle: bool) -> Result<Option<Leftover>, String> {
    let file = Leftover(runtime_dir().join(format!("koon-region-{}.png", next())));
    let mut capture = tokio::process::Command::new("koon-capture");
    capture.arg("--region").arg("--output").arg(&file.0);
    if circle {
        capture.arg("--circle");
    }
    let done = capture.kill_on_drop(true).status().await;
    match done.map_err(|e| format!("koon-capture: {e}"))?.code() {
        Some(0) => Ok(Some(file)),
        Some(130) => Ok(None),
        _ => Err("koon-capture failed".into()),
    }
}

fn runtime_dir() -> std::path::PathBuf {
    std::env::var_os("XDG_RUNTIME_DIR").map_or_else(std::env::temp_dir, Into::into)
}

fn next() -> String {
    static COUNT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let count = COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    format!("{}-{count}", std::process::id())
}

/// A file that is removed when nobody needs it.
struct Leftover(std::path::PathBuf);

impl Drop for Leftover {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

async fn read_out(program: &mut tokio::process::Command) -> Result<String, String> {
    let output = program.kill_on_drop(true).output().await;
    let output = output.map_err(|e| e.to_string())?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_owned());
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

/// The text in a region that the user selects; `None` if they gave up. It
/// stays on this computer.
pub async fn screen_text() -> Result<Option<String>, String> {
    let Some(file) = region(false).await? else {
        return Ok(None);
    };
    let mut ask = tokio::process::Command::new("tesseract");
    let languages = read_out(ask.arg("--list-langs")).await.unwrap_or_default();
    let languages: Vec<&str> = languages.lines().skip(1).filter(|l| *l != "osd").collect();
    let mut read = tokio::process::Command::new("tesseract");
    read.arg(&file.0).arg("stdout");
    if !languages.is_empty() {
        read.args(["-l", &languages.join("+")]);
    }
    read_out(&mut read).await.map(Some)
}

/// Lets the user point at something and opens what Google Lens says about it.
/// The browser itself sends the picture there: results belong to who asked.
pub async fn search_picture(o: &Options) -> Result<(), String> {
    if !o
        .text("search.imageSearch.imageSearchEngineBaseUrl")
        .contains("lens.google.com")
    {
        return Err("only Google Lens takes pictures from a page".into());
    }
    let circle = o.enabled("search.imageSearch.useCircleSelection");
    let Some(file) = region(circle).await? else {
        return Ok(());
    };
    let picture = read_out(
        tokio::process::Command::new("base64")
            .arg("-w0")
            .arg(&file.0),
    )
    .await?;
    let page = Leftover(file.0.with_extension("html"));
    std::fs::write(&page.0, lens_page(&picture)).map_err(|e| e.to_string())?;
    let url = crate::launch::shell_quote(&page.0.to_string_lossy());
    crate::launch::spawn_shell(&format!("xdg-open {url}"), None).map_err(|e| e.to_string())?;
    // The browser has read it by then.
    tokio::time::sleep(Duration::from_secs(60)).await;
    drop(page);
    Ok(())
}

/// Sends the picture to Lens as a form as soon as it is open.
fn lens_page(picture: &str) -> String {
    format!(
        r#"<!doctype html><html><head><meta charset="utf-8"><title>Google Lens</title>
<meta name="color-scheme" content="dark light"></head><body>
<form method="POST" enctype="multipart/form-data"><input type="file" name="encoded_image" hidden></form>
<script>
const bytes = Uint8Array.from(atob("{picture}"), c => c.charCodeAt(0));
const files = new DataTransfer();
files.items.add(new File([bytes], "image.png", {{ type: "image/png" }}));
const form = document.forms[0];
form.encoded_image.files = files.files;
form.action = "https://lens.google.com/v3/upload?ep=ccm&s=&st=" + Date.now();
form.submit();
</script></body></html>
"#
    )
}

/// A colour of the screen, such as `#38BDF8`, which is on the clipboard then.
pub async fn pick_color() -> Result<Option<String>, String> {
    let mut pick = tokio::process::Command::new("koon-capture");
    let picked = pick.arg("--pick-color").kill_on_drop(true).output().await;
    let picked = picked.map_err(|e| format!("koon-capture: {e}"))?;
    match picked.status.code() {
        Some(0) => Ok(Some(String::from_utf8_lossy(&picked.stdout).trim().into())),
        Some(130) => Ok(None),
        _ => Err(String::from_utf8_lossy(&picked.stderr).trim().to_owned()),
    }
}

/// Whether `koon-capture --record` records now.
pub fn is_recording() -> bool {
    let file = runtime_dir().join("koon-capture/recording.pid");
    let Ok(pid) = std::fs::read_to_string(file) else {
        return false;
    };
    let name = std::fs::read_to_string(format!("/proc/{}/comm", pid.trim()));
    name.is_ok_and(|name| name.trim() == "wf-recorder")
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
