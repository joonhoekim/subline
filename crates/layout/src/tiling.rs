//! How one grid cell's tiles are laid out. Everything that depends on the way of laying them out
//! is asked here; the cell and the grid know only tiles in order.

use serde::{Deserialize, Serialize};

use crate::{
    bsp::{self, Dir, Node, Rect, Seam, Shape},
    main_tiles::{MainRule, MainShape, MainTiles, Spot},
};

/// A closed set of names: each variant and the word that names it in the settings and in what
/// is saved, the first the default.
macro_rules! named {
    ($(#[doc = $doc:literal])* $set:ident {
        $(#[doc = $first_doc:literal])* $first:ident = $first_word:literal,
        $($(#[doc = $variant_doc:literal])* $variant:ident = $word:literal),+ $(,)?
    }) => {
        $(#[doc = $doc])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
        pub enum $set {
            $(#[doc = $first_doc])*
            #[default]
            $first,
            $($(#[doc = $variant_doc])* $variant,)+
        }

        impl $set {
            pub const ALL: &'static [Self] = &[Self::$first, $(Self::$variant,)+];
            pub const NAMES: &'static [&'static str] = &[$first_word, $($word,)+];

            pub const fn name(self) -> &'static str {
                match self {
                    Self::$first => $first_word,
                    $(Self::$variant => $word,)+
                }
            }

            pub fn named(word: &str) -> Option<Self> {
                Self::ALL.iter().copied().find(|c| c.name() == word)
            }
        }
    };
}
pub(crate) use named;

named! {
    /// The ways a cell's tiles are split.
    TileMode {
        /// Binary splits along the longer side.
        Bsp = "bsp",
        /// One main tile and the rest.
        Main = "main",
    }
}

impl Serialize for TileMode {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.name())
    }
}

impl<'de> Deserialize<'de> for TileMode {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let word = String::deserialize(deserializer)?;
        Self::named(&word).ok_or_else(|| serde::de::Error::unknown_variant(&word, Self::NAMES))
    }
}

impl TileMode {
    pub fn next(self) -> Self {
        match self {
            Self::Bsp => Self::Main,
            Self::Main => Self::Bsp,
        }
    }
}

/// What is kept of a cell's tiles, to be filled with its windows in order.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum TileShape {
    Main(MainShape),
    Bsp(Shape),
}

impl TileShape {
    /// How many windows it holds; none for a main tile and its side, which hold any.
    pub fn holds(&self) -> Option<usize> {
        fn leaves(shape: &Shape) -> usize {
            match shape {
                Shape::Leaf => 1,
                Shape::Split { first, second, .. } => leaves(first) + leaves(second),
            }
        }
        match self {
            Self::Main(_) => None,
            Self::Bsp(shape) => Some(leaves(shape)),
        }
    }

    /// Every share in it is a number from 0 to 1.
    pub fn fits(&self) -> bool {
        fn share(r: f64) -> bool {
            (0.0..=1.0).contains(&r)
        }
        fn splits(shape: &Shape) -> bool {
            match shape {
                Shape::Leaf => true,
                Shape::Split {
                    ratio,
                    first,
                    second,
                    ..
                } => share(*ratio) && splits(first) && splits(second),
            }
        }
        match self {
            Self::Main(m) => share(m.main),
            Self::Bsp(shape) => splits(shape),
        }
    }

    pub fn mode(&self) -> TileMode {
        match self {
            Self::Main(_) => TileMode::Main,
            Self::Bsp(_) => TileMode::Bsp,
        }
    }
}

/// A cell's tiles, none when the cell is empty. Tiles are numbered in the order they are held.
#[derive(Debug, Clone, PartialEq)]
pub enum Tiling<W> {
    Bsp(Option<Node<W>>),
    Main(MainTiles<W>),
}

impl<W> Default for Tiling<W> {
    fn default() -> Self {
        Self::Bsp(None)
    }
}

impl<W> Tiling<W> {
    pub(crate) fn empty(mode: TileMode, share: f64, rule: MainRule) -> Self {
        match mode {
            TileMode::Bsp => Self::Bsp(None),
            TileMode::Main => Self::Main(MainTiles::new(Vec::new(), share, rule)),
        }
    }

    pub fn mode(&self) -> TileMode {
        match self {
            Self::Bsp(_) => TileMode::Bsp,
            Self::Main(_) => TileMode::Main,
        }
    }

    /// The same tiles in order split the `mode` way, and where tile `active` is then. Going to a
    /// main tile, the focused tile becomes it, with `share` of the cell.
    pub(crate) fn into_mode(
        self,
        mode: TileMode,
        active: usize,
        share: f64,
        rule: MainRule,
    ) -> (Self, usize) {
        match (self, mode) {
            (Self::Bsp(tiles), TileMode::Main) => {
                let mut windows = tiles.map(Node::into_leaves).unwrap_or_default();
                if active < windows.len() {
                    let focused = windows.remove(active);
                    windows.insert(0, focused);
                }
                (Self::Main(MainTiles::new(windows, share, rule)), 0)
            }
            (Self::Main(tiles), TileMode::Bsp) => {
                let mut bsp = Self::Bsp(None);
                let mut last = 0;
                for window in tiles.into_windows() {
                    last = bsp.add(last, window);
                }
                (bsp, active)
            }
            (same @ Self::Bsp(_), TileMode::Bsp) | (same @ Self::Main(_), TileMode::Main) => {
                (same, active)
            }
        }
    }

    /// The main tile's share, where there is one.
    pub(crate) fn main_share(&self) -> Option<f64> {
        match self {
            Self::Bsp(_) => None,
            Self::Main(tiles) => Some(tiles.main_share()),
        }
    }

    pub(crate) fn main_rule(&self) -> Option<MainRule> {
        match self {
            Self::Bsp(_) => None,
            Self::Main(tiles) => Some(tiles.rule()),
        }
    }

    pub(crate) fn set_main_rule(&mut self, rule: MainRule) {
        match self {
            Self::Bsp(_) => {}
            Self::Main(tiles) => tiles.set_rule(rule),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn len(&self) -> usize {
        match self {
            Self::Bsp(tiles) => tiles.as_ref().map_or(0, Node::leaf_count),
            Self::Main(tiles) => tiles.windows().len(),
        }
    }

    pub fn leaves(&self) -> Vec<&W> {
        match self {
            Self::Bsp(tiles) => tiles.as_ref().map(Node::leaves).unwrap_or_default(),
            Self::Main(tiles) => tiles.windows().iter().collect(),
        }
    }

    pub fn rects(&self, area: Rect) -> Vec<Rect> {
        match self {
            Self::Bsp(tiles) => tiles.as_ref().map(|t| t.rects(area)).unwrap_or_default(),
            Self::Main(tiles) => tiles.rects(area),
        }
    }

    pub fn seams(&self, area: Rect) -> Vec<Seam> {
        match self {
            Self::Bsp(tiles) => tiles.as_ref().map(|t| t.seams(area)).unwrap_or_default(),
            Self::Main(tiles) => tiles.seams(area),
        }
    }

    /// The share tile `index` has of what it shares; None for a lone tile.
    pub fn share(&self, index: usize) -> Option<f64> {
        match self {
            Self::Bsp(tiles) => tiles.as_ref()?.share(index),
            Self::Main(tiles) => tiles.share(index),
        }
    }

    pub(crate) fn set_share(&mut self, index: usize, share: f64) -> bool {
        match self {
            Self::Bsp(tiles) => tiles.as_mut().is_some_and(|t| t.set_share(index, share)),
            Self::Main(tiles) => tiles.set_share(index, share),
        }
    }

    /// The first part's share at the seam of `SeamKind::Split(split)`.
    pub(crate) fn ratio(&mut self, split: usize) -> Option<f64> {
        match self {
            Self::Bsp(tiles) => tiles.as_mut()?.ratio(split),
            Self::Main(tiles) => tiles.ratio(split),
        }
    }

    pub(crate) fn set_ratio(&mut self, split: usize, ratio: f64) -> bool {
        match self {
            Self::Bsp(tiles) => tiles.as_mut().is_some_and(|t| t.set_ratio(split, ratio)),
            Self::Main(tiles) => tiles.set_ratio(split, ratio),
        }
    }

    pub(crate) fn leaf_mut(&mut self, index: usize) -> Option<&mut W> {
        match self {
            Self::Bsp(tiles) => tiles.as_mut()?.leaf_mut(index),
            Self::Main(tiles) => tiles.window_mut(index),
        }
    }

    pub(crate) fn swap(&mut self, a: usize, b: usize) {
        match self {
            Self::Bsp(tiles) => {
                if let Some(tiles) = tiles {
                    tiles.swap(a, b);
                }
            }
            Self::Main(tiles) => tiles.swap(a, b),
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
            Self::Main(tiles) => tiles.add(window),
        }
    }

    /// Where a tile put on the `dir` side of tile `at` goes when that is a place among the tiles
    /// in order (`Spot::Before`) or nowhere that way (`Spot::Middle`); None where it splits tile
    /// `at`, which `add_beside` does.
    pub(crate) fn spot(&self, at: usize, dir: Dir, area: Rect) -> Option<Spot> {
        match self {
            Self::Bsp(_) => None,
            Self::Main(tiles) => Some(tiles.spot(at, dir, area)),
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
            Self::Main(tiles) => match tiles.spot(at, dir, area) {
                Spot::Before(index) => tiles.insert(index, window),
                Spot::Middle => tiles.add(window),
            },
        }
    }

    /// `window` takes place `index` among the tiles in order; returns its tile. Binary splits
    /// have no such place: it shares the tile there.
    pub(crate) fn insert(&mut self, index: usize, window: W) -> usize {
        match self {
            Self::Bsp(_) => self.add(index.min(self.len().saturating_sub(1)), window),
            Self::Main(tiles) => tiles.insert(index, window),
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
            Self::Main(tiles) => tiles.remove(index),
        }
    }

    pub(crate) fn map<V>(self, f: &mut impl FnMut(W) -> V) -> Tiling<V> {
        match self {
            Self::Bsp(tiles) => Tiling::Bsp(tiles.map(|t| t.map(f))),
            Self::Main(tiles) => Tiling::Main(tiles.map(f)),
        }
    }

    /// What a session keeps of the tiles; None for an empty cell.
    pub fn shape(&self) -> Option<TileShape> {
        match self {
            Self::Bsp(tiles) => tiles.as_ref().map(|t| TileShape::Bsp(t.shape())),
            Self::Main(tiles) => {
                (!tiles.windows().is_empty()).then(|| TileShape::Main(tiles.shape()))
            }
        }
    }

    /// `shape` filled with `windows` in order; a tile whose window is missing gives its place up.
    pub(crate) fn from_shape(
        shape: &TileShape,
        windows: &mut impl Iterator<Item = Option<W>>,
        rule: MainRule,
    ) -> Self {
        match shape {
            TileShape::Bsp(shape) => Self::Bsp(Node::from_shape(shape, windows)),
            TileShape::Main(shape) => Self::Main(MainTiles::new(
                windows.flatten().collect(),
                shape.main,
                rule,
            )),
        }
    }

    #[cfg(any(test, debug_assertions))]
    pub(crate) fn check(&self, area: Rect) -> Result<(), String> {
        match self {
            Self::Bsp(Some(tiles)) => tiles.check(area),
            Self::Bsp(None) => Ok(()),
            Self::Main(tiles) => tiles.check(area),
        }
    }
}
