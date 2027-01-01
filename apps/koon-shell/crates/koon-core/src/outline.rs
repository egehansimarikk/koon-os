//! Text as the outlines of its letters, for a `Path`: Slint can neither turn
//! text nor set the axes of a variable font.

use std::fmt::Write;
use std::sync::Arc;

use skrifa::instance::{Location, Size};
use skrifa::outline::{DrawSettings, OutlinePen};
use skrifa::{FontRef, MetadataProvider};

/// A font file, and how it is set.
#[derive(Clone)]
pub struct Face {
    data: Arc<Vec<u8>>,
    index: u32,
    location: Location,
}

/// What is asked of a font. Those with the axes follow it exactly; of the
/// others, fontconfig chooses the closest file.
#[derive(Debug, Clone, PartialEq)]
pub struct Wish {
    pub family: String,
    /// 100 to 1000, 400 is normal.
    pub weight: f32,
    /// In percent.
    pub width: f32,
    /// 0 to 100, how round the ends of the strokes are.
    pub roundness: f32,
}

impl Wish {
    pub fn new(family: &str, weight: f32) -> Self {
        Self {
            family: family.into(),
            weight,
            width: 100.,
            roundness: 0.,
        }
    }
}

/// fontconfig's names for weights are its own scale.
fn fontconfig_weight(weight: f32) -> u32 {
    const SCALE: [(f32, f32); 10] = [
        (100., 0.),
        (200., 40.),
        (300., 50.),
        (400., 80.),
        (500., 100.),
        (600., 180.),
        (700., 200.),
        (800., 205.),
        (900., 210.),
        (1000., 215.),
    ];
    let weight = weight.clamp(100., 1000.);
    let above = SCALE
        .iter()
        .position(|(w, _)| *w >= weight)
        .unwrap_or(9)
        .max(1);
    let ((low, a), (high, b)) = (SCALE[above - 1], SCALE[above]);
    (a + (b - a) * (weight - low) / (high - low)).round() as u32
}

impl Face {
    /// Asks fontconfig and reads a file, so not on the thread of the windows.
    pub fn load(wish: &Wish) -> Option<Self> {
        // `:` and `-` mean something in a pattern.
        let family: String = wish
            .family
            .chars()
            .flat_map(|c| {
                let special = matches!(c, ':' | '-' | ',' | '\\');
                special.then_some('\\').into_iter().chain([c])
            })
            .collect();
        let pattern = format!("{family}:weight={}", fontconfig_weight(wish.weight));
        let found = std::process::Command::new("fc-match")
            .args(["-f", "%{file}\n%{index}", &pattern])
            .output()
            .ok()?;
        let found = String::from_utf8(found.stdout).ok()?;
        let (file, index) = found.split_once('\n')?;
        // The upper half names an instance of a variable font.
        let index = index.trim().parse::<u32>().unwrap_or(0) & 0xffff;
        Self::new(std::fs::read(file).ok()?, index, wish)
    }

    fn new(data: Vec<u8>, index: u32, wish: &Wish) -> Option<Self> {
        let font = FontRef::from_index(&data, index).ok()?;
        let location = font.axes().location([
            ("wght", wish.weight),
            ("wdth", wish.width),
            ("ROND", wish.roundness),
        ]);
        Some(Self {
            data: Arc::new(data),
            index,
            location,
        })
    }

    fn font(&self) -> Option<FontRef<'_>> {
        FontRef::from_index(&self.data, self.index).ok()
    }

    /// How wide `text` is, `size` pixels high.
    pub fn width(&self, text: &str, size: f32) -> f32 {
        let Some(font) = self.font() else { return 0. };
        let (letters, metrics) = (
            font.charmap(),
            font.glyph_metrics(Size::new(size), &self.location),
        );
        let advance = |c| metrics.advance_width(letters.map(c)?);
        text.chars().filter_map(advance).sum()
    }

    /// The height of capitals and digits.
    pub fn cap_height(&self, size: f32) -> f32 {
        let metrics = self
            .font()
            .map(|f| f.metrics(Size::new(size), &self.location));
        metrics.and_then(|m| m.cap_height).unwrap_or(size * 0.7)
    }

    /// Adds `text` to `path`. `place` says where a point goes that is that far
    /// right of the beginning and above the line it is written on.
    fn write(
        &self,
        path: &mut String,
        text: &str,
        size: f32,
        place: impl Fn(f32, f32) -> (f32, f32),
    ) {
        let Some(font) = self.font() else { return };
        let (letters, glyphs) = (font.charmap(), font.outline_glyphs());
        let metrics = font.glyph_metrics(Size::new(size), &self.location);
        let mut left = 0.;
        for letter in text.chars() {
            let Some(id) = letters.map(letter) else {
                continue;
            };
            if let Some(glyph) = glyphs.get(id) {
                let mut pen = Pen {
                    path,
                    place: |x: f32, y: f32| place(left + x, y),
                };
                let settings = DrawSettings::unhinted(Size::new(size), &self.location);
                let _ = glyph.draw(settings, &mut pen);
            }
            left += metrics.advance_width(id).unwrap_or(0.);
        }
    }

    /// Adds `text` with its middle at `middle`.
    pub fn centered(&self, path: &mut String, text: &str, size: f32, middle: (f32, f32)) {
        let left = middle.0 - self.width(text, size) / 2.;
        let base = middle.1 + self.cap_height(size) / 2.;
        self.write(path, text, size, |x, y| (left + x, base - y));
    }

    /// Adds `text` around a circle, each letter turned with it. The middle of
    /// the first is `start` degrees clockwise from the top, the others follow
    /// `step` degrees apart.
    pub fn around(
        &self,
        path: &mut String,
        text: &str,
        size: f32,
        (middle, radius): ((f32, f32), f32),
        (start, step): (f32, f32),
    ) {
        let half = self.cap_height(size) / 2.;
        for (i, letter) in text.chars().enumerate() {
            let letter = letter.to_string();
            let left = self.width(&letter, size) / 2.;
            let (sin, cos) = (start + step * i as f32).to_radians().sin_cos();
            self.write(path, &letter, size, |x, y| {
                let (x, y) = (x - left, radius - half + y);
                (middle.0 + x * cos + y * sin, middle.1 + x * sin - y * cos)
            });
        }
    }
}

struct Pen<'a, P> {
    path: &'a mut String,
    place: P,
}

impl<P: Fn(f32, f32) -> (f32, f32)> Pen<'_, P> {
    fn add(&mut self, command: char, points: &[(f32, f32)]) {
        self.path.push(command);
        for (x, y) in points {
            let (x, y) = (self.place)(*x, *y);
            let _ = write!(self.path, "{x:.2} {y:.2} ");
        }
    }
}

impl<P: Fn(f32, f32) -> (f32, f32)> OutlinePen for Pen<'_, P> {
    fn move_to(&mut self, x: f32, y: f32) {
        self.add('M', &[(x, y)]);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.add('L', &[(x, y)]);
    }
    fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        self.add('Q', &[(cx, cy), (x, y)]);
    }
    fn curve_to(&mut self, ax: f32, ay: f32, bx: f32, by: f32, x: f32, y: f32) {
        self.add('C', &[(ax, ay), (bx, by), (x, y)]);
    }
    fn close(&mut self) {
        self.path.push('Z');
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weights_go_from_one_scale_to_the_other() {
        assert_eq!(fontconfig_weight(400.), 80);
        assert_eq!(fontconfig_weight(350.), 65);
        assert_eq!(fontconfig_weight(700.), 200);
        assert_eq!(fontconfig_weight(5000.), 215);
    }

    #[test]
    fn letters_become_a_path() {
        // Any font will do; a computer without one has nothing to test.
        let Some(face) = Face::load(&Wish::new("sans-serif", 400.)) else {
            return;
        };
        assert!(face.width("88", 40.) > face.width("8", 40.));
        let mut path = String::new();
        face.centered(&mut path, "08:30", 40., (100., 50.));
        assert!(path.starts_with('M') && path.ends_with('Z') && !path.contains("NaN"));
        let mut round = String::new();
        face.around(&mut round, "Thu 31", 20., ((100., 100.), 80.), (0., 12.));
        assert!(round.len() > 100);
    }
}
