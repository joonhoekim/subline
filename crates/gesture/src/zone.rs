use crate::Edge;

/// Where along its edge a zone lies: left, center, right on the top and bottom edges; top,
/// center, bottom on the left and right ones.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Zone {
    /// The left or the top.
    First,
    Center,
    /// The right or the bottom.
    Last,
}

impl Zone {
    pub const ALL: [Self; 3] = [Self::First, Self::Center, Self::Last];
}

/// One of the twelve thirds of the screen's edges, as seen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct EdgeZone {
    pub edge: Edge,
    pub zone: Zone,
}

impl EdgeZone {
    pub const TOP_LEFT: Self = Self {
        edge: Edge::Top,
        zone: Zone::First,
    };
    pub const TOP_CENTER: Self = Self {
        edge: Edge::Top,
        zone: Zone::Center,
    };
    pub const TOP_RIGHT: Self = Self {
        edge: Edge::Top,
        zone: Zone::Last,
    };
    pub const BOTTOM_LEFT: Self = Self {
        edge: Edge::Bottom,
        zone: Zone::First,
    };
    pub const BOTTOM_CENTER: Self = Self {
        edge: Edge::Bottom,
        zone: Zone::Center,
    };
    pub const BOTTOM_RIGHT: Self = Self {
        edge: Edge::Bottom,
        zone: Zone::Last,
    };
    pub const LEFT_TOP: Self = Self {
        edge: Edge::Left,
        zone: Zone::First,
    };
    pub const LEFT_CENTER: Self = Self {
        edge: Edge::Left,
        zone: Zone::Center,
    };
    pub const LEFT_BOTTOM: Self = Self {
        edge: Edge::Left,
        zone: Zone::Last,
    };
    pub const RIGHT_TOP: Self = Self {
        edge: Edge::Right,
        zone: Zone::First,
    };
    pub const RIGHT_CENTER: Self = Self {
        edge: Edge::Right,
        zone: Zone::Center,
    };
    pub const RIGHT_BOTTOM: Self = Self {
        edge: Edge::Right,
        zone: Zone::Last,
    };

    pub const ALL: [Self; 12] = [
        Self::TOP_LEFT,
        Self::TOP_CENTER,
        Self::TOP_RIGHT,
        Self::BOTTOM_LEFT,
        Self::BOTTOM_CENTER,
        Self::BOTTOM_RIGHT,
        Self::LEFT_TOP,
        Self::LEFT_CENTER,
        Self::LEFT_BOTTOM,
        Self::RIGHT_TOP,
        Self::RIGHT_CENTER,
        Self::RIGHT_BOTTOM,
    ];

    /// As the docs and the settings write it: `top.left`, `right.bottom`.
    pub fn name(self) -> &'static str {
        const NAMES: [&str; 12] = [
            "top.left",
            "top.center",
            "top.right",
            "bottom.left",
            "bottom.center",
            "bottom.right",
            "left.top",
            "left.center",
            "left.bottom",
            "right.top",
            "right.center",
            "right.bottom",
        ];
        NAMES[self.edge as usize * 3 + self.zone as usize]
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|z| z.name() == name)
    }
}

/// What a drag in from a zone does. Its stages and outcomes follow from this, not from the edge.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EdgeAction {
    /// Out to the overview, then the whole grid.
    Zoom,
    /// The top bar peeked, then the notifications.
    Notifications,
    /// The top bar peeked, then control center.
    ControlCenter,
    /// The dock, then home (with the overview between if `bottom_overview`).
    DockHome,
    Keyboard,
    /// A drawer comes out with the finger; which, the compositor knows.
    Drawer,
    /// Something done once, when the pull is let go of far enough in; which, the compositor
    /// knows.
    Once,
}

impl EdgeAction {
    /// The shell as it comes.
    pub const fn default_of(zone: EdgeZone) -> Option<Self> {
        match zone {
            EdgeZone::TOP_LEFT => Some(Self::Zoom),
            EdgeZone::TOP_CENTER => Some(Self::Notifications),
            EdgeZone::TOP_RIGHT => Some(Self::ControlCenter),
            EdgeZone {
                edge: Edge::Bottom, ..
            } => Some(Self::DockHome),
            EdgeZone::RIGHT_BOTTOM => Some(Self::Keyboard),
            _ => None,
        }
    }

    pub const fn defaults() -> [[Option<Self>; 3]; 4] {
        let mut all = [[None; 3]; 4];
        let mut i = 0;
        while i < EdgeZone::ALL.len() {
            let zone = EdgeZone::ALL[i];
            all[zone.edge as usize][zone.zone as usize] = Self::default_of(zone);
            i += 1;
        }
        all
    }
}

/// Each edge's two boundaries, as fractions of its length from the left or the top: where the
/// first zone ends and where the last begins.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Splits(pub [(f64, f64); 4]);

impl Default for Splits {
    fn default() -> Self {
        Self::DEFAULT
    }
}

impl Splits {
    pub const DEFAULT: Self = Self([(1.0 / 3.0, 2.0 / 3.0); 4]);

    /// `along` is 0..1 from the left or the top.
    pub fn zone_at(&self, edge: Edge, along: f64) -> Zone {
        let (first, last) = self.of(edge);
        if along < first {
            Zone::First
        } else if along >= last {
            Zone::Last
        } else {
            Zone::Center
        }
    }

    /// Where `zone` runs along its edge, 0..1.
    pub fn span(&self, zone: EdgeZone) -> (f64, f64) {
        let (first, last) = self.of(zone.edge);
        match zone.zone {
            Zone::First => (0.0, first),
            Zone::Center => (first, last),
            Zone::Last => (last, 1.0),
        }
    }

    /// A last boundary set before the first one leaves no center.
    fn of(&self, edge: Edge) -> (f64, f64) {
        let (first, last) = self.0[edge as usize];
        let first = first.clamp(0.0, 1.0);
        (first, last.clamp(first, 1.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_go_both_ways() {
        for zone in EdgeZone::ALL {
            assert_eq!(EdgeZone::from_name(zone.name()), Some(zone));
        }
        assert_eq!(EdgeZone::RIGHT_BOTTOM.name(), "right.bottom");
        assert_eq!(EdgeZone::TOP_RIGHT.name(), "top.right");
    }

    #[test]
    fn thirds_by_default_and_the_boundaries_move() {
        let s = Splits::default();
        assert_eq!(s.zone_at(Edge::Top, 0.2), Zone::First);
        assert_eq!(s.zone_at(Edge::Top, 0.5), Zone::Center);
        assert_eq!(s.zone_at(Edge::Right, 0.7), Zone::Last);
        let mut s = Splits::default();
        s.0[Edge::Right as usize] = (0.3, 0.6);
        assert_eq!(s.zone_at(Edge::Right, 0.62), Zone::Last);
        assert_eq!(s.span(EdgeZone::RIGHT_BOTTOM), (0.6, 1.0));
        s.0[Edge::Left as usize] = (0.7, 0.4);
        assert_eq!(s.zone_at(Edge::Left, 0.69), Zone::First);
        assert_eq!(s.zone_at(Edge::Left, 0.7), Zone::Last, "no center");
    }

    #[test]
    fn the_defaults_are_the_shell_as_it_was() {
        let a = EdgeAction::defaults();
        let of = |z: EdgeZone| a[z.edge as usize][z.zone as usize];
        assert_eq!(of(EdgeZone::RIGHT_BOTTOM), Some(EdgeAction::Keyboard));
        assert_eq!(of(EdgeZone::BOTTOM_LEFT), Some(EdgeAction::DockHome));
        assert_eq!(of(EdgeZone::TOP_CENTER), Some(EdgeAction::Notifications));
        assert!(
            [
                EdgeZone::LEFT_TOP,
                EdgeZone::LEFT_CENTER,
                EdgeZone::LEFT_BOTTOM,
                EdgeZone::RIGHT_TOP,
                EdgeZone::RIGHT_CENTER
            ]
            .iter()
            .all(|&z| of(z).is_none())
        );
    }
}
