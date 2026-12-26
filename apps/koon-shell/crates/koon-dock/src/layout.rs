//! The dock's geometry (`DESIGN.md` § 4), without any widgets.
//!
//! The window is built from these numbers and so are the layer surface's
//! size, exclusive zone and input region; keep them the only source.
//!
//! ```text
//! card height    = 8 + icon + 8          (64 px for 48 px icons)
//! exclusive zone = 8 + card height + 8   (80 px)
//! ```
//!
//! A cell is 4 px larger than its icon on every side, which gives hover
//! fills and click targets some room; the card's own padding is what is left
//! of the 8 × 12 px around the icons.

use koon_wayland::Rect;

/// Space between an icon and the card's edge.
const PAD_Y: f32 = 8.0;
const PAD_X: f32 = 12.0;
/// How far a cell reaches beyond its icon.
pub const CELL_PAD: f32 = 4.0;
/// Padding of the card around the cells.
const CARD_PAD_X: f32 = PAD_X - CELL_PAD;
/// Gap between two cells (icons are 12 px apart).
const CELL_GAP: f32 = 12.0 - 2.0 * CELL_PAD;
/// Width of a divider with its breathing room.
const DIVIDER: f32 = 9.0;
/// Gap between the card and the screen edge (inside the surface).
pub const BOTTOM_GAP: f32 = 8.0;
/// Gap between the card and the windows above it.
const TOP_GAP: f32 = 8.0;
/// Icons are not made smaller than this for a dock that is too wide.
const SMALLEST_ICON: f32 = 24.0;
/// Transparent room left and right of the card for the name bubbles of the
/// outer icons.
const SIDE_ROOM: f32 = 64.0;
/// The surface has room for a multiple of this many cells. A compositor moves
/// a centred surface as soon as it asks for another size, one frame before
/// the picture for it arrives, so the dock jumps. This way it only does when
/// it outgrows its room, not each time an app opens or closes.
const ROOM_STEP: usize = 8;
/// Closest the menu gets to the surface's side edges.
const EDGE: f32 = 4.0;

/// Name bubble: height and gap above the card.
pub const TIP_HEIGHT: f32 = 28.0;
pub const TIP_GAP: f32 = 12.0;
/// Context menu.
pub const MENU_WIDTH: f32 = 200.0;
const MENU_ROW: f32 = 32.0;
const MENU_PADDING: f32 = 4.0;
pub const MENU_GAP: f32 = 8.0;
const MENU_MAX_ROWS: usize = 3;

/// Pointer strip at the screen edge that brings a hidden dock back.
const REVEAL_STRIP: f32 = 2.0;

/// The height of `MenuCard` in koon-core's `ui/shell.slint`.
fn menu_height(rows: usize) -> f32 {
    2.0 * MENU_PADDING + rows as f32 * MENU_ROW
}

/// How much an icon grows whose centre is `distance` cells from the pointer: 1
/// under it, ½ one cell away, ⅙ two cells away and 0 from three cells on. It is
/// smooth everywhere, so the wave rolls without kinks as the pointer moves.
pub fn falloff(distance: f32) -> f32 {
    // (1 + c·d²)^-p fitted through d = 1 → ½ and d = 2 → ⅙ …
    const C: f32 = 0.62;
    const P: f32 = 1.437;
    let d = distance.abs();
    let core = (1.0 + C * d * d).powf(-P);
    // … then tapered to zero between two and three cells.
    let t = (d - 2.0).clamp(0.0, 1.0);
    core * (1.0 - t * t * (3.0 - 2.0 * t))
}

/// What takes pointer input right now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Input {
    /// The card; with intelli-hide also the gap below it, so a dock that
    /// was just revealed from the screen edge stays under the pointer.
    Card { gap: bool },
    /// The menu is open: the whole surface, so a click beside it closes it.
    Surface,
    /// Slid away: only the strip at the screen edge.
    Strip,
}

/// Icon size and slot counts; everything else follows.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Layout {
    pub icon: f32,
    /// Width of the screen, if that is known; the surface stays within it.
    pub screen: Option<f32>,
    /// Slots before the divider (0 = no pinned apps, no divider).
    pub pinned: usize,
    /// All slots, the "all apps" button not included.
    pub slots: usize,
}

impl Layout {
    /// The same slots on a screen that is `width` wide: with many of them the
    /// icons get smaller, so that the dock does not run off the screen.
    pub fn fitted(self, width: f32) -> Self {
        let mut layout = Self {
            screen: Some(width),
            ..self
        };
        while layout.card_width() + 2.0 * EDGE > width && layout.icon > SMALLEST_ICON {
            layout.icon -= 1.0;
        }
        layout
    }

    pub fn cell(&self) -> f32 {
        self.icon + 2.0 * CELL_PAD
    }

    /// Position of the divider between pinned and other running apps.
    pub fn split(&self) -> Option<usize> {
        (self.pinned > 0 && self.slots > self.pinned).then_some(self.pinned)
    }

    /// Left edge of slot `pos` inside the card; `slots` is the "all apps"
    /// button.
    pub fn slot_x(&self, pos: usize) -> f32 {
        let pitch = self.cell() + CELL_GAP;
        let mut dividers = 0.0;
        if self.split().is_some_and(|at| pos >= at) {
            dividers += 1.0;
        }
        if pos >= self.slots && self.slots > 0 {
            dividers += 1.0;
        }
        CARD_PAD_X + pos as f32 * pitch + dividers * (DIVIDER + CELL_GAP)
    }

    /// Middle of the dividers inside the card.
    pub fn dividers(&self) -> Vec<f32> {
        let end = (self.slots > 0).then_some(self.slots);
        let before = |pos| self.slot_x(pos) - CELL_GAP - DIVIDER / 2.0;
        self.split().into_iter().chain(end).map(before).collect()
    }

    /// The slot at `x` inside the card.
    pub fn slot_at(&self, x: f32) -> Option<usize> {
        let near = |&pos: &usize| (x - self.center(pos)).abs() <= self.pitch() / 2.0;
        (0..=self.slots).find(near)
    }

    /// Left edge of the menu of slot `pos` in the surface.
    pub fn menu_x(&self, pos: usize) -> f32 {
        let x = self.card_x() + self.center(pos) - MENU_WIDTH / 2.0;
        x.clamp(EDGE, self.surface().0 - MENU_WIDTH - EDGE)
    }

    /// Horizontal centre of slot `pos` inside the card.
    pub fn center(&self, pos: usize) -> f32 {
        self.slot_x(pos) + self.cell() / 2.0
    }

    /// Distance between the centres of two neighbours.
    pub fn pitch(&self) -> f32 {
        self.cell() + CELL_GAP
    }

    pub fn card_width(&self) -> f32 {
        self.slot_x(self.slots) + self.cell() + CARD_PAD_X
    }

    pub fn card_height(&self) -> f32 {
        self.icon + 2.0 * PAD_Y
    }

    /// Size of the layer surface: the card, room for more apps, and the room
    /// above and beside it that bubbles and the menu need.
    pub fn surface(&self) -> (f32, f32) {
        let cells = (self.slots + 1).next_multiple_of(ROOM_STEP) as f32;
        let widest = 2.0 * (CARD_PAD_X + DIVIDER + CELL_GAP) + cells * self.pitch() - CELL_GAP;
        let width = (widest + 2.0 * SIDE_ROOM)
            .min(self.screen.unwrap_or(f32::INFINITY))
            .max(self.card_width() + 2.0 * EDGE)
            .max(MENU_WIDTH + 2.0 * EDGE);
        let above = (menu_height(MENU_MAX_ROWS) + MENU_GAP).max(TIP_HEIGHT + TIP_GAP) + EDGE;
        (
            width.ceil(),
            (above + self.card_height() + BOTTOM_GAP).ceil(),
        )
    }

    pub fn card_x(&self) -> f32 {
        ((self.surface().0 - self.card_width()) / 2.0).floor()
    }

    /// What maximised windows stay clear of: the card and the gaps above and
    /// below it.
    pub fn exclusive_zone(&self) -> f32 {
        TOP_GAP + self.card_height() + BOTTOM_GAP
    }

    /// The icon of slot `pos` in the surface, at its normal size.
    pub fn icon_area(&self, pos: usize) -> Rect {
        let top = self.surface().1 - BOTTOM_GAP - self.card_height() + PAD_Y;
        let size = self.icon.round() as i32;
        Rect {
            x: (self.card_x() + self.slot_x(pos) + CELL_PAD).round() as i32,
            y: top.round() as i32,
            width: size,
            height: size,
        }
    }

    pub fn region(&self, input: Input) -> Rect {
        let (width, height) = self.surface();
        let top = height - BOTTOM_GAP - self.card_height();
        let (x, y, w, h) = match input {
            Input::Surface => (0.0, 0.0, width, height),
            Input::Strip => (0.0, height - REVEAL_STRIP, width, REVEAL_STRIP),
            Input::Card { gap } => {
                let gap = if gap { BOTTOM_GAP } else { 0.0 };
                (
                    self.card_x(),
                    top,
                    self.card_width(),
                    self.card_height() + gap,
                )
            }
        };
        Rect {
            x: x.floor() as i32,
            y: y.floor() as i32,
            width: w.ceil() as i32,
            height: h.ceil() as i32,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DEFAULT: Layout = Layout {
        icon: 48.0,
        screen: None,
        pinned: 4,
        slots: 6,
    };

    #[test]
    fn default_dock_matches_the_design() {
        assert_eq!(DEFAULT.card_height(), 64.0);
        assert_eq!(DEFAULT.exclusive_zone(), 80.0);
        // Icons are 12 px from the card's sides and from each other.
        assert_eq!(DEFAULT.center(0) - DEFAULT.icon / 2.0, 12.0);
        assert_eq!(DEFAULT.pitch() - DEFAULT.icon, 12.0);
        assert_eq!(DEFAULT.card_width() - DEFAULT.center(6), 12.0 + 24.0);
    }

    #[test]
    fn windows_do_not_touch_the_card() {
        let card = DEFAULT.region(Input::Card { gap: false });
        let card_top = DEFAULT.surface().1 - card.y as f32;
        assert_eq!(DEFAULT.exclusive_zone() - card_top, 8.0);
    }

    /// 1920 × 1080 at 100 %, 125 %, 150 % and 200 %, and a small screen.
    #[test]
    fn fits_the_screen_at_every_scale() {
        for width in [1920.0, 1536.0, 1280.0, 960.0, 800.0] {
            // The usual dock keeps its size.
            assert_eq!(DEFAULT.fitted(width).icon, DEFAULT.icon, "{width}");
            for slots in 1..=16 {
                let layout = Layout { slots, ..DEFAULT }.fitted(width);
                assert!(layout.surface().0 <= width, "{slots} on {width}");
                assert!((SMALLEST_ICON..=48.0).contains(&layout.icon));
            }
        }
        // Not smaller than can be used.
        let crowded = Layout {
            slots: 90,
            ..DEFAULT
        };
        assert_eq!(crowded.fitted(1280.0).icon, SMALLEST_ICON);
    }

    /// Each new size lets a centred surface jump.
    #[test]
    fn the_surface_keeps_its_size_when_apps_open() {
        let with = |pinned, slots| Layout {
            pinned,
            slots,
            ..DEFAULT
        };
        let usual = with(4, 4).surface();
        for slots in 4..=7 {
            assert_eq!(with(4, slots).surface(), usual, "{slots} apps");
        }
        assert!(with(4, 8).surface().0 > usual.0);
        // The outer names have their room even when it is full.
        for slots in 0..40 {
            for pinned in 0..=slots {
                assert!(with(pinned, slots).card_x() >= SIDE_ROOM);
            }
        }
    }

    #[test]
    fn dividers_shift_the_slots_behind_them() {
        let pitch = DEFAULT.pitch();
        assert_eq!(DEFAULT.center(3) - DEFAULT.center(2), pitch);
        assert_eq!(
            DEFAULT.center(4) - DEFAULT.center(3),
            pitch + DIVIDER + CELL_GAP
        );
        // Only pinned apps: a single divider, before "all apps".
        let pinned = Layout {
            slots: 4,
            ..DEFAULT
        };
        assert_eq!(pinned.split(), None);
        assert_eq!(
            pinned.center(4) - pinned.center(3),
            pitch + DIVIDER + CELL_GAP
        );
        // Nothing at all: just the "all apps" button.
        let empty = Layout {
            icon: 42.0,
            screen: None,
            pinned: 0,
            slots: 0,
        };
        assert_eq!(empty.card_width(), 42.0 + 24.0);
    }

    #[test]
    fn dividers_are_between_the_cells_beside_them() {
        let [split, end] = DEFAULT.dividers()[..] else {
            panic!("two dividers")
        };
        assert_eq!(split, (DEFAULT.center(3) + DEFAULT.center(4)) / 2.0);
        assert_eq!(end, (DEFAULT.center(5) + DEFAULT.center(6)) / 2.0);
    }

    #[test]
    fn finds_the_slot_under_the_pointer() {
        for pos in 0..=6 {
            assert_eq!(DEFAULT.slot_at(DEFAULT.center(pos)), Some(pos));
        }
        let [split, _] = DEFAULT.dividers()[..] else {
            panic!("two dividers")
        };
        assert_eq!(DEFAULT.slot_at(split), None);
        assert_eq!(DEFAULT.slot_at(-10.0), None);
    }

    #[test]
    fn the_wave_ends_after_two_cells() {
        assert!((falloff(0.0) - 1.0).abs() < 1e-6);
        assert!((falloff(1.0) - 0.5).abs() < 0.01);
        assert!((falloff(-2.0) - 1.0 / 6.0).abs() < 0.01);
        assert_eq!((falloff(3.0), falloff(7.5)), (0.0, 0.0));
        let steps: Vec<f32> = (0..=60).map(|i| falloff(i as f32 / 20.0)).collect();
        assert!(steps.is_sorted_by(|a, b| a >= b));
    }

    #[test]
    fn only_the_card_takes_input() {
        let (width, height) = DEFAULT.surface();
        let card = DEFAULT.region(Input::Card { gap: false });
        assert_eq!(card.width, DEFAULT.card_width() as i32);
        assert_eq!(card.height, 64);
        assert_eq!(card.y + card.height, height as i32 - 8);
        assert_eq!(card.x, DEFAULT.card_x().floor() as i32);
        assert_eq!(DEFAULT.region(Input::Card { gap: true }).height, 72);
        let strip = DEFAULT.region(Input::Strip);
        assert_eq!((strip.y, strip.height), (height as i32 - 2, 2));
        let all = DEFAULT.region(Input::Surface);
        assert_eq!((all.width, all.height), (width as i32, height as i32));
    }

    #[test]
    fn windows_shrink_to_the_middle_of_their_slot() {
        for pos in 0..DEFAULT.slots {
            let area = DEFAULT.icon_area(pos);
            assert_eq!((area.width, area.height), (48, 48));
            let middle = DEFAULT.card_x() + DEFAULT.center(pos);
            assert!((area.x as f32 + 24.0 - middle).abs() <= 1.0);
            // Inside the card.
            let card = DEFAULT.region(Input::Card { gap: false });
            assert!(area.y > card.y && area.y + area.height < card.y + card.height);
        }
    }
}
