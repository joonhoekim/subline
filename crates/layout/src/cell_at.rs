//! A cell by where it is: columns right of the grid's middle cell and rows above it.

use std::fmt;

use serde::{Deserialize, Serialize};

/// The middle cell is `0,0`; x grows to the right, y upward. Written `x,y`, and `[x, y]` in a
/// document.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(from = "[i32; 2]", into = "[i32; 2]")]
pub struct CellAt {
    pub x: i32,
    pub y: i32,
}

impl CellAt {
    pub const MIDDLE: Self = Self { x: 0, y: 0 };

    pub fn new(x: i32, y: i32) -> Self {
        Self { x, y }
    }

    /// The cell at `index`, row by row from the top left, of a grid of `rows` and `columns`.
    pub fn of(index: usize, (rows, columns): (usize, usize)) -> Self {
        let (row, column) = (index / columns.max(1), index % columns.max(1));
        Self {
            x: column as i32 - (columns / 2) as i32,
            y: (rows / 2) as i32 - row as i32,
        }
    }

    /// Its index, row by row from the top left, when the grid has it.
    pub fn index(self, (rows, columns): (usize, usize)) -> Option<usize> {
        let column = usize::try_from(self.x + (columns / 2) as i32).ok()?;
        let row = usize::try_from((rows / 2) as i32 - self.y).ok()?;
        (column < columns && row < rows).then_some(row * columns + column)
    }

    /// `x,y`.
    pub fn parse(text: &str) -> Option<Self> {
        let (x, y) = text.split_once(',')?;
        Some(Self {
            x: x.trim().parse().ok()?,
            y: y.trim().parse().ok()?,
        })
    }
}

impl From<[i32; 2]> for CellAt {
    fn from([x, y]: [i32; 2]) -> Self {
        Self { x, y }
    }
}

impl From<CellAt> for [i32; 2] {
    fn from(at: CellAt) -> Self {
        [at.x, at.y]
    }
}

impl fmt::Display for CellAt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{},{}", self.x, self.y)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_middle_is_naught_and_up_is_more() {
        let size = (3, 3);
        assert_eq!(CellAt::of(4, size), CellAt::MIDDLE);
        assert_eq!(CellAt::of(0, size), CellAt::new(-1, 1));
        assert_eq!(CellAt::of(8, size), CellAt::new(1, -1));
        assert_eq!(CellAt::of(12, (5, 5)), CellAt::MIDDLE);
        for i in 0..15 {
            assert_eq!(CellAt::of(i, (3, 5)).index((3, 5)), Some(i));
        }
        assert_eq!(CellAt::new(2, 0).index(size), None);
        assert_eq!(CellAt::new(0, -2).index(size), None);
        assert_eq!(CellAt::parse("-1, 1"), Some(CellAt::new(-1, 1)));
        assert_eq!(CellAt::parse("1"), None);
        assert_eq!(CellAt::new(-1, 0).to_string(), "-1,0");
        assert_eq!(
            serde_json::to_string(&CellAt::new(1, -1)).unwrap(),
            "[1,-1]"
        );
    }
}
