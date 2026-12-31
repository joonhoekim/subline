//! The tiles of one grid cell: a binary split tree. Each split shares its rectangle between two
//! parts along the rectangle's longer side, so a turned screen turns the splits with it.

use serde::{Deserialize, Serialize};

pub use subline_geom::Rect;
pub use subline_grid::Dir;

/// A split of `area` puts its parts side by side along its longer side, or across it when `flip`.
pub fn side_by_side(area: &Rect, flip: bool) -> bool {
    (area.w >= area.h) != flip
}

/// The two parts of a split with `ratio` for the first.
pub(crate) fn split(area: &Rect, ratio: f64, flip: bool) -> (Rect, Rect) {
    if side_by_side(area, flip) {
        let w = (area.w as f64 * ratio).round() as i32;
        (
            Rect { w, ..*area },
            Rect {
                x: area.x + w,
                w: area.w - w,
                ..*area
            },
        )
    } else {
        let h = (area.h as f64 * ratio).round() as i32;
        (
            Rect { h, ..*area },
            Rect {
                y: area.y + h,
                h: area.h - h,
                ..*area
            },
        )
    }
}

/// What a finger does with a line between tiles.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SeamKind {
    /// Pulled, it changes the share at this place among the cell's shares (binary splits: outer
    /// before inner, first part before second).
    Split(usize),
    /// The tiles on either side keep equal shares: it is only held, to lift a tile.
    Fixed,
}

/// The line between two parts of a cell: the rectangle the parts share, which way they lie, and
/// where the line is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Seam {
    pub kind: SeamKind,
    pub area: Rect,
    pub side_by_side: bool,
    pub at: i32,
}

/// A tree's form without its windows, leaves in order: what the session keeps.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Shape {
    Leaf,
    Split {
        ratio: f64,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        flip: bool,
        first: Box<Shape>,
        second: Box<Shape>,
    },
}

/// Leaves are numbered in order, first part before second. A flipped split lies across its
/// rectangle's longer side instead of along it.
#[derive(Debug, Clone, PartialEq)]
pub enum Node<W> {
    Leaf(W),
    Split {
        ratio: f64,
        flip: bool,
        first: Box<Node<W>>,
        second: Box<Node<W>>,
    },
}

/// The least share a split leaves either part.
pub const MIN_SHARE: f64 = 1.0 / 6.0;

/// `rects` fill `area` without overlap.
#[cfg(any(test, debug_assertions))]
pub(crate) fn covers(rects: &[Rect], area: Rect) -> Result<(), String> {
    let inside = |r: &Rect| {
        r.w >= 0
            && r.h >= 0
            && r.x >= area.x
            && r.y >= area.y
            && r.x + r.w <= area.x + area.w
            && r.y + r.h <= area.y + area.h
    };
    if let Some(r) = rects.iter().find(|r| !inside(r)) {
        return Err(format!("tile {r:?} outside {area:?}"));
    }
    let covered: i64 = rects.iter().map(|r| r.w as i64 * r.h as i64).sum();
    if covered != area.w as i64 * area.h as i64 {
        return Err(format!("tiles cover {covered} of {area:?}"));
    }
    let overlap = |a: &Rect, b: &Rect| {
        a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h
    };
    for (i, a) in rects.iter().enumerate() {
        if let Some(b) = rects[i + 1..].iter().find(|b| overlap(a, b)) {
            return Err(format!("tiles {a:?} and {b:?} overlap"));
        }
    }
    Ok(())
}

impl<W> Node<W> {
    pub fn leaves(&self) -> Vec<&W> {
        match self {
            Self::Leaf(w) => vec![w],
            Self::Split { first, second, .. } => {
                let mut out = first.leaves();
                out.extend(second.leaves());
                out
            }
        }
    }

    fn leaves_mut<'a>(&'a mut self, out: &mut Vec<&'a mut W>) {
        match self {
            Self::Leaf(w) => out.push(w),
            Self::Split { first, second, .. } => {
                first.leaves_mut(out);
                second.leaves_mut(out);
            }
        }
    }

    pub(crate) fn into_leaves(self) -> Vec<W> {
        match self {
            Self::Leaf(w) => vec![w],
            Self::Split { first, second, .. } => {
                let mut out = first.into_leaves();
                out.extend(second.into_leaves());
                out
            }
        }
    }

    pub fn leaf_count(&self) -> usize {
        match self {
            Self::Leaf(_) => 1,
            Self::Split { first, second, .. } => first.leaf_count() + second.leaf_count(),
        }
    }

    /// Leaf `index` shares its place with `window`, put second; returns the new leaf's index.
    pub fn split(self, index: usize, window: W) -> (Self, usize) {
        self.split_with(index, window, false, false)
    }

    /// Leaf `index` shares its place with `window`, put first if `before`, the split flipped if
    /// `flip`; returns the new leaf's index.
    pub(crate) fn split_with(
        self,
        index: usize,
        window: W,
        before: bool,
        flip: bool,
    ) -> (Self, usize) {
        let mut at = Some(index);
        let mut window = Some(window);
        let node = self.split_at(&mut at, &mut window, before, flip);
        (node, if before { index } else { index + 1 })
    }

    fn split_at(
        self,
        at: &mut Option<usize>,
        window: &mut Option<W>,
        before: bool,
        flip: bool,
    ) -> Self {
        match self {
            Self::Leaf(w) => match *at {
                Some(0) => {
                    *at = None;
                    let new = Box::new(Self::Leaf(window.take().expect("split once")));
                    let old = Box::new(Self::Leaf(w));
                    let (first, second) = if before { (new, old) } else { (old, new) };
                    Self::Split {
                        ratio: 0.5,
                        flip,
                        first,
                        second,
                    }
                }
                Some(n) => {
                    *at = Some(n - 1);
                    Self::Leaf(w)
                }
                None => Self::Leaf(w),
            },
            Self::Split {
                ratio,
                flip: own,
                first,
                second,
            } => {
                let first = first.split_at(at, window, before, flip);
                let second = second.split_at(at, window, before, flip);
                Self::Split {
                    ratio,
                    flip: own,
                    first: Box::new(first),
                    second: Box::new(second),
                }
            }
        }
    }

    pub(crate) fn leaf_mut(&mut self, index: usize) -> Option<&mut W> {
        let mut leaves = Vec::new();
        self.leaves_mut(&mut leaves);
        leaves.into_iter().nth(index)
    }

    pub fn map<V>(self, f: &mut impl FnMut(W) -> V) -> Node<V> {
        match self {
            Self::Leaf(w) => Node::Leaf(f(w)),
            Self::Split {
                ratio,
                flip,
                first,
                second,
            } => Node::Split {
                ratio,
                flip,
                first: Box::new(first.map(f)),
                second: Box::new(second.map(f)),
            },
        }
    }

    /// Number the original splits in preorder. A split survives only with
    /// at least one tiled leaf on each side.
    pub(crate) fn kept_splits(&self, floating: &impl Fn(&W) -> bool, kept: &mut Vec<bool>) -> bool {
        match self {
            Self::Leaf(w) => !floating(w),
            Self::Split { first, second, .. } => {
                let index = kept.len();
                kept.push(false);
                let a = first.kept_splits(floating, kept);
                let b = second.kept_splits(floating, kept);
                kept[index] = a && b;
                a || b
            }
        }
    }

    /// Every split's line within `area`.
    pub fn seams(&self, area: Rect) -> Vec<Seam> {
        let mut out = Vec::new();
        self.seams_into(area, &mut out);
        out
    }

    fn seams_into(&self, area: Rect, out: &mut Vec<Seam>) {
        let Self::Split {
            ratio,
            flip,
            first,
            second,
        } = self
        else {
            return;
        };
        let (a, b) = split(&area, *ratio, *flip);
        let side_by_side = side_by_side(&area, *flip);
        out.push(Seam {
            kind: SeamKind::Split(out.len()),
            area,
            side_by_side,
            at: if side_by_side { b.x } else { b.y },
        });
        first.seams_into(a, out);
        second.seams_into(b, out);
    }

    /// Split `index`'s node, numbered as `seams` numbers them.
    fn split_node(&mut self, index: usize) -> Option<&mut Self> {
        let mut at = index;
        self.split_node_at(&mut at)
    }

    fn split_node_at(&mut self, at: &mut usize) -> Option<&mut Self> {
        if matches!(self, Self::Leaf(_)) {
            return None;
        }
        if *at == 0 {
            return Some(self);
        }
        *at -= 1;
        let Self::Split { first, second, .. } = self else {
            return None;
        };
        match first.split_node_at(at) {
            Some(found) => Some(found),
            None => second.split_node_at(at),
        }
    }

    /// Split `index`'s share for its first part.
    pub fn ratio(&mut self, index: usize) -> Option<f64> {
        match self.split_node(index)? {
            Self::Split { ratio, .. } => Some(*ratio),
            Self::Leaf(_) => None,
        }
    }

    /// Gives split `index`'s first part `ratio`, kept within MIN_SHARE of either end.
    pub(crate) fn set_ratio(&mut self, index: usize, ratio: f64) -> bool {
        match self.split_node(index) {
            Some(Self::Split { ratio: r, .. }) => {
                let ratio = ratio.clamp(MIN_SHARE, 1.0 - MIN_SHARE);
                let changed = (ratio - *r).abs() > 1e-9;
                *r = ratio;
                changed
            }
            _ => false,
        }
    }

    /// Takes leaf `index` out; its sibling takes its place. Returns what is left, the window, and
    /// the leaf that took the space: the one next to it in order on the sibling's side.
    pub fn remove(self, index: usize) -> (Option<Self>, W, usize) {
        let mut at = Some(index);
        let mut taken = None;
        let mut first_part = false;
        let rest = self.remove_at(&mut at, &mut taken, &mut first_part);
        let heir = if first_part {
            index
        } else {
            index.saturating_sub(1)
        };
        (rest, taken.expect("a leaf at that index"), heir)
    }

    fn remove_at(
        self,
        at: &mut Option<usize>,
        taken: &mut Option<W>,
        first_part: &mut bool,
    ) -> Option<Self> {
        match self {
            Self::Leaf(w) => match *at {
                Some(0) => {
                    *at = None;
                    *taken = Some(w);
                    None
                }
                Some(n) => {
                    *at = Some(n - 1);
                    Some(Self::Leaf(w))
                }
                None => Some(Self::Leaf(w)),
            },
            Self::Split {
                ratio,
                flip,
                first,
                second,
            } => {
                let first = first.remove_at(at, taken, first_part);
                let second = second.remove_at(at, taken, first_part);
                // Only the removed leaf itself comes back as nothing, so this is its parent.
                match (first, second) {
                    (Some(a), Some(b)) => Some(Self::Split {
                        ratio,
                        flip,
                        first: Box::new(a),
                        second: Box::new(b),
                    }),
                    (Some(a), None) => {
                        *first_part = false;
                        Some(a)
                    }
                    (None, Some(b)) => {
                        *first_part = true;
                        Some(b)
                    }
                    (None, None) => None,
                }
            }
        }
    }

    /// Each leaf's rectangle within `area`, in order.
    pub fn rects(&self, area: Rect) -> Vec<Rect> {
        let mut out = Vec::new();
        self.rects_into(area, &mut out);
        out
    }

    fn rects_into(&self, area: Rect, out: &mut Vec<Rect>) {
        match self {
            Self::Leaf(_) => out.push(area),
            Self::Split {
                ratio,
                flip,
                first,
                second,
            } => {
                let (a, b) = split(&area, *ratio, *flip);
                first.rects_into(a, out);
                second.rects_into(b, out);
            }
        }
    }

    pub fn swap(&mut self, a: usize, b: usize) {
        let mut leaves = Vec::new();
        self.leaves_mut(&mut leaves);
        let (lo, hi) = (a.min(b), a.max(b));
        if lo == hi || hi >= leaves.len() {
            return;
        }
        let (left, right) = leaves.split_at_mut(hi);
        std::mem::swap(left[lo], right[0]);
    }

    /// The share of its split that leaf `index` has; None for a lone leaf.
    pub fn share(&self, index: usize) -> Option<f64> {
        let mut at = index;
        self.share_at(&mut at)
            .map(|(ratio, first)| if first { ratio } else { 1.0 - ratio })
    }

    fn share_at(&self, at: &mut usize) -> Option<(f64, bool)> {
        let Self::Split {
            ratio,
            first,
            second,
            ..
        } = self
        else {
            return None;
        };
        for (part, is_first) in [(first, true), (second, false)] {
            match part.as_ref() {
                Self::Leaf(_) if *at == 0 => return Some((*ratio, is_first)),
                Self::Leaf(_) => *at -= 1,
                split => {
                    let n = split.leaf_count();
                    if *at < n {
                        return split.share_at(at);
                    }
                    *at -= n;
                }
            }
        }
        None
    }

    /// Gives leaf `index` `share` of its split, kept within MIN_SHARE of either end.
    pub(crate) fn set_share(&mut self, index: usize, share: f64) -> bool {
        let share = share.clamp(MIN_SHARE, 1.0 - MIN_SHARE);
        let mut at = index;
        self.set_share_at(&mut at, share)
    }

    fn set_share_at(&mut self, at: &mut usize, share: f64) -> bool {
        let Self::Split {
            ratio,
            first,
            second,
            ..
        } = self
        else {
            return false;
        };
        for is_first in [true, false] {
            let part = if is_first {
                first.as_mut()
            } else {
                second.as_mut()
            };
            match part {
                Self::Leaf(_) if *at == 0 => {
                    let new = if is_first { share } else { 1.0 - share };
                    let changed = (new - *ratio).abs() > 1e-9;
                    *ratio = new;
                    return changed;
                }
                Self::Leaf(_) => *at -= 1,
                split => {
                    let n = split.leaf_count();
                    if *at < n {
                        return split.set_share_at(at, share);
                    }
                    *at -= n;
                }
            }
        }
        false
    }

    /// What every operation must leave true: each split within MIN_SHARE of either end, and the
    /// leaves' rectangles filling `area` without overlap.
    #[cfg(any(test, debug_assertions))]
    pub fn check(&self, area: Rect) -> Result<(), String> {
        fn ratios<W>(node: &Node<W>) -> Result<(), String> {
            let Node::Split {
                ratio,
                first,
                second,
                ..
            } = node
            else {
                return Ok(());
            };
            if !(MIN_SHARE - 1e-9..=1.0 - MIN_SHARE + 1e-9).contains(ratio) {
                return Err(format!("split ratio {ratio}"));
            }
            ratios(first)?;
            ratios(second)
        }
        ratios(self)?;
        covers(&self.rects(area), area)
    }

    pub fn shape(&self) -> Shape {
        match self {
            Self::Leaf(_) => Shape::Leaf,
            Self::Split {
                ratio,
                flip,
                first,
                second,
            } => Shape::Split {
                ratio: *ratio,
                flip: *flip,
                first: Box::new(first.shape()),
                second: Box::new(second.shape()),
            },
        }
    }

    /// `shape` filled with `windows` in order; a leaf whose window is missing gives its place
    /// to its sibling.
    pub(crate) fn from_shape(
        shape: &Shape,
        windows: &mut impl Iterator<Item = Option<W>>,
    ) -> Option<Self> {
        match shape {
            Shape::Leaf => windows.next().flatten().map(Self::Leaf),
            Shape::Split {
                ratio,
                flip,
                first,
                second,
            } => {
                let first = Self::from_shape(first, windows);
                let second = Self::from_shape(second, windows);
                match (first, second) {
                    (Some(a), Some(b)) => Some(Self::Split {
                        ratio: ratio.clamp(MIN_SHARE, 1.0 - MIN_SHARE),
                        flip: *flip,
                        first: Box::new(a),
                        second: Box::new(b),
                    }),
                    (a, b) => a.or(b),
                }
            }
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// xorshift64*: the same sequence for a seed everywhere, for tests that try operations at
    /// random.
    pub(crate) struct Rng(u64);

    impl Rng {
        pub(crate) fn new(seed: u64) -> Self {
            Self(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1)
        }

        pub(crate) fn next(&mut self) -> u64 {
            self.0 ^= self.0 >> 12;
            self.0 ^= self.0 << 25;
            self.0 ^= self.0 >> 27;
            self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
        }

        /// Below `n`.
        pub(crate) fn below(&mut self, n: usize) -> usize {
            (self.next() % n.max(1) as u64) as usize
        }

        pub(crate) fn chance(&mut self, one_in: usize) -> bool {
            self.below(one_in) == 0
        }
    }

    const AREA: Rect = Rect {
        x: 0,
        y: 0,
        w: 1200,
        h: 800,
    };

    fn tree(n: u32) -> Node<u32> {
        let mut node = Node::Leaf(1);
        for w in 2..=n {
            node = node.split(w as usize - 2, w).0;
        }
        node
    }

    #[test]
    fn each_window_splits_the_last_along_its_longer_side() {
        let node = tree(3);
        assert_eq!(node.leaves(), [&1, &2, &3]);
        let rects = node.rects(AREA);
        assert_eq!(
            rects[0],
            Rect {
                x: 0,
                y: 0,
                w: 600,
                h: 800
            },
            "side by side first"
        );
        assert_eq!(
            rects[1],
            Rect {
                x: 600,
                y: 0,
                w: 600,
                h: 400
            },
            "then the tall half top and bottom"
        );
        assert_eq!(
            rects[2],
            Rect {
                x: 600,
                y: 400,
                w: 600,
                h: 400
            }
        );
        let turned = node.rects(Rect {
            x: 0,
            y: 0,
            w: 800,
            h: 1200,
        });
        assert_eq!(
            turned[0],
            Rect {
                x: 0,
                y: 0,
                w: 800,
                h: 600
            },
            "a turned screen turns the splits"
        );
    }

    #[test]
    fn closing_gives_the_space_to_the_sibling() {
        let (rest, w, heir) = tree(3).remove(1);
        assert_eq!(w, 2);
        let rest = rest.unwrap();
        assert_eq!(rest.leaves(), [&1, &3]);
        assert_eq!(
            rest.rects(AREA)[1],
            Rect {
                x: 600,
                y: 0,
                w: 600,
                h: 800
            },
            "3 takes 2's half back"
        );
        assert_eq!(heir, 1, "the one that took the space: 3, now second");

        let (rest, _, heir) = tree(3).remove(2);
        assert_eq!(rest.unwrap().leaves(), [&1, &2]);
        assert_eq!(heir, 1, "2 took 3's place");

        let (rest, _, heir) = tree(3).remove(0);
        let rest = rest.unwrap();
        assert_eq!(
            rest.rects(AREA),
            [
                Rect {
                    x: 0,
                    y: 0,
                    w: 600,
                    h: 800
                },
                Rect {
                    x: 600,
                    y: 0,
                    w: 600,
                    h: 800
                }
            ],
            "the whole cell is wide again"
        );
        assert_eq!(heir, 0);

        let (rest, w, _) = Node::Leaf(7).remove(0);
        assert!(rest.is_none());
        assert_eq!(w, 7);
    }

    #[test]
    fn swapping_and_shares() {
        let mut node = tree(3);
        node.swap(0, 2);
        assert_eq!(node.leaves(), [&3, &2, &1]);
        assert_eq!(node.share(0), Some(0.5));
        assert!(node.set_share(0, 2.0 / 3.0));
        assert_eq!(node.rects(AREA)[0].w, 800);
        assert!(
            (node.share(1).unwrap() - 0.5).abs() < 1e-9,
            "the inner split is its own"
        );
        assert!(node.set_share(2, 1.0 / 3.0));
        assert_eq!(node.rects(AREA)[2].h, 267);
        node.set_share(1, 0.99);
        assert!((node.share(1).unwrap() - (1.0 - MIN_SHARE)).abs() < 1e-9);
        assert_eq!(Node::Leaf(1).share(0), None);
    }

    #[test]
    fn seams_and_their_ratios() {
        let mut node = tree(3);
        let seams = node.seams(AREA);
        assert_eq!(seams.len(), 2);
        assert_eq!(
            (seams[0].kind, seams[0].side_by_side, seams[0].at),
            (SeamKind::Split(0), true, 600)
        );
        assert_eq!(
            (
                seams[1].kind,
                seams[1].side_by_side,
                seams[1].at,
                seams[1].area
            ),
            (
                SeamKind::Split(1),
                false,
                400,
                Rect {
                    x: 600,
                    y: 0,
                    w: 600,
                    h: 800
                }
            )
        );
        assert!(node.set_ratio(0, 0.25));
        assert_eq!(node.ratio(0), Some(0.25));
        assert_eq!(
            node.seams(AREA)[1].area.x,
            300,
            "the inner split moves with the outer line"
        );
        node.set_ratio(1, 0.95);
        assert!((node.ratio(1).unwrap() - (1.0 - MIN_SHARE)).abs() < 1e-9);
        assert_eq!(node.ratio(2), None);
    }

    #[test]
    fn putting_a_window_on_a_side_of_a_tile() {
        let (node, index) = Node::Leaf(1).split_with(0, 2, true, true);
        assert_eq!((node.leaves(), index), (vec![&2, &1], 0));
        assert_eq!(
            node.rects(AREA),
            [
                Rect {
                    x: 0,
                    y: 0,
                    w: 1200,
                    h: 400
                },
                Rect {
                    x: 0,
                    y: 400,
                    w: 1200,
                    h: 400
                }
            ],
            "flipped: across the longer side"
        );
        let shape = node.shape();
        let back = Node::from_shape(&shape, &mut [Some(2), Some(1)].into_iter()).unwrap();
        assert_eq!(back, node, "the flip is kept");
        let turned = node.rects(Rect {
            x: 0,
            y: 0,
            w: 800,
            h: 1200,
        });
        assert_eq!(turned[0].w, 400, "and turns with the screen");
        let (node, index) = node.split_with(1, 3, false, false);
        assert_eq!((node.leaves(), index), (vec![&2, &1, &3], 2));
        assert_eq!(node.clone().map(&mut |w| w * 10).leaves(), [&20, &10, &30]);
        let mut node = node;
        *node.leaf_mut(2).unwrap() = 9;
        assert_eq!(node.leaves(), [&2, &1, &9]);
    }

    #[test]
    fn shapes_come_back_with_their_windows() {
        let mut node = tree(3);
        node.set_share(0, 1.0 / 3.0);
        let shape = node.shape();
        let text = serde_json::to_string(&shape).unwrap();
        let shape: Shape = serde_json::from_str(&text).unwrap();
        let back = Node::from_shape(&shape, &mut [Some(1), Some(2), Some(3)].into_iter()).unwrap();
        assert_eq!(back, node);
        let partial = Node::from_shape(&shape, &mut [Some(1), None, Some(3)].into_iter()).unwrap();
        assert_eq!(partial.leaves(), [&1, &3]);
        assert_eq!(
            partial.rects(AREA)[1],
            Rect {
                x: 400,
                y: 0,
                w: 800,
                h: 800
            }
        );
        assert!(Node::<u32>::from_shape(&shape, &mut [None, None, None].into_iter()).is_none());
    }

    #[test]
    fn operations_at_random_keep_the_tree_whole() {
        for seed in 0..1000 {
            let mut rng = Rng::new(seed);
            let mut node: Option<Node<u32>> = None;
            let mut windows: Vec<u32> = Vec::new();
            let mut next = 0;
            for step in 0..200 {
                let len = windows.len();
                let op = rng.below(7);
                node = match (node.take(), op) {
                    (None, _) => {
                        next += 1;
                        windows.push(next);
                        Some(Node::Leaf(next))
                    }
                    (Some(n), 0 | 1) if len < 12 => {
                        next += 1;
                        let at = rng.below(len);
                        let (before, flip) = (rng.chance(2), rng.chance(3));
                        let (n, index) = n.split_with(at, next, before, flip);
                        assert_eq!(
                            n.leaves()[index],
                            &next,
                            "seed {seed} step {step}: the new leaf's index"
                        );
                        windows.insert(index, next);
                        Some(n)
                    }
                    (Some(n), 2) => {
                        let at = rng.below(len);
                        let (rest, w, heir) = n.remove(at);
                        assert_eq!(
                            w,
                            windows.remove(at),
                            "seed {seed} step {step}: the leaf taken"
                        );
                        if let Some(rest) = &rest {
                            assert!(
                                heir < rest.leaf_count(),
                                "seed {seed} step {step}: heir {heir} of {}",
                                rest.leaf_count()
                            );
                        }
                        rest
                    }
                    (Some(mut n), 3) => {
                        let (a, b) = (rng.below(len), rng.below(len));
                        n.swap(a, b);
                        windows.swap(a, b);
                        Some(n)
                    }
                    (Some(mut n), 4) => {
                        n.set_ratio(rng.below(len), rng.below(13) as f64 / 12.0);
                        Some(n)
                    }
                    (Some(mut n), 5) => {
                        n.set_share(rng.below(len), rng.below(13) as f64 / 12.0);
                        Some(n)
                    }
                    (Some(n), _) => {
                        let shape = n.shape();
                        let mut kept: Vec<Option<u32>> = windows
                            .iter()
                            .map(|&w| (!rng.chance(4)).then_some(w))
                            .collect();
                        let back = Node::from_shape(&shape, &mut kept.clone().into_iter());
                        kept.retain(Option::is_some);
                        windows = kept.into_iter().flatten().collect();
                        back
                    }
                };
                let leaves: Vec<u32> = node
                    .as_ref()
                    .map(|n| n.leaves().into_iter().copied().collect())
                    .unwrap_or_default();
                assert_eq!(
                    leaves, windows,
                    "seed {seed} step {step} op {op}: the leaves"
                );
                for area in [
                    AREA,
                    Rect {
                        x: 7,
                        y: 3,
                        w: 800,
                        h: 1200,
                    },
                ] {
                    if let Some(Err(err)) = node.as_ref().map(|n| n.check(area)) {
                        panic!("seed {seed} step {step} op {op}: {err}");
                    }
                }
            }
        }
    }
}
