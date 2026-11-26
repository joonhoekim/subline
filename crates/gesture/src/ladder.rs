use crate::{Config, EdgeAction, projected};

/// The picture reaches the overview this far into a zoom, and the whole grid this far; the
/// stops are a third of the way to the first and midway to the second.
const ZOOM_OVERVIEW_SETTLE_MM: f64 = 30.0;
const ZOOM_WHOLE_SETTLE_MM: f64 = 70.0;
/// Past the dock's stop home is all there this much further on.
const HOME_SETTLE_MM: f64 = 25.0;

/// One stage of a pull, entered from the one before.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stop {
    /// Let go of this far in or further, the pull lands here.
    pub at_mm: f64,
    /// Where what follows the finger has come all the way to this stage.
    pub settle_mm: f64,
    /// Crossing `at_mm`, either way, is worth a haptic tick.
    pub tick: bool,
}

/// How a release picks its stage.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Judge {
    /// Where the finger is. With `flick`, one thrown inward lands on the deepest stage and one
    /// thrown back cancels: a short pull is let go of fast too, which a projection cannot tell
    /// from a short flick.
    Distance { flick: bool },
    /// Where the finger would have carried it.
    Projected,
}

/// What a pull goes through with distance: stage 0, where nothing happens, then a stage a stop.
#[derive(Debug, Clone, PartialEq)]
pub struct Ladder {
    pub stops: Vec<Stop>,
    pub judge: Judge,
}

impl Ladder {
    pub fn stage_at(&self, mm: f64) -> u8 {
        self.stops.iter().filter(|s| mm >= s.at_mm).count() as u8
    }

    /// The ticking stops passed at `mm`.
    pub fn ticks_at(&self, mm: f64) -> u8 {
        self.stops
            .iter()
            .filter(|s| s.tick && mm >= s.at_mm)
            .count() as u8
    }

    /// How far along the stages what follows the finger is at `mm`: 1.0 where the first has
    /// settled, 2.5 midway from the second's to the third's.
    pub fn depth(&self, mm: f64) -> f64 {
        let mut from = 0.0;
        for (i, stop) in self.stops.iter().enumerate() {
            if mm < stop.settle_mm {
                let span = stop.settle_mm - from;
                return i as f64
                    + if span > 0.0 {
                        ((mm - from) / span).max(0.0)
                    } else {
                        1.0
                    };
            }
            from = stop.settle_mm;
        }
        self.stops.len() as f64
    }

    /// The stage a pull let go of at `mm`, going inward at `velocity` (mm/s), lands on.
    pub fn land(&self, mm: f64, velocity: f64, config: &Config) -> u8 {
        match self.judge {
            Judge::Distance { flick: true } if velocity <= -config.edge_flick_mm_s => 0,
            Judge::Distance { flick: true } if velocity >= config.edge_flick_mm_s => {
                self.stops.len() as u8
            }
            Judge::Distance { .. } => self.stage_at(mm),
            Judge::Projected => self.stage_at(projected(mm, velocity, config.projection_decel_s)),
        }
    }

    /// The dock, then home; with `bottom_overview` the overview between them.
    pub fn dock_home(config: &Config) -> Self {
        let dock = config.dock_threshold_mm;
        let mut stops = vec![Stop {
            at_mm: config.edge_cancel_mm,
            settle_mm: dock,
            tick: false,
        }];
        if config.bottom_overview {
            stops.push(Stop {
                at_mm: dock,
                settle_mm: config.home_mm - 10.0,
                tick: true,
            });
            stops.push(Stop {
                at_mm: config.home_mm,
                settle_mm: config.home_mm + 10.0,
                tick: true,
            });
        } else {
            stops.push(Stop {
                at_mm: dock,
                settle_mm: dock + HOME_SETTLE_MM,
                tick: true,
            });
        }
        Self {
            stops,
            judge: Judge::Distance { flick: true },
        }
    }

    /// The overview, then the whole grid where there is one to go out to.
    pub fn zoom(config: &Config, whole: bool) -> Self {
        let mut stops = vec![Stop {
            at_mm: config.top_overview_mm,
            settle_mm: ZOOM_OVERVIEW_SETTLE_MM,
            tick: true,
        }];
        if whole {
            stops.push(Stop {
                at_mm: config.top_whole_mm,
                settle_mm: ZOOM_WHOLE_SETTLE_MM,
                tick: true,
            });
        }
        Self {
            stops,
            judge: Judge::Distance { flick: true },
        }
    }

    /// The top bar peeked, then the panel. The panel is as tall as what it holds, so where its
    /// release lands is the compositor's to say; these stops are the tick and the peek.
    pub fn panel(config: &Config) -> Self {
        let open = config.control_center_mm;
        let stops = vec![
            Stop {
                at_mm: config.edge_cancel_mm,
                settle_mm: config.edge_cancel_mm,
                tick: false,
            },
            Stop {
                at_mm: open,
                settle_mm: open,
                tick: true,
            },
        ];
        Self {
            stops,
            judge: Judge::Distance { flick: false },
        }
    }

    /// `calling`: the keyboard is down and comes in with the finger, so the release is carried
    /// on; one that is up is sent away by distance alone.
    pub fn keyboard(config: &Config, calling: bool) -> Self {
        let at = config.keyboard_mm;
        Self {
            stops: vec![Stop {
                at_mm: at,
                settle_mm: at,
                tick: true,
            }],
            judge: if calling {
                Judge::Projected
            } else {
                Judge::Distance { flick: false }
            },
        }
    }
}

impl Ladder {
    /// One stage: done once the release is carried `action_mm` in, as the three- and
    /// four-finger gestures bound to such an action are.
    pub fn once(config: &Config) -> Self {
        let at = config.action_mm;
        Self {
            stops: vec![Stop {
                at_mm: at,
                settle_mm: at,
                tick: true,
            }],
            judge: Judge::Projected,
        }
    }
}

impl EdgeAction {
    /// What its pull goes through, before the compositor says what only it knows (`set_ladder`).
    pub fn ladder(self, config: &Config) -> Ladder {
        match self {
            EdgeAction::Zoom => Ladder::zoom(config, false),
            EdgeAction::Notifications | EdgeAction::ControlCenter => Ladder::panel(config),
            EdgeAction::DockHome => Ladder::dock_home(config),
            EdgeAction::Keyboard => Ladder::keyboard(config, true),
            EdgeAction::Drawer | EdgeAction::Once => Ladder::once(config),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_depth_runs_through_where_the_stages_settle() {
        let c = Config::default();
        let zoom = Ladder::zoom(&c, true);
        assert_eq!(zoom.depth(0.0), 0.0);
        assert_eq!(zoom.depth(15.0), 0.5);
        assert_eq!(zoom.depth(30.0), 1.0);
        assert_eq!(zoom.depth(50.0), 1.5);
        assert_eq!(zoom.depth(90.0), 2.0, "no further than the last");
        assert_eq!(Ladder::zoom(&c, false).depth(90.0), 1.0);
        let home = Ladder::dock_home(&c);
        assert_eq!(
            (home.depth(12.5), home.depth(25.0), home.depth(37.5)),
            (0.5, 1.0, 1.5)
        );
        let three = Ladder::dock_home(&Config {
            bottom_overview: true,
            ..c
        });
        assert_eq!(
            (three.depth(40.0), three.depth(50.0), three.depth(60.0)),
            (2.0, 2.5, 3.0)
        );
    }

    #[test]
    fn the_stops_tick_where_they_say() {
        let c = Config::default();
        let home = Ladder::dock_home(&c);
        assert_eq!(
            (home.stage_at(10.0), home.ticks_at(10.0)),
            (1, 0),
            "the dock comes without a tick"
        );
        assert_eq!((home.stage_at(30.0), home.ticks_at(30.0)), (2, 1));
        assert_eq!(Ladder::zoom(&c, true).ticks_at(12.0), 1);
    }

    #[test]
    fn a_release_lands_by_distance_a_flick_or_where_it_was_going() {
        let c = Config::default();
        let home = Ladder::dock_home(&c);
        assert_eq!(
            home.land(15.0, 150.0, &c),
            1,
            "a dock let go of fast is still the dock"
        );
        assert_eq!(home.land(15.0, 320.0, &c), 2, "a flick goes deepest");
        assert_eq!(home.land(60.0, -320.0, &c), 0, "thrown back");
        let panel = Ladder::panel(&c);
        assert_eq!(panel.land(15.0, 900.0, &c), 1, "no flick");
        let calling = Ladder::keyboard(&c, true);
        assert_eq!(
            calling.land(6.0, 20.0, &c),
            1,
            "6 mm going 20 mm/s is carried to 14"
        );
        assert_eq!(calling.land(6.0, 0.0, &c), 0);
        assert_eq!(
            Ladder::keyboard(&c, false).land(6.0, 20.0, &c),
            0,
            "sent away by distance"
        );
    }

    #[test]
    fn something_done_once_is_done_where_the_release_is_carried_to() {
        let c = Config::default();
        let once = EdgeAction::Once.ladder(&c);
        assert_eq!(once.land(16.0, 0.0, &c), 1);
        assert_eq!(once.land(8.0, 0.0, &c), 0);
        assert_eq!(
            once.land(8.0, 30.0, &c),
            1,
            "8 mm going 30 mm/s is carried to 20"
        );
        assert_eq!((once.ticks_at(14.0), once.ticks_at(15.0)), (0, 1));
    }
}
