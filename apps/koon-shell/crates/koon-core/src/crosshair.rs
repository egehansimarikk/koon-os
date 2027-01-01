//! Crosshairs from the codes that Valorant shares them with, such as
//! `0;P;d;1;0l;10;0o;2;1b;0`: keys and their values in turn.

use slint::Color;

/// Four lines around the middle.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Lines {
    shown: bool,
    opacity: f32,
    length: f32,
    /// Of the vertical ones, if they have a length of their own.
    vertical: f32,
    apart: bool,
    thickness: f32,
    offset: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Crosshair {
    color: Color,
    own_color: Color,
    outline: bool,
    outline_opacity: f32,
    outline_thickness: f32,
    dot: bool,
    dot_opacity: f32,
    dot_size: f32,
    inner: Lines,
    outer: Lines,
}

/// A rectangle, measured from the middle.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Part {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub color: Color,
}

const WHITE: Color = Color::from_rgb_u8(255, 255, 255);

/// The colours that have a number in the game; 8 is one's own.
const COLORS: [Color; 8] = [
    WHITE,
    Color::from_rgb_u8(0, 255, 0),
    Color::from_rgb_u8(127, 255, 0),
    Color::from_rgb_u8(223, 255, 0),
    Color::from_rgb_u8(255, 255, 0),
    Color::from_rgb_u8(0, 255, 255),
    Color::from_rgb_u8(255, 0, 255),
    Color::from_rgb_u8(255, 0, 0),
];

impl Default for Crosshair {
    /// What the game has before anything is changed.
    fn default() -> Self {
        let lines = |opacity, length, offset| Lines {
            shown: true,
            opacity,
            length,
            vertical: length,
            apart: false,
            thickness: 2.,
            offset,
        };
        Self {
            color: WHITE,
            own_color: WHITE,
            outline: true,
            outline_opacity: 0.5,
            outline_thickness: 1.,
            dot: false,
            dot_opacity: 1.,
            dot_size: 2.,
            inner: lines(0.8, 6., 3.),
            outer: lines(0.35, 2., 10.),
        }
    }
}

impl Crosshair {
    /// What is unknown or no number is left out.
    pub fn parse(code: &str) -> Self {
        let mut it = Self::default();
        let words: Vec<&str> = code.trim().split(';').map(str::trim).collect();
        let mut own = false;
        for [key, value] in words.as_chunks().0 {
            let (key, value) = (*key, *value);
            if key == "u" {
                let digits = value.trim_start_matches('#').get(..6);
                if let Some(rgb) = digits.and_then(|d| u32::from_str_radix(d, 16).ok()) {
                    let [_, r, g, b] = rgb.to_be_bytes();
                    it.own_color = Color::from_rgb_u8(r, g, b);
                }
                continue;
            }
            let Some(n) = value.parse::<f32>().ok().filter(|n| n.is_finite()) else {
                continue;
            };
            // Nothing in the game is larger.
            let size = n.clamp(0., 100.);
            let part = n.clamp(0., 1.);
            let on = n == 1.;
            match key {
                "c" => {
                    own = n == 8.;
                    it.color = COLORS.get(n.max(0.) as usize).copied().unwrap_or(WHITE);
                }
                "h" => it.outline = on,
                "o" => it.outline_opacity = part,
                "t" => it.outline_thickness = size,
                "d" => it.dot = on,
                "a" => it.dot_opacity = part,
                "z" => it.dot_size = size,
                _ => {
                    let lines = match key.as_bytes().first() {
                        Some(b'0') => &mut it.inner,
                        Some(b'1') => &mut it.outer,
                        _ => continue,
                    };
                    match &key[1..] {
                        "b" => lines.shown = on,
                        "a" => lines.opacity = part,
                        "l" => lines.length = size,
                        "v" => lines.vertical = size,
                        "g" => lines.apart = on,
                        "t" => lines.thickness = size,
                        "o" => lines.offset = size,
                        _ => {}
                    }
                }
            }
        }
        if own {
            it.color = it.own_color;
        }
        for lines in [&mut it.inner, &mut it.outer] {
            if !lines.apart {
                lines.vertical = lines.length;
            }
        }
        it
    }

    fn outline(&self) -> f32 {
        if self.outline {
            self.outline_thickness
        } else {
            0.
        }
    }

    /// Where a line begins, from the middle.
    fn start(&self, lines: &Lines) -> f32 {
        self.dot_size / 2. + 1. + lines.offset
    }

    /// Of the square that it fits in.
    pub fn size(&self) -> f32 {
        let reach = |lines: &Lines| self.start(lines) + lines.length.max(lines.vertical);
        let reach = [&self.inner, &self.outer].map(reach);
        let dot = self.dot_size / 2.;
        2. * (dot.max(reach[0]).max(reach[1]) + self.outline()) + 2.
    }

    /// The outlines are parts of their own, each before what it is around.
    pub fn parts(&self) -> Vec<Part> {
        let mut parts = Vec::new();
        let dark = Color::from_argb_f32(self.outline_opacity, 0., 0., 0.);
        let border = self.outline();
        let mut add = |x: f32, y: f32, width: f32, height: f32, opacity: f32| {
            if width <= 0. || height <= 0. || opacity <= 0. {
                return;
            }
            let mut part = |x, y, width, height, color| {
                parts.push(Part {
                    x,
                    y,
                    width,
                    height,
                    color,
                });
            };
            if border > 0. {
                let wide = width + 2. * border;
                part(x - border, y - border, wide, border, dark);
                part(x - border, y + height, wide, border, dark);
                part(x - border, y, border, height, dark);
                part(x + width, y, border, height, dark);
            }
            let color = self.color.with_alpha(opacity);
            part(x, y, width, height, color);
        };
        if self.dot {
            let half = self.dot_size / 2.;
            add(-half, -half, 2. * half, 2. * half, self.dot_opacity);
        }
        for lines in [&self.inner, &self.outer] {
            if !lines.shown {
                continue;
            }
            let from = self.start(lines);
            let thick = lines.thickness;
            // An odd one cannot be in the middle of two pixels.
            let side = -(thick / 2.).floor();
            let near = if thick % 2. == 1. { from - 1. } else { from };
            let (across, down) = (lines.length, lines.vertical);
            add(from, side, across, thick, lines.opacity);
            add(-near - across, side, across, thick, lines.opacity);
            add(side, from, thick, down, lines.opacity);
            add(side, -near - down, thick, down, lines.opacity);
        }
        parts
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_code_is_read() {
        let it = Crosshair::parse("0;P;d;1;0l;10;0o;2;1b;0");
        assert!(it.dot && !it.outer.shown && it.inner.shown);
        assert_eq!((it.inner.length, it.inner.vertical), (10., 10.));
        assert_eq!(it.inner.offset, 2.);
        // The dot and four lines, each with four sides.
        assert_eq!(it.parts().len(), 5 * 5);
        assert_eq!(it.size(), 2. * (1. + 1. + 2. + 10. + 1.) + 2.);
    }

    #[test]
    fn colours_and_lengths_of_ones_own() {
        let it = Crosshair::parse("0;P;c;8;u;12AB34FF;h;0;0g;1;0v;3;1b;0");
        assert_eq!(it.color, Color::from_rgb_u8(0x12, 0xab, 0x34));
        assert_eq!((it.inner.length, it.inner.vertical), (6., 3.));
        assert_eq!(it.parts().len(), 4);
        assert_eq!(Crosshair::parse("c;1").color, Color::from_rgb_u8(0, 255, 0));
    }

    #[test]
    fn nonsense_changes_nothing() {
        for code in ["", ";;;", "0l", "x;y;0q;4;0l;NaN;c;ü;é;1"] {
            assert_eq!(Crosshair::parse(code), Crosshair::default(), "{code}");
        }
        assert!(Crosshair::parse("0l;1e30").size() < 300.);
    }

    #[test]
    fn it_is_symmetric() {
        for code in ["", "0t;3;1t;1", "d;1;z;4"] {
            let parts = Crosshair::parse(code).parts();
            let odd = code.contains(";3");
            let left = parts.iter().map(|p| p.x).fold(f32::MAX, f32::min);
            let right = parts.iter().map(|p| p.x + p.width).fold(f32::MIN, f32::max);
            assert_eq!(-left, if odd { right - 1. } else { right }, "{code}");
        }
    }
}
