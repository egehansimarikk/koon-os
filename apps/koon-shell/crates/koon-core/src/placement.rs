//! Where on a wallpaper there is the least to see, for the clock.

use image::imageops::FilterType;

use crate::impulse::Options;
use crate::pictures::DynamicImage;

/// What the options say about where something on the wallpaper is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Place {
    Quietest,
    Busiest,
    /// Chosen by hand: its top left corner.
    At(f32, f32),
}

impl Place {
    /// Of `widget`, such as `background.widgets.clock`.
    pub fn of(o: &Options, widget: &str) -> Self {
        let at = |axis| o.number(&format!("{widget}.{axis}")) as f32;
        match o.text(&format!("{widget}.placementStrategy")) {
            "leastBusy" => Self::Quietest,
            "mostBusy" => Self::Busiest,
            _ => Self::At(at("x"), at("y")),
        }
    }

    pub fn is_by_hand(self) -> bool {
        matches!(self, Self::At(..))
    }

    /// Where that is on a picture that fills a screen of `size`. Takes a
    /// moment.
    pub fn find(self, picture: &DynamicImage, size: (u32, u32)) -> Spot {
        match self {
            Self::Quietest => find(picture, size, false),
            Self::Busiest => find(picture, size, true),
            Self::At(x, y) => at(picture, size, (x, y)),
        }
    }

    /// The top left corner of something `area` large on a screen of `size`;
    /// in its middle until the wallpaper was looked at.
    pub fn corner(self, spot: Option<Spot>, size: (f32, f32), area: (f32, f32)) -> (f32, f32) {
        let (x, y) = match (self, spot) {
            (Self::At(x, y), _) => (x, y),
            (_, Some(spot)) => (spot.x - area.0 / 2., spot.y - area.1 / 2.),
            (_, None) => ((size.0 - area.0) / 2., (size.1 - area.1) / 2.),
        };
        (
            x.clamp(0., (size.0 - area.0).max(0.)),
            y.clamp(0., (size.1 - area.1).max(0.)),
        )
    }
}

/// A place on the screen in logical pixels, for the middle of something.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spot {
    pub x: f32,
    pub y: f32,
    /// The wallpaper is dark there.
    pub dark: bool,
}

/// The picture is looked at in this fraction of its size on the screen.
const SCALE: u32 = 8;
/// Of what is placed, and what stays free at the edges of the screen.
const SIDE: u32 = 300;
const EDGE: u32 = 200;

/// Sums of everything above and to the left.
struct Sums {
    columns: usize,
    sums: Vec<f64>,
}

impl Sums {
    fn new(values: &[f64], width: usize) -> Self {
        let columns = width + 1;
        let mut sums = vec![0.; columns * (values.len() / width + 1)];
        for (i, value) in values.iter().enumerate() {
            let at = (i / width + 1) * columns + i % width + 1;
            sums[at] = value + sums[at - 1] + sums[at - columns] - sums[at - columns - 1];
        }
        Self { columns, sums }
    }

    fn of(&self, x: usize, y: usize, width: usize, height: usize) -> f64 {
        let at = |x: usize, y: usize| self.sums[y * self.columns + x];
        at(x + width, y + height) - at(x, y + height) - at(x + width, y) + at(x, y)
    }
}

/// What it is like around a place that was chosen by hand.
fn at(picture: &DynamicImage, (width, height): (u32, u32), (x, y): (f32, f32)) -> Spot {
    let (w, h) = ((width / SCALE).max(1), (height / SCALE).max(1));
    let small = picture
        .resize_to_fill(w, h, FilterType::Triangle)
        .into_luma8();
    let from = |at: f32, size: u32| {
        let start = (at.max(0.) as u32).saturating_sub(SIDE / 2) / SCALE;
        start.min(size - 1)
    };
    let (left, top) = (from(x, w), from(y, h));
    let (mut sum, mut count) = (0_u64, 0_u64);
    for py in top..(top + SIDE / SCALE).min(h) {
        for px in left..(left + SIDE / SCALE).min(w) {
            sum += u64::from(small.get_pixel(px, py).0[0]);
            count += 1;
        }
    }
    Spot {
        x,
        y,
        dark: sum < 128 * count.max(1),
    }
}

/// The quietest square of the picture where it fills a screen of `width` ×
/// `height`, or the one where the most happens.
fn find(picture: &DynamicImage, (width, height): (u32, u32), busiest: bool) -> Spot {
    let (w, h) = ((width / SCALE).max(1), (height / SCALE).max(1));
    let small = picture
        .resize_to_fill(w, h, FilterType::Triangle)
        .into_luma8();
    let values: Vec<f64> = small.as_raw().iter().map(|v| f64::from(*v)).collect();
    let squares: Vec<f64> = values.iter().map(|v| v * v).collect();
    let (sums, squares) = (
        Sums::new(&values, w as usize),
        Sums::new(&squares, w as usize),
    );
    // Small screens have less room.
    let room = |size: u32| {
        let side = (SIDE / SCALE).min(size);
        let edge = (EDGE / SCALE).min((size - side) / 2);
        (
            side as usize,
            edge as usize,
            (size - side) as usize - edge as usize,
        )
    };
    let ((sw, left, right), (sh, top, bottom)) = (room(w), room(h));
    let area = (sw * sh) as f64;
    let mut best: Option<(f64, usize, usize, f64)> = None;
    for y in top..=bottom {
        for x in left..=right {
            let mean = sums.of(x, y, sw, sh) / area;
            let spread = squares.of(x, y, sw, sh) / area - mean * mean;
            let better = best.is_none_or(|(so_far, ..)| {
                if busiest {
                    spread > so_far + 1e-6
                } else {
                    spread < so_far - 1e-6
                }
            });
            if better {
                best = Some((spread, x, y, mean));
            }
        }
    }
    let (_, x, y, mean) = best.unwrap_or_default();
    Spot {
        x: (x as f32 + sw as f32 / 2.) * SCALE as f32,
        y: (y as f32 + sh as f32 / 2.) * SCALE as f32,
        dark: mean < 128.,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgb, RgbImage};

    #[test]
    fn finds_the_quiet_and_the_busy_part() {
        // Stripes on the left, a plain dark surface on the right.
        let picture = RgbImage::from_fn(1600, 900, |x, _| {
            let bright = x < 900 && x / 20 % 2 == 0;
            Rgb(if bright { [255; 3] } else { [20; 3] })
        });
        let picture = DynamicImage::ImageRgb8(picture);
        let quiet = find(&picture, (1600, 900), false);
        assert!(quiet.x > 1040. && quiet.dark, "{quiet:?}");
        let busy = find(&picture, (1600, 900), true);
        assert!(busy.x < 900., "{busy:?}");
        assert!(at(&picture, (1600, 900), (1300., 400.)).dark);
        // A screen with hardly any room.
        let tiny = find(&picture, (200, 100), false);
        assert!(tiny.x <= 200. && tiny.y <= 104.);
    }
}
