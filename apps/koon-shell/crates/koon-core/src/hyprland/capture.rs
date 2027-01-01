//! Pictures of windows, also of those on another workspace, by `grim`.

use std::process::Stdio;
use std::time::Duration;

use tokio::process::Command;

use super::ipc::Client;
use crate::pictures::{self, Pixels};

/// A window that doesn't answer has no picture.
const LIMIT: Duration = Duration::from_secs(1);

/// The size in which a window fits into `most`, in logical pixels. It is never
/// enlarged.
pub fn fit(client: &Client, most: (f32, f32)) -> (f32, f32) {
    let [w, h] = client.size.map(|side| (side as f32).max(1.));
    let scale = (most.0 / w).min(most.1 / h).min(1.);
    ((w * scale).round().max(1.), (h * scale).round().max(1.))
}

/// What is in the window now, for [`fit`]'s size on a screen like its own.
/// `radius` is that of the corners, in logical pixels.
pub async fn window(client: &Client, most: (f32, f32), radius: f32) -> Option<Pixels> {
    let id = &client.stable_id;
    if id.is_empty() || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let (width, _) = fit(client, most);
    let factor = width / (client.size[0] as f32).max(1.);
    let grim = Command::new("grim")
        .args(["-T", id, "-t", "ppm", "-s", &format!("{factor:.4}"), "-"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .output();
    let output = tokio::time::timeout(LIMIT, grim).await.ok()?.ok()?;
    let logical = width;
    let picture = move || {
        let (width, height, rgb) = ppm(&output.stdout)?;
        let bytes = rgb
            .as_chunks::<3>()
            .0
            .iter()
            .flat_map(|&[r, g, b]| [r, g, b, 255]);
        let picture = pictures::from_rgba(width, height, bytes.collect())?;
        let radius = radius * width as f32 / logical;
        Some(pictures::rounded(&picture, width, height, radius))
    };
    tokio::task::spawn_blocking(picture).await.ok()?
}

/// Width, height and pixels of a binary PPM with a byte for each colour.
fn ppm(data: &[u8]) -> Option<(u32, u32, &[u8])> {
    let mut rest = data.strip_prefix(b"P6")?;
    let mut number = || {
        let start = rest.iter().position(|b| !b.is_ascii_whitespace())?;
        rest = &rest[start..];
        let end = rest.iter().position(|b| !b.is_ascii_digit())?;
        let (digits, after) = rest.split_at(end);
        rest = after;
        std::str::from_utf8(digits).ok()?.parse::<u32>().ok()
    };
    let (width, height, most) = (number()?, number()?, number()?);
    let pixels = rest.get(1..)?;
    let length = width as usize * height as usize * 3;
    (most == 255 && length > 0 && pixels.len() >= length)
        .then(|| (width, height, &pixels[..length]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_grim_writes() {
        let data = b"P6\n2 1\n255\n\x01\x02\x03\n\x05\x06";
        assert_eq!(ppm(data), Some((2, 1, &b"\x01\x02\x03\n\x05\x06"[..])));
        assert_eq!(ppm(b"P6\n2 1\n255\n\x01"), None);
        assert_eq!(ppm(b"P5\n2 1\n255\n\x01\x02"), None);
        assert_eq!(ppm(b""), None);
    }

    #[test]
    fn windows_keep_their_shape() {
        let client = |size| Client {
            size,
            ..Client::default()
        };
        let most = (300., 200.);
        assert_eq!(fit(&client([1800., 600.]), most), (300., 100.));
        assert_eq!(fit(&client([600., 1000.]), most), (120., 200.));
        assert_eq!(fit(&client([200., 100.]), most), (200., 100.));
        assert_eq!(fit(&client([0., 0.]), most), (1., 1.));
    }
}
