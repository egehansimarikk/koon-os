//! Pictures in exactly the size they are shown in. Slint's software renderer
//! has no rounded clipping and draws an SVG file anew in every frame, so both
//! are done once here, on any thread.

use std::cell::RefCell;
use std::path::{Path, PathBuf};

use i_slint_core::graphics::{IntSize, image_to_rgba8_with_target_size};
pub use image::DynamicImage;
use image::RgbaImage;
use image::imageops::{self, FilterType};
use slint::{Image, Rgb8Pixel, Rgba8Pixel, SharedPixelBuffer};

use crate::icons;

pub type Pixels = SharedPixelBuffer<Rgba8Pixel>;
/// Without transparency, for pictures that fill a screen.
pub type Opaque = SharedPixelBuffer<Rgb8Pixel>;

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

fn filled(picture: &DynamicImage, width: u32, height: u32) -> DynamicImage {
    // Averages while it shrinks, so a wallpaper needs no slower filter.
    picture.resize_to_fill(width.max(1), height.max(1), FilterType::Triangle)
}

/// Fills `width`×`height` with the middle of the picture.
pub fn cover(picture: &DynamicImage, width: u32, height: u32) -> Pixels {
    pixels(&filled(picture, width, height).into_rgba8())
}

/// [`cover`] for a picture behind everything else.
pub fn opaque(picture: &DynamicImage, width: u32, height: u32) -> Opaque {
    let picture = filled(picture, width, height).into_rgb8();
    SharedPixelBuffer::clone_from_slice(picture.as_raw(), picture.width(), picture.height())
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

/// A picture from rows of RGBA bytes without gaps.
pub fn from_rgba(width: u32, height: u32, bytes: Vec<u8>) -> Option<DynamicImage> {
    RgbaImage::from_raw(width, height, bytes).map(DynamicImage::ImageRgba8)
}

pub fn pixels(picture: &RgbaImage) -> Pixels {
    SharedPixelBuffer::clone_from_slice(picture.as_raw(), picture.width(), picture.height())
}

pub fn image(pixels: Pixels) -> Image {
    Image::from_rgba8(pixels)
}

/// The icon of an application (`Icon=` of its desktop entry: a name in the
/// icon theme, or a file) as a square of `size` pixels. Reads files and may
/// draw an SVG file, so not on the thread of the windows.
pub fn icon(name: &str, size: u32) -> Option<Pixels> {
    icon_file(
        &icons::lookup(name, size.min(u32::from(u16::MAX)) as u16)?,
        size,
    )
}

/// [`icon`] from a file that is known.
pub fn icon_file(path: &Path, size: u32) -> Option<Pixels> {
    let size = size.max(1);
    let picture = if path.extension().is_some_and(|e| e == "svg" || e == "svgz") {
        let svg = Image::load_from_svg_data(&std::fs::read(path).ok()?).ok()?;
        let drawn = image_to_rgba8_with_target_size(&svg, IntSize::new(size, size))?;
        RgbaImage::from_raw(drawn.width(), drawn.height(), drawn.as_bytes().to_vec())?
    } else {
        read(path)?.into_rgba8()
    };
    Some(square(&DynamicImage::ImageRgba8(picture), size))
}

/// `picture` in the middle of a square of `size` pixels.
pub fn square(picture: &DynamicImage, size: u32) -> Pixels {
    pixels(&fitted(&premultiplied(picture.to_rgba8()), size, false))
}

/// `picture` in the middle of a square of `size` pixels, as large as it fits.
fn fitted(picture: &RgbaImage, size: u32, premultiplied: bool) -> RgbaImage {
    let (width, height) = picture.dimensions();
    let scale = f64::from(size) / f64::from(width.max(height).max(1));
    let side = |length: u32| ((f64::from(length) * scale).round() as u32).clamp(1, size);
    let (width, height) = (side(width), side(height));
    let mut square = RgbaImage::new(size, size);
    let (x, y) = ((size - width) / 2, (size - height) / 2);
    if picture.dimensions() == (width, height) {
        imageops::replace(&mut square, picture, x.into(), y.into());
    } else {
        // Averages while it shrinks.
        let scaled = imageops::resize(picture, width, height, FilterType::Triangle);
        imageops::replace(&mut square, &scaled, x.into(), y.into());
    }
    if !premultiplied {
        for pixel in square.pixels_mut() {
            let [r, g, b, a] = pixel.0.map(u32::from);
            let color = |c: u32| ((c * 255 + a / 2) / a.max(1)).min(255) as u8;
            pixel.0 = [color(r), color(g), color(b), a as u8];
        }
    }
    square
}

/// The colour of clear pixels must not bleed into their neighbours when a
/// picture is scaled.
fn premultiplied(mut picture: RgbaImage) -> RgbaImage {
    for pixel in picture.pixels_mut() {
        let [r, g, b, a] = pixel.0.map(u32::from);
        let color = |c: u32| ((c * a + 127) / 255) as u8;
        pixel.0 = [color(r), color(g), color(b), a as u8];
    }
    picture
}

/// A square picture that is shown in different sizes, each of which is made
/// once.
pub struct Scalable {
    source: RgbaImage,
    made: RefCell<Vec<(u32, Image)>>,
}

impl Scalable {
    pub fn new(source: &Pixels) -> Self {
        let bytes = source.as_bytes().to_vec();
        let source = RgbaImage::from_raw(source.width(), source.height(), bytes);
        Self {
            source: premultiplied(source.unwrap_or_default()),
            made: RefCell::default(),
        }
    }

    /// The picture for a square of `size` logical pixels.
    pub fn at(&self, size: f32, scale: f32) -> Image {
        let size = ((size * scale).round() as u32).max(1);
        let mut made = self.made.borrow_mut();
        if let Some((_, image)) = made.iter().find(|(s, _)| *s == size) {
            return image.clone();
        }
        let image = Image::from_rgba8_premultiplied(pixels(&fitted(&self.source, size, true)));
        made.push((size, image.clone()));
        image
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icons_are_square_and_keep_their_colour() {
        let folder = std::env::temp_dir().join(format!("koon-icon-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let svg = folder.join("wide.svg");
        let wide = r##"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="10">
            <rect width="20" height="10" fill="#0000c8"/></svg>"##;
        std::fs::write(&svg, wide).unwrap();
        // Clear pixels are black here, but must not darken the edge.
        let png = folder.join("dot.png");
        let red = |x: u32, _| image::Rgba(if x < 32 { [200, 0, 0, 255] } else { [0; 4] });
        RgbaImage::from_fn(64, 64, red).save(&png).unwrap();

        let blue = icon_file(&svg, 40).unwrap();
        let at = |p: &Pixels, x: u32, y: u32| p.as_slice()[(y * p.width() + x) as usize];
        assert_eq!((blue.width(), blue.height()), (40, 40));
        assert_eq!(at(&blue, 20, 20), Rgba8Pixel::new(0, 0, 200, 255));
        assert_eq!(at(&blue, 20, 2).a, 0, "a wide icon is centred");

        let dot = icon_file(&png, 9).unwrap();
        let edge = at(&dot, 4, 4);
        assert!((1..255).contains(&edge.a) && edge.r > 190, "{edge:?}");
        assert!(icon_file(&folder.join("missing.png"), 16).is_none());

        let sized = Scalable::new(&blue);
        let small = sized.at(10.0, 1.5);
        assert_eq!((small.size().width, small.size().height), (15, 15));
        assert_eq!(small, sized.at(15.0, 1.0), "made once");
        std::fs::remove_dir_all(&folder).unwrap();
    }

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
