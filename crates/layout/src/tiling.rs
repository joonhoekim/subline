//! How one grid cell's tiles are laid out. Everything that depends on the way of laying them out
//! is asked here; the cell and the grid know only tiles in order.

use crate::bsp::{self, Dir, Node, Rect, Seam, Shape};

/// A cell's tiles, none when the cell is empty. Tiles are numbered in the order they are held.
#[derive(Debug, Clone, PartialEq)]
pub enum Tiling<W> {
    /// Binary splits along the longer side.
    Bsp(Option<Node<W>>),
}

impl<W> Default for Tiling<W> {
    fn default() -> Self {
        Self::Bsp(None)
    }
}

impl<W> Tiling<W> {
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn len(&self) -> usize {
        match self {
            Self::Bsp(tiles) => tiles.as_ref().map_or(0, Node::len),
        }
    }

    pub fn leaves(&self) -> Vec<&W> {
        match self {
            Self::Bsp(tiles) => tiles.as_ref().map(Node::leaves).unwrap_or_default(),
        }
    }

    pub fn rects(&self, area: Rect) -> Vec<Rect> {
        match self {
            Self::Bsp(tiles) => tiles.as_ref().map(|t| t.rects(area)).unwrap_or_default(),
        }
    }

    pub fn seams(&self, area: Rect) -> Vec<Seam> {
        match self {
            Self::Bsp(tiles) => tiles.as_ref().map(|t| t.seams(area)).unwrap_or_default(),
        }
    }

    /// The share tile `index` has of what it shares; None for a lone tile.
    pub fn share(&self, index: usize) -> Option<f64> {
        match self {
            Self::Bsp(tiles) => tiles.as_ref()?.share(index),
        }
    }

    pub(crate) fn set_share(&mut self, index: usize, share: f64) -> bool {
        match self {
            Self::Bsp(tiles) => tiles.as_mut().is_some_and(|t| t.set_share(index, share)),
        }
    }

    /// The first part's share at seam `split`.
    pub(crate) fn ratio(&mut self, split: usize) -> Option<f64> {
        match self {
            Self::Bsp(tiles) => tiles.as_mut()?.ratio(split),
        }
    }

    pub(crate) fn set_ratio(&mut self, split: usize, ratio: f64) -> bool {
        match self {
            Self::Bsp(tiles) => tiles.as_mut().is_some_and(|t| t.set_ratio(split, ratio)),
        }
    }

    pub(crate) fn leaf_mut(&mut self, index: usize) -> Option<&mut W> {
        match self {
            Self::Bsp(tiles) => tiles.as_mut()?.leaf_mut(index),
        }
    }

    pub(crate) fn swap(&mut self, a: usize, b: usize) {
        match self {
            Self::Bsp(tiles) => {
                if let Some(tiles) = tiles {
                    tiles.swap(a, b);
                }
            }
        }
    }

    /// `window` comes in as a new window does, tile `at` the focused one; returns its tile.
    pub(crate) fn add(&mut self, at: usize, window: W) -> usize {
        match self {
            Self::Bsp(tiles) => match tiles.take() {
                None => {
                    *tiles = Some(Node::Leaf(window));
                    0
                }
                Some(node) => {
                    let (node, index) = node.split(at, window);
                    *tiles = Some(node);
                    index
                }
            },
        }
    }

    /// `window` comes in on the `dir` side of tile `at`, the tiles laid out in `area`; returns
    /// its tile.
    pub(crate) fn add_beside(&mut self, at: usize, window: W, dir: Dir, area: Rect) -> usize {
        match self {
            Self::Bsp(tiles) => {
                let Some(node) = tiles.take() else {
                    *tiles = Some(Node::Leaf(window));
                    return 0;
                };
                let flip = dir.horizontal() != bsp::side_by_side(&node.rects(area)[at], false);
                let (node, index) = node.split_with(at, window, dir.first(), flip);
                *tiles = Some(node);
                index
            }
        }
    }

    /// Takes tile `index` out: its window, and the tile that takes the focus it had.
    pub(crate) fn remove(&mut self, index: usize) -> Option<(W, usize)> {
        match self {
            Self::Bsp(tiles) => {
                let (rest, window, heir) = tiles.take()?.remove(index);
                *tiles = rest;
                Some((window, heir))
            }
        }
    }

    pub(crate) fn map<V>(self, f: &mut impl FnMut(W) -> V) -> Tiling<V> {
        match self {
            Self::Bsp(tiles) => Tiling::Bsp(tiles.map(|t| t.map(f))),
        }
    }

    /// What a session keeps of the tiles; None for an empty cell.
    pub fn shape(&self) -> Option<Shape> {
        match self {
            Self::Bsp(tiles) => tiles.as_ref().map(Node::shape),
        }
    }

    /// `shape` filled with `windows` in order; a tile whose window is missing gives its place up.
    pub(crate) fn from_shape(shape: &Shape, windows: &mut impl Iterator<Item = Option<W>>) -> Self {
        Self::Bsp(Node::from_shape(shape, windows))
    }

    #[cfg(any(test, debug_assertions))]
    pub(crate) fn check(&self, area: Rect) -> Result<(), String> {
        match self {
            Self::Bsp(Some(tiles)) => tiles.check(area),
            Self::Bsp(None) => Ok(()),
        }
    }
}
