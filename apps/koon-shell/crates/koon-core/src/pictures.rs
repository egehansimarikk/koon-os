//! Pictures in exactly the size they are shown in. Slint's software renderer
//! has no rounded clipping and draws an SVG file anew in every frame, so both
//! are done once here, on any thread.

use std::path::{Path, PathBuf};

use image::imageops::FilterType;
use image::{DynamicImage, RgbaImage};
use slint::{Image, Rgba8Pixel, SharedPixelBuffer};

pub type Pixels = SharedPixelBuffer<Rgba8Pixel>;

/// The picture at `path`, decoded by its content: AccountsService icons have
/// no file extension.
pub fn read(path: &Path) -> Option<DynamicImage> {
    let decode = || {
        let reader = image::ImageReader::open(path)?.with_guessed_format()?;
        reader.decode().map_err(std::io::Error::other)
    };
    match decode() {
        Ok(picture) => Some(picture),
        Err(err) => {
            log::warn!("{}: {err}", path.display());
            None
        }
    }
}

/// Fills `width`×`height` with the middle of the picture.
pub fn cover(picture: &DynamicImage, width: u32, height: u32) -> Pixels {
    // Averages while it shrinks, so a wallpaper needs no slower filter.
    let filled = picture.resize_to_fill(width.max(1), height.max(1), FilterType::Triangle);
    pixels(&filled.into_rgba8())
}

/// [`cover`] with the corners cut off along circles of `radius`; half of the
/// size makes a disc.
pub fn rounded(picture: &DynamicImage, width: u32, height: u32, radius: f32) -> Pixels {
    let mut cut = cover(picture, width, height);
    let (columns, rows) = (width as f32, height as f32);
    let radius = radius.min(columns / 2.0).min(rows / 2.0);
    for (i, pixel) in cut.make_mut_slice().iter_mut().enumerate() {
        let i = i as u32;
        let (x, y) = ((i % width) as f32 + 0.5, (i / width) as f32 + 0.5);
        // From the nearest point of the inner rectangle that has no corners.
        let dx = x - x.clamp(radius, columns - radius);
        let dy = y - y.clamp(radius, rows - radius);
        let inside = (radius - dx.hypot(dy) + 0.5).clamp(0.0, 1.0);
        pixel.a = (f32::from(pixel.a) * inside).round() as u8;
    }
    cut
}

/// The disc with the picture at `path` for an `Avatar` of `size` logical
/// pixels, sharp up to a scale of 2.
pub async fn avatar(path: PathBuf, size: u32) -> Option<Pixels> {
    let size = size * 2;
    let make = move || read(&path).map(|p| rounded(&p, size, size, size as f32 / 2.0));
    tokio::task::spawn_blocking(make).await.ok().flatten()
}

pub fn pixels(picture: &RgbaImage) -> Pixels {
    SharedPixelBuffer::clone_from_slice(picture.as_raw(), picture.width(), picture.height())
}

pub fn image(pixels: Pixels) -> Image {
    Image::from_rgba8(pixels)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_disc_has_no_corners() {
        let red =
            DynamicImage::ImageRgba8(RgbaImage::from_pixel(40, 20, image::Rgba([200, 0, 0, 255])));
        let disc = rounded(&red, 16, 16, 8.0);
        let alpha = |x: usize, y: usize| disc.as_slice()[y * 16 + x].a;
        assert_eq!((disc.width(), disc.height()), (16, 16));
        assert_eq!((alpha(0, 0), alpha(15, 15)), (0, 0));
        assert_eq!((alpha(8, 8), alpha(8, 1)), (255, 255));
        // The edge is smooth.
        assert!((1..255).contains(&alpha(2, 2)), "{}", alpha(2, 2));
    }
}
