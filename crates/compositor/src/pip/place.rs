//! Where a picture in picture window rests on its display, worked out without the compositor:
//! its corner, put away past an edge, the size it may have. Points are the display's own, from
//! its top left corner.

use subline_geom::Rect;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Corner {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

impl Corner {
    /// The first free one is taken, in this order.
    pub const ORDER: [Corner; 4] = [Corner::BottomRight, Corner::BottomLeft, Corner::TopRight, Corner::TopLeft];

    pub fn name(self) -> &'static str {
        match self {
            Corner::TopLeft => "top-left",
            Corner::TopRight => "top-right",
            Corner::BottomLeft => "bottom-left",
            Corner::BottomRight => "bottom-right",
        }
    }

    pub fn right(self) -> bool {
        matches!(self, Corner::TopRight | Corner::BottomRight)
    }

    pub fn bottom(self) -> bool {
        matches!(self, Corner::BottomLeft | Corner::BottomRight)
    }

    pub fn of(right: bool, bottom: bool) -> Self {
        match (right, bottom) {
            (false, false) => Corner::TopLeft,
            (true, false) => Corner::TopRight,
            (false, true) => Corner::BottomLeft,
            (true, true) => Corner::BottomRight,
        }
    }
}

/// Put away past the display's left or right edge, a tab showing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
}

impl Side {
    pub fn name(self) -> &'static str {
        match self {
            Side::Left => "left",
            Side::Right => "right",
        }
    }
}

/// Where it may go on a display: its view's size, the work area, how far corners keep from the
/// work area's edges, and how much of a window put away still shows.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bounds {
    pub view: (f64, f64),
    pub area: Rect<f64>,
    pub margin: f64,
    pub tab: f64,
}

impl Bounds {
    /// The top left corner a window of `size` rests at.
    pub fn rest(&self, corner: Corner, stashed: Option<Side>, (w, h): (f64, f64)) -> (f64, f64) {
        let a = self.area;
        let x = match stashed {
            Some(Side::Left) => self.tab - w,
            Some(Side::Right) => self.view.0 - self.tab,
            None if corner.right() => a.x + a.w - self.margin - w,
            None => a.x + self.margin,
        };
        let y = if corner.bottom() { a.y + a.h - self.margin - h } else { a.y + self.margin };
        (x, y.max(a.y))
    }

    /// Where a window let go goes, by the middle it would come to with its speed: past the
    /// display's left or right edge it is put away there, else to the corner of its quarter.
    pub fn landing(&self, (x, y): (f64, f64)) -> (Corner, Option<Side>) {
        let a = self.area;
        let right = x > a.x + a.w / 2.0;
        let corner = Corner::of(right, y > a.y + a.h / 2.0);
        let stashed = match x {
            x if x < 0.0 => Some(Side::Left),
            x if x > self.view.0 => Some(Side::Right),
            _ => None,
        };
        (corner, stashed)
    }

    /// The widest a window of `aspect` (width over height) may be, and the narrowest, by the
    /// app's limits (0 for none) and the work area.
    pub fn widths(&self, aspect: f64, min: (i32, i32), max: (i32, i32)) -> (f64, f64) {
        let room = (self.area.w - 2.0 * self.margin).min((self.area.h - 2.0 * self.margin) * aspect).max(1.0);
        let mut low = 1.0f64;
        let mut high = room;
        if min.0 > 0 {
            low = low.max(min.0 as f64);
        }
        if min.1 > 0 {
            low = low.max(min.1 as f64 * aspect);
        }
        if max.0 > 0 {
            high = high.min(max.0 as f64);
        }
        if max.1 > 0 {
            high = high.min(max.1 as f64 * aspect);
        }
        (low.min(high), high)
    }

    /// A new window's width: a quarter of the display's long side, within what it may be.
    pub fn first_width(&self, aspect: f64, min: (i32, i32), max: (i32, i32)) -> f64 {
        let (low, high) = self.widths(aspect, min, max);
        (self.view.0.max(self.view.1) / 4.0).clamp(low, high)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bounds() -> Bounds {
        Bounds { view: (1520.0, 952.0), area: Rect::new(0.0, 40.0, 1520.0, 912.0), margin: 44.0, tab: 60.0 }
    }

    #[test]
    fn corners_keep_off_the_edges_of_the_work_area() {
        let b = bounds();
        assert_eq!(b.rest(Corner::BottomRight, None, (380.0, 214.0)), (1520.0 - 44.0 - 380.0, 952.0 - 44.0 - 214.0));
        assert_eq!(b.rest(Corner::TopLeft, None, (380.0, 214.0)), (44.0, 84.0), "under the strip");
        assert_eq!(b.rest(Corner::BottomLeft, Some(Side::Left), (380.0, 214.0)).0, 60.0 - 380.0, "the tab shows");
        assert_eq!(b.rest(Corner::TopRight, Some(Side::Right), (380.0, 214.0)).0, 1520.0 - 60.0);
    }

    #[test]
    fn a_window_let_go_lands_in_its_quarter_or_past_an_edge() {
        let b = bounds();
        assert_eq!(b.landing((100.0, 100.0)), (Corner::TopLeft, None));
        assert_eq!(b.landing((1400.0, 900.0)), (Corner::BottomRight, None));
        assert_eq!(b.landing((900.0, 300.0)), (Corner::TopRight, None));
        assert_eq!(b.landing((-10.0, 800.0)), (Corner::BottomLeft, Some(Side::Left)));
        assert_eq!(b.landing((1600.0, 300.0)), (Corner::TopRight, Some(Side::Right)));
    }

    #[test]
    fn sizes_keep_within_the_apps_limits_and_the_display() {
        let b = bounds();
        let aspect = 16.0 / 9.0;
        assert_eq!(b.first_width(aspect, (284, 160), (1216, 761)), 380.0);
        assert_eq!(b.first_width(aspect, (500, 0), (0, 0)), 500.0, "the app's least");
        assert_eq!(b.first_width(aspect, (0, 0), (300, 0)), 300.0, "the app's most");
        assert_eq!(b.first_width(aspect, (0, 300), (0, 0)), 300.0 * aspect, "a height's limit through the aspect");
        let (_, high) = b.widths(aspect, (0, 0), (0, 0));
        assert_eq!(high, 1520.0 - 88.0, "the work area's width");
        let (low, high) = b.widths(aspect, (2000, 0), (0, 0));
        assert_eq!(low, high, "an app wider than the display gets the display");
    }
}
