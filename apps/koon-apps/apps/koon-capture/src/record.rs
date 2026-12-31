//! `koon-capture --record`: records a region or a screen into a video until
//! it is called again. The first call stays and looks after the recorder.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use koon_sys::{home_dir, run, runtime_dir};
use koon_wayland::Shell;
use serde_json::Value;
use tokio::process::{Child, Command};
use tokio::runtime::Runtime;

use crate::options::Options;
use crate::replay::{self, Encoder, ReplayConfig};
use crate::select::{self, Chosen, Want};
use crate::shot::{self, Geometry, Tools, timestamped_path};
use crate::{EXIT_CANCELLED, fail};

const RECORDER: &str = "wf-recorder";
const TIMEOUT: Duration = Duration::from_secs(5);

/// Kōon Shell looks for it, too.
fn pid_file() -> PathBuf {
    runtime_dir().join("koon-capture/recording.pid")
}

/// The recorder that `file` names, if it still runs.
fn running(file: &Path) -> Option<u32> {
    let pid = std::fs::read_to_string(file).ok()?.trim().parse().ok()?;
    let name = std::fs::read_to_string(format!("/proc/{pid}/comm")).ok()?;
    (name.trim() == RECORDER).then_some(pid)
}

/// The arguments for a recording into `file`.
fn arguments(config: &ReplayConfig, place: Option<Geometry>, file: &Path) -> Vec<String> {
    let mut args = replay::wf_args(config);
    if let Some(place) = place {
        args.extend(["-g".into(), place.to_string()]);
    }
    if !args.iter().any(|arg| arg == "h264_vaapi") {
        // These encoders want an even number of pixels each way.
        args.extend(["-F".into(), "crop=trunc(iw/2)*2:trunc(ih/2)*2".into()]);
    }
    args.extend(["-f".into(), file.to_string_lossy().into_owned()]);
    args
}

/// The screen with the focus, from `hyprctl -j monitors`.
fn focused(monitors: &str) -> Option<String> {
    let monitors: Value = serde_json::from_str(monitors).ok()?;
    let monitor = monitors.as_array()?.iter().find(|m| m.get("focused") == Some(&Value::Bool(true)))?;
    Some(monitor.get("name")?.as_str()?.to_owned())
}

/// Shows or hides the sign in the bar, if there is one.
async fn tell_panel() {
    let _ = run("koon-panel", &["--ctl", "recording"], TIMEOUT).await;
}

pub fn toggle(runtime: &Runtime, screen: bool, sound: bool) -> u8 {
    let tools = Tools::detect();
    if let Some(pid) = running(&pid_file()) {
        // It finishes the file, and the call that waits for it tells the rest.
        let stop = runtime.block_on(run("kill", &["-INT", &pid.to_string()], TIMEOUT));
        return match stop {
            Ok(out) if out.success() => 0,
            Ok(out) => fail(out.detail()),
            Err(err) => fail(err),
        };
    }
    let place = if screen {
        None
    } else {
        match select::choose(runtime, Want::Place, tools) {
            Ok(Chosen::Place(output, place)) => Some((output, place)),
            Ok(_) | Err(shot::ShotError::Cancelled) => return EXIT_CANCELLED,
            Err(err) => return fail(err),
        }
    };
    runtime.block_on(async {
        match record(place, sound, tools).await {
            Ok(()) => 0,
            Err(err) => {
                shot::notify(tools, "Recording failed", &err).await;
                fail(err)
            }
        }
    })
}

async fn record(place: Option<(String, Geometry)>, sound: bool, tools: Tools) -> Result<(), String> {
    let folder = Options::load().recordings.unwrap_or_else(|| home_dir().join("Videos"));
    tokio::fs::create_dir_all(&folder).await.map_err(|e| format!("{}: {e}", folder.display()))?;
    let now = chrono::Local::now().naive_local();
    let file = timestamped_path(&folder, "Recording", "mp4", now, |path| path.exists());

    let mut config = ReplayConfig::new(0);
    config.audio = sound;
    let (output, place) = place.map_or((None, None), |(output, place)| (Some(output), Some(place)));
    config.output = match output {
        Some(output) => Some(output),
        None => {
            let monitors = run("hyprctl", &["-j", "monitors"], TIMEOUT).await;
            let focused = monitors.ok().and_then(|out| focused(&out.stdout));
            focused.or_else(|| Shell::connect().ok()?.outputs().first().map(|o| o.name.clone()))
        }
    };
    let (mut recorder, said) = match start(&config, place, &file).await {
        // The driver decodes only, or there is none for this card.
        Err(err) if config.encoder == Encoder::Auto => {
            tracing::warn!("{err}; without the graphics card then");
            config.encoder = Encoder::Software;
            start(&config, place, &file).await?
        }
        started => started?,
    };
    let sign = pid_file();
    if let (Some(folder), Some(pid)) = (sign.parent(), recorder.id()) {
        let _ = std::fs::create_dir_all(folder);
        std::fs::write(&sign, pid.to_string()).map_err(|e| format!("{}: {e}", sign.display()))?;
    }
    tell_panel().await;
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    shot::notify(tools, "Recording started", &name).await;
    let end = recorder.wait().await;
    let _ = std::fs::remove_file(&sign);
    tell_panel().await;
    if !end.is_ok_and(|end| end.success()) {
        return Err(why(said).await);
    }
    println!("{}", file.display());
    shot::notify(tools, "Recording saved", &file.to_string_lossy()).await;
    Ok(())
}

type Said = tokio::task::JoinHandle<String>;

/// Starts the recorder. An error is one that shows at once.
async fn start(
    config: &ReplayConfig,
    place: Option<Geometry>,
    file: &Path,
) -> Result<(Child, Option<Said>), String> {
    let mut recorder = Command::new(RECORDER)
        .args(arguments(config, place, file))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => format!("`{RECORDER}` is not installed"),
            _ => format!("{RECORDER}: {e}"),
        })?;
    // Read all the time: it would stop when nobody takes what it says.
    let said = recorder.stderr.take().map(|pipe| tokio::spawn(last_lines(pipe)));
    tokio::select! {
        _ = recorder.wait() => {
            let _ = tokio::fs::remove_file(file).await;
            Err(why(said).await)
        }
        () = tokio::time::sleep(Duration::from_millis(700)) => Ok((recorder, said)),
    }
}

/// What the recorder said last.
async fn why(said: Option<Said>) -> String {
    let said = match said {
        Some(said) => said.await.unwrap_or_default(),
        None => String::new(),
    };
    if said.is_empty() { format!("{RECORDER} ended unexpectedly") } else { said }
}

async fn last_lines(pipe: tokio::process::ChildStderr) -> String {
    use tokio::io::{AsyncBufReadExt, BufReader};
    let mut lines = BufReader::new(pipe).lines();
    let mut last = std::collections::VecDeque::new();
    while let Ok(Some(line)) = lines.next_line().await {
        if last.len() == 3 {
            last.pop_front();
        }
        last.push_back(line);
    }
    Vec::from(last).join(" / ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_region_with_an_encoder_that_needs_even_sides() {
        let mut config = ReplayConfig {
            seconds: 0,
            fps: 60,
            encoder: Encoder::Software,
            audio: false,
            vaapi_device: Some("/dev/dri/renderD128".into()),
            nvidia: false,
            output: Some("DP-1".into()),
        };
        let place = Geometry { x: 10, y: 20, w: 301, h: 200 };
        let args = arguments(&config, Some(place), Path::new("/v/a.mp4")).join(" ");
        assert!(args.contains("-o DP-1") && args.contains("-g 10,20 301x200"), "{args}");
        assert!(args.contains("libx264") && args.contains("crop=") && args.ends_with("-f /v/a.mp4"));
        assert!(!args.contains("--audio"));
        config.encoder = Encoder::Auto;
        config.audio = true;
        let args = arguments(&config, None, Path::new("a")).join(" ");
        assert!(!args.contains("crop=") && args.contains("--audio"), "{args}");
    }

    #[test]
    fn only_a_recorder_counts_as_one() {
        let file = std::env::temp_dir().join(format!("koon-recording-{}", std::process::id()));
        std::fs::write(&file, std::process::id().to_string()).unwrap();
        assert_eq!(running(&file), None);
        std::fs::remove_file(&file).unwrap();
        assert_eq!(running(&file), None);
        let monitors = r#"[{"name": "A", "focused": false}, {"name": "B", "focused": true}]"#;
        assert_eq!(focused(monitors).as_deref(), Some("B"));
    }
}
