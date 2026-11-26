//! Synthetic gestures, laid out on the display as it is seen and in millimetres, turned into a
//! trace in the panel's native coordinates: what the panel would send for the same hand.

use subline_gesture::{Timed, TouchEvent, Trace, TraceHeader};

/// How often a finger reports, as the panel does at 120 Hz.
const STEP_US: u64 = 8_000;
/// Fingers of a multi-finger swipe lie this far apart.
const SPREAD_MM: f64 = 14.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Screen {
    /// Logical size as seen, after rotation.
    pub w: f64,
    pub h: f64,
    pub mm_per_px: f64,
    /// Clockwise degrees the panel is turned: 0, 90, 180, 270.
    pub rotation: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Edge {
    Top,
    Bottom,
    Left,
    Right,
}

impl Screen {
    /// `logical` and `size_mm` as IPC `outputs` gives them, `transform` its name.
    pub fn new(logical: [i32; 4], size_mm: [i32; 2], transform: &str) -> Self {
        let (w, h) = (logical[2] as f64, logical[3] as f64);
        let diag_mm = ((size_mm[0] as f64).powi(2) + (size_mm[1] as f64).powi(2)).sqrt();
        // 0.157 mm per logical px is the Y705 panel at scale 2; a guess for a panel that says nothing.
        let mm_per_px = if diag_mm > 0.0 {
            diag_mm / (w * w + h * h).sqrt()
        } else {
            0.157
        };
        let rotation = match transform {
            "90" => 90,
            "180" => 180,
            "270" => 270,
            _ => 0,
        };
        Self {
            w,
            h,
            mm_per_px,
            rotation,
        }
    }

    fn mm_x(&self, mm: f64) -> f64 {
        mm / self.mm_per_px / self.w
    }

    fn mm_y(&self, mm: f64) -> f64 {
        mm / self.mm_per_px / self.h
    }

    /// From a point of the display as seen (0..1) to the panel's own, undoing the rotation
    /// subline applies to touches (`Rotation::to_screen`).
    pub fn to_native(&self, (x, y): (f64, f64)) -> (f64, f64) {
        match self.rotation {
            90 => (y, 1.0 - x),
            180 => (1.0 - x, 1.0 - y),
            270 => (1.0 - y, x),
            _ => (x, y),
        }
    }

    /// A point given in logical pixels from the display's corner.
    pub fn at_px(&self, x: f64, y: f64) -> (f64, f64) {
        (x / self.w, y / self.h)
    }
}

/// Finger events in display fractions, turned native when done.
pub struct Builder {
    screen: Screen,
    events: Vec<Timed>,
    t: u64,
    note: String,
}

impl Builder {
    pub fn new(screen: Screen, note: impl Into<String>) -> Self {
        Self {
            screen,
            events: Vec::new(),
            t: 0,
            note: note.into(),
        }
    }

    fn push(&mut self, event: TouchEvent) {
        let event = match event {
            TouchEvent::Down { slot, x, y } => {
                let (x, y) = self.screen.to_native((x, y));
                TouchEvent::Down { slot, x, y }
            }
            TouchEvent::Motion { slot, x, y } => {
                let (x, y) = self.screen.to_native((x, y));
                TouchEvent::Motion { slot, x, y }
            }
            other => other,
        };
        self.events.push(Timed {
            t_us: self.t,
            event,
        });
    }

    fn frame(&mut self) {
        self.push(TouchEvent::Frame);
    }

    pub fn wait(&mut self, ms: u64) -> &mut Self {
        self.t += ms * 1000;
        self
    }

    pub fn down(&mut self, points: &[(f64, f64)]) -> &mut Self {
        for (slot, &(x, y)) in points.iter().enumerate() {
            self.push(TouchEvent::Down {
                slot: slot as u32,
                x,
                y,
            });
        }
        self.frame();
        self
    }

    /// Every finger from where it is to `to` in a straight line over `ms`.
    pub fn moving(&mut self, from: &[(f64, f64)], to: &[(f64, f64)], ms: u64) -> &mut Self {
        let steps = (ms * 1000 / STEP_US).max(1);
        for i in 1..=steps {
            self.t += STEP_US;
            let f = i as f64 / steps as f64;
            for (slot, (a, b)) in from.iter().zip(to).enumerate() {
                self.push(TouchEvent::Motion {
                    slot: slot as u32,
                    x: a.0 + (b.0 - a.0) * f,
                    y: a.1 + (b.1 - a.1) * f,
                });
            }
            self.frame();
        }
        self
    }

    /// Held still for `ms`, reporting as a resting finger does.
    pub fn hold(&mut self, at: &[(f64, f64)], ms: u64) -> &mut Self {
        let steps = ms * 1000 / STEP_US;
        for _ in 0..steps {
            self.t += STEP_US;
            for (slot, &(x, y)) in at.iter().enumerate() {
                self.push(TouchEvent::Motion {
                    slot: slot as u32,
                    x,
                    y,
                });
            }
            self.frame();
        }
        self
    }

    pub fn up(&mut self, fingers: usize) -> &mut Self {
        self.t += STEP_US;
        for slot in 0..fingers {
            self.push(TouchEvent::Up { slot: slot as u32 });
        }
        self.frame();
        self
    }

    pub fn trace(&self) -> Trace {
        Trace {
            header: TraceHeader {
                subline_trace: TraceHeader::VERSION,
                device: "synthetic".into(),
                size_mm: None,
                note: Some(format!("{}; native panel coordinates", self.note)),
            },
            events: self.events.clone(),
        }
    }
}

pub fn tap(screen: Screen, at: (f64, f64)) -> Trace {
    Builder::new(screen, format!("tap at {at:?}"))
        .down(&[at])
        .wait(60)
        .up(1)
        .trace()
}

pub fn long_press(screen: Screen, at: (f64, f64), ms: u64) -> Trace {
    Builder::new(screen, format!("long press at {at:?} for {ms} ms"))
        .down(&[at])
        .hold(&[at], ms)
        .up(1)
        .trace()
}

/// `fingers` side by side across the motion, from `from` to `to` (their middle) over `ms`, then
/// held `hold_ms` before they lift.
pub fn swipe(
    screen: Screen,
    fingers: usize,
    from: (f64, f64),
    to: (f64, f64),
    ms: u64,
    hold_ms: u64,
) -> Trace {
    let (dx, dy) = (to.0 - from.0, to.1 - from.1);
    let horizontal = (dx * screen.w).abs() > (dy * screen.h).abs();
    let spread = |p: (f64, f64)| -> Vec<(f64, f64)> {
        (0..fingers)
            .map(|i| {
                let k = i as f64 - (fingers as f64 - 1.0) / 2.0;
                match horizontal {
                    true => (p.0, p.1 + k * screen.mm_y(SPREAD_MM)),
                    false => (p.0 + k * screen.mm_x(SPREAD_MM), p.1),
                }
            })
            .collect()
    };
    let (a, b) = (spread(from), spread(to));
    Builder::new(
        screen,
        format!("{fingers}-finger swipe {from:?} to {to:?} in {ms} ms"),
    )
    .down(&a)
    .moving(&a, &b, ms)
    .hold(&b, hold_ms)
    .up(fingers)
    .trace()
}

/// One finger from the very edge inward by `mm` over `ms`, at `along` (0..1) of the edge, held
/// `rest_ms` before it lifts (0 is a flick).
pub fn edge(screen: Screen, edge: Edge, along: f64, mm: f64, ms: u64, rest_ms: u64) -> Trace {
    const AT: f64 = 0.9999;
    let (from, to) = match edge {
        Edge::Bottom => ((along, AT), (along, AT - screen.mm_y(mm))),
        Edge::Top => ((along, 1.0 - AT), (along, 1.0 - AT + screen.mm_y(mm))),
        Edge::Left => ((1.0 - AT, along), (1.0 - AT + screen.mm_x(mm), along)),
        Edge::Right => ((AT, along), (AT - screen.mm_x(mm), along)),
    };
    Builder::new(
        screen,
        format!("{edge:?} edge {mm} mm in {ms} ms, rest {rest_ms} ms"),
    )
    .down(&[from])
    .moving(&[from], &[to], ms)
    .hold(&[to], rest_ms)
    .up(1)
    .trace()
}

/// `fingers` on a circle around `center` whose radius goes from `from_mm` to `to_mm` over `ms`.
pub fn pinch(
    screen: Screen,
    fingers: usize,
    center: (f64, f64),
    from_mm: f64,
    to_mm: f64,
    ms: u64,
    hold_ms: u64,
) -> Trace {
    let ring = |r: f64| -> Vec<(f64, f64)> {
        (0..fingers)
            .map(|i| {
                let a =
                    std::f64::consts::TAU * i as f64 / fingers as f64 + std::f64::consts::FRAC_PI_4;
                (
                    center.0 + screen.mm_x(r) * a.cos(),
                    center.1 + screen.mm_y(r) * a.sin(),
                )
            })
            .collect()
    };
    let (a, b) = (ring(from_mm), ring(to_mm));
    Builder::new(
        screen,
        format!("{fingers}-finger pinch at {center:?} from {from_mm} to {to_mm} mm"),
    )
    .down(&a)
    .moving(&a, &b, ms)
    .hold(&b, hold_ms)
    .up(fingers)
    .trace()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn panel(rotation: u32) -> Screen {
        Screen {
            w: 952.0,
            h: 1520.0,
            mm_per_px: 0.157,
            rotation,
        }
    }

    /// `Rotation::apply` in the compositor: what a native point becomes on screen.
    fn to_screen(rotation: u32, (x, y): (f64, f64)) -> (f64, f64) {
        match rotation {
            90 => (1.0 - y, x),
            180 => (1.0 - x, 1.0 - y),
            270 => (y, 1.0 - x),
            _ => (x, y),
        }
    }

    #[test]
    fn native_points_come_back_where_they_were_meant() {
        for rotation in [0, 90, 180, 270] {
            let screen = panel(rotation);
            for p in [(0.1, 0.2), (0.9, 0.05), (0.5, 0.5)] {
                let back = to_screen(rotation, screen.to_native(p));
                assert!(
                    (back.0 - p.0).abs() < 1e-9 && (back.1 - p.1).abs() < 1e-9,
                    "{rotation}: {p:?} -> {back:?}"
                );
            }
        }
    }

    #[test]
    fn an_edge_pull_goes_its_length_in_millimetres() {
        let trace = edge(panel(0), Edge::Bottom, 0.5, 45.0, 300, 0);
        let ys: Vec<f64> = trace
            .events
            .iter()
            .filter_map(|e| match e.event {
                TouchEvent::Down { y, .. } | TouchEvent::Motion { y, .. } => Some(y),
                _ => None,
            })
            .collect();
        let mm = (ys[0] - ys[ys.len() - 1]) * 1520.0 * 0.157;
        assert!((mm - 45.0).abs() < 0.01, "{mm}");
        assert!(matches!(
            trace.events.last().unwrap().event,
            TouchEvent::Frame
        ));
    }

    #[test]
    fn swipes_lift_every_finger() {
        let trace = swipe(panel(90), 3, (0.8, 0.5), (0.2, 0.5), 200, 0);
        let downs = trace
            .events
            .iter()
            .filter(|e| matches!(e.event, TouchEvent::Down { .. }))
            .count();
        let ups = trace
            .events
            .iter()
            .filter(|e| matches!(e.event, TouchEvent::Up { .. }))
            .count();
        assert_eq!((downs, ups), (3, 3));
    }
}
