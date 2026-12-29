//! Hyprland socket2 supplies events. Snapshot all geometry in logical pixels.
use std::collections::HashMap;
use std::io;

use futures::channel::mpsc::Sender;
use futures::{SinkExt, Stream};
use koon_wayland::Rect;
use serde_json::Value;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::net::UnixStream;
use tokio::sync::watch;

struct Geometry {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

impl Geometry {
    fn overlaps(&self, other: &Self) -> bool {
        self.width > 0.0
            && self.height > 0.0
            && self.x < other.x + other.width
            && other.x < self.x + self.width
            && self.y < other.y + other.height
            && other.y < self.y + self.height
    }
}

struct View {
    id: i64,
    pid: i64,
    role: String,
    mapped: bool,
    minimized: bool,
    output_id: i64,
    geometry: Geometry,
}

#[derive(Default)]
struct Views {
    surface: Option<View>,
    windows: HashMap<i64, View>,
}

impl Views {
    fn update(&mut self, view: View, unmapped: bool) {
        let visible = !unmapped && view.mapped && !view.minimized && view.output_id >= 0;
        if view.pid == i64::from(std::process::id()) && view.role == "desktop-environment" {
            self.surface = visible.then_some(view);
        } else if visible && view.role == "toplevel" {
            self.windows.insert(view.id, view);
        } else {
            self.windows.remove(&view.id);
        }
    }

    fn covered(&self, card: Rect) -> Option<bool> {
        let surface = self.surface.as_ref()?;
        let area = Geometry {
            x: surface.geometry.x + f64::from(card.x),
            y: surface.geometry.y + f64::from(card.y),
            width: f64::from(card.width),
            height: f64::from(card.height),
        };
        Some(
            self.windows
                .values()
                .any(|w| w.output_id == surface.output_id && w.geometry.overlaps(&area)),
        )
    }
}

async fn query(name: &str) -> io::Result<Value> {
    let result = tokio::process::Command::new("hyprctl")
        .args(["-j", name])
        .output()
        .await?;
    if !result.status.success() {
        return Err(io::Error::other("hyprctl failed"));
    }
    Ok(serde_json::from_slice(&result.stdout)?)
}

fn snapshot(layers: &Value, monitors: &Value, clients: &Value) -> Views {
    let mut views = Views::default();
    for mon in monitors.as_array().into_iter().flatten() {
        let Some(name) = mon["name"].as_str() else {
            continue;
        };
        let Some(output_id) = mon["id"].as_i64() else {
            continue;
        };
        let Some(levels) = layers[name]["levels"].as_object() else {
            continue;
        };
        for layer in levels.values().filter_map(Value::as_array).flatten() {
            if layer["namespace"] != "koon-dock" || layer["pid"] != std::process::id() {
                continue;
            }
            views.update(
                View {
                    id: 0,
                    pid: std::process::id().into(),
                    role: "desktop-environment".into(),
                    mapped: true,
                    minimized: false,
                    output_id,
                    geometry: Geometry {
                        // Layer positions are output-local. Clients use global coordinates.
                        x: layer["x"].as_f64().unwrap_or_default()
                            + mon["x"].as_f64().unwrap_or_default(),
                        y: layer["y"].as_f64().unwrap_or_default()
                            + mon["y"].as_f64().unwrap_or_default(),
                        width: 0.,
                        height: 0.,
                    },
                },
                false,
            );
        }
        for (id, c) in clients.as_array().into_iter().flatten().enumerate() {
            if c["monitor"] != output_id || c["hidden"] == true || c["mapped"] != true {
                continue;
            }
            let ws = &c["workspace"]["id"];
            if c["pinned"] != true
                && ws != &mon["activeWorkspace"]["id"]
                && ws != &mon["specialWorkspace"]["id"]
            {
                continue;
            }
            views.update(
                View {
                    id: id as i64,
                    pid: 0,
                    role: "toplevel".into(),
                    mapped: true,
                    minimized: false,
                    output_id,
                    geometry: Geometry {
                        x: c["at"][0].as_f64().unwrap_or_default(),
                        y: c["at"][1].as_f64().unwrap_or_default(),
                        width: c["size"][0].as_f64().unwrap_or_default(),
                        height: c["size"][1].as_f64().unwrap_or_default(),
                    },
                },
                false,
            );
        }
    }
    views
}

pub fn stream(mut card: watch::Receiver<Option<Rect>>) -> impl Stream<Item = Option<bool>> {
    crate::stream::channel(1, async move |mut output| {
        while card.changed().await.is_ok() {
            if card.borrow().is_none() {
                continue;
            }
            if let Err(err) = follow(&mut card, &mut output).await {
                log::warn!("window positions unavailable (Hyprland IPC): {err}");
                let _ = output.send(None).await;
            }
        }
    })
}

async fn follow(
    card: &mut watch::Receiver<Option<Rect>>,
    output: &mut Sender<Option<bool>>,
) -> io::Result<()> {
    let var = |name| std::env::var(name).map_err(io::Error::other);
    let path = format!(
        "{}/hypr/{}/.socket2.sock",
        var("XDG_RUNTIME_DIR")?,
        var("HYPRLAND_INSTANCE_SIGNATURE")?
    );
    let mut lines = BufReader::new(UnixStream::connect(path).await?).lines();
    let mut last = None;
    loop {
        let Some(area) = *card.borrow() else {
            return Ok(());
        };
        let (layers, monitors, clients) =
            tokio::try_join!(query("layers"), query("monitors"), query("clients"))?;
        let covered = snapshot(&layers, &monitors, &clients).covered(area);
        if last != covered {
            if output.send(covered).await.is_err() {
                return Ok(());
            }
            last = covered;
        }
        loop {
            tokio::select! {
                changed = card.changed() => {
                    if changed.is_err() { return Ok(()) }
                    break;
                },
                line = lines.next_line() => {
                    let Some(line) = line? else { return Ok(()) };
                    let event = line.split_once(">>").map(|p| p.0);
                    if matches!(event, Some("openwindow" | "closewindow" | "movewindow"
                        | "workspace" | "fullscreen" | "changefloatingmode" | "focusedmon"
                        | "monitoradded" | "monitorremoved" | "activespecial" | "activewindowv2"
                        | "minimized" | "custom" | "openlayer" | "configreloaded")) {
                        break;
                    }
                },
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // In a 1280 x 720 output the card occupies [440, 840) x [648, 712).
    const CARD: Rect = Rect {
        x: 123,
        y: 116,
        width: 400,
        height: 64,
    };

    #[test]
    fn only_the_visible_workspace_covers_the_hyprland_layer() {
        use serde_json::json;
        let layers = json!({"DP-1":{"levels":{"2":[{"namespace":"koon-dock","pid":std::process::id(),"x":317,"y":532}]}}});
        let monitors = json!([{"id":1,"name":"DP-1","x":1280,"activeWorkspace":{"id":3},"specialWorkspace":{"id":0}}]);
        let mut clients = json!([{"monitor":1,"mapped":true,"at":[1780,549],"size":[160,100],"workspace":{"id":2}}]);
        assert_eq!(
            snapshot(&layers, &monitors, &clients).covered(CARD),
            Some(false)
        );
        clients[0]["workspace"]["id"] = json!(3);
        assert_eq!(
            snapshot(&layers, &monitors, &clients).covered(CARD),
            Some(true)
        );
        clients[0]["hidden"] = json!(true);
        assert_eq!(
            snapshot(&layers, &monitors, &clients).covered(CARD),
            Some(false)
        );
    }

    fn window(id: i64, x: f64, y: f64, width: f64, height: f64) -> View {
        View {
            id,
            pid: 1,
            role: "toplevel".into(),
            mapped: true,
            minimized: false,
            output_id: 1,
            geometry: Geometry {
                x,
                y,
                width,
                height,
            },
        }
    }

    fn desktop() -> Views {
        let mut views = Views::default();
        let mut dock = window(3, 317.0, 532.0, 646.0, 188.0);
        dock.pid = std::process::id().into();
        dock.role = "desktop-environment".into();
        views.update(dock, false);
        views
    }

    #[test]
    fn a_small_window_dragged_one_pixel_onto_the_card() {
        let mut views = desktop();
        for (y, covered) in [(548.0, false), (549.0, true), (530.0, false)] {
            views.update(window(1, 500.0, y, 160.0, 100.0), false);
            assert_eq!(views.covered(CARD), Some(covered));
        }
    }

    #[test]
    fn either_tile_covers_the_card_until_both_are_gone() {
        let mut views = desktop();
        let tile = |id| window(id, if id == 1 { 0.0 } else { 640.0 }, 0.0, 640.0, 720.0);
        views.update(tile(1), false);
        views.update(tile(2), false);
        assert_eq!(views.covered(CARD), Some(true));
        views.update(tile(1), true);
        assert_eq!(views.covered(CARD), Some(true));
        views.update(
            View {
                minimized: true,
                ..tile(2)
            },
            false,
        );
        assert_eq!(views.covered(CARD), Some(false));
    }

    #[test]
    fn transparent_room_and_touching_edges_do_not_count() {
        let mut views = desktop();
        for (x, y) in [
            (340.0, 640.0),
            (840.0, 645.0),
            (500.0, 548.0),
            (500.0, 712.0),
        ] {
            views.update(window(1, x, y, 100.0, 100.0), false);
            assert_eq!(views.covered(CARD), Some(false));
        }
    }

    #[test]
    fn only_visible_windows_on_the_same_output_count() {
        let mut views = desktop();
        let full = || window(1, 0.0, 0.0, 1280.0, 720.0);
        views.update(full(), false);
        assert_eq!(views.covered(CARD), Some(true));
        for other in [
            View {
                output_id: 2,
                ..full()
            },
            View {
                mapped: false,
                ..full()
            },
            View {
                role: "desktop-environment".into(),
                pid: -1,
                ..full()
            },
            window(1, -1280.0, 0.0, 1280.0, 720.0),
        ] {
            views.update(other, false);
            assert_eq!(views.covered(CARD), Some(false));
        }
    }
}
