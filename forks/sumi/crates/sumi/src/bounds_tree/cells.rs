//! mirin: the small bounds of a frame, by the cells of a grid they reach
//! into. Most of what a page draws is small and touches its neighbours
//! alone: a card's text, its fill. Asking a cell looks at the few bounds
//! there, where the tree is gone down (and grows) with every one of a page's
//! thousands. Bounds that are large, out of the grid, or in a cell that is
//! full stay in the tree, so neither a heap of bounds nor a wide one costs
//! more than it did.

use super::Key;
use crate::Bounds;

/// A cell's side, in the bounds' own unit (device pixels in a scene).
const SIDE: f32 = 64.;
/// Cells across and down: windows up to 8192 by 4096 are all in it.
const COLUMNS: usize = 128;
const ROWS: usize = 64;
/// The most cells one bounds is put in.
const MOST_CELLS: usize = 9;
/// The most bounds kept in one cell.
const MOST_IN_CELL: usize = 48;

#[derive(Debug)]
pub(super) struct Cells<U: Clone + std::fmt::Debug + Default + PartialEq> {
    /// Row after row; none until the first bounds is put in.
    cells: Vec<Vec<(Bounds<U>, Key)>>,
    /// The cells with anything in them.
    used: Vec<u16>,
}

impl<U: Clone + std::fmt::Debug + Default + PartialEq> Default for Cells<U> {
    fn default() -> Self {
        Self {
            cells: Vec::new(),
            used: Vec::new(),
        }
    }
}

/// The first and last column and row that bounds reach into, both within the
/// grid, and whether the bounds are.
struct Reach {
    columns: (usize, usize),
    rows: (usize, usize),
    inside: bool,
}

impl Reach {
    fn of<U>(bounds: &Bounds<U>) -> Self
    where
        U: Copy
            + Into<f32>
            + std::ops::Add<U, Output = U>
            + Clone
            + std::fmt::Debug
            + Default
            + PartialEq,
    {
        let (x, y): (f32, f32) = (bounds.origin.x.into(), bounds.origin.y.into());
        // Summed as `Bounds::intersects` sums them.
        let far_x: f32 = (bounds.origin.x + bounds.size.width).into();
        let far_y: f32 = (bounds.origin.y + bounds.size.height).into();
        // `as` keeps what is out of the grid at its edge, and not-a-number at 0.
        let cells = |at: f32, far: f32, count: usize| {
            let cell = |at: f32| ((at / SIDE) as usize).min(count - 1);
            (cell(at.min(far)), cell(at.max(far)))
        };
        Self {
            columns: cells(x, far_x, COLUMNS),
            rows: cells(y, far_y, ROWS),
            inside: x >= 0.
                && y >= 0.
                && far_x >= x
                && far_y >= y
                && far_x < COLUMNS as f32 * SIDE
                && far_y < ROWS as f32 * SIDE,
        }
    }

    fn cells(&self) -> impl Iterator<Item = usize> + use<> {
        let (first, last) = self.columns;
        (self.rows.0..=self.rows.1)
            .flat_map(move |row| (first..=last).map(move |column| row * COLUMNS + column))
    }

    fn len(&self) -> usize {
        let across = |(first, last): (usize, usize)| last - first + 1;
        across(self.columns) * across(self.rows)
    }
}

impl<U> Cells<U>
where
    U: Copy
        + Into<f32>
        + std::ops::Add<U, Output = U>
        + PartialOrd
        + Clone
        + std::fmt::Debug
        + Default
        + PartialEq,
{
    pub(super) fn clear(&mut self) {
        for cell in self.used.drain(..) {
            self.cells[cell as usize].clear();
        }
    }

    /// Keep `bounds` here, or say that the tree has to.
    pub(super) fn insert(&mut self, bounds: Bounds<U>, key: Key) -> bool {
        let reach = Reach::of(&bounds);
        if !reach.inside || reach.len() > MOST_CELLS {
            return false;
        }
        if self.cells.is_empty() {
            self.cells.resize(COLUMNS * ROWS, Vec::new());
        }
        if reach
            .cells()
            .any(|cell| self.cells[cell].len() >= MOST_IN_CELL)
        {
            return false;
        }
        for at in reach.cells() {
            let cell = &mut self.cells[at];
            if cell.is_empty() {
                self.used.push(at as u16);
            }
            cell.push((bounds, key));
        }
        true
    }

    /// The highest key among the bounds here that intersect `query`.
    pub(super) fn max_key(&self, query: &Bounds<U>) -> Option<Key> {
        let mut highest = None;
        if self.used.is_empty() {
            return highest;
        }
        let mut look = |cell: usize| {
            for (bounds, key) in &self.cells[cell] {
                if Some(*key) > highest && query.intersects(bounds) {
                    highest = Some(*key);
                }
            }
        };
        let reach = Reach::of(query);
        if reach.len() <= self.used.len() {
            reach.cells().for_each(&mut look);
        } else {
            self.used.iter().for_each(|&cell| look(cell as usize));
        }
        highest
    }
}
