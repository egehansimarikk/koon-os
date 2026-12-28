//! Wayfire's ipc-rules plugin reports window positions, which foreign-toplevel
//! does not. The two protocols number windows independently. Find our layer
//! surface by process and compare rectangles in its output's logical pixels.

use std::collections::HashMap;
use std::io;

use futures::channel::mpsc::Sender;
use futures::{SinkExt, Stream};
use koon_wayland::Rect;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixStream;
use tokio::sync::watch;

#[derive(Deserialize)]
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

#[derive(Deserialize)]
#[serde(rename_all = "kebab-case")]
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

// Wayfire prefixes each JSON message with its byte length in native order.
async fn request(socket: &mut BufReader<UnixStream>, method: &str, data: Value) -> io::Result<()> {
    let bytes = serde_json::to_vec(&json!({"method": method, "data": data}))?;
    socket
        .write_all(&(bytes.len() as u32).to_ne_bytes())
        .await?;
    socket.write_all(&bytes).await
}

async fn receive(socket: &mut BufReader<UnixStream>) -> io::Result<Value> {
    let mut header = [0; 4];
    socket.read_exact(&mut header).await?;
    let size = u32::from_ne_bytes(header) as usize;
    if size > 1 << 20 {
        return Err(io::Error::other("oversized Wayfire message"));
    }
    let mut bytes = vec![0; size];
    socket.read_exact(&mut bytes).await?;
    Ok(serde_json::from_slice(&bytes)?)
}

// Events preceding the reply are already in the snapshot.
async fn snapshot(socket: &mut BufReader<UnixStream>) -> io::Result<Views> {
    request(socket, "window-rules/list-views", json!({})).await?;
    loop {
        let reply = receive(socket).await?;
        if reply.get("event").is_none() {
            let mut views = Views::default();
            for view in serde_json::from_value::<Vec<View>>(reply)? {
                views.update(view, false);
            }
            return Ok(views);
        }
    }
}

/// Report only changes in overlap. A missing card stops the subscription,
/// a missing result lets the caller fall back to foreign-toplevel.
pub fn stream(mut card: watch::Receiver<Option<Rect>>) -> impl Stream<Item = Option<bool>> {
    crate::stream::channel(1, async move |mut output| {
        while card.changed().await.is_ok() {
            if card.borrow().is_none() {
                continue;
            }
            if let Err(err) = follow(&mut card, &mut output).await {
                log::warn!("window positions unavailable (Wayfire ipc and ipc-rules): {err}");
                let _ = output.send(None).await;
            }
        }
    })
}

async fn follow(
    card: &mut watch::Receiver<Option<Rect>>,
    output: &mut Sender<Option<bool>>,
) -> io::Result<()> {
    let path = std::env::var_os("WAYFIRE_SOCKET")
        .ok_or_else(|| io::Error::other("WAYFIRE_SOCKET is unset"))?;
    let mut socket = BufReader::new(UnixStream::connect(path).await?);
    let events = json!({"events": [
        "view-mapped", "view-unmapped", "view-geometry-changed", "view-minimized",
        "view-set-output", "view-workspace-changed", "view-wset-changed",
        "wset-workspace-changed", "output-wset-changed"
    ]});
    // Subscribe before taking the snapshot so that no move can slip through.
    request(&mut socket, "window-rules/events/watch", events).await?;
    if receive(&mut socket).await?["result"] != "ok" {
        return Err(io::Error::other("Wayfire refused the window subscription"));
    }
    let mut views = snapshot(&mut socket).await?;
    let mut last = None;
    loop {
        let Some(area) = *card.borrow() else {
            return Ok(());
        };
        let covered = views.covered(area);
        if last != covered {
            if output.send(covered).await.is_err() {
                return Ok(());
            }
            last = covered;
        }
        // Only select before reading the length. A card change must never
        // interrupt a partially read frame.
        tokio::select! {
            changed = card.changed() => {
                if changed.is_err() || card.borrow().is_none() {
                    return Ok(());
                }
                views = snapshot(&mut socket).await?;
                continue;
            }
            ready = socket.fill_buf() => { ready?; },
        }
        let mut event = receive(&mut socket).await?;
        if let Some(view) = event.get_mut("view") {
            views.update(
                serde_json::from_value(view.take())?,
                event["event"] == "view-unmapped",
            );
        } else {
            // On a workspace switch Wayfire moves the whole set relative to
            // the output. The event itself carries no window positions.
            views = snapshot(&mut socket).await?;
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
