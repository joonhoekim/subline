//! The tiles of one grid cell: a binary split tree. Each split shares its rectangle between two
//! parts along the rectangle's longer side, so a turned screen turns the splits with it.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    fn center(&self) -> (f64, f64) {
        (self.x as f64 + self.w as f64 / 2.0, self.y as f64 + self.h as f64 / 2.0)
    }

    /// The two parts of a split with `ratio` for the first.
    fn split(&self, ratio: f64) -> (Rect, Rect) {
        if self.w >= self.h {
            let w = (self.w as f64 * ratio).round() as i32;
            (Rect { w, ..*self }, Rect { x: self.x + w, w: self.w - w, ..*self })
        } else {
            let h = (self.h as f64 * ratio).round() as i32;
            (Rect { h, ..*self }, Rect { y: self.y + h, h: self.h - h, ..*self })
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dir {
    Left,
    Right,
    Up,
    Down,
}

impl Dir {
    pub fn from_delta(dx: isize, dy: isize) -> Option<Self> {
        match (dx.signum(), dy.signum()) {
            (-1, 0) => Some(Self::Left),
            (1, 0) => Some(Self::Right),
            (0, -1) => Some(Self::Up),
            (0, 1) => Some(Self::Down),
            _ => None,
        }
    }

    fn horizontal(self) -> bool {
        matches!(self, Self::Left | Self::Right)
    }
}

/// A tree's form without its windows, leaves in order: what the session keeps.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Shape {
    Leaf,
    Split { ratio: f64, first: Box<Shape>, second: Box<Shape> },
}

/// Leaves are numbered in order, first part before second.
#[derive(Debug, Clone, PartialEq)]
pub enum Node<W> {
    Leaf(W),
    Split { ratio: f64, first: Box<Node<W>>, second: Box<Node<W>> },
}

/// The least share a split leaves either part.
pub const MIN_SHARE: f64 = 1.0 / 6.0;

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

    pub fn len(&self) -> usize {
        match self {
            Self::Leaf(_) => 1,
            Self::Split { first, second, .. } => first.len() + second.len(),
        }
    }

    /// Leaf `index` shares its place with `window`, put second; returns the new leaf's index.
    pub fn split(self, index: usize, window: W) -> (Self, usize) {
        let mut at = Some(index);
        let mut window = Some(window);
        let node = self.split_at(&mut at, &mut window);
        (node, index + 1)
    }

    fn split_at(self, at: &mut Option<usize>, window: &mut Option<W>) -> Self {
        match self {
            Self::Leaf(w) => match *at {
                Some(0) => {
                    *at = None;
                    let new = window.take().expect("split once");
                    Self::Split { ratio: 0.5, first: Box::new(Self::Leaf(w)), second: Box::new(Self::Leaf(new)) }
                }
                Some(n) => {
                    *at = Some(n - 1);
                    Self::Leaf(w)
                }
                None => Self::Leaf(w),
            },
            Self::Split { ratio, first, second } => {
                let first = first.split_at(at, window);
                let second = second.split_at(at, window);
                Self::Split { ratio, first: Box::new(first), second: Box::new(second) }
            }
        }
    }

    /// Takes leaf `index` out; its sibling takes its place. Returns what is left, the window, and
    /// the leaf that took the space: the one next to it in order on the sibling's side.
    pub fn remove(self, index: usize) -> (Option<Self>, W, usize) {
        let mut at = Some(index);
        let mut taken = None;
        let mut first_part = false;
        let rest = self.remove_at(&mut at, &mut taken, &mut first_part);
        let heir = if first_part { index } else { index.saturating_sub(1) };
        (rest, taken.expect("a leaf at that index"), heir)
    }

    fn remove_at(self, at: &mut Option<usize>, taken: &mut Option<W>, first_part: &mut bool) -> Option<Self> {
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
            Self::Split { ratio, first, second } => {
                let first = first.remove_at(at, taken, first_part);
                let second = second.remove_at(at, taken, first_part);
                // Only the removed leaf itself comes back as nothing, so this is its parent.
                match (first, second) {
                    (Some(a), Some(b)) => Some(Self::Split { ratio, first: Box::new(a), second: Box::new(b) }),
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
            Self::Split { ratio, first, second } => {
                let (a, b) = area.split(*ratio);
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
        self.share_at(&mut at).map(|(ratio, first)| if first { ratio } else { 1.0 - ratio })
    }

    fn share_at(&self, at: &mut usize) -> Option<(f64, bool)> {
        let Self::Split { ratio, first, second } = self else { return None };
        for (part, is_first) in [(first, true), (second, false)] {
            match part.as_ref() {
                Self::Leaf(_) if *at == 0 => return Some((*ratio, is_first)),
                Self::Leaf(_) => *at -= 1,
                split => {
                    let n = split.len();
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
    pub fn set_share(&mut self, index: usize, share: f64) -> bool {
        let share = share.clamp(MIN_SHARE, 1.0 - MIN_SHARE);
        let mut at = index;
        self.set_share_at(&mut at, share)
    }

    fn set_share_at(&mut self, at: &mut usize, share: f64) -> bool {
        let Self::Split { ratio, first, second } = self else { return false };
        for is_first in [true, false] {
            let part = if is_first { first.as_mut() } else { second.as_mut() };
            match part {
                Self::Leaf(_) if *at == 0 => {
                    let new = if is_first { share } else { 1.0 - share };
                    let changed = (new - *ratio).abs() > 1e-9;
                    *ratio = new;
                    return changed;
                }
                Self::Leaf(_) => *at -= 1,
                split => {
                    let n = split.len();
                    if *at < n {
                        return split.set_share_at(at, share);
                    }
                    *at -= n;
                }
            }
        }
        false
    }

    pub fn shape(&self) -> Shape {
        match self {
            Self::Leaf(_) => Shape::Leaf,
            Self::Split { ratio, first, second } => Shape::Split { ratio: *ratio, first: Box::new(first.shape()), second: Box::new(second.shape()) },
        }
    }

    /// `shape` filled with `windows` in order; a leaf whose window is missing gives its place
    /// to its sibling.
    pub fn from_shape(shape: &Shape, windows: &mut impl Iterator<Item = Option<W>>) -> Option<Self> {
        match shape {
            Shape::Leaf => windows.next().flatten().map(Self::Leaf),
            Shape::Split { ratio, first, second } => {
                let first = Self::from_shape(first, windows);
                let second = Self::from_shape(second, windows);
                match (first, second) {
                    (Some(a), Some(b)) => Some(Self::Split { ratio: ratio.clamp(MIN_SHARE, 1.0 - MIN_SHARE), first: Box::new(a), second: Box::new(b) }),
                    (a, b) => a.or(b),
                }
            }
        }
    }
}

/// The tile beside `rects[from]` towards `dir`: the one sharing the most of that side, then the
/// nearest, then the first.
pub fn neighbor(rects: &[Rect], from: usize, dir: Dir) -> Option<usize> {
    let r = rects.get(from)?;
    let touching = |c: &Rect| match dir {
        Dir::Left => (c.x + c.w - r.x).abs() <= 1,
        Dir::Right => (r.x + r.w - c.x).abs() <= 1,
        Dir::Up => (c.y + c.h - r.y).abs() <= 1,
        Dir::Down => (r.y + r.h - c.y).abs() <= 1,
    };
    let overlap = |c: &Rect| match dir.horizontal() {
        true => (r.y + r.h).min(c.y + c.h) - r.y.max(c.y),
        false => (r.x + r.w).min(c.x + c.w) - r.x.max(c.x),
    };
    let distance = |c: &Rect| {
        let (a, b) = (r.center(), c.center());
        (a.0 - b.0).hypot(a.1 - b.1)
    };
    rects
        .iter()
        .enumerate()
        .filter(|&(i, c)| i != from && touching(c) && overlap(c) > 0)
        .min_by(|(_, a), (_, b)| overlap(b).cmp(&overlap(a)).then(distance(a).total_cmp(&distance(b))))
        .map(|(i, _)| i)
}

/// Coming in moving `dir`, the tile on the side entered that spans `along` (the other axis'
/// position), or the nearest to it on that side.
pub fn entered(rects: &[Rect], area: Rect, dir: Dir, along: f64) -> Option<usize> {
    let on_side = |c: &Rect| match dir {
        Dir::Right => c.x == area.x,
        Dir::Left => c.x + c.w == area.x + area.w,
        Dir::Down => c.y == area.y,
        Dir::Up => c.y + c.h == area.y + area.h,
    };
    let gap = |c: &Rect| {
        let (from, to) = if dir.horizontal() { (c.y, c.y + c.h) } else { (c.x, c.x + c.w) };
        if along < from as f64 {
            from as f64 - along
        } else if along > to as f64 {
            along - to as f64
        } else {
            0.0
        }
    };
    rects.iter().enumerate().filter(|(_, c)| on_side(c)).min_by(|(_, a), (_, b)| gap(a).total_cmp(&gap(b))).map(|(i, _)| i)
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: Rect = Rect { x: 0, y: 0, w: 1200, h: 800 };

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
        assert_eq!(rects[0], Rect { x: 0, y: 0, w: 600, h: 800 }, "side by side first");
        assert_eq!(rects[1], Rect { x: 600, y: 0, w: 600, h: 400 }, "then the tall half top and bottom");
        assert_eq!(rects[2], Rect { x: 600, y: 400, w: 600, h: 400 });
        let turned = node.rects(Rect { x: 0, y: 0, w: 800, h: 1200 });
        assert_eq!(turned[0], Rect { x: 0, y: 0, w: 800, h: 600 }, "a turned screen turns the splits");
    }

    #[test]
    fn closing_gives_the_space_to_the_sibling() {
        let (rest, w, heir) = tree(3).remove(1);
        assert_eq!(w, 2);
        let rest = rest.unwrap();
        assert_eq!(rest.leaves(), [&1, &3]);
        assert_eq!(rest.rects(AREA)[1], Rect { x: 600, y: 0, w: 600, h: 800 }, "3 takes 2's half back");
        assert_eq!(heir, 1, "the one that took the space: 3, now second");

        let (rest, _, heir) = tree(3).remove(2);
        assert_eq!(rest.unwrap().leaves(), [&1, &2]);
        assert_eq!(heir, 1, "2 took 3's place");

        let (rest, _, heir) = tree(3).remove(0);
        let rest = rest.unwrap();
        assert_eq!(rest.rects(AREA), [Rect { x: 0, y: 0, w: 600, h: 800 }, Rect { x: 600, y: 0, w: 600, h: 800 }], "the whole cell is wide again");
        assert_eq!(heir, 0);

        let (rest, w, _) = Node::Leaf(7).remove(0);
        assert!(rest.is_none());
        assert_eq!(w, 7);
    }

    #[test]
    fn neighbors_are_found_by_their_shared_side() {
        let rects = tree(3).rects(AREA);
        assert_eq!(neighbor(&rects, 0, Dir::Right), Some(1), "the upper of the two shares as much, nearer first");
        assert_eq!(neighbor(&rects, 2, Dir::Left), Some(0));
        assert_eq!(neighbor(&rects, 1, Dir::Down), Some(2));
        assert_eq!(neighbor(&rects, 2, Dir::Up), Some(1));
        assert_eq!(neighbor(&rects, 0, Dir::Left), None, "past the cell's edge");
        assert_eq!(neighbor(&rects, 1, Dir::Up), None);
        assert_eq!(entered(&rects, AREA, Dir::Left, 200.0), Some(1), "coming in from the right, at the height of the upper one");
        assert_eq!(entered(&rects, AREA, Dir::Left, 600.0), Some(2));
        assert_eq!(entered(&rects, AREA, Dir::Right, 700.0), Some(0));
        assert_eq!(entered(&rects, AREA, Dir::Up, 100.0), Some(0));
        assert_eq!(entered(&rects, AREA, Dir::Up, 1000.0), Some(2));
    }

    #[test]
    fn swapping_and_shares() {
        let mut node = tree(3);
        node.swap(0, 2);
        assert_eq!(node.leaves(), [&3, &2, &1]);
        assert_eq!(node.share(0), Some(0.5));
        assert!(node.set_share(0, 2.0 / 3.0));
        assert_eq!(node.rects(AREA)[0].w, 800);
        assert!((node.share(1).unwrap() - 0.5).abs() < 1e-9, "the inner split is its own");
        assert!(node.set_share(2, 1.0 / 3.0));
        assert_eq!(node.rects(AREA)[2].h, 267);
        node.set_share(1, 0.99);
        assert!((node.share(1).unwrap() - (1.0 - MIN_SHARE)).abs() < 1e-9);
        assert_eq!(Node::Leaf(1).share(0), None);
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
        assert_eq!(partial.rects(AREA)[1], Rect { x: 400, y: 0, w: 800, h: 800 });
        assert!(Node::<u32>::from_shape(&shape, &mut [None, None, None].into_iter()).is_none());
    }
}
