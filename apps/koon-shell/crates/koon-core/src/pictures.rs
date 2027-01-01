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

/// The same picture with fewer pixels.
pub fn smaller(picture: &Pixels, width: u32, height: u32) -> Pixels {
    let bytes = picture.as_bytes().to_vec();
    match RgbaImage::from_raw(picture.width(), picture.height(), bytes) {
        Some(picture) => cover(&picture.into(), width, height),
        None => picture.clone(),
    }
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
    for (i, pixel) in cut.make_mut_slice().iter_mut().enumerate() {
        let i = i as u32;
        let inside = inside((i % width, i / width), (width, height), radius);
        pixel.a = (f32::from(pixel.a) * inside).round() as u8;
    }
    cut
}

/// The picture as colours without shapes, `width`×`height` pixels, with round
/// corners: for what lies behind text.
pub fn backdrop(picture: &Pixels, width: u32, height: u32, radius: f32) -> Option<Pixels> {
    let bytes = picture.as_bytes().to_vec();
    let picture = from_rgba(picture.width(), picture.height(), bytes)?;
    // As small as this, a blur costs nothing and enlarging does the rest.
    let small = filled(&picture, width / 12, height / 12).blur(1.6);
    let large = small.resize_exact(width.max(1), height.max(1), FilterType::CatmullRom);
    Some(rounded(&large, width, height, radius))
}

/// The picture out of focus where it fills `width`×`height` pixels, `zoom`
/// times larger than that needs. `radius` is how far its colours run, on a
/// screen of 1080 lines.
pub fn blurred(
    picture: &DynamicImage,
    (width, height): (u32, u32),
    radius: f32,
    zoom: f32,
) -> Opaque {
    // A colour is hardly seen beyond three deviations.
    let deviation = radius.max(0.) / 3.3 * height as f32 / 1080.;
    // A small picture takes no time, and enlarging it smooths it further.
    let step = (deviation / 2.).max(1.);
    let small = |length: u32| (length as f32 / step).ceil() as u32;
    let (w, h) = (picture.width(), picture.height());
    let part = |length: u32| ((length as f32 / zoom.max(1.)) as u32).max(1);
    let middle = picture.crop_imm((w - part(w)) / 2, (h - part(h)) / 2, part(w), part(h));
    let mut blurred = filled(&middle, small(width), small(height));
    if deviation > 0.3 {
        blurred = blurred.blur(deviation / step);
    }
    let large = blurred.resize_exact(width.max(1), height.max(1), FilterType::CatmullRom);
    let large = large.into_rgb8();
    SharedPixelBuffer::clone_from_slice(large.as_raw(), large.width(), large.height())
}

/// How much of a pixel is left when the corners of a picture are cut off.
fn inside((x, y): (u32, u32), (width, height): (u32, u32), radius: f32) -> f32 {
    let (columns, rows) = (width as f32, height as f32);
    let radius = radius.min(columns / 2.0).min(rows / 2.0);
    let (x, y) = (x as f32 + 0.5, y as f32 + 0.5);
    // From the nearest point of the inner rectangle that has no corners.
    let dx = x - x.clamp(radius, columns - radius);
    let dy = y - y.clamp(radius, rows - radius);
    (radius - dx.hypot(dy) + 0.5).clamp(0.0, 1.0)
}

/// The square in the middle of a picture, at most `most` pixels wide. Never
/// enlarged. Its colours are premultiplied.
pub fn middle(picture: &DynamicImage, most: u32) -> Option<Pixels> {
    let (width, height) = (picture.width(), picture.height());
    let side = width.min(height);
    if side == 0 {
        return None;
    }
    let square = picture.crop_imm((width - side) / 2, (height - side) / 2, side, side);
    let square = premultiplied(square.into_rgba8());
    Some(pixels(&if side > most {
        shrunk(&square, most.max(1))
    } else {
        square
    }))
}

/// A premultiplied square with sides of `side` pixels, as sharp as it gets.
fn shrunk(square: &RgbaImage, side: u32) -> RgbaImage {
    let mut small = imageops::resize(square, side, side, FilterType::Lanczos3);
    // The filter overshoots at hard edges.
    for pixel in small.pixels_mut() {
        let [r, g, b, a] = pixel.0;
        pixel.0 = [r.min(a), g.min(a), b.min(a), a];
    }
    small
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

/// The icons of programs with these names, in `size` pixels, a few at a time.
/// Those that are not there are left out.
pub fn read_icons(
    names: Vec<String>,
    size: u32,
) -> impl futures::Stream<Item = Vec<(String, Pixels)>> + Send + 'static {
    use futures::SinkExt;
    const AT_ONCE: usize = 12;
    crate::stream::channel(2, async move |mut output| {
        for names in names.chunks(AT_ONCE) {
            let names = names.to_vec();
            let read = move || {
                let icons = names.into_iter().filter_map(|name| {
                    let icon = icon(&name, size)?;
                    Some((name, icon))
                });
                icons.collect::<Vec<_>>()
            };
            let icons = tokio::task::spawn_blocking(read).await.unwrap_or_default();
            if output.send(icons).await.is_err() {
                return;
            }
        }
    })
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

/// An icon in its own colours, or in few that fit what is around it.
pub struct Tinted {
    source: Pixels,
    plain: Scalable,
    toned: RefCell<Option<(slint::Color, Scalable)>>,
}

impl Tinted {
    pub fn new(source: &Pixels) -> Self {
        Self {
            source: source.clone(),
            plain: Scalable::new(source),
            toned: RefCell::default(),
        }
    }

    /// The picture for a square of `size` logical pixels: nearly grey and with
    /// a hint of `ink`, if there is one.
    pub fn at(&self, size: f32, scale: f32, ink: Option<slint::Color>) -> Image {
        let Some(ink) = ink else {
            return self.plain.at(size, scale);
        };
        let known = self.toned.take().filter(|(color, _)| *color == ink);
        let toned = known.unwrap_or_else(|| {
            let mut picture = self.source.clone();
            for pixel in picture.make_mut_slice() {
                *pixel = tone(*pixel, ink);
            }
            (ink, Scalable::new(&picture))
        });
        let image = toned.1.at(size, scale);
        self.toned.replace(Some(toned));
        image
    }
}

/// Four fifths of the colour go, and a tenth of `ink` comes.
fn tone(pixel: slint::Rgba8Pixel, ink: slint::Color) -> slint::Rgba8Pixel {
    let [r, g, b] = [pixel.r, pixel.g, pixel.b].map(f32::from);
    let grey = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    let mix = |own: f32, ink: u8| ((own * 0.2 + grey * 0.8) * 0.9 + f32::from(ink) * 0.1).round();
    slint::Rgba8Pixel {
        r: mix(r, ink.red()) as u8,
        g: mix(g, ink.green()) as u8,
        b: mix(b, ink.blue()) as u8,
        a: pixel.a,
    }
}

/// A square picture with round corners (a cover) that is shown in one size, on
/// outputs of any scale. Scaled once from the best there is to exactly the
/// pixels it covers, and never enlarged: a smaller one stays small.
pub struct Cover {
    source: RgbaImage,
    size: f32,
    radius: f32,
    made: RefCell<Vec<(u32, Image)>>,
}

impl Cover {
    /// From a [`middle`], for `size` logical pixels.
    pub fn new(source: &Pixels, size: f32, radius: f32) -> Self {
        let bytes = source.as_bytes().to_vec();
        let source = RgbaImage::from_raw(source.width(), source.height(), bytes);
        Self {
            source: source.unwrap_or_default(),
            size,
            radius,
            made: RefCell::default(),
        }
    }

    /// The picture, one of its pixels for each of the output's, and its size
    /// in logical pixels.
    pub fn at(&self, scale: f32) -> (Image, f32) {
        let target = ((self.size * scale).round() as u32).max(1);
        let mut side = target.min(self.source.width());
        // With the same space on both sides, it is between no two pixels.
        side -= (target - side) % 2;
        if side == 0 {
            return Default::default();
        }
        let logical = if side == target {
            self.size
        } else {
            side as f32 / scale
        };
        let mut made = self.made.borrow_mut();
        if let Some((_, image)) = made.iter().find(|(s, _)| *s == side) {
            return (image.clone(), logical);
        }
        let mut picture = if side < target {
            imageops::crop_imm(&self.source, 0, 0, side, side).to_image()
        } else if side < self.source.width() {
            shrunk(&self.source, side)
        } else {
            self.source.clone()
        };
        let radius = self.radius * side as f32 / self.size;
        for (x, y, pixel) in picture.enumerate_pixels_mut() {
            let inside = inside((x, y), (side, side), radius);
            pixel.0 = pixel.0.map(|c| (f32::from(c) * inside).round() as u8);
        }
        let image = Image::from_rgba8_premultiplied(pixels(&picture));
        made.push((side, image.clone()));
        (image, logical)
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
    fn a_wide_cover_is_cropped_and_not_squeezed() {
        // 16:9, with a green square in the middle of red.
        let video = |x: u32, _| {
            image::Rgba(if (280..1000).contains(&x) {
                [0, 200, 0, 255]
            } else {
                [200, 0, 0, 255]
            })
        };
        let video = DynamicImage::ImageRgba8(RgbaImage::from_fn(1280, 720, video));
        let square = middle(&video, 312).unwrap();
        assert_eq!((square.width(), square.height()), (312, 312));
        let green = Rgba8Pixel::new(0, 200, 0, 255);
        assert!(
            square.as_slice().iter().all(|p| *p == green),
            "red is cut off"
        );
        let tall = middle(&video.rotate90(), 312).unwrap();
        assert!(tall.as_slice().iter().all(|p| *p == green));
        assert!(middle(&DynamicImage::new_rgba8(0, 9), 312).is_none());
    }

    #[test]
    fn a_cover_has_a_pixel_for_each_of_the_output() {
        let lines = |x: u32, _| {
            image::Rgba(if x.is_multiple_of(2) {
                [255; 4]
            } else {
                [0, 0, 0, 255]
            })
        };
        let cover = |side: u32| {
            let picture = DynamicImage::ImageRgba8(RgbaImage::from_fn(side, side, lines));
            Cover::new(&middle(&picture, 312).unwrap(), 52.0, 8.0)
        };
        let large = cover(640);
        for (scale, side) in [
            (1.0, 52),
            (1.25, 65),
            (1.5, 78),
            (1.75, 91),
            (2.0, 104),
            (3.0, 156),
        ] {
            let (image, logical) = large.at(scale);
            assert_eq!((image.size().width, image.size().height), (side, side));
            assert_eq!(logical, 52.0);
            let bytes = image.to_rgba8_premultiplied().unwrap();
            let at = |x: u32, y: u32| bytes.as_slice()[(y * side + x) as usize];
            assert_eq!(
                (at(0, 0).a, at(side - 1, side - 1).a),
                (0, 0),
                "round corners"
            );
            assert_eq!((at(side / 2, 0).a, at(side / 2, side / 2).a), (255, 255));
            assert!(bytes.as_slice().iter().all(|p| p.r <= p.a));
        }
        assert_eq!(large.at(1.5).0, large.at(1.5).0, "made once");

        // A small one keeps its own pixels.
        let small = cover(64);
        let (image, logical) = small.at(2.0);
        assert_eq!((image.size().width, logical), (64, 32.0));
        let bytes = image.to_rgba8_premultiplied().unwrap();
        let row: Vec<u8> = bytes.as_slice()[64 * 32..][..4]
            .iter()
            .map(|p| p.r)
            .collect();
        assert_eq!(row, [255, 0, 255, 0]);
        assert_eq!(small.at(1.0).0.size().width, 52);
        // 33 of 52 pixels would be half a pixel off.
        assert_eq!(cover(33).at(1.0).0.size().width, 32);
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
