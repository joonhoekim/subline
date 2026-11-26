mod edge;
mod edge_continue;
mod ladder;
mod recognizer;
mod touchpad;
mod trace;
mod velocity;
mod zone;

pub use edge::{Edge, EdgeChange, EdgeDrag, EdgeOutcome};
pub use edge_continue::{Contact, ContinueConfig, EdgeContinue, End, Note, Verdict};
pub use ladder::{Judge, Ladder, Stop};
pub use recognizer::{Axis, Config, Gesture, Output, Recognizer};
pub use touchpad::{PadConfig, PadEvent, Touchpad};
pub use trace::{Timed, TouchEvent, Trace, TraceHeader};
pub use velocity::VelocityTracker;
pub use zone::{EdgeAction, EdgeZone, Splits, Zone};

/// Where a release would carry the motion: current position plus velocity times a deceleration constant.
pub fn projected(delta: f64, velocity: f64, decel_s: f64) -> f64 {
    delta + velocity * decel_s
}

/// Displacement past a boundary, compressed so it approaches but never exceeds `limit`.
pub fn rubber_band(delta: f64, limit: f64) -> f64 {
    let x = delta.abs();
    delta.signum() * limit * (1.0 - 1.0 / (x * 0.55 / limit + 1.0))
}
