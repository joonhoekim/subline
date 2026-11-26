//! How far behind the input is read: libinput stamps each event when the kernel saw it, and the
//! difference to when it is read is the time the main loop could not get to it. A stall is told
//! once as it begins and once as it ends, with when (the log's time), how long and on what.

use std::time::Duration;

use smithay::backend::input::{Event, InputBackend, InputEvent};

/// Read this late, the loop was held up.
pub const BEHIND: Duration = Duration::from_millis(100);

#[derive(Debug, Default)]
pub struct Lag {
    behind: Option<Behind>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Behind {
    worst: Duration,
    events: u32,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Told {
    Began,
    /// The worst of it, and how many events came late.
    Ended {
        worst: Duration,
        events: u32,
    },
}

impl Lag {
    pub fn heard(&mut self, lag: Duration) -> Option<Told> {
        match (&mut self.behind, lag >= BEHIND) {
            (None, true) => {
                self.behind = Some(Behind {
                    worst: lag,
                    events: 1,
                });
                Some(Told::Began)
            }
            (Some(b), true) => {
                b.worst = b.worst.max(lag);
                b.events += 1;
                None
            }
            (Some(_), false) => {
                let Behind { worst, events } = self.behind.take()?;
                Some(Told::Ended { worst, events })
            }
            (None, false) => None,
        }
    }
}

/// When the kernel saw the event (µs), and from what.
pub fn stamp<I: InputBackend>(event: &InputEvent<I>) -> Option<(u64, I::Device)> {
    fn of<I: InputBackend, E: Event<I>>(e: &E) -> Option<(u64, I::Device)> {
        Some((e.time().micros(), e.device()))
    }
    match event {
        InputEvent::Keyboard { event } => of(event),
        InputEvent::PointerMotion { event } => of(event),
        InputEvent::PointerMotionAbsolute { event } => of(event),
        InputEvent::PointerButton { event } => of(event),
        InputEvent::PointerAxis { event } => of(event),
        InputEvent::TouchDown { event } => of(event),
        InputEvent::TouchMotion { event } => of(event),
        InputEvent::TouchUp { event } => of(event),
        InputEvent::TouchCancel { event } => of(event),
        InputEvent::TouchFrame { event } => of(event),
        InputEvent::TabletToolAxis { event } => of(event),
        InputEvent::TabletToolProximity { event } => of(event),
        InputEvent::TabletToolTip { event } => of(event),
        InputEvent::TabletToolButton { event } => of(event),
        InputEvent::GestureSwipeBegin { event } => of(event),
        InputEvent::GestureSwipeUpdate { event } => of(event),
        InputEvent::GestureSwipeEnd { event } => of(event),
        InputEvent::GesturePinchBegin { event } => of(event),
        InputEvent::GesturePinchUpdate { event } => of(event),
        InputEvent::GesturePinchEnd { event } => of(event),
        InputEvent::GestureHoldBegin { event } => of(event),
        InputEvent::GestureHoldEnd { event } => of(event),
        InputEvent::SwitchToggle { event } => of(event),
        InputEvent::DeviceAdded { .. }
        | InputEvent::DeviceRemoved { .. }
        | InputEvent::Special(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn a_stall_is_told_as_it_begins_and_as_it_ends() {
        let mut lag = Lag::default();
        assert_eq!(lag.heard(ms(3)), None);
        assert_eq!(lag.heard(ms(320)), Some(Told::Began));
        assert_eq!(lag.heard(ms(900)), None, "once");
        assert_eq!(lag.heard(ms(150)), None);
        assert_eq!(
            lag.heard(ms(2)),
            Some(Told::Ended {
                worst: ms(900),
                events: 3
            })
        );
        assert_eq!(lag.heard(ms(2)), None);
    }
}
