//! Decoding of icons and screenshots, off the UI thread.
//!
//! The pixels are decoded into a [`SharedPixelBuffer`], which can cross
//! threads; the window turns it into a `slint::Image`. A file that is not an
//! image, or one of a format that is not built in (SVG, for one), gives
//! `None`, and the window shows the app's initial instead.

use std::io::Cursor;

use image::{ImageReader, Limits};
use slint::{Rgba8Pixel, SharedPixelBuffer};
use tokio::sync::Semaphore;

use crate::cache::Cache;

/// The widest side, in pixels, an icon is kept at.
pub const ICON_SIDE: u32 = 192;
/// The widest side of a screenshot.
pub const SHOT_SIDE: u32 = 960;
/// An image larger than this in either direction is refused.
const MAX_DIMENSION: u32 = 8192;

/// At most this many images are fetched at once, so a page of 48 cards does
/// not start 48 processes.
const FETCHES_AT_ONCE: usize = 6;

fn permits() -> &'static Semaphore {
    static PERMITS: std::sync::OnceLock<Semaphore> = std::sync::OnceLock::new();
    PERMITS.get_or_init(|| Semaphore::new(FETCHES_AT_ONCE))
}

/// Decodes `bytes` into pixels no wider or taller than `max_side`.
pub fn decode(bytes: &[u8], max_side: u32) -> Option<SharedPixelBuffer<Rgba8Pixel>> {
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_DIMENSION);
    limits.max_image_height = Some(MAX_DIMENSION);
    limits.max_alloc = Some(256 * 1024 * 1024);
    let mut reader = ImageReader::new(Cursor::new(bytes)).with_guessed_format().ok()?;
    reader.limits(limits);
    let mut decoded = reader.decode().ok()?;
    if decoded.width().max(decoded.height()) > max_side {
        decoded = decoded.thumbnail(max_side, max_side);
    }
    let rgba = decoded.to_rgba8();
    Some(SharedPixelBuffer::clone_from_slice(rgba.as_raw(), rgba.width(), rgba.height()))
}

/// Fetches (or reads from the cache) and decodes the image at `url`.
pub async fn load(cache: &Cache, url: &str, max_side: u32) -> Option<SharedPixelBuffer<Rgba8Pixel>> {
    // The logos of the built-in Kōon apps are inside the program.
    if let Some(bytes) = crate::builtin::bundled_icon(url) {
        return tokio::task::spawn_blocking(move || decode(bytes, max_side)).await.ok().flatten();
    }
    let _permit = permits().acquire().await.ok()?;
    let bytes = match cache.image(url).await {
        Ok(bytes) => bytes,
        Err(err) => {
            tracing::debug!("no image from {url}: {err}");
            return None;
        }
    };
    tokio::task::spawn_blocking(move || decode(&bytes, max_side)).await.ok().flatten()
}

/// The icon of an installed Flatpak, from the folders Flatpak exports to.
pub async fn load_local_icon(id: &str) -> Option<SharedPixelBuffer<Rgba8Pixel>> {
    if !crate::flatpak::is_valid_app_id(id) {
        return None;
    }
    let roots = [
        koon_sys::data_dir().join("flatpak/exports/share/icons/hicolor"),
        std::path::PathBuf::from("/var/lib/flatpak/exports/share/icons/hicolor"),
    ];
    for root in roots {
        for size in ["128x128", "256x256", "64x64", "512x512", "48x48"] {
            let path = root.join(size).join("apps").join(format!("{id}.png"));
            if let Ok(bytes) = tokio::fs::read(&path).await {
                return tokio::task::spawn_blocking(move || decode(&bytes, ICON_SIDE)).await.ok().flatten();
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use image::ImageFormat;

    use super::*;

    fn png(width: u32, height: u32) -> Vec<u8> {
        let mut out = Vec::new();
        let image = image::RgbaImage::from_pixel(width, height, image::Rgba([200, 30, 30, 255]));
        image.write_to(&mut Cursor::new(&mut out), ImageFormat::Png).expect("encodes");
        out
    }

    #[test]
    fn a_png_decodes() {
        let buffer = decode(&png(16, 8), ICON_SIDE).expect("decodes");
        assert_eq!((buffer.width(), buffer.height()), (16, 8));
        assert_eq!(buffer.as_slice()[0], Rgba8Pixel { r: 200, g: 30, b: 30, a: 255 });
    }

    #[test]
    fn large_images_are_scaled_down_keeping_their_shape() {
        let buffer = decode(&png(400, 200), 100).expect("decodes");
        assert_eq!((buffer.width(), buffer.height()), (100, 50));
    }

    #[test]
    fn garbage_and_unsupported_formats_give_nothing() {
        assert!(decode(b"not an image", ICON_SIDE).is_none());
        assert!(decode(b"", ICON_SIDE).is_none());
        assert!(decode(b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>", ICON_SIDE).is_none());
        // A PNG cut short.
        let mut cut = png(32, 32);
        cut.truncate(40);
        assert!(decode(&cut, ICON_SIDE).is_none());
    }

    #[tokio::test]
    async fn local_icons_of_bad_ids_are_not_looked_up() {
        assert!(load_local_icon("../../etc/passwd").await.is_none());
        assert!(load_local_icon("org.example.Missing").await.is_none());
    }
}
