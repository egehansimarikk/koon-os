use std::collections::BTreeSet;

use crate::keymap::Motion;

/// Selected rows, the keyboard cursor and the fixed end of a range.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Selection {
    rows: BTreeSet<usize>,
    cursor: Option<usize>,
    anchor: Option<usize>,
}

impl Selection {
    /// These rows, with the cursor on the first.
    pub fn of(rows: impl IntoIterator<Item = usize>) -> Self {
        let rows: BTreeSet<usize> = rows.into_iter().collect();
        let first = rows.first().copied();
        Self { rows, cursor: first, anchor: first }
    }

    pub fn contains(&self, row: usize) -> bool {
        self.rows.contains(&row)
    }

    pub fn rows(&self) -> &BTreeSet<usize> {
        &self.rows
    }

    pub fn cursor(&self) -> Option<usize> {
        self.cursor
    }

    /// The row, if it is the only one.
    pub fn single(&self) -> Option<usize> {
        self.rows.first().copied().filter(|_| self.rows.len() == 1)
    }

    pub fn click(&mut self, row: usize, toggle: bool, extend: bool) {
        match (toggle, extend) {
            (_, true) => self.extend_to(row),
            (true, false) => {
                if !self.rows.remove(&row) {
                    self.rows.insert(row);
                }
                self.cursor = Some(row);
                self.anchor = Some(row);
            }
            (false, false) => *self = Self::of([row]),
        }
    }

    fn extend_to(&mut self, row: usize) {
        let anchor = self.anchor.unwrap_or(row);
        self.rows = (anchor.min(row)..=anchor.max(row)).collect();
        self.cursor = Some(row);
        self.anchor = Some(anchor);
    }

    /// Moves the cursor among `len` items in rows of `columns`. `page` is the
    /// number of rows on a page.
    pub fn step(&mut self, motion: Motion, extend: bool, len: usize, columns: usize, page: usize) {
        let Some(last) = len.checked_sub(1) else { return };
        let Some(from) = self.cursor else {
            let start = if motion == Motion::Last { last } else { 0 };
            *self = Self::of([start]);
            return;
        };
        let back = |n: usize| if from >= n { from - n } else { from % columns };
        // Down from the last full row goes to the end of a shorter one.
        let ahead = |n: usize| {
            if from + n <= last {
                from + n
            } else if from / columns < last / columns {
                last
            } else {
                from
            }
        };
        let to = match motion {
            Motion::Left if columns > 1 => from.saturating_sub(1),
            Motion::Right if columns > 1 => (from + 1).min(last),
            Motion::Left | Motion::Right => return,
            Motion::Up => back(columns),
            Motion::Down => ahead(columns),
            Motion::PageUp => back(columns * page),
            Motion::PageDown => ahead(columns * page),
            Motion::First => 0,
            Motion::Last => last,
        };
        if extend {
            self.extend_to(to);
        } else {
            *self = Self::of([to]);
        }
    }

    pub fn select_all(&mut self, len: usize) {
        self.rows = (0..len).collect();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(s: &Selection) -> Vec<usize> {
        s.rows().iter().copied().collect()
    }

    #[test]
    fn clicks() {
        let mut s = Selection::default();
        s.click(2, false, false);
        s.click(5, true, false);
        assert_eq!(rows(&s), [2, 5]);
        s.click(2, true, false);
        assert_eq!((rows(&s), s.single()), (vec![5], Some(5)));
        s.click(4, false, false);
        s.click(6, false, true);
        assert_eq!(rows(&s), [4, 5, 6]);
        // The other end stays fixed.
        s.click(3, false, true);
        assert_eq!(rows(&s), [3, 4]);
    }

    #[test]
    fn keys_in_a_grid() {
        // 0 1 2 3
        // 4 5 6 7
        // 8 9
        let mut s = Selection::default();
        let mut step = |motion, extend| {
            s.step(motion, extend, 10, 4, 2);
            (s.cursor().unwrap(), s.rows().len())
        };
        assert_eq!(step(Motion::Down, false), (0, 1));
        assert_eq!(step(Motion::Up, false), (0, 1));
        assert_eq!(step(Motion::Right, false), (1, 1));
        assert_eq!(step(Motion::Down, false), (5, 1));
        assert_eq!(step(Motion::Right, false), (6, 1));
        assert_eq!(step(Motion::Down, false), (9, 1));
        assert_eq!(step(Motion::Down, false), (9, 1));
        assert_eq!(step(Motion::PageUp, false), (1, 1));
        assert_eq!(step(Motion::Last, true), (9, 9));
        let mut empty = Selection::default();
        empty.step(Motion::Down, false, 0, 1, 10);
        assert_eq!(empty, Selection::default());
    }
}
