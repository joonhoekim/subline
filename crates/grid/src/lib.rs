//! Where a direction leads: from a cell of a grid to the one beside it, from a tile
//! to the tile beside it, and into the next cell at the tile level with the one left. Cells are
//! numbers and tiles plain rectangles, in whole px or in fractions, so any window manager can
//! keep its own windows and ask.

use subline_geom::{Coord, Point, Rect};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dir {
    Left,
    Right,
    Up,
    Down,
}

impl Dir {
    pub fn name(self) -> &'static str {
        match self {
            Self::Left => "left",
            Self::Right => "right",
            Self::Up => "up",
            Self::Down => "down",
        }
    }

    /// Columns and rows one step goes.
    pub fn delta(self) -> (isize, isize) {
        match self {
            Self::Left => (-1, 0),
            Self::Right => (1, 0),
            Self::Up => (0, -1),
            Self::Down => (0, 1),
        }
    }

    pub fn horizontal(self) -> bool {
        matches!(self, Self::Left | Self::Right)
    }

    /// Left or above what it is beside.
    pub fn first(self) -> bool {
        matches!(self, Self::Left | Self::Up)
    }
}

/// `rows` × `columns` cells, numbered row by row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Grid {
    pub rows: usize,
    pub columns: usize,
}

impl Grid {
    pub const fn new(rows: usize, columns: usize) -> Self {
        Self { rows, columns }
    }

    pub fn cells(self) -> usize {
        self.rows * self.columns
    }

    /// Row and column of cell `index`.
    pub fn cell_of(self, index: usize) -> (usize, usize) {
        let columns = self.columns.max(1);
        (index / columns, index % columns)
    }

    pub fn index(self, row: usize, column: usize) -> Option<usize> {
        (row < self.rows && column < self.columns).then_some(row * self.columns + column)
    }

    /// The cell `dx` columns and `dy` rows from `index`, if there is one: the edges do not wrap.
    pub fn beside(self, index: usize, dx: isize, dy: isize) -> Option<usize> {
        let (r, c) = self.cell_of(index);
        self.index(r.checked_add_signed(dy)?, c.checked_add_signed(dx)?)
    }

    pub fn towards(self, index: usize, dir: Dir) -> Option<usize> {
        let (dx, dy) = dir.delta();
        self.beside(index, dx, dy)
    }

    /// Cell `index` of grid `was` in this one, the middles lined up and cells past the edge
    /// moved to the nearest one there.
    pub fn centred(self, index: usize, was: Grid) -> usize {
        let along = |at: usize, was: usize, now: usize| {
            (at as isize - (was as isize - 1) / 2 + (now as isize - 1) / 2)
                .clamp(0, now as isize - 1) as usize
        };
        let (cols_was, cols_now) = (was.columns.max(1), self.columns.max(1));
        along(index / cols_was, was.rows.max(1), self.rows.max(1)) * cols_now
            + along(index % cols_was, cols_was, cols_now)
    }

    /// Where cell `index` goes in this grid: `centred` from grid `was`, or from a list of
    /// cells (`None`) row by row, those past the last cell into it.
    pub fn cell_from(self, index: usize, was: Option<Grid>) -> usize {
        match was {
            Some(was) => self.centred(index, was),
            None => index.min(self.cells().max(1) - 1),
        }
    }
}

impl From<(usize, usize)> for Grid {
    fn from((rows, columns): (usize, usize)) -> Self {
        Self::new(rows, columns)
    }
}

/// A coordinate tiles can be measured in.
pub trait Unit: Coord {
    const ZERO: Self;
    /// How far apart two edges may be and still meet: a px or a point, for rounding.
    const SLACK: Self;
    fn to_f64(self) -> f64;
}

impl Unit for i32 {
    const ZERO: Self = 0;
    const SLACK: Self = 1;
    fn to_f64(self) -> f64 {
        self as f64
    }
}

impl Unit for f64 {
    const ZERO: Self = 0.0;
    const SLACK: Self = 1.0;
    fn to_f64(self) -> f64 {
        self
    }
}

fn apart<N: Unit>(a: N, b: N) -> N {
    if a < b { b - a } else { a - b }
}

fn min<N: Unit>(a: N, b: N) -> N {
    if b < a { b } else { a }
}

fn max<N: Unit>(a: N, b: N) -> N {
    if a < b { b } else { a }
}

fn center<N: Unit>(r: &Rect<N>) -> Point<f64> {
    Point::new(
        r.x.to_f64() + r.w.to_f64() / 2.0,
        r.y.to_f64() + r.h.to_f64() / 2.0,
    )
}

/// The tile beside `rects[from]` towards `dir`: the one sharing the most of that side, then the
/// nearest, then the first.
pub fn neighbor<N: Unit>(rects: &[Rect<N>], from: usize, dir: Dir) -> Option<usize> {
    let r = rects.get(from)?;
    let meet = |a: N, b: N| apart(a, b) <= N::SLACK;
    let touching = |c: &Rect<N>| match dir {
        Dir::Left => meet(c.right(), r.x),
        Dir::Right => meet(r.right(), c.x),
        Dir::Up => meet(c.bottom(), r.y),
        Dir::Down => meet(r.bottom(), c.y),
    };
    let overlap = |c: &Rect<N>| {
        match dir.horizontal() {
            true => min(r.bottom(), c.bottom()) - max(r.y, c.y),
            false => min(r.right(), c.right()) - max(r.x, c.x),
        }
        .to_f64()
    };
    let distance = |c: &Rect<N>| {
        let (a, b) = (center(r), center(c));
        (a.x - b.x).hypot(a.y - b.y)
    };
    rects
        .iter()
        .enumerate()
        .filter(|&(i, c)| i != from && touching(c) && overlap(c) > 0.0)
        .min_by(|(_, a), (_, b)| {
            overlap(b)
                .total_cmp(&overlap(a))
                .then(distance(a).total_cmp(&distance(b)))
        })
        .map(|(i, _)| i)
}

/// Coming into `area` moving `dir`, the tile on the side entered that spans `along` (the other
/// axis' position), or the nearest to it on that side.
pub fn entered<N: Unit>(rects: &[Rect<N>], area: Rect<N>, dir: Dir, along: f64) -> Option<usize> {
    let on = |a: N, b: N| apart(a, b) < N::SLACK;
    let on_side = |c: &Rect<N>| match dir {
        Dir::Right => on(c.x, area.x),
        Dir::Left => on(c.right(), area.right()),
        Dir::Down => on(c.y, area.y),
        Dir::Up => on(c.bottom(), area.bottom()),
    };
    let gap = |c: &Rect<N>| {
        let (from, to) = if dir.horizontal() {
            (c.y, c.bottom())
        } else {
            (c.x, c.right())
        };
        let (from, to) = (from.to_f64(), to.to_f64());
        if along < from {
            from - along
        } else if along > to {
            along - to
        } else {
            0.0
        }
    };
    rects
        .iter()
        .enumerate()
        .filter(|(_, c)| on_side(c))
        .min_by(|(_, a), (_, b)| gap(a).total_cmp(&gap(b)))
        .map(|(i, _)| i)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cells_beside_stop_at_the_edges() {
        let g = Grid::new(2, 3);
        assert_eq!(g.cell_of(4), (1, 1));
        assert_eq!(g.index(1, 2), Some(5));
        assert_eq!(g.index(2, 0), None);
        assert_eq!(g.beside(4, 1, 0), Some(5));
        assert_eq!(
            g.beside(5, 1, 0),
            None,
            "the end of a row does not wrap to the next"
        );
        assert_eq!(g.beside(3, -1, 0), None);
        assert_eq!(g.towards(1, Dir::Down), Some(4));
        assert_eq!(g.towards(4, Dir::Down), None);
        assert_eq!(g.towards(1, Dir::Up), None);
        assert_eq!(g.beside(0, 2, 1), Some(5));
    }

    #[test]
    fn centred_cells() {
        let (five, three) = (Grid::new(5, 5), Grid::new(3, 3));
        assert_eq!(three.centred(12, five), 4, "the middle stays the middle");
        assert_eq!(three.centred(6, five), 0);
        assert_eq!(
            three.centred(0, five),
            0,
            "a corner past the edge goes to the nearest"
        );
        assert_eq!(five.centred(4, three), 12);
        assert_eq!(five.centred(0, three), 6, "a bigger grid adds cells around");
        assert_eq!(three.centred(1, Grid::new(1, 3)), 4);
    }

    #[test]
    fn cells_fill_a_grid_row_by_row() {
        let g = Grid::new(2, 2);
        assert_eq!(
            (0..6).map(|i| g.cell_from(i, None)).collect::<Vec<_>>(),
            [0, 1, 2, 3, 3, 3]
        );
        assert_eq!(
            Grid::new(1, 1).cell_from(4, Some(Grid::new(3, 3))),
            0,
            "everything into the one cell left"
        );
        assert_eq!(g.cell_from(8, Some(Grid::new(3, 3))), 3);
    }

    const AREA: Rect = Rect {
        x: 0,
        y: 0,
        w: 1200,
        h: 800,
    };

    /// One tile on the left, two stacked on the right.
    fn three() -> [Rect; 3] {
        [
            Rect::new(0, 0, 600, 800),
            Rect::new(600, 0, 600, 400),
            Rect::new(600, 400, 600, 400),
        ]
    }

    #[test]
    fn neighbors_are_found_by_their_shared_side() {
        let rects = three();
        assert_eq!(
            neighbor(&rects, 0, Dir::Right),
            Some(1),
            "the upper of the two shares as much, nearer first"
        );
        assert_eq!(neighbor(&rects, 2, Dir::Left), Some(0));
        assert_eq!(neighbor(&rects, 1, Dir::Down), Some(2));
        assert_eq!(neighbor(&rects, 2, Dir::Up), Some(1));
        assert_eq!(neighbor(&rects, 0, Dir::Left), None, "past the cell's edge");
        assert_eq!(neighbor(&rects, 1, Dir::Up), None);
        assert_eq!(neighbor(&rects, 3, Dir::Up), None);
        assert_eq!(
            entered(&rects, AREA, Dir::Left, 200.0),
            Some(1),
            "coming in from the right, at the height of the upper one"
        );
        assert_eq!(entered(&rects, AREA, Dir::Left, 600.0), Some(2));
        assert_eq!(entered(&rects, AREA, Dir::Right, 700.0), Some(0));
        assert_eq!(entered(&rects, AREA, Dir::Up, 100.0), Some(0));
        assert_eq!(entered(&rects, AREA, Dir::Up, 1000.0), Some(2));
    }

    #[test]
    fn the_most_shared_side_wins() {
        let rects = [
            Rect::new(0, 0, 600, 800),
            Rect::new(600, 0, 600, 300),
            Rect::new(600, 300, 600, 500),
        ];
        assert_eq!(neighbor(&rects, 0, Dir::Right), Some(2));
        let apart = [Rect::new(0, 0, 600, 800), Rect::new(602, 0, 600, 800)];
        assert_eq!(
            neighbor(&apart, 0, Dir::Right),
            None,
            "a gap is not a shared side"
        );
    }

    #[test]
    fn fractions_of_points() {
        let third = 1000.0 / 3.0;
        let rects = [
            Rect::new(0.0, 0.0, third, 600.0),
            Rect::new(third, 0.0, third, 600.0),
            Rect::new(third + third, 0.0, 1000.0 - (third + third), 300.0),
            Rect::new(third + third, 300.0, 1000.0 - (third + third), 300.0),
        ];
        let area = Rect::new(0.0, 0.0, 1000.0, 600.0);
        assert_eq!(neighbor(&rects, 0, Dir::Right), Some(1));
        assert_eq!(neighbor(&rects, 1, Dir::Right), Some(2));
        assert_eq!(neighbor(&rects, 3, Dir::Left), Some(1));
        assert_eq!(neighbor(&rects, 2, Dir::Down), Some(3));
        assert_eq!(neighbor(&rects, 1, Dir::Up), None);
        assert_eq!(
            entered(&rects, area, Dir::Left, 450.0),
            Some(3),
            "the right edge, rounded or not"
        );
        assert_eq!(entered(&rects, area, Dir::Down, 500.0), Some(1));
        assert_eq!(entered(&rects, area, Dir::Up, 999.5), Some(3));
        assert_eq!(entered(&rects, area, Dir::Down, 999.5), Some(2));
        let offset = [
            Rect::new(-1440.5, 25.25, 720.25, 875.0),
            Rect::new(-720.25, 25.25, 720.25, 875.0),
        ];
        assert_eq!(
            neighbor(&offset, 1, Dir::Left),
            Some(0),
            "on a display left of the main one"
        );
        assert_eq!(
            entered(
                &offset,
                Rect::new(-1440.5, 25.25, 1440.5, 875.0),
                Dir::Right,
                0.0
            ),
            Some(0)
        );
    }
}
