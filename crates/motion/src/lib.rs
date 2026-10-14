//! What moves on screen: values held by a finger or springing to rest, scrolls, reveals, and the
//! camera over the ribbon.

use std::time::Instant;

use subline_gesture::{Config, Spring, projected, rubber_band};

/// Visual offset of the ribbon from its settled layout along one axis, in logical pixels.
#[derive(Debug, Clone, Copy, Default)]
pub enum Motion {
    #[default]
    Still,
    Drag { offset: f64 },
    Spring { spring: Spring, start: Instant },
}

/// How much faster than asked every spring goes: above 1 when motion is reduced. Fingers are
/// followed as they are; only what moves by itself ends sooner.
static PACE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0x3ff0_0000_0000_0000);

pub fn set_pace(pace: f64) {
    PACE.store(pace.max(0.1).to_bits(), std::sync::atomic::Ordering::Relaxed);
}

pub fn pace() -> f64 {
    f64::from_bits(PACE.load(std::sync::atomic::Ordering::Relaxed))
}

pub const SETTLED_PX: f64 = 0.5;
/// For a 0-to-1 slide.
pub const SETTLED: f64 = 0.001;

impl Motion {
    pub fn value(&self, now: Instant) -> f64 {
        match *self {
            Self::Still => 0.0,
            Self::Drag { offset } => offset,
            Self::Spring { spring, start } => spring.value(now.duration_since(start).as_secs_f64()),
        }
    }

    pub fn velocity(&self, now: Instant) -> f64 {
        match *self {
            Self::Spring { spring, start } => spring.velocity_at(now.duration_since(start).as_secs_f64()),
            _ => 0.0,
        }
    }

    #[inline]
    pub fn is_moving(&self) -> bool {
        !matches!(self, Self::Still)
    }

    /// The settled layout jumped by `-delta`; keep what is on screen where it is and let it spring home.
    pub fn shift(&mut self, delta: f64, now: Instant, omega: f64) {
        if delta == 0.0 {
            return;
        }
        *self = match *self {
            Self::Drag { offset } => Self::Drag { offset: offset + delta },
            other => Self::Spring {
                spring: Spring::new(omega * pace(), other.value(now) + delta, other.velocity(now)),
                start: now,
            },
        };
    }

    /// Rest is left to the next tick, which knows what counts as rest in this motion's units.
    pub fn release(&mut self, velocity: f64, now: Instant, omega: f64) {
        *self = Self::Spring { spring: Spring::new(omega * pace(), self.value(now), velocity), start: now };
    }

    /// Returns whether it is still moving; `within` is in this motion's units.
    pub fn tick(&mut self, now: Instant, within: f64) -> bool {
        if let Self::Spring { spring, start } = *self
            && spring.is_done(now.duration_since(start).as_secs_f64(), within)
        {
            *self = Self::Still;
        }
        self.is_moving()
    }
}

#[derive(Debug, Default, Clone, Copy)]
pub struct Slide {
    pub target: f64,
    pub motion: Motion,
}

impl Slide {
    pub fn at(target: f64) -> Self {
        Self { target, motion: Motion::Still }
    }

    pub fn value(&self, now: Instant) -> f64 {
        self.target + self.motion.value(now)
    }

    pub fn hold(&mut self, value: f64) {
        self.motion = Motion::Drag { offset: value - self.target };
    }

    pub fn go(&mut self, target: f64, velocity: f64, now: Instant, omega: f64) {
        let value = self.value(now);
        self.target = target;
        self.motion = Motion::Drag { offset: value - target };
        self.motion.release(velocity, now, omega);
    }

    /// To `target` from what is on screen, keeping its speed.
    pub fn aim(&mut self, target: f64, now: Instant, omega: f64) {
        self.motion.shift(self.target - target, now, omega);
        self.target = target;
    }

    pub fn settled(&mut self, now: Instant, within: f64) -> bool {
        !self.motion.tick(now, within)
    }

    #[inline]
    pub fn is_held(&self) -> bool {
        matches!(self.motion, Motion::Drag { .. })
    }

    #[inline]
    pub fn is_springing(&self) -> bool {
        matches!(self.motion, Motion::Spring { .. })
    }
}

/// `raw` within `min..=max`, past either end compressed to at most `give` more; no give stops it there.
pub fn banded(raw: f64, min: f64, max: f64, give: f64) -> f64 {
    if give <= 0.0 {
        raw.clamp(min, max.max(min))
    } else if raw < min {
        min - rubber_band(min - raw, give)
    } else if raw > max {
        max + rubber_band(raw - max, give)
    } else {
        raw
    }
}

/// A scrolled offset in logical px: held by a finger it follows it, giving past its ends, and let
/// go it glides to where its speed takes it within them.
#[derive(Debug, Default, Clone, Copy)]
pub struct Scroller {
    pub slide: Slide,
    pub min: f64,
    pub max: f64,
    pub give: f64,
}

impl Scroller {
    pub fn value(&self, now: Instant) -> f64 {
        self.slide.value(now)
    }

    pub fn fit(&mut self, min: f64, max: f64, give: f64) -> &mut Self {
        (self.min, self.max, self.give) = (min, max, give);
        self
    }

    /// A finger lands: a glide stops under it. Where it stood, and whether it was gliding faster
    /// than `gliding` (a finger landing on a glide stops it and taps nothing).
    pub fn grab(&mut self, now: Instant, gliding: f64) -> (f64, bool) {
        let fast = self.slide.motion.velocity(now).abs() > gliding;
        let from = self.slide.value(now);
        if self.slide.is_springing() {
            self.slide.hold(from);
        }
        (from, fast)
    }

    pub fn drag(&mut self, raw: f64) {
        self.slide.hold(banded(raw, self.min, self.max, self.give));
    }

    /// Let go: on to where its speed carries it, within the ends; past one it springs back still.
    pub fn release(&mut self, velocity: f64, now: Instant, config: &Config) {
        let inside = (self.min..=self.max).contains(&self.slide.value(now));
        self.fling(velocity, inside, now, config);
    }

    pub fn fling(&mut self, velocity: f64, keep_velocity: bool, now: Instant, config: &Config) {
        let target = projected(self.slide.value(now), velocity, config.projection_decel_s).clamp(self.min, self.max);
        self.slide.go(target, if keep_velocity { velocity } else { 0.0 }, now, config.spring_omega);
    }

    /// A finger that held it without scrolling lifts: back within the ends.
    pub fn settle(&mut self, now: Instant, omega: f64) {
        if self.slide.is_held() {
            self.slide.go(self.slide.value(now).clamp(self.min, self.max), 0.0, now, omega);
        }
    }
}

/// How far something pulled out shows: 0 away, 1 all the way out.
#[derive(Debug, Default, Clone, Copy)]
pub struct Reveal {
    pub slide: Slide,
}

impl Reveal {
    pub fn at(value: f64) -> Self {
        Self { slide: Slide::at(value) }
    }

    /// Held at `value` by what moves it, away once let go of.
    pub fn held(value: f64) -> Self {
        Self { slide: Slide { target: 0.0, motion: Motion::Drag { offset: value } } }
    }

    pub fn value(&self, now: Instant) -> f64 {
        self.slide.value(now)
    }

    #[inline]
    pub fn target(&self) -> f64 {
        self.slide.target
    }

    #[inline]
    pub fn is_open(&self) -> bool {
        self.slide.target == 1.0
    }

    #[inline]
    pub fn is_moving(&self) -> bool {
        self.slide.motion.is_moving()
    }

    #[inline]
    pub fn is_held(&self) -> bool {
        self.slide.is_held()
    }

    /// Past all the way out it gives, compressed to at most `give` more.
    pub fn past_open(value: f64, give: f64) -> f64 {
        if value > 1.0 { 1.0 + rubber_band(value - 1.0, give) } else { value }
    }

    pub fn hold(&mut self, value: f64) {
        self.slide.hold(value);
    }

    /// Held at `raw`, giving past all the way out.
    pub fn pull(&mut self, raw: f64, give: f64) {
        self.slide.hold(Self::past_open(raw, give));
    }

    /// Held at `raw`, giving past either end.
    pub fn pull_within(&mut self, raw: f64, give: f64) {
        self.slide.hold(banded(raw, 0.0, 1.0, give));
    }

    /// Whether a release opens it: past `threshold` once carried on by `velocity` (reveal/s).
    pub fn opens(&self, now: Instant, velocity: f64, decel_s: f64, threshold: f64) -> bool {
        projected(self.value(now), velocity, decel_s) > threshold
    }

    pub fn go(&mut self, open: bool, velocity: f64, now: Instant, omega: f64) {
        self.slide.go(if open { 1.0 } else { 0.0 }, velocity, now, omega);
    }

    pub fn settled(&mut self, now: Instant, within: f64) -> bool {
        self.slide.settled(now, within)
    }
}

/// Camera over the ribbon: zoom 1.0 is the ribbon itself, smaller zooms out around the screen
/// center; presence fades the ribbon out for home. Both spring between targets and can be held by
/// a finger, so every transition continues from what is on screen.
pub struct Camera {
    zoom: Slide,
    presence: Slide,
}

impl Camera {
    /// Still at `zoom`, the ribbon away.
    pub fn new(zoom: f64) -> Self {
        Self { zoom: Slide::at(zoom), presence: Slide::at(0.0) }
    }

    #[inline]
    pub fn zoom(&self, now: Instant) -> f64 {
        self.zoom.value(now)
    }

    #[inline]
    pub fn presence(&self, now: Instant) -> f64 {
        self.presence.value(now).clamp(0.0, 1.0)
    }

    pub fn aim(&mut self, (zoom, presence): (f64, f64), now: Instant, omega: f64) {
        self.zoom.aim(zoom, now, omega);
        self.presence.aim(presence, now, omega);
    }

    pub fn snap(&mut self, (zoom, presence): (f64, f64)) {
        (self.zoom, self.presence) = (Slide::at(zoom), Slide::at(presence));
    }

    pub fn drag(&mut self, zoom: f64, presence: f64) {
        self.zoom.hold(zoom);
        self.presence.hold(presence);
    }

    /// `zoom_velocity` carries the fingers' speed into the zoom's spring.
    pub fn release(&mut self, zoom_velocity: f64, now: Instant, omega: f64) {
        for (slide, velocity) in [(&mut self.zoom, zoom_velocity), (&mut self.presence, 0.0)] {
            if slide.is_held() {
                slide.motion.release(velocity, now, omega);
            }
        }
    }

    pub fn tick(&mut self, now: Instant) -> bool {
        // A thousandth is well under a pixel or a shade at this panel's size.
        !self.zoom.settled(now, SETTLED) | !self.presence.settled(now, SETTLED)
    }

    #[inline]
    pub fn is_moving(&self) -> bool {
        self.zoom.is_springing() || self.presence.is_springing()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letting_go_keeps_a_small_offset_moving() {
        // A zoom offset is far below a pixel's worth; release must not mistake it for rest.
        let now = Instant::now();
        let mut m = Motion::Drag { offset: -0.24 };
        m.release(0.0, now, 20.0);
        assert!((m.value(now) + 0.24).abs() < 1e-9);
        assert!(m.is_moving());
    }

    #[test]
    fn a_scroller_gives_past_its_ends_and_glides_within_them() {
        let config = Config::default();
        let now = Instant::now();
        let mut s = Scroller::default();
        s.fit(0.0, 100.0, 20.0);
        s.drag(50.0);
        assert_eq!(s.value(now), 50.0);
        s.drag(-1000.0);
        assert!(s.value(now) < 0.0 && s.value(now) > -20.0, "{}", s.value(now));
        s.drag(1000.0);
        assert!(s.value(now) > 100.0 && s.value(now) < 120.0);
        s.release(5000.0, now, &config);
        assert_eq!(s.slide.target, 100.0);
        assert_eq!(s.slide.motion.velocity(now), 0.0, "let go past an end, it comes back still");
        s.drag(50.0);
        s.release(-100.0, now, &config);
        assert!(s.slide.target < 50.0 && s.slide.motion.velocity(now) < 0.0, "inside, it keeps its speed");
        let (from, gliding) = s.grab(now, 10.0);
        assert!((from - 50.0).abs() < 1e-9 && gliding && s.slide.is_held());
    }

    #[test]
    fn without_give_a_scroller_stops_at_its_ends() {
        assert_eq!(banded(-5.0, 0.0, 10.0, 0.0), 0.0);
        assert_eq!(banded(15.0, 0.0, 10.0, 0.0), 10.0);
        assert_eq!(banded(15.0, 0.0, -3.0, 0.0), 0.0);
    }

    #[test]
    fn a_reveal_gives_past_open() {
        let now = Instant::now();
        let mut r = Reveal::at(0.0);
        r.pull(1.5, 0.08);
        assert!(r.value(now) > 1.0 && r.value(now) < 1.08);
        r.pull(-0.5, 0.08);
        assert_eq!(r.value(now), -0.5, "only past open");
        r.pull_within(-0.5, 0.1);
        assert!(r.value(now) < 0.0 && r.value(now) > -0.1);
        assert!(r.opens(now, 20.0, 0.1, 0.5), "a flick opens it");
        assert!(!r.opens(now, 0.0, 0.1, 0.5));
        r.go(true, 0.0, now, 20.0);
        assert!(r.is_open() && r.is_moving());
        let h = Reveal::held(0.4);
        assert_eq!((h.value(now), h.target()), (0.4, 0.0));
    }

    #[test]
    fn aiming_keeps_what_is_on_screen() {
        let now = Instant::now();
        let mut s = Slide::at(0.0);
        s.aim(1.0, now, 20.0);
        assert!((s.value(now) - 0.0).abs() < 1e-9 && s.target == 1.0);
        s.aim(1.0, now, 20.0);
        assert!(s.is_springing());
    }
}
