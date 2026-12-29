//! Blocking desktop service adapters. Run only on worker threads.
use crate::impulse::Options;
use serde_json::{Value, json};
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

fn agent(o: &Options) -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(15)))
        .user_agent(o.text("networking.userAgent"))
        .max_redirects(0)
        .build()
        .into()
}

pub fn weather(o: &Options) -> Result<String, String> {
    let city = o.text("bar.weather.city");
    if city.is_empty() && !o.enabled("bar.weather.enableGPS") {
        return Err("Choose a city in Bar settings".into());
    }
    let unit = if o.enabled("bar.weather.useUSCS") {
        "u"
    } else {
        "m"
    };
    let url = format!("https://wttr.in/{}?format=%l+%c+%t&{unit}", encode(city));
    let text = agent(o)
        .get(&url)
        .call()
        .map_err(|e| e.to_string())?
        .body_mut()
        .with_config()
        .limit(4096)
        .read_to_string()
        .map_err(|e| e.to_string())?;
    Ok(text.trim().chars().take(64).collect())
}

pub fn translate(o: &Options, input: &str) -> Result<String, String> {
    if !o.enabled("sidebar.translator.enable") {
        return Err("Enable translation in Interface first".into());
    }
    let language = |key: &str, default: &str| {
        let s = o.text(key);
        if s == "auto" {
            default.to_owned()
        } else {
            encode(s)
        }
    };
    let to = language(
        "language.translator.targetLanguage",
        if std::env::var("LANG").unwrap_or_default().starts_with("tr") {
            "tr"
        } else {
            "en"
        },
    );
    let from = language("language.translator.sourceLanguage", "auto");
    let url = format!(
        "https://translate.googleapis.com/translate_a/single?client=gtx&sl={from}&tl={to}&dt=t&q={}",
        encode(input)
    );
    let data = agent(o)
        .get(&url)
        .call()
        .map_err(|e| e.to_string())?
        .body_mut()
        .with_config()
        .limit(262144)
        .read_to_string()
        .map_err(|e| e.to_string())?;
    let v: Value = serde_json::from_str(&data).map_err(|e| e.to_string())?;
    let lines = v[0].as_array().ok_or("Translation unavailable")?;
    Ok(lines.iter().filter_map(|l| l[0].as_str()).collect())
}

// Model endpoints are configured explicitly. No ambient credentials, shell commands,
// screenshots or window metadata are sent. Secrets never go in impulse.json.
pub fn ask(o: &Options, input: &str) -> Result<String, String> {
    let policy = o.number("policies.ai") as u8;
    if policy == 0 {
        return Err("AI is off in General".into());
    }
    let model = &o.value("ai.extraModels")[0];
    let endpoint = model["endpoint"]
        .as_str()
        .ok_or("Configure a model in Services")?;
    let local = ["http://localhost:", "http://127.0.0.1:"]
        .iter()
        .any(|prefix| {
            endpoint
                .strip_prefix(prefix)
                .and_then(|s| s.split_once('/'))
                .is_some_and(|(port, _)| port.parse::<u16>().is_ok())
        });
    if !local && (policy != 1 || !endpoint.starts_with("https://")) {
        return Err("Model endpoint blocked by AI policy".into());
    }
    let mut req = agent(o)
        .post(endpoint)
        .header("Content-Type", "application/json");
    if model["requires_key"].as_bool() == Some(true) {
        let id = model["key_id"].as_str().ok_or("Missing key id")?;
        let output = std::process::Command::new("secret-tool")
            .args(["lookup", "application", "koon-shell", "model", id])
            .output()
            .map_err(|e| e.to_string())?;
        if !output.status.success() {
            return Err("No model credential found in keyring".into());
        }
        req = req.header(
            "Authorization",
            format!("Bearer {}", String::from_utf8_lossy(&output.stdout).trim()),
        );
    }
    let body = json!({"model":model["model"],"messages":[{"role":"system","content":o.text("ai.systemPrompt")},{"role":"user","content":input}]});
    let text = req
        .send(body.to_string())
        .map_err(|_| "Model request failed")?
        .body_mut()
        .with_config()
        .limit(1048576)
        .read_to_string()
        .map_err(|e| e.to_string())?;
    let v: Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    v["choices"][0]["message"]["content"]
        .as_str()
        .map(str::to_string)
        .ok_or("No reply".into())
}

pub fn todos(edit: Option<(&str, usize)>) -> io::Result<Vec<String>> {
    let path = crate::config::config_home().join("koon/todo.json");
    if let Some((new, index)) = edit {
        crate::atomic::edit(
            &path,
            |old| {
                let mut list: Vec<String> = serde_json::from_str(old.unwrap_or("[]"))?;
                if !new.trim().is_empty() {
                    list.push(new.trim().into());
                } else if index < list.len() {
                    list.remove(index);
                }
                Ok(serde_json::to_string_pretty(&list)?)
            },
            || Ok(()),
        )?;
    }
    if !path.try_exists()? {
        return Ok(vec![]);
    }
    Ok(serde_json::from_str(&std::fs::read_to_string(path)?)?)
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
            let mut night = crate::night_light::read().await;
            night.enabled = !night.enabled;
            night.temperature = opts.number("light.night.colorTemperature") as u16;
            night.all_day = !opts.enabled("light.night.automatic");
            crate::night_light::apply(night).await
        }
        "darkMode" => {
            let dark = !crate::setup::prefers_dark().await.unwrap_or(true);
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
        _ => Err(format!("Unavailable action {name}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn query_text_cannot_add_parameters() {
        assert_eq!(encode("a&b=? +"), "a%26b%3D%3F%20%2B");
        assert!(ask(&Options::default(), "test").is_err());
        assert!(translate(&Options::default(), "test").is_err());
    }
}
