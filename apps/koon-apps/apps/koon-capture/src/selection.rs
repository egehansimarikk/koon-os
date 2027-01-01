//! The region being selected on the frozen screens: what the pointer and the
//! keys do to it. No windows here, so all of it is tested.

/// A drag shorter than this, in logical pixels, is a click.
const CLICK: f32 = 4.0;

/// A place or a size on one screen, in logical pixels.
pub type Point = (f32, f32);

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Area {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Area {
    fn between(a: Point, b: Point) -> Self {
        Self { x: a.0.min(b.0), y: a.1.min(b.1), w: (a.0 - b.0).abs(), h: (a.1 - b.1).abs() }
    }

    fn whole((w, h): Point) -> Self {
        Self { x: 0.0, y: 0.0, w, h }
    }

    fn contains(self, (x, y): Point) -> bool {
        x >= self.x && y >= self.y && x < self.x + self.w && y < self.y + self.h
    }

    /// With `by` more on each side, as far as the screen goes.
    fn grown(self, by: f32, (w, h): Point) -> Self {
        let (x, y) = ((self.x - by).max(0.0), (self.y - by).max(0.0));
        Self { x, y, w: (self.x + self.w + by).min(w) - x, h: (self.y + self.h + by).min(h) - y }
    }

    /// The part of it on a screen of `size`; `None` if nothing is.
    pub fn on_screen(self, size: Point) -> Option<Self> {
        let part = self.grown(0.0, size);
        (part.w >= CLICK && part.h >= CLICK).then_some(part)
    }

    /// Moves it, but not out of the screen.
    fn moved_to(self, (x, y): Point, (w, h): Point) -> Self {
        Self { x: x.clamp(0.0, (w - self.w).max(0.0)), y: y.clamp(0.0, (h - self.h).max(0.0)), ..self }
    }

    /// The pixels it covers in the picture of a screen of `size`:
    /// `(x, y, width, height)`, at least one and never outside.
    pub fn pixels(self, size: Point, picture: (u32, u32)) -> (u32, u32, u32, u32) {
        let axis = |start: f32, length: f32, logical: f32, pixels: u32| {
            let scale = pixels as f32 / logical.max(1.0);
            let first = ((start * scale).round() as u32).min(pixels.saturating_sub(1));
            let end = (((start + length) * scale).round() as u32).clamp(first + 1, pixels.max(first + 1));
            (first, end - first)
        };
        let (x, w) = axis(self.x, self.w, size.0, picture.0);
        let (y, h) = axis(self.y, self.h, size.1, picture.1);
        (x, y, w, h)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Drag {
    /// A new area, from this corner.
    New(Point),
    /// The area moves; this is where in it the pointer holds it.
    Move(Point),
}

/// The selection on one of several screens.
#[derive(Debug, Default)]
pub struct Selection {
    /// Logical size of each screen.
    screens: Vec<Point>,
    /// The screen in use: the one with the area, else the one under the pointer.
    screen: usize,
    area: Option<Area>,
    drag: Option<Drag>,
    /// What was selected before the whole screen was.
    before: Option<Option<Area>>,
    /// What a click selects: windows and pictures, each on its screen.
    pub targets: Vec<(usize, Area)>,
    /// Around one that was clicked.
    pub padding: f32,
    /// Where the pointer is.
    at: Option<(usize, Point)>,
}

impl Selection {
    pub fn new(screens: Vec<Point>) -> Self {
        Self { screens, ..Self::default() }
    }

    fn size(&self) -> Point {
        self.size_of(self.screen)
    }

    pub fn size_of(&self, screen: usize) -> Point {
        self.screens.get(screen).copied().unwrap_or_default()
    }

    /// The compositor may give a surface another size than it announced.
    pub fn resize(&mut self, screen: usize, size: Point) {
        if let Some(old) = self.screens.get_mut(screen).filter(|old| **old != size) {
            *old = size;
            if screen == self.screen {
                (self.area, self.drag, self.before) = (None, None, None);
            }
        }
    }

    /// The area, if it is on `screen`.
    pub fn on(&self, screen: usize) -> Option<Area> {
        self.area.filter(|_| screen == self.screen)
    }

    /// The screen and the area to capture.
    pub fn chosen(&self) -> Option<(usize, Area)> {
        self.area.map(|area| (self.screen, area))
    }

    pub fn is_dragging(&self) -> bool {
        self.drag.is_some()
    }

    pub fn is_whole(&self) -> bool {
        self.before.is_some()
    }

    /// The pointer is over `screen`.
    pub fn hover(&mut self, screen: usize) {
        if self.area.is_none() && self.drag.is_none() {
            self.screen = screen;
        }
    }

    pub fn point(&mut self, screen: usize, at: Point) {
        self.at = Some((screen, at));
    }

    pub fn pointer(&self) -> Option<(usize, Point)> {
        self.at
    }

    /// The target under the pointer, while a click would select it.
    pub fn target(&self) -> Option<usize> {
        let (screen, at) = self.at.filter(|_| self.area.is_none())?;
        self.targets.iter().position(|(on, area)| *on == screen && area.contains(at))
    }

    pub fn press(&mut self, screen: usize, at: Point) {
        let inside = self.on(screen).filter(|a| a.contains(at) && !self.is_whole());
        self.drag = Some(match inside {
            Some(area) => Drag::Move((at.0 - area.x, at.1 - area.y)),
            None => {
                (self.screen, self.area, self.before) = (screen, None, None);
                Drag::New(at)
            }
        });
    }

    pub fn drag_to(&mut self, (x, y): Point) {
        let (w, h) = self.size();
        match self.drag {
            Some(Drag::New(from)) => {
                let area = Area::between(from, (x.clamp(0.0, w), y.clamp(0.0, h)));
                // Once it is there, it may also become small again.
                if self.area.is_some() || area.w.max(area.h) >= CLICK {
                    self.area = Some(area);
                }
            }
            Some(Drag::Move(hold)) => {
                self.area = self.area.map(|a| a.moved_to((x - hold.0, y - hold.1), (w, h)));
            }
            None => {}
        }
    }

    pub fn release(&mut self) {
        if self.drag.take().is_some_and(|d| matches!(d, Drag::New(_))) {
            // A line or a dot is nothing to take a picture of.
            let drawn = self.area.is_some();
            self.area = self.area.filter(|a| a.w.min(a.h) >= CLICK);
            if !drawn && let Some(target) = self.target() {
                let size = self.size();
                self.area = Some(self.targets[target].1.grown(self.padding, size));
            }
        }
    }

    /// Selects what a drawn line goes around, with `padding` more.
    pub fn surround(&mut self, line: &[Point], padding: f32) {
        let Some(first) = line.first() else { return };
        let (mut low, mut high) = (*first, *first);
        for (x, y) in line {
            low = (low.0.min(*x), low.1.min(*y));
            high = (high.0.max(*x), high.1.max(*y));
        }
        let around = Area::between(low, high);
        if around.w.max(around.h) >= CLICK {
            self.area = Some(around.grown(padding, self.size()));
        }
    }

    /// Switches between the whole screen and what was selected before.
    pub fn toggle_whole(&mut self) {
        if self.is_dragging() {
            return;
        }
        match self.before.take() {
            Some(before) => self.area = before,
            None => {
                self.before = Some(self.area);
                self.area = Some(Area::whole(self.size()));
            }
        }
    }

    /// The arrow keys: moves the area by `(dx, dy)`, or its lower right corner.
    pub fn nudge(&mut self, (dx, dy): Point, corner: bool) {
        if self.is_dragging() || self.is_whole() {
            return;
        }
        let (w, h) = self.size();
        self.area = self.area.map(|a| {
            if corner {
                let side =
                    |start: f32, length: f32, by: f32, end: f32| (length + by).min(end - start).max(CLICK);
                Area { w: side(a.x, a.w, dx, w), h: side(a.y, a.h, dy, h), ..a }
            } else {
                a.moved_to((a.x + dx, a.y + dy), (w, h))
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn area(x: f32, y: f32, w: f32, h: f32) -> Area {
        Area { x, y, w, h }
    }

    fn drawn(from: Point, to: Point) -> Selection {
        let mut s = Selection::new(vec![(800.0, 600.0), (400.0, 300.0)]);
        s.press(0, from);
        s.drag_to(to);
        s.release();
        s
    }

    #[test]
    fn a_drag_selects_in_every_direction_and_stays_on_the_screen() {
        assert_eq!(drawn((10.0, 20.0), (110.0, 70.0)).on(0), Some(area(10.0, 20.0, 100.0, 50.0)));
        assert_eq!(drawn((110.0, 70.0), (10.0, 20.0)).on(0), Some(area(10.0, 20.0, 100.0, 50.0)));
        assert_eq!(drawn((700.0, 500.0), (9000.0, 9000.0)).on(0), Some(area(700.0, 500.0, 100.0, 100.0)));
        assert_eq!(drawn((50.0, 50.0), (-9.0, -9.0)).on(0), Some(area(0.0, 0.0, 50.0, 50.0)));
    }

    #[test]
    fn a_click_or_a_line_selects_nothing() {
        assert_eq!(drawn((10.0, 10.0), (12.0, 11.0)).chosen(), None);
        assert_eq!(drawn((10.0, 10.0), (300.0, 11.0)).chosen(), None);
        // A click beside the area gives it up.
        let mut s = drawn((10.0, 10.0), (100.0, 100.0));
        s.press(0, (400.0, 400.0));
        s.release();
        assert_eq!(s.chosen(), None);
    }

    #[test]
    fn a_click_selects_the_target_under_it() {
        let mut s = Selection::new(vec![(800.0, 600.0)]);
        s.targets = vec![(0, area(300.0, 200.0, 50.0, 50.0)), (0, area(0.0, 100.0, 400.0, 300.0))];
        s.padding = 5.0;
        let mut click = |at| {
            s.point(0, at);
            s.press(0, at);
            s.release();
            s.on(0)
        };
        assert_eq!(click((310.0, 210.0)), Some(area(295.0, 195.0, 60.0, 60.0)));
        // The screen ends there.
        assert_eq!(click((10.0, 110.0)), Some(area(0.0, 95.0, 405.0, 310.0)));
        assert_eq!(click((700.0, 500.0)), None);
        // What is drawn counts, wherever it began.
        s.press(0, (310.0, 210.0));
        s.drag_to((330.0, 240.0));
        s.release();
        assert_eq!(s.on(0), Some(area(310.0, 210.0, 20.0, 30.0)));
        assert_eq!(area(-10.0, 0.0, 12.0, 50.0).on_screen((800.0, 600.0)), None);
    }

    #[test]
    fn a_drag_inside_moves_the_area() {
        let mut s = drawn((10.0, 10.0), (110.0, 60.0));
        s.press(0, (20.0, 20.0));
        assert!(s.is_dragging());
        s.drag_to((70.0, 40.0));
        assert_eq!(s.on(0), Some(area(60.0, 30.0, 100.0, 50.0)));
        s.drag_to((9000.0, -50.0));
        s.release();
        assert_eq!(s.on(0), Some(area(700.0, 0.0, 100.0, 50.0)));
    }

    #[test]
    fn only_one_screen_has_an_area() {
        let mut s = drawn((10.0, 10.0), (110.0, 60.0));
        s.hover(1);
        assert!(s.on(0).is_some() && s.on(1).is_none());
        s.press(1, (0.0, 0.0));
        s.drag_to((900.0, 900.0));
        assert_eq!((s.on(0), s.on(1)), (None, Some(area(0.0, 0.0, 400.0, 300.0))));
    }

    #[test]
    fn the_whole_screen_is_the_one_under_the_pointer_and_comes_off_again() {
        let mut s = Selection::new(vec![(800.0, 600.0), (400.0, 300.0)]);
        s.hover(1);
        s.toggle_whole();
        assert_eq!(s.chosen(), Some((1, area(0.0, 0.0, 400.0, 300.0))));
        s.toggle_whole();
        assert_eq!(s.chosen(), None);

        let mut s = drawn((10.0, 10.0), (110.0, 60.0));
        s.toggle_whole();
        s.nudge((5.0, 5.0), false);
        assert_eq!(s.on(0), Some(area(0.0, 0.0, 800.0, 600.0)));
        s.toggle_whole();
        assert_eq!(s.on(0), Some(area(10.0, 10.0, 100.0, 50.0)));
        // A drag on the whole screen starts a new area.
        s.toggle_whole();
        s.press(0, (100.0, 100.0));
        s.drag_to((200.0, 200.0));
        assert_eq!(s.on(0), Some(area(100.0, 100.0, 100.0, 100.0)));
        assert!(!s.is_whole());
    }

    #[test]
    fn arrow_keys_move_and_resize_within_the_screen() {
        let mut s = drawn((10.0, 10.0), (110.0, 60.0));
        s.nudge((-20.0, 1.0), false);
        assert_eq!(s.on(0), Some(area(0.0, 11.0, 100.0, 50.0)));
        s.nudge((5.0, -90.0), true);
        assert_eq!(s.on(0), Some(area(0.0, 11.0, 105.0, CLICK)));
        s.nudge((9000.0, 0.0), true);
        assert_eq!(s.on(0).unwrap().w, 800.0);
    }

    #[test]
    fn pixels_follow_the_scale_of_the_screen() {
        let half = area(10.0, 20.0, 100.0, 50.0);
        assert_eq!(half.pixels((800.0, 600.0), (800, 600)), (10, 20, 100, 50));
        assert_eq!(half.pixels((800.0, 600.0), (1200, 900)), (15, 30, 150, 75));
        let edge = area(799.9, 599.9, 0.1, 0.1);
        assert_eq!(edge.pixels((800.0, 600.0), (800, 600)), (799, 599, 1, 1));
        assert_eq!(Area::whole((1536.0, 864.0)).pixels((1536.0, 864.0), (1920, 1080)), (0, 0, 1920, 1080));
    }
}
