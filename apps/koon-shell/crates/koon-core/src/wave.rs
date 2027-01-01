//! How loud each pitch is that the computer plays, from `cava`, for the curve
//! behind what plays. It runs only while someone looks at the stream.

use std::path::PathBuf;
use std::process::Stdio;

use futures::{SinkExt, Stream};
use tokio::io::{AsyncBufReadExt, BufReader};

/// The loudest that a value gets.
const MOST: f32 = 1000.0;
const CONFIG: &str = "[general]
framerate = 30
autosens = 1
bars = 50
sleep_timer = 2

[output]
method = raw
raw_target = /dev/stdout
data_format = ascii
ascii_max_range = 1000
channels = mono
mono_option = average

[smoothing]
noise_reduction = 20
";

fn config() -> std::io::Result<PathBuf> {
    let folder = std::env::var_os("XDG_RUNTIME_DIR").map_or_else(std::env::temp_dir, PathBuf::from);
    let file = folder.join("koon-wave.conf");
    std::fs::write(&file, CONFIG)?;
    Ok(file)
}

/// The points from low to high, each from 0 to 1. Ends at once without `cava`.
pub fn stream() -> impl Stream<Item = Vec<f32>> {
    crate::stream::channel(2, async move |mut output| {
        let Ok(Ok(file)) = tokio::task::spawn_blocking(config).await else {
            return;
        };
        let child = tokio::process::Command::new("cava")
            .arg("-p")
            .arg(file)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn();
        let mut child = match child {
            Ok(child) => child,
            Err(err) => {
                log::info!("no waves behind what plays: {err}");
                return;
            }
        };
        let Some(stdout) = child.stdout.take() else {
            return;
        };
        let mut lines = BufReader::new(stdout).lines();
        let mut last = String::new();
        while let Ok(Some(line)) = lines.next_line().await {
            // In silence, every line is the same.
            if line == last {
                continue;
            }
            if output.send(points(&line)).await.is_err() {
                return;
            }
            last = line;
        }
    })
}

fn points(line: &str) -> Vec<f32> {
    let values = line.split(';').filter_map(|v| v.trim().parse::<f32>().ok());
    values.map(|v| (v / MOST).clamp(0.0, 1.0)).collect()
}

/// The area under the points as the commands of a `Path` that is 300 wide and
/// 100 high. Every point is the mean of those around it.
pub fn area(points: &[f32]) -> String {
    use std::fmt::Write;
    const AROUND: usize = 2;
    if points.len() < 2 || points.iter().all(|p| *p <= 0.0) {
        return String::new();
    }
    let mut path = "M 0 100".to_owned();
    for i in 0..points.len() {
        let near = &points[i.saturating_sub(AROUND)..(i + AROUND + 1).min(points.len())];
        let mean = near.iter().sum::<f32>() / near.len() as f32;
        let x = i as f32 * 300.0 / (points.len() - 1) as f32;
        let _ = write!(path, " L {x:.1} {:.1}", 100.0 - mean * 100.0);
    }
    path.push_str(" L 300 100 Z");
    path
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_becomes_a_curve() {
        assert_eq!(points("0;500;1000;1200;\n"), [0.0, 0.5, 1.0, 1.0]);
        assert_eq!(area(&[0.0, 0.0, 0.0]), "", "silence draws nothing");
        assert_eq!(
            area(&[0.0, 0.5, 1.0]),
            "M 0 100 L 0.0 50.0 L 150.0 50.0 L 300.0 50.0 L 300 100 Z"
        );
    }
}
