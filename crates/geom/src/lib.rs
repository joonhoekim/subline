//! Logical geometry without a backend: points, sizes, rectangles, the room kept clear along a
//! display's sides, and the panel's turns.

use std::ops::{Add, Sub};

/// What a coordinate can be: whole logical px, or fractions of them on the way to the screen.
pub trait Coord: Copy + PartialOrd + Add<Output = Self> + Sub<Output = Self> {}

impl Coord for i32 {}
impl Coord for f64 {}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Point<N = i32> {
    pub x: N,
    pub y: N,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Size<N = i32> {
    pub w: N,
    pub h: N,
}

/// From its top left corner, `w` wide and `h` high.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Rect<N = i32> {
    pub x: N,
    pub y: N,
    pub w: N,
    pub h: N,
}

impl<N> Point<N> {
    pub const fn new(x: N, y: N) -> Self {
        Self { x, y }
    }
}

impl<N: Coord> Add for Point<N> {
    type Output = Self;
    fn add(self, o: Self) -> Self {
        Self::new(self.x + o.x, self.y + o.y)
    }
}

impl<N: Coord> Sub for Point<N> {
    type Output = Self;
    fn sub(self, o: Self) -> Self {
        Self::new(self.x - o.x, self.y - o.y)
    }
}

impl<N> From<(N, N)> for Point<N> {
    fn from((x, y): (N, N)) -> Self {
        Self::new(x, y)
    }
}

impl<N> Size<N> {
    pub const fn new(w: N, h: N) -> Self {
        Self { w, h }
    }
}

impl<N> Rect<N> {
    pub const fn new(x: N, y: N, w: N, h: N) -> Self {
        Self { x, y, w, h }
    }
}

impl<N: Coord> Rect<N> {
    pub fn loc(&self) -> Point<N> {
        Point::new(self.x, self.y)
    }

    pub fn size(&self) -> Size<N> {
        Size::new(self.w, self.h)
    }

    #[inline]
    pub fn right(&self) -> N {
        self.x + self.w
    }

    #[inline]
    pub fn bottom(&self) -> N {
        self.y + self.h
    }

    #[inline]
    pub fn overlaps(&self, other: &Self) -> bool {
        self.x < other.right()
            && other.x < self.right()
            && self.y < other.bottom()
            && other.y < self.bottom()
    }

    /// They share a stretch of edge, not just a corner.
    pub fn touches(&self, other: &Self) -> bool {
        let across = self.y < other.bottom() && other.y < self.bottom();
        let along = self.x < other.right() && other.x < self.right();
        (across && (self.right() == other.x || other.right() == self.x))
            || (along && (self.bottom() == other.y || other.bottom() == self.y))
    }
}

impl Rect<i32> {
    pub fn to_f64(self) -> Rect<f64> {
        Rect::new(self.x as f64, self.y as f64, self.w as f64, self.h as f64)
    }

    pub fn center(&self) -> Point<f64> {
        Point::new(
            self.x as f64 + self.w as f64 / 2.0,
            self.y as f64 + self.h as f64 / 2.0,
        )
    }
}

/// Logical px kept clear along each side of a display, by the top bar today.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Insets {
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
    pub left: i32,
}

impl Insets {
    #[inline]
    pub fn shrink(self, r: Rect) -> Rect {
        Rect::new(
            r.x + self.left,
            r.y + self.top,
            r.w - self.horizontal(),
            r.h - self.vertical(),
        )
    }

    /// The area inside a `w` × `h` view, from the view's corner.
    pub fn area(self, w: i32, h: i32) -> Rect {
        self.shrink(Rect::new(0, 0, w, h))
    }

    #[inline]
    pub fn vertical(self) -> i32 {
        self.top + self.bottom
    }

    #[inline]
    pub fn horizontal(self) -> i32 {
        self.left + self.right
    }
}

/// How far the panel is turned, clockwise.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Rotation {
    #[default]
    Normal,
    Rot90,
    Rot180,
    Rot270,
}

impl Rotation {
    pub const ALL: [Rotation; 4] = [
        Rotation::Normal,
        Rotation::Rot90,
        Rotation::Rot180,
        Rotation::Rot270,
    ];

    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "0" => Self::Normal,
            "90" => Self::Rot90,
            "180" => Self::Rot180,
            "270" => Self::Rot270,
            _ => return None,
        })
    }

    /// iio-sensor-proxy's names for which edge is up. `left-up` is landscape with the bottom
    /// (USB) port on top, seen on the device 2026-10-08.
    pub fn from_sensor(name: &str) -> Option<Self> {
        Some(match name {
            "normal" => Self::Normal,
            "left-up" => Self::Rot90,
            "bottom-up" => Self::Rot180,
            "right-up" => Self::Rot270,
            _ => return None,
        })
    }

    /// Clockwise, in degrees.
    pub fn degrees(self) -> f32 {
        match self {
            Self::Normal => 0.0,
            Self::Rot90 => 90.0,
            Self::Rot180 => 180.0,
            Self::Rot270 => 270.0,
        }
    }

    /// A point on the unturned panel, 0 to 1 across each side, where the turned screen has it.
    #[inline]
    pub fn to_screen(self, x: f64, y: f64) -> (f64, f64) {
        match self {
            Self::Normal => (x, y),
            Self::Rot90 => (1.0 - y, x),
            Self::Rot180 => (1.0 - x, 1.0 - y),
            Self::Rot270 => (y, 1.0 - x),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn touching_is_more_than_a_corner() {
        let a = Rect::new(0, 0, 100, 100);
        assert!(a.touches(&Rect::new(100, 50, 10, 10)));
        assert!(!a.touches(&Rect::new(100, 100, 10, 10)), "corner to corner");
        assert!(!a.touches(&Rect::new(101, 0, 10, 10)), "a gap");
        assert!(
            !a.overlaps(&Rect::new(100, 50, 10, 10)),
            "touching is not overlapping"
        );
        assert!(a.overlaps(&Rect::new(99, 99, 10, 10)));
    }

    #[test]
    fn insets_shrink_from_each_side() {
        let insets = Insets {
            top: 32,
            right: 4,
            bottom: 8,
            left: 2,
        };
        assert_eq!(
            insets.shrink(Rect::new(100, 0, 1000, 800)),
            Rect::new(102, 32, 994, 760)
        );
        assert_eq!(insets.area(1000, 800), Rect::new(2, 32, 994, 760));
    }

    #[test]
    fn a_quarter_turn_four_times_is_none() {
        for r in Rotation::ALL {
            assert_eq!(Rotation::parse(&format!("{}", r.degrees())), Some(r));
        }
        let mut p = (0.2, 0.7);
        for _ in 0..4 {
            p = Rotation::Rot90.to_screen(p.0, p.1);
        }
        assert!((p.0 - 0.2).abs() < 1e-12 && (p.1 - 0.7).abs() < 1e-12);
        assert_eq!(
            Rotation::Rot90.to_screen(0.0, 0.0),
            (1.0, 0.0),
            "the top left goes to the top right"
        );
    }
}
