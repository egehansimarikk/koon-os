//! The shapes of Material: polygons with round corners. As `commands` for a
//! `Path`, because neither Slint nor its software renderer knows them.

use std::f32::consts::{PI, TAU};
use std::fmt::Write;

type Point = (f32, f32);

/// A corner and the radius it is rounded with.
type Corner = (f32, f32, f32);

/// An outline of cubic curves, in a square with sides of 1.
#[derive(Debug, Clone, PartialEq)]
pub struct Shape {
    start: Point,
    curves: Vec<[Point; 3]>,
}

fn minus(a: Point, b: Point) -> Point {
    (a.0 - b.0, a.1 - b.1)
}

/// `from`, and `by` along `direction`.
fn along(from: Point, direction: Point, by: f32) -> Point {
    (from.0 + direction.0 * by, from.1 + direction.1 * by)
}

fn turned((x, y): Point, angle: f32) -> Point {
    let (sin, cos) = angle.sin_cos();
    (x * cos - y * sin, x * sin + y * cos)
}

/// The same corners `times` times around the middle of the square.
fn repeated(corners: &[Corner], times: usize) -> Vec<Corner> {
    let mut all = Vec::new();
    for turn in 0..times {
        let angle = TAU * turn as f32 / times as f32;
        all.extend(corners.iter().map(|(x, y, radius)| {
            let (x, y) = turned((x - 0.5, y - 0.5), angle);
            (x + 0.5, y + 0.5, *radius)
        }));
    }
    all
}

impl Shape {
    /// Around a circle, as wide as the square.
    fn new(corners: &[Corner]) -> Self {
        let count = corners.len();
        let at = |i: usize| (corners[i % count].0, corners[i % count].1);
        // What a corner would like to take from both of its sides.
        let wanted: Vec<(Point, Point, f32, f32)> = (0..count)
            .map(|i| {
                let here = at(i);
                let unit = |to: Point| {
                    let (x, y) = minus(to, here);
                    let length = x.hypot(y).max(1e-6);
                    (x / length, y / length)
                };
                let (back, on) = (unit(at(i + count - 1)), unit(at(i + 1)));
                let cos = (back.0 * on.0 + back.1 * on.1).clamp(-1., 1.);
                let angle = cos.acos();
                let cut = if angle > 1e-3 && PI - angle > 1e-3 {
                    corners[i].2 / (angle / 2.).tan()
                } else {
                    0.
                };
                (back, on, angle, cut)
            })
            .collect();
        // Two corners share a side that is too short for both.
        let share: Vec<f32> = (0..count)
            .map(|i| {
                let (dx, dy) = minus(at(i + 1), at(i));
                let both = wanted[i].3 + wanted[(i + 1) % count].3;
                (dx.hypot(dy) / both.max(1e-6)).min(1.)
            })
            .collect();
        let mut curves = Vec::new();
        let mut start = None;
        for (i, (back, on, angle, cut)) in wanted.iter().enumerate() {
            let cut = cut * share[i].min(share[(i + count - 1) % count]);
            let radius = cut * (angle / 2.).tan();
            let handle = 4. / 3. * ((PI - angle) / 4.).tan() * radius;
            let (a, d) = (along(at(i), *back, cut), along(at(i), *on, cut));
            if start.is_none() {
                start = Some(a);
            } else {
                curves.push([a, a, a]);
            }
            curves.push([along(a, *back, -handle), along(d, *on, -handle), d]);
        }
        Self {
            start: start.unwrap_or_default(),
            curves,
        }
        .fitted()
    }

    fn map(&mut self, change: impl Fn(Point) -> Point) {
        self.start = change(self.start);
        for point in self.curves.iter_mut().flatten() {
            *point = change(*point);
        }
    }

    /// As large as the square, in its middle.
    fn fitted(mut self) -> Self {
        let mut low = self.start;
        let mut high = self.start;
        let mut from = self.start;
        for [b, c, d] in &self.curves {
            for step in 1..=8 {
                let t = step as f32 / 8.;
                let s = 1. - t;
                let on = |a: f32, b: f32, c: f32, d: f32| {
                    s * s * s * a + 3. * s * s * t * b + 3. * s * t * t * c + t * t * t * d
                };
                let (x, y) = (on(from.0, b.0, c.0, d.0), on(from.1, b.1, c.1, d.1));
                low = (low.0.min(x), low.1.min(y));
                high = (high.0.max(x), high.1.max(y));
            }
            from = *d;
        }
        let side = (high.0 - low.0).max(high.1 - low.1).max(1e-6);
        let middle = ((low.0 + high.0) / 2., (low.1 + high.1) / 2.);
        self.map(|p| {
            let (x, y) = minus(p, middle);
            (x / side + 0.5, y / side + 0.5)
        });
        self
    }

    #[must_use]
    pub fn turned(mut self, degrees: f32) -> Self {
        self.map(|(x, y)| {
            let (x, y) = turned((x - 0.5, y - 0.5), degrees.to_radians());
            (x + 0.5, y + 0.5)
        });
        self
    }

    /// `count` rays, whose inner ends are at `inner` of their length.
    fn star(count: usize, inner: f32, rounding: f32) -> Self {
        let corner = |i: usize| {
            let radius = if i.is_multiple_of(2) { 0.5 } else { inner / 2. };
            let (sin, cos) = (PI * i as f32 / count as f32).sin_cos();
            (0.5 + radius * cos, 0.5 + radius * sin, rounding / 2.)
        };
        Self::new(&(0..count * 2).map(corner).collect::<Vec<_>>())
    }

    pub fn circle() -> Self {
        Self::new(&repeated(&[(0., 0., 0.5)], 4))
    }

    /// A cookie with as many waves around its edge.
    pub fn cookie(sides: usize) -> Self {
        match sides {
            0..=2 => Self::circle(),
            4 => Self::new(&repeated(&[(1.237, 1.236, 0.258), (0.5, 0.918, 0.233)], 4)),
            6 => Self::new(&repeated(&[(0.723, 0.884, 0.394), (0.5, 1.099, 0.398)], 6)),
            7 => Self::star(7, 0.75, 0.5).turned(360. * 5. / 28.),
            9 | 12 => Self::star(sides, 0.8, 0.5).turned(30.),
            _ => {
                let rounding = if sides < 17 { 1.5 } else { 1.1 };
                Self::star(sides, 0.8, rounding / sides as f32).turned(30.)
            }
        }
    }

    /// [`Shape::cookie`] whose edge is a sine wave.
    pub fn wavy(sides: usize) -> Self {
        let steps = (sides * 12).clamp(48, 480);
        let on = |i: usize| {
            let angle = TAU * i as f32 / steps as f32;
            let radius = 0.48 + 0.02 * (angle * sides as f32 + PI / 2.).sin();
            (0.5 + angle.cos() * radius, 0.5 + angle.sin() * radius)
        };
        Self {
            start: on(0),
            curves: (1..=steps).map(|i| [on(i); 3]).collect(),
        }
    }

    pub fn pill() -> Self {
        let corners = [
            (0.428, -0.001, 0.426),
            (0.961, 0.039, 0.426),
            (1.001, 0.428, 0.),
            (1., 0.609, 1.),
        ];
        Self::new(&repeated(&corners, 2)).turned(180.)
    }

    pub fn pentagon() -> Self {
        Self::new(&[
            (0.828, 0.97, 0.169),
            (0.172, 0.97, 0.169),
            (-0.03, 0.365, 0.164),
            (0.5, -0.009, 0.172),
            (1.03, 0.365, 0.164),
        ])
    }

    pub fn arrow() -> Self {
        Self::new(&[
            (1.225, 1.06, 0.211),
            (0.5, 0.892, 0.313),
            (-0.216, 1.05, 0.207),
            (0.499, -0.16, 0.215),
        ])
    }

    pub fn diamond() -> Self {
        Self::new(&repeated(&[(0.5, 1.096, 0.151), (0.04, 0.5, 0.159)], 2))
    }

    pub fn clam_shell() -> Self {
        let corners = [
            (0.829, 0.841, 0.159),
            (0.171, 0.841, 0.159),
            (-0.02, 0.5, 0.14),
        ];
        Self::new(&repeated(&corners, 2))
    }

    pub fn clover() -> Self {
        let corners = [
            (1.099, 0.725, 0.476),
            (0.725, 1.099, 0.476),
            (0.5, 0.926, 0.),
        ];
        Self::new(&repeated(&corners, 4))
    }

    pub fn soft_burst() -> Self {
        let corners = [(0.193, 0.277, 0.053), (0.176, 0.055, 0.053)];
        Self::new(&repeated(&corners, 10)).turned(180.)
    }

    /// Adds it to `path`, `size` wide with its left upper corner at `at`.
    pub fn draw(&self, path: &mut String, at: Point, size: f32) {
        let place = |(x, y): Point| (at.0 + x * size, at.1 + y * size);
        let (x, y) = place(self.start);
        let _ = write!(path, "M{x:.2} {y:.2}");
        for curve in &self.curves {
            let [b, c, d] = curve.map(place);
            if curve[0] == curve[2] && curve[1] == curve[2] {
                let _ = write!(path, "L{:.2} {:.2}", d.0, d.1);
            } else {
                let _ = write!(
                    path,
                    "C{:.2} {:.2} {:.2} {:.2} {:.2} {:.2}",
                    b.0, b.1, c.0, c.1, d.0, d.1
                );
            }
        }
        path.push('Z');
    }

    pub fn path(&self, size: f32) -> String {
        let mut path = String::new();
        self.draw(&mut path, (0., 0.), size);
        path
    }
}

/// Adds a bar with round ends to `path`: from `from` to `to` away from
/// `middle`, in the direction of `degrees` clockwise from the top.
pub fn bar(path: &mut String, middle: Point, degrees: f32, from: f32, to: f32, thickness: f32) {
    let (sin, cos) = degrees.to_radians().sin_cos();
    let (along, across) = ((sin, -cos), (cos, sin));
    let half = thickness / 2.;
    let (from, to) = (from.min(to) + half, from.max(to) - half);
    let at = |distance: f32, side: f32| {
        (
            middle.0 + along.0 * distance + across.0 * side * half,
            middle.1 + along.1 * distance + across.1 * side * half,
        )
    };
    let ((ax, ay), (bx, by)) = (at(from, -1.), at(to, -1.));
    let ((cx, cy), (dx, dy)) = (at(to, 1.), at(from, 1.));
    let _ = write!(
        path,
        "M{ax:.2} {ay:.2}L{bx:.2} {by:.2}A{half:.2} {half:.2} 0 0 1 {cx:.2} {cy:.2}\
         L{dx:.2} {dy:.2}A{half:.2} {half:.2} 0 0 1 {ax:.2} {ay:.2}Z"
    );
}

/// Adds a disc to `path`.
pub fn disc(path: &mut String, (x, y): Point, radius: f32) {
    let (left, right) = (x - radius, x + radius);
    let _ = write!(
        path,
        "M{left:.2} {y:.2}A{radius:.2} {radius:.2} 0 0 1 {right:.2} {y:.2}\
         A{radius:.2} {radius:.2} 0 0 1 {left:.2} {y:.2}Z"
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn radii(shape: &Shape) -> (f32, f32) {
        let ends = shape.curves.iter().map(|c| c[2]);
        let far = ends.map(|(x, y)| (x - 0.5).hypot(y - 0.5));
        far.fold((1., 0.), |(low, high), r| (low.min(r), high.max(r)))
    }

    #[test]
    fn a_circle_is_round() {
        let (low, high) = radii(&Shape::circle());
        assert!((low - 0.5).abs() < 0.01 && (high - 0.5).abs() < 0.01);
    }

    #[test]
    fn every_shape_fills_its_square() {
        let shapes = [
            Shape::pill(),
            Shape::pentagon(),
            Shape::arrow(),
            Shape::diamond(),
            Shape::clam_shell(),
            Shape::clover(),
            Shape::soft_burst(),
        ];
        let cookies = [3, 4, 5, 6, 7, 9, 12, 14, 23, 40].map(Shape::cookie);
        for shape in shapes.iter().chain(&cookies).chain(&[Shape::wavy(12)]) {
            let (_, high) = radii(shape);
            assert!(high > 0.4 && high < 0.75, "{high} {shape:?}");
            let path = shape.path(100.);
            assert!(path.starts_with('M') && path.ends_with('Z') && !path.contains("NaN"));
        }
    }

    #[test]
    fn a_cookie_has_as_many_waves_as_asked_for() {
        let cookie = Shape::cookie(14);
        // Each ray and each notch is one round corner.
        let corners = cookie.curves.iter().filter(|c| c[0] != c[2]).count();
        assert_eq!(corners, 28);
    }
}
