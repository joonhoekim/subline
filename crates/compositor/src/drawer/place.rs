//! Where a drawer lies on its display: against the edge it comes from or in the middle, as much
//! of the work area as the settings give it, all of it but a gap when maximized, and past its
//! edge while it is away.

use subline_geom::Rect;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Edge {
    Left,
    #[default]
    Right,
    Top,
    Bottom,
}

impl Edge {
    pub fn name(self) -> &'static str {
        match self {
            Edge::Left => "left",
            Edge::Right => "right",
            Edge::Top => "top",
            Edge::Bottom => "bottom",
        }
    }

    pub fn named(name: &str) -> Option<Self> {
        [Edge::Left, Edge::Right, Edge::Top, Edge::Bottom].into_iter().find(|e| e.name() == name)
    }

    /// A drawer from it slides along x.
    pub fn is_side(self) -> bool {
        matches!(self, Edge::Left | Edge::Right)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    Edge,
    Center,
}

/// A display as a drawer sees it, from the display's corner.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bounds {
    pub view: (f64, f64),
    /// Where windows may lie.
    pub area: Rect<f64>,
    pub place: Place,
    /// The drawer's share of the area across its edge, and the least it takes.
    pub ratio: f64,
    pub min: f64,
    /// Left around a maximized drawer and one in the middle.
    pub gap: f64,
    /// The bar on top of the window.
    pub bar: f64,
}

impl Bounds {
    /// The drawer with its bar, out and at rest, around a window that draws no smaller than
    /// `least`.
    pub fn rest(&self, edge: Edge, maximized: bool, least: (i32, i32)) -> Rect<f64> {
        let a = self.area;
        if maximized {
            let gap = self.gap.min(a.w / 4.0).min(a.h / 4.0);
            return Rect::new(a.x + gap, a.y + gap, a.w - 2.0 * gap, a.h - 2.0 * gap);
        }
        let (across, least) = if edge.is_side() { (a.w, least.0 as f64) } else { (a.h, least.1 as f64 + self.bar) };
        let size = (self.ratio * across).max(self.min).max(least).min(across);
        let gap = if self.place == Place::Center { self.gap.min(a.w / 4.0).min(a.h / 4.0) } else { 0.0 };
        let (w, h) = if edge.is_side() { (size.min(a.w - 2.0 * gap), a.h - 2.0 * gap) } else { (a.w - 2.0 * gap, size.min(a.h - 2.0 * gap)) };
        match (self.place, edge) {
            (Place::Center, _) => Rect::new(a.x + (a.w - w) / 2.0, a.y + (a.h - h) / 2.0, w, h),
            (Place::Edge, Edge::Left) => Rect::new(a.x, a.y, w, h),
            (Place::Edge, Edge::Right) => Rect::new(a.x + a.w - w, a.y, w, h),
            (Place::Edge, Edge::Top) => Rect::new(a.x, a.y, w, h),
            (Place::Edge, Edge::Bottom) => Rect::new(a.x, a.y + a.h - h, w, h),
        }
    }

    /// How far `rect` lies from where it is out when it is away: all of it past `edge`.
    pub fn away(&self, edge: Edge, rect: Rect<f64>) -> (f64, f64) {
        match edge {
            Edge::Left => (-(rect.x + rect.w), 0.0),
            Edge::Right => (self.view.0 - rect.x, 0.0),
            Edge::Top => (0.0, -(rect.y + rect.h)),
            Edge::Bottom => (0.0, self.view.1 - rect.y),
        }
    }

    /// The drawer as drawn: `shown` of the way out (0 away, 1 out), `full` of the way to
    /// maximized.
    pub fn drawn(&self, edge: Edge, shown: f64, full: f64, least: (i32, i32)) -> Rect<f64> {
        let (a, b) = (self.rest(edge, false, least), self.rest(edge, true, least));
        let mix = |a: f64, b: f64| a + (b - a) * full;
        let rect = Rect::new(mix(a.x, b.x), mix(a.y, b.y), mix(a.w, b.w), mix(a.h, b.h));
        let (dx, dy) = self.away(edge, rect);
        Rect::new(rect.x + dx * (1.0 - shown), rect.y + dy * (1.0 - shown), rect.w, rect.h)
    }

    /// How far a finger travels in from `edge` to bring a drawer all the way out.
    pub fn travel(&self, edge: Edge, least: (i32, i32)) -> f64 {
        let (dx, dy) = self.away(edge, self.rest(edge, false, least));
        dx.abs().max(dy.abs()).max(1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bounds(place: Place) -> Bounds {
        Bounds { view: (1000.0, 600.0), area: Rect::new(0.0, 40.0, 1000.0, 560.0), place, ratio: 0.5, min: 300.0, gap: 10.0, bar: 30.0 }
    }

    #[test]
    fn against_its_edge_it_takes_its_share_and_no_less_than_the_least() {
        let b = bounds(Place::Edge);
        assert_eq!(b.rest(Edge::Right, false, (0, 0)), Rect::new(500.0, 40.0, 500.0, 560.0));
        assert_eq!(b.rest(Edge::Left, false, (0, 0)), Rect::new(0.0, 40.0, 500.0, 560.0));
        assert_eq!(b.rest(Edge::Bottom, false, (0, 0)), Rect::new(0.0, 300.0, 1000.0, 300.0), "the least wins over half of 560");
        assert_eq!(b.rest(Edge::Top, false, (0, 0)).h, 300.0);
        let narrow = Bounds { view: (400.0, 600.0), area: Rect::new(0.0, 40.0, 400.0, 560.0), ..b };
        assert_eq!(narrow.rest(Edge::Right, false, (0, 0)), Rect::new(100.0, 40.0, 300.0, 560.0), "a small screen gives more than its share");
        let tiny = Bounds { view: (200.0, 600.0), area: Rect::new(0.0, 40.0, 200.0, 560.0), ..b };
        assert_eq!(tiny.rest(Edge::Right, false, (0, 0)).w, 200.0, "never more than there is");
        assert_eq!(b.rest(Edge::Right, false, (700, 0)).w, 700.0, "an app that draws no smaller");
        assert_eq!(b.rest(Edge::Bottom, false, (0, 400)).h, 430.0, "its least and the bar");
    }

    #[test]
    fn maximized_it_leaves_a_gap_and_in_the_middle_too() {
        let b = bounds(Place::Edge);
        assert_eq!(b.rest(Edge::Right, true, (0, 0)), Rect::new(10.0, 50.0, 980.0, 540.0));
        let c = bounds(Place::Center);
        assert_eq!(c.rest(Edge::Left, false, (0, 0)), Rect::new(250.0, 50.0, 500.0, 540.0));
        assert_eq!(c.rest(Edge::Top, false, (0, 0)), Rect::new(10.0, 170.0, 980.0, 300.0));
        assert_eq!(c.rest(Edge::Left, true, (0, 0)), b.rest(Edge::Left, true, (0, 0)));
    }

    #[test]
    fn away_it_is_all_past_its_edge() {
        let b = bounds(Place::Edge);
        assert_eq!(b.drawn(Edge::Right, 0.0, 0.0, (0, 0)).x, 1000.0);
        assert_eq!(b.drawn(Edge::Left, 0.0, 0.0, (0, 0)).x, -500.0);
        assert_eq!(b.drawn(Edge::Top, 0.0, 0.0, (0, 0)).y, -300.0, "past the top bar's room too");
        assert_eq!(b.drawn(Edge::Bottom, 0.0, 0.0, (0, 0)).y, 600.0);
        assert_eq!(b.drawn(Edge::Right, 0.5, 0.0, (0, 0)).x, 750.0);
        assert_eq!(b.drawn(Edge::Right, 1.0, 0.0, (0, 0)), b.rest(Edge::Right, false, (0, 0)));
        assert_eq!(b.drawn(Edge::Right, 1.0, 1.0, (0, 0)), b.rest(Edge::Right, true, (0, 0)));
        let c = bounds(Place::Center);
        assert_eq!(c.drawn(Edge::Left, 0.0, 0.0, (0, 0)).x, -500.0, "one in the middle comes the whole way from its edge");
        assert_eq!(c.travel(Edge::Left, (0, 0)), 750.0);
        assert_eq!(b.travel(Edge::Right, (0, 0)), 500.0);
    }
}
