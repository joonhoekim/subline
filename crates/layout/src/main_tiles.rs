//! One main tile that keeps its share of the cell, and the rest sharing what is left equally.
//! The main tile and the rest lie along the cell's longer side, the rest across it, so a turned
//! screen turns them. The main tile is the first, the rest follow in the order they lie.

use serde::{Deserialize, Serialize};

use crate::{
    bsp::{self, Dir, MIN_SHARE, Rect, Seam, SeamKind},
    tiling::named,
};

named! {
    /// Which end of the cell the main tile takes.
    MainSide {
        /// Left, or top in a cell taller than wide.
        First = "first",
        Last = "last",
    }
}

named! {
    /// Where a new window goes.
    MainNew {
        /// After the rest: the main tile stays.
        Rest = "rest",
        /// It becomes the main tile, the one before it the first of the rest.
        Main = "main",
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MainRule {
    pub side: MainSide,
    pub new: MainNew,
}

/// What is kept of a main-tile cell: the main tile's share.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MainShape {
    pub main: f64,
}

/// Where a tile put on a side of another goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Spot {
    /// There is no splitting that way: as on the tile's middle.
    Middle,
    /// Before or after the tile, or as the main tile: this place among the tiles as they are.
    Before(usize),
}

#[derive(Debug, Clone, PartialEq)]
pub struct MainTiles<W> {
    windows: Vec<W>,
    share: f64,
    rule: MainRule,
}

impl<W> MainTiles<W> {
    pub(crate) fn new(windows: Vec<W>, share: f64, rule: MainRule) -> Self {
        Self {
            windows,
            share: share.clamp(MIN_SHARE, 1.0 - MIN_SHARE),
            rule,
        }
    }

    pub(crate) fn into_windows(self) -> Vec<W> {
        self.windows
    }

    pub(crate) fn windows(&self) -> &[W] {
        &self.windows
    }

    pub(crate) fn window_mut(&mut self, index: usize) -> Option<&mut W> {
        self.windows.get_mut(index)
    }

    pub(crate) fn main_share(&self) -> f64 {
        self.share
    }

    pub(crate) fn rule(&self) -> MainRule {
        self.rule
    }

    pub(crate) fn set_rule(&mut self, rule: MainRule) {
        self.rule = rule;
    }

    /// The first part's share of the cell: the main tile's, or the rest's when the main tile is
    /// last.
    fn first_share(&self) -> f64 {
        match self.rule.side {
            MainSide::First => self.share,
            MainSide::Last => 1.0 - self.share,
        }
    }

    /// The main tile's place and the rest's, for two tiles or more.
    fn parts(&self, area: Rect) -> (Rect, Rect) {
        let (first, second) = bsp::split(&area, self.first_share(), false);
        match self.rule.side {
            MainSide::First => (first, second),
            MainSide::Last => (second, first),
        }
    }

    pub(crate) fn rects(&self, area: Rect) -> Vec<Rect> {
        match self.windows.len() {
            0 => Vec::new(),
            1 => vec![area],
            n => {
                let (main, rest) = self.parts(area);
                let across = !bsp::side_by_side(&area, false);
                let count = n as i32 - 1;
                let length = if across { rest.w } else { rest.h };
                let (each, spare) = (length / count, length % count);
                let mut at = if across { rest.x } else { rest.y };
                let mut out = vec![main];
                for i in 0..count {
                    let size = each + i32::from(i < spare);
                    out.push(if across {
                        Rect {
                            x: at,
                            w: size,
                            ..rest
                        }
                    } else {
                        Rect {
                            y: at,
                            h: size,
                            ..rest
                        }
                    });
                    at += size;
                }
                out
            }
        }
    }

    /// The line between the main tile and the rest, which is pulled, then the lines between the
    /// rest.
    pub(crate) fn seams(&self, area: Rect) -> Vec<Seam> {
        if self.windows.len() < 2 {
            return Vec::new();
        }
        let side_by_side = bsp::side_by_side(&area, false);
        let rects = self.rects(area);
        let (main, rest) = self.parts(area);
        let second = match self.rule.side {
            MainSide::First => rest,
            MainSide::Last => main,
        };
        let mut out = vec![Seam {
            kind: SeamKind::Split(0),
            area,
            side_by_side,
            at: if side_by_side { second.x } else { second.y },
        }];
        out.extend(rects[2..].iter().map(|r| Seam {
            kind: SeamKind::Fixed,
            area: rest,
            side_by_side: !side_by_side,
            at: if side_by_side { r.y } else { r.x },
        }));
        out
    }

    pub(crate) fn share(&self, index: usize) -> Option<f64> {
        (self.windows.len() >= 2 && index < self.windows.len()).then_some(match index {
            0 => self.share,
            _ => 1.0 - self.share,
        })
    }

    fn set_main_share(&mut self, share: f64) -> bool {
        let share = share.clamp(MIN_SHARE, 1.0 - MIN_SHARE);
        let changed = (share - self.share).abs() > 1e-9;
        self.share = share;
        changed
    }

    pub(crate) fn set_share(&mut self, index: usize, share: f64) -> bool {
        match self.share(index) {
            None => false,
            Some(_) if index == 0 => self.set_main_share(share),
            Some(_) => self.set_main_share(1.0 - share),
        }
    }

    pub(crate) fn ratio(&self, split: usize) -> Option<f64> {
        (split == 0 && self.windows.len() >= 2).then(|| self.first_share())
    }

    pub(crate) fn set_ratio(&mut self, split: usize, ratio: f64) -> bool {
        if self.ratio(split).is_none() {
            return false;
        }
        match self.rule.side {
            MainSide::First => self.set_main_share(ratio),
            MainSide::Last => self.set_main_share(1.0 - ratio),
        }
    }

    pub(crate) fn swap(&mut self, a: usize, b: usize) {
        if a < self.windows.len() && b < self.windows.len() {
            self.windows.swap(a, b);
        }
    }

    pub(crate) fn add(&mut self, window: W) -> usize {
        match self.rule.new {
            MainNew::Rest => {
                self.windows.push(window);
                self.windows.len() - 1
            }
            MainNew::Main => {
                self.windows.insert(0, window);
                0
            }
        }
    }

    /// `window` takes place `index` among the tiles, those from there on moving back.
    pub(crate) fn insert(&mut self, index: usize, window: W) -> usize {
        let index = index.min(self.windows.len());
        self.windows.insert(index, window);
        index
    }

    /// The window, and the tile that takes the focus it had: the new main tile after the main
    /// tile, the tile before after one of the rest.
    pub(crate) fn remove(&mut self, index: usize) -> Option<(W, usize)> {
        (index < self.windows.len()).then(|| (self.windows.remove(index), index.saturating_sub(1)))
    }

    /// Where a tile put on the `dir` side of tile `target` goes, the tiles laid out in `area`.
    pub(crate) fn spot(&self, target: usize, dir: Dir, area: Rect) -> Spot {
        let side_by_side = bsp::side_by_side(&area, false);
        let towards_rest = match (side_by_side, self.rule.side) {
            (true, MainSide::First) => Dir::Right,
            (true, MainSide::Last) => Dir::Left,
            (false, MainSide::First) => Dir::Down,
            (false, MainSide::Last) => Dir::Up,
        };
        if target == 0 {
            return Spot::Before(usize::from(dir == towards_rest));
        }
        if dir.horizontal() == side_by_side {
            return Spot::Middle;
        }
        Spot::Before(if dir.first() { target } else { target + 1 })
    }

    pub(crate) fn map<V>(self, f: &mut impl FnMut(W) -> V) -> MainTiles<V> {
        MainTiles {
            windows: self.windows.into_iter().map(f).collect(),
            share: self.share,
            rule: self.rule,
        }
    }

    pub(crate) fn shape(&self) -> MainShape {
        MainShape { main: self.share }
    }

    #[cfg(any(test, debug_assertions))]
    pub(crate) fn check(&self, area: Rect) -> Result<(), String> {
        if !(MIN_SHARE - 1e-9..=1.0 - MIN_SHARE + 1e-9).contains(&self.share) {
            return Err(format!("main share {}", self.share));
        }
        if self.windows.is_empty() {
            return Ok(());
        }
        bsp::covers(&self.rects(area), area)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WIDE: Rect = Rect {
        x: 0,
        y: 0,
        w: 1200,
        h: 800,
    };
    const TALL: Rect = Rect {
        x: 0,
        y: 0,
        w: 800,
        h: 1200,
    };

    fn tiles(n: u32, side: MainSide) -> MainTiles<u32> {
        MainTiles::new(
            (0..n).collect(),
            2.0 / 3.0,
            MainRule {
                side,
                new: MainNew::Rest,
            },
        )
    }

    fn rect(x: i32, y: i32, w: i32, h: i32) -> Rect {
        Rect { x, y, w, h }
    }

    #[test]
    fn the_main_tile_keeps_its_share_and_the_rest_share_what_is_left() {
        assert_eq!(tiles(1, MainSide::First).rects(WIDE), [WIDE]);
        assert_eq!(
            tiles(3, MainSide::First).rects(WIDE),
            [
                rect(0, 0, 800, 800),
                rect(800, 0, 400, 400),
                rect(800, 400, 400, 400)
            ]
        );
        assert_eq!(
            tiles(3, MainSide::Last).rects(WIDE),
            [
                rect(400, 0, 800, 800),
                rect(0, 0, 400, 400),
                rect(0, 400, 400, 400)
            ]
        );
        assert_eq!(
            tiles(3, MainSide::First).rects(TALL),
            [
                rect(0, 0, 800, 800),
                rect(0, 800, 400, 400),
                rect(400, 800, 400, 400)
            ],
            "a tall cell has the main tile on top and the rest side by side"
        );
    }

    #[test]
    fn pixels_left_over_go_to_the_first_of_the_rest_and_the_cell_is_filled() {
        for n in 1..9 {
            for side in [MainSide::First, MainSide::Last] {
                for area in [WIDE, TALL, rect(7, 3, 1001, 997)] {
                    tiles(n, side).check(area).unwrap();
                }
            }
        }
        let heights: Vec<i32> = tiles(4, MainSide::First).rects(WIDE)[1..]
            .iter()
            .map(|r| r.h)
            .collect();
        assert_eq!(heights, [267, 267, 266]);
    }

    #[test]
    fn only_the_line_beside_the_main_tile_is_pulled() {
        let seams = tiles(4, MainSide::First).seams(WIDE);
        assert_eq!(
            seams
                .iter()
                .map(|s| (s.kind, s.side_by_side, s.at))
                .collect::<Vec<_>>(),
            [
                (SeamKind::Split(0), true, 800),
                (SeamKind::Fixed, false, 267),
                (SeamKind::Fixed, false, 534)
            ]
        );
        assert_eq!(seams[1].area, rect(800, 0, 400, 800));
        assert!(tiles(1, MainSide::First).seams(WIDE).is_empty());

        let mut last = tiles(2, MainSide::Last);
        assert_eq!(last.seams(WIDE)[0].at, 400);
        assert!((last.ratio(0).unwrap() - 1.0 / 3.0).abs() < 1e-9);
        assert!(last.set_ratio(0, 0.5));
        assert!((last.main_share() - 0.5).abs() < 1e-9);
        assert!(!last.set_ratio(1, 0.5), "the rest's lines are not pulled");
    }

    #[test]
    fn a_share_is_the_main_tiles_or_the_rests() {
        let mut t = tiles(3, MainSide::First);
        assert_eq!(tiles(1, MainSide::First).share(0), None);
        assert!((t.share(2).unwrap() - 1.0 / 3.0).abs() < 1e-9);
        assert!(
            t.set_share(2, 0.5),
            "widening one of the rest narrows the main tile"
        );
        assert!((t.main_share() - 0.5).abs() < 1e-9);
        assert!(t.set_share(0, 0.99));
        assert!(
            (t.main_share() - 5.0 / 6.0).abs() < 1e-9,
            "within a sixth of either end"
        );
    }

    #[test]
    fn a_new_window_goes_after_the_rest_or_takes_the_main_tile() {
        let mut t = tiles(2, MainSide::First);
        assert_eq!(t.add(9), 2);
        assert_eq!(t.windows(), [0, 1, 9]);
        t.set_rule(MainRule {
            side: MainSide::First,
            new: MainNew::Main,
        });
        assert_eq!(t.add(8), 0);
        assert_eq!(t.windows(), [8, 0, 1, 9]);
    }

    #[test]
    fn the_first_of_the_rest_takes_a_closed_main_tiles_place() {
        let mut t = tiles(3, MainSide::First);
        assert_eq!(t.remove(0), Some((0, 0)));
        assert_eq!(t.windows(), [1, 2]);
        assert_eq!(
            t.remove(1),
            Some((2, 0)),
            "after the last of the rest, the one before"
        );
        assert_eq!(t.remove(5), None);
    }

    #[test]
    fn a_side_of_a_tile_is_a_place_among_the_tiles_or_none() {
        let t = tiles(3, MainSide::First);
        assert_eq!(
            t.spot(0, Dir::Right, WIDE),
            Spot::Before(1),
            "the rest's side"
        );
        for dir in [Dir::Left, Dir::Up, Dir::Down] {
            assert_eq!(t.spot(0, dir, WIDE), Spot::Before(0), "as the main tile");
        }
        assert_eq!(t.spot(1, Dir::Up, WIDE), Spot::Before(1));
        assert_eq!(t.spot(1, Dir::Down, WIDE), Spot::Before(2));
        assert_eq!(t.spot(2, Dir::Left, WIDE), Spot::Middle);
        assert_eq!(t.spot(2, Dir::Right, WIDE), Spot::Middle);

        let last = tiles(3, MainSide::Last);
        assert_eq!(last.spot(0, Dir::Left, WIDE), Spot::Before(1));
        assert_eq!(t.spot(0, Dir::Down, TALL), Spot::Before(1));
        assert_eq!(t.spot(1, Dir::Left, TALL), Spot::Before(1));
        assert_eq!(t.spot(1, Dir::Up, TALL), Spot::Middle);
    }
}
