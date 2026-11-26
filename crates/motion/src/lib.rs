//! What moves on screen: values held by a finger or springing to rest, scrolls, reveals, and the
//! camera over the cell view.

mod spring;

use std::time::Instant;

pub use spring::Spring;
use subline_gesture::{Config, projected, rubber_band};

/// Visual offset of the cell view from its settled layout along one axis, in logical pixels.
#[derive(Debug, Clone, Copy, Default)]
pub enum Motion {
    #[default]
    Still,
    Drag {
        offset: f64,
    },
    /// `thrown`: set going by `release`, as a finger lets go; `shift_by` keeps it a spring of its
    /// own frequency whatever comes after.
    Spring {
        spring: Spring,
        start: Instant,
        thrown: bool,
    },
    /// From `from` with `velocity` home along a timed curve.
    Ease {
        from: f64,
        velocity: f64,
        start: Instant,
        ease: Ease,
    },
}

/// How a motion that is not a finger's goes home.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Settle {
    /// A spring of this angular frequency.
    Spring(f64),
    Ease(Ease),
}

/// A timed curve over `seconds`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ease {
    pub curve: Curve,
    pub seconds: f64,
}

impl Ease {
    /// How far along (0..1) and how fast (per second) it is `elapsed` seconds in, sooner when
    /// motion is reduced; at the end it rests on 1.
    pub fn at(&self, elapsed: f64) -> (f64, f64) {
        if off() {
            return (1.0, 0.0);
        }
        let seconds = self.seconds / pace();
        let x = elapsed.max(0.0) / seconds;
        if x >= 1.0 {
            return (1.0, 0.0);
        }
        let (position, slope) = self.curve.at(x);
        (position, slope / seconds)
    }
}

/// How far along a timed move is at each moment, 0 at the start and 1 at the end.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Curve {
    /// A cubic Bézier from (0, 0) to (1, 1) through two points, as CSS's `cubic-bezier()`.
    Bezier([f64; 4]),
    ExpoOut,
    QuintOut,
    BackOut,
    ElasticOut,
    BounceOut,
}

impl Curve {
    /// How far along at time fraction `x` (0..1), and how fast, per time fraction.
    fn at(&self, x: f64) -> (f64, f64) {
        let x = x.clamp(0.0, 1.0);
        match *self {
            Self::Bezier(points) => bezier(points, x),
            Self::ExpoOut => {
                // Scaled to end on 1, not 2⁻¹⁰ short of it.
                let (e, k) = ((-10.0 * x).exp2(), 1.0 / (1.0 - (-10.0f64).exp2()));
                (k * (1.0 - e), k * 10.0 * std::f64::consts::LN_2 * e)
            }
            Self::QuintOut => (1.0 - (1.0 - x).powi(5), 5.0 * (1.0 - x).powi(4)),
            Self::BackOut => {
                let (c1, c3, u) = (1.70158, 2.70158, x - 1.0);
                (
                    1.0 + c3 * u.powi(3) + c1 * u * u,
                    3.0 * c3 * u * u + 2.0 * c1 * u,
                )
            }
            Self::ElasticOut => {
                let (c4, e) = (std::f64::consts::TAU / 3.0, (-10.0 * x).exp2());
                let a = (10.0 * x - 0.75) * c4;
                (
                    1.0 + e * a.sin(),
                    e * (10.0 * c4 * a.cos() - 10.0 * std::f64::consts::LN_2 * a.sin()),
                )
            }
            Self::BounceOut => {
                let (n, d) = (7.5625, 2.75);
                let (offset, rest) = match x {
                    x if x < 1.0 / d => (0.0, 0.0),
                    x if x < 2.0 / d => (1.5 / d, 0.75),
                    x if x < 2.5 / d => (2.25 / d, 0.9375),
                    _ => (2.625 / d, 0.984375),
                };
                let u = x - offset;
                (n * u * u + rest, 2.0 * n * u)
            }
        }
    }
}

fn bezier([x1, y1, x2, y2]: [f64; 4], x: f64) -> (f64, f64) {
    let point = |a: f64, b: f64, s: f64| {
        3.0 * a * s * (1.0 - s).powi(2) + 3.0 * b * s * s * (1.0 - s) + s.powi(3)
    };
    let slope = |a: f64, b: f64, s: f64| {
        3.0 * a * (1.0 - s).powi(2) + 6.0 * (b - a) * s * (1.0 - s) + 3.0 * (1.0 - b) * s * s
    };
    let mut s = x;
    for _ in 0..8 {
        let d = slope(x1, x2, s);
        if d.abs() < 1e-6 {
            break;
        }
        s = (s - (point(x1, x2, s) - x) / d).clamp(0.0, 1.0);
    }
    // Newton can stall on a flat stretch; halving always lands.
    if (point(x1, x2, s) - x).abs() > 1e-6 {
        let (mut lo, mut hi) = (0.0, 1.0);
        for _ in 0..40 {
            s = (lo + hi) / 2.0;
            if point(x1, x2, s) < x { lo = s } else { hi = s }
        }
    }
    let dx = slope(x1, x2, s);
    (
        point(y1, y2, s),
        if dx.abs() < 1e-9 {
            0.0
        } else {
            slope(y1, y2, s) / dx
        },
    )
}

/// The curves a move can take, by the name settings give them: None for the spring.
pub fn named_curve(name: &str, custom: &str) -> Option<Curve> {
    Some(match name {
        "glide" => Curve::Bezier(GLIDE),
        "smooth" => Curve::Bezier([0.65, 0.0, 0.35, 1.0]),
        "snappy" => Curve::Bezier([0.05, 0.7, 0.1, 1.0]),
        "overshoot" => Curve::Bezier([0.34, 1.4, 0.64, 1.0]),
        "expo_out" => Curve::ExpoOut,
        "quint_out" => Curve::QuintOut,
        "back_out" => Curve::BackOut,
        "elastic_out" => Curve::ElasticOut,
        "bounce_out" => Curve::BounceOut,
        "custom" => Curve::Bezier(parse_curve(custom).unwrap_or(GLIDE)),
        _ => return None,
    })
}

const GLIDE: [f64; 4] = [0.3, 0.0, 0.2, 1.0];

/// `x1, y1, x2, y2`, apart by commas or spaces, with x1 and x2 within 0..1.
pub(crate) fn parse_curve(text: &str) -> Option<[f64; 4]> {
    let numbers: Vec<f64> = text
        .split(|c: char| c == ',' || c.is_whitespace())
        .filter(|part| !part.is_empty())
        .map(|part| part.parse().ok().filter(|n: &f64| n.is_finite()))
        .collect::<Option<_>>()?;
    let curve: [f64; 4] = numbers.try_into().ok()?;
    ((0.0..=1.0).contains(&curve[0]) && (0.0..=1.0).contains(&curve[2])).then_some(curve)
}

/// How far the camera draws back while the cells are `remaining` cells from rest, out of `depth`:
/// all of it until half a cell is left, then in as they land.
pub fn dip(depth: f64, remaining: f64) -> f64 {
    let t = (remaining / 0.5).clamp(0.0, 1.0);
    1.0 - depth * t * t * (3.0 - 2.0 * t)
}

/// How much faster than asked every spring goes: above 1 when motion is reduced. Fingers are
/// followed as they are; only what moves by itself ends sooner.
static PACE: std::sync::atomic::AtomicU64 =
    std::sync::atomic::AtomicU64::new(0x3ff0_0000_0000_0000);

pub fn set_pace(pace: f64) {
    PACE.store(
        pace.max(0.1).to_bits(),
        std::sync::atomic::Ordering::Relaxed,
    );
}

pub fn pace() -> f64 {
    f64::from_bits(PACE.load(std::sync::atomic::Ordering::Relaxed))
}

static OFF: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Motion turned off: what moves by itself is at its end at once; a thrown scroll still glides.
pub fn set_off(off: bool) {
    OFF.store(off, std::sync::atomic::Ordering::Relaxed);
}

pub fn off() -> bool {
    OFF.load(std::sync::atomic::Ordering::Relaxed)
}

/// `elapsed` seconds of something of a set length as far as it has got: sooner by the pace, and
/// over at once with motion off.
pub fn timed(elapsed: f64) -> f64 {
    if off() {
        f64::INFINITY
    } else {
        elapsed * pace()
    }
}

/// Motion is reduced (or off): what moves by itself may move less, not only sooner.
pub fn reduced() -> bool {
    pace() > 1.0 || off()
}

/// The damping ratio of what is let go of: 1 comes to rest without passing it, below swings past
/// and back. Things moved into place without a hand stay at 1.
static DAMPING: std::sync::atomic::AtomicU64 =
    std::sync::atomic::AtomicU64::new(0x3ff0_0000_0000_0000);

pub fn set_damping(zeta: f64) {
    DAMPING.store(
        zeta.clamp(0.05, 1.0).to_bits(),
        std::sync::atomic::Ordering::Relaxed,
    );
}

/// Reduced motion lets nothing swing.
pub fn damping() -> f64 {
    if reduced() {
        1.0
    } else {
        f64::from_bits(DAMPING.load(std::sync::atomic::Ordering::Relaxed))
    }
}

pub const SETTLED_PX: f64 = 0.5;
/// For a 0-to-1 slide.
pub const SETTLED: f64 = 0.001;

impl Motion {
    pub fn value(&self, now: Instant) -> f64 {
        match *self {
            Self::Still => 0.0,
            Self::Drag { offset } => offset,
            Self::Spring { spring, start, .. } => {
                spring.value(now.duration_since(start).as_secs_f64())
            }
            Self::Ease {
                from,
                velocity,
                start,
                ease,
            } => {
                let x = now.duration_since(start).as_secs_f64() / ease.seconds;
                if x >= 1.0 {
                    return 0.0;
                }
                // The speed it had fades out over the curve, so a move on a move keeps its place
                // and speed; a curve that starts steep adds its own speed at once.
                from * (1.0 - ease.curve.at(x).0) + velocity * ease.seconds * x * (1.0 - x).powi(2)
            }
        }
    }

    pub fn velocity(&self, now: Instant) -> f64 {
        match *self {
            Self::Spring { spring, start, .. } => {
                spring.velocity_at(now.duration_since(start).as_secs_f64())
            }
            Self::Ease {
                from,
                velocity,
                start,
                ease,
            } => {
                let x = now.duration_since(start).as_secs_f64() / ease.seconds;
                if x >= 1.0 {
                    return 0.0;
                }
                -from * ease.curve.at(x).1 / ease.seconds + velocity * (1.0 - x) * (1.0 - 3.0 * x)
            }
            _ => 0.0,
        }
    }

    #[inline]
    pub fn is_moving(&self) -> bool {
        !matches!(self, Self::Still)
    }

    /// The settled layout jumped by `-delta`; keep what is on screen where it is and let it spring home.
    pub fn shift(&mut self, delta: f64, now: Instant, omega: f64) {
        self.shift_by(delta, now, Settle::Spring(omega));
    }

    /// As `shift`, going home as `settle` says; a finger's throw stays a spring.
    pub fn shift_by(&mut self, delta: f64, now: Instant, settle: Settle) {
        if delta == 0.0 {
            return;
        }
        let (value, velocity) = (self.value(now) + delta, self.velocity(now));
        *self = match (*self, settle) {
            (Self::Drag { offset }, _) => Self::Drag {
                offset: offset + delta,
            },
            (
                Self::Spring {
                    spring,
                    thrown: true,
                    ..
                },
                _,
            ) => Self::Spring {
                spring: Spring {
                    offset: value,
                    velocity,
                    ..spring
                },
                start: now,
                thrown: true,
            },
            _ if off() => Self::Still,
            (_, Settle::Ease(ease)) => Self::Ease {
                from: value,
                velocity,
                start: now,
                ease: Ease {
                    seconds: ease.seconds / pace(),
                    ..ease
                },
            },
            (_, Settle::Spring(omega)) => Self::Spring {
                spring: Spring::new(omega * pace(), value, velocity),
                start: now,
                thrown: false,
            },
        };
    }

    /// Rest is left to the next tick, which knows what counts as rest in this motion's units.
    pub fn release(&mut self, velocity: f64, now: Instant, omega: f64) {
        self.release_damped(velocity, now, omega, damping());
    }

    /// As `release`, with a damping ratio of its own.
    pub fn release_damped(&mut self, velocity: f64, now: Instant, omega: f64, zeta: f64) {
        if off() {
            *self = Self::Still;
            return;
        }
        self.glide(velocity, now, omega, zeta);
    }

    /// As `release_damped`, even with motion off: a thrown scroll's glide is the hand's.
    fn glide(&mut self, velocity: f64, now: Instant, omega: f64, zeta: f64) {
        *self = Self::Spring {
            spring: Spring::damped(omega * pace(), zeta, self.value(now), velocity),
            start: now,
            thrown: true,
        };
    }

    /// Returns whether it is still moving; `within` is in this motion's units.
    pub fn tick(&mut self, now: Instant, within: f64) -> bool {
        let done = match *self {
            Self::Spring { spring, start, .. } => {
                spring.is_done(now.duration_since(start).as_secs_f64(), within)
            }
            Self::Ease { start, ease, .. } => {
                now.duration_since(start).as_secs_f64() >= ease.seconds
            }
            _ => false,
        };
        if done {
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
        Self {
            target,
            motion: Motion::Still,
        }
    }

    pub fn value(&self, now: Instant) -> f64 {
        self.target + self.motion.value(now)
    }

    pub fn hold(&mut self, value: f64) {
        self.motion = Motion::Drag {
            offset: value - self.target,
        };
    }

    pub fn go(&mut self, target: f64, velocity: f64, now: Instant, omega: f64) {
        let value = self.value(now);
        self.target = target;
        self.motion = Motion::Drag {
            offset: value - target,
        };
        self.motion.release(velocity, now, omega);
    }

    /// To `target` from what is on screen, keeping its speed. Held, it stays held where it is;
    /// let go of it first (as `Reveal::aim` does) to have it move.
    pub fn aim(&mut self, target: f64, now: Instant, omega: f64) {
        self.motion.shift(self.target - target, now, omega);
        self.target = target;
    }

    pub fn settled(&mut self, now: Instant, within: f64) -> bool {
        !self.motion.tick(now, within)
    }

    /// A spring come `within` of its target goes on `by` times as stiff, from where it is and as
    /// fast; true if it did.
    pub fn quicken(&mut self, now: Instant, within: f64, by: f64) -> bool {
        let Motion::Spring { spring, thrown, .. } = self.motion else {
            return false;
        };
        let offset = self.motion.value(now);
        if offset.abs() >= within {
            return false;
        }
        let velocity = self.motion.velocity(now);
        self.motion = Motion::Spring {
            spring: Spring::damped(spring.omega * by, spring.zeta, offset, velocity),
            start: now,
            thrown,
        };
        true
    }

    #[inline]
    pub fn is_held(&self) -> bool {
        matches!(self.motion, Motion::Drag { .. })
    }

    #[inline]
    pub fn is_springing(&self) -> bool {
        matches!(self.motion, Motion::Spring { .. } | Motion::Ease { .. })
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

    /// Its ends; a content shorter than its view (`max` below `min`, as while it grows) has one.
    pub fn fit(&mut self, min: f64, max: f64, give: f64) -> &mut Self {
        (self.min, self.max, self.give) = (min, max.max(min), give);
        self
    }

    /// Its ends anew, giving past them as much as before.
    pub fn within(&mut self, min: f64, max: f64) -> &mut Self {
        let give = self.give;
        self.fit(min, max, give)
    }

    /// A wheel's turn: on by `by` from where it heads, within its ends, keeping its speed.
    pub fn wheel(&mut self, by: f64, now: Instant, omega: f64) {
        let target = (self.slide.target + by).clamp(self.min, self.max);
        self.slide.aim(target, now, omega);
    }

    /// Heads for the nearest place within `lo..=hi` (as much as must be in sight) and its ends,
    /// if that is not where it heads already.
    pub fn show(&mut self, lo: f64, hi: f64, now: Instant, omega: f64) {
        let target = self
            .slide
            .target
            .clamp(lo, hi.max(lo))
            .clamp(self.min, self.max);
        if target != self.slide.target {
            self.slide.aim(target, now, omega);
        }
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
        let target = projected(self.slide.value(now), velocity, config.projection_decel_s)
            .clamp(self.min, self.max);
        let value = self.slide.value(now);
        self.slide.target = target;
        self.slide.motion = Motion::Drag {
            offset: value - target,
        };
        self.slide.motion.glide(
            if keep_velocity { velocity } else { 0.0 },
            now,
            config.spring_omega,
            damping(),
        );
    }

    /// A finger that held it without scrolling lifts: back within the ends.
    pub fn settle(&mut self, now: Instant, omega: f64) {
        if self.slide.is_held() {
            self.slide.go(
                self.slide.value(now).clamp(self.min, self.max),
                0.0,
                now,
                omega,
            );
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
        Self {
            slide: Slide::at(value),
        }
    }

    /// Held at `value` by what moves it, away once let go of.
    pub fn held(value: f64) -> Self {
        Self {
            slide: Slide {
                target: 0.0,
                motion: Motion::Drag { offset: value },
            },
        }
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
        if value > 1.0 {
            1.0 + rubber_band(value - 1.0, give)
        } else {
            value
        }
    }

    pub fn hold(&mut self, value: f64) {
        self.slide.hold(value);
    }

    /// A finger lands on it: held where it is drawn, still heading for its target as far as
    /// `release` and `aim` know, so a tap that does not move it can send it on. Where it stood and
    /// that target.
    pub fn grab(&mut self, now: Instant) -> (f64, f64) {
        let value = self.value(now);
        self.slide.hold(value);
        (value, self.target())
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
        self.slide
            .go(if open { 1.0 } else { 0.0 }, velocity, now, omega);
    }

    /// Let go at `velocity` (reveal/s): open if carried past `fraction` of the way from where it
    /// was heading, so the way back takes as much as the way there. Past either end it goes on
    /// still. Returns whether it opens.
    pub fn release(
        &mut self,
        velocity: f64,
        now: Instant,
        decel_s: f64,
        fraction: f64,
        omega: f64,
    ) -> bool {
        let open = self.opens(
            now,
            velocity,
            decel_s,
            if self.target() == 0.0 {
                fraction
            } else {
                1.0 - fraction
            },
        );
        let inside = (0.0..=1.0).contains(&self.value(now));
        self.go(open, if inside { velocity } else { 0.0 }, now, omega);
        open
    }

    /// Open or away from what is on screen, keeping its speed; held, it is let go of first.
    pub fn aim(&mut self, open: bool, now: Instant, omega: f64) {
        if self.is_held() {
            self.slide.motion.release(0.0, now, omega);
        }
        self.slide.aim(if open { 1.0 } else { 0.0 }, now, omega);
    }

    pub fn settled(&mut self, now: Instant, within: f64) -> bool {
        self.slide.settled(now, within)
    }
}

/// Camera over the cell view: zoom 1.0 is the cell view itself, smaller zooms out around the screen
/// center; presence fades the cell view out for home. Both spring between targets and can be held by
/// a finger, so every transition continues from what is on screen.
pub struct Camera {
    zoom: Slide,
    presence: Slide,
    /// The drawing back during a move between cells, multiplied into the zoom: 1 at rest.
    dip: Slide,
    /// The zoom's spring has quickened for its landing since last aimed.
    quick: bool,
}

/// How a camera's zoom lands, in zoom units (a pixel at the display's edge is one over half its
/// longer side): it rests within `within` of its target and its spring quickens `by` times
/// within `quicken`. Drawn between zooms, a window is resampled and soft; the end is where it
/// shows, nearly still.
#[derive(Debug, Clone, Copy)]
pub struct Landing {
    pub within: f64,
    pub quicken: f64,
    pub by: f64,
}

impl Default for Landing {
    fn default() -> Self {
        Self {
            within: SETTLED,
            quicken: 0.0,
            by: 1.0,
        }
    }
}

impl Camera {
    /// Still at `zoom`, the cell view away.
    pub fn new(zoom: f64) -> Self {
        Self {
            zoom: Slide::at(zoom),
            presence: Slide::at(0.0),
            dip: Slide::at(1.0),
            quick: false,
        }
    }

    /// How far a move draws it back, 1 at rest.
    #[inline]
    pub fn dip(&self, now: Instant) -> f64 {
        self.dip.value(now)
    }

    /// As drawn, with any dip.
    #[inline]
    pub fn zoom(&self, now: Instant) -> f64 {
        self.zoom.value(now) * self.dip.value(now)
    }

    /// As the view sets it, without the dip.
    #[inline]
    pub fn view_zoom(&self, now: Instant) -> f64 {
        self.zoom.value(now)
    }

    /// Toward a dip of `to`: held there while a finger moves the cells, else springing.
    pub fn dip_to(&mut self, to: f64, held: bool, now: Instant, omega: f64) {
        if held {
            self.dip.hold(to);
            return;
        }
        if self.dip.is_held() {
            self.dip.motion.release_damped(0.0, now, omega, 1.0);
        }
        self.dip.aim(to, now, omega);
    }

    #[inline]
    pub fn presence(&self, now: Instant) -> f64 {
        self.presence.value(now).clamp(0.0, 1.0)
    }

    pub fn aim(&mut self, (zoom, presence): (f64, f64), now: Instant, omega: f64) {
        if self.zoom.target != zoom {
            self.quick = false;
        }
        self.zoom.aim(zoom, now, omega);
        self.presence.aim(presence, now, omega);
    }

    pub fn snap(&mut self, (zoom, presence): (f64, f64)) {
        (self.zoom, self.presence) = (Slide::at(zoom), Slide::at(presence));
        self.quick = false;
    }

    pub fn drag(&mut self, zoom: f64, presence: f64) {
        self.quick = false;
        self.zoom.hold(zoom);
        self.presence.hold(presence);
    }

    /// `zoom_velocity` carries the fingers' speed into the zoom's spring.
    pub fn release(&mut self, zoom_velocity: f64, now: Instant, omega: f64) {
        for (slide, velocity) in [(&mut self.zoom, zoom_velocity), (&mut self.presence, 0.0)] {
            if slide.is_held() {
                slide.motion.release_damped(velocity, now, omega, 1.0);
            }
        }
    }

    pub fn tick(&mut self, now: Instant, landing: Landing) -> bool {
        if landing.by > 1.0 {
            self.quick = self.quick || self.zoom.quicken(now, landing.quicken, landing.by);
        }
        // A dip lands while the cells still slide, its windows moving anyway, and it moves their
        // far edges sideways: it does not hurry, and stops where the stop cannot be seen.
        !self.zoom.settled(now, landing.within)
            | !self.presence.settled(now, SETTLED)
            | !self.dip.settled(now, landing.within / 3.0)
    }

    #[inline]
    pub fn is_moving(&self) -> bool {
        self.zoom.is_springing() || self.presence.is_springing() || self.dip.is_springing()
    }

    /// A finger has its zoom or dip.
    #[inline]
    pub fn is_held(&self) -> bool {
        self.zoom.is_held() || self.dip.is_held()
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
        assert!(
            s.value(now) < 0.0 && s.value(now) > -20.0,
            "{}",
            s.value(now)
        );
        s.drag(1000.0);
        assert!(s.value(now) > 100.0 && s.value(now) < 120.0);
        s.release(5000.0, now, &config);
        assert_eq!(s.slide.target, 100.0);
        assert_eq!(
            s.slide.motion.velocity(now),
            0.0,
            "let go past an end, it comes back still"
        );
        s.drag(50.0);
        s.release(-100.0, now, &config);
        assert!(
            s.slide.target < 50.0 && s.slide.motion.velocity(now) < 0.0,
            "inside, it keeps its speed"
        );
        let (from, gliding) = s.grab(now, 10.0);
        assert!((from - 50.0).abs() < 1e-9 && gliding && s.slide.is_held());
    }

    #[test]
    fn a_scroller_shorter_than_its_view_lets_go_at_its_start() {
        let now = Instant::now();
        let mut s = Scroller::default();
        s.fit(0.0, -2.0, 10.0).drag(5.0);
        s.release(30.0, now, &Config::default());
        assert_eq!(s.slide.target, 0.0);
    }

    #[test]
    fn a_wheel_and_a_shown_row_keep_a_scroller_within_its_ends() {
        let now = Instant::now();
        let mut s = Scroller::default();
        s.fit(0.0, 100.0, 20.0)
            .within(0.0, 80.0)
            .wheel(500.0, now, 20.0);
        assert_eq!((s.slide.target, s.give), (80.0, 20.0));
        s.wheel(-30.0, now, 20.0);
        assert_eq!(s.slide.target, 50.0);
        s.show(60.0, 90.0, now, 20.0);
        assert_eq!(s.slide.target, 60.0);
        s.show(200.0, 150.0, now, 20.0);
        assert_eq!(s.slide.target, 80.0);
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

    fn later(now: Instant, ms: u64) -> Instant {
        now + std::time::Duration::from_millis(ms)
    }

    #[test]
    fn a_grabbed_reveal_holds_where_it_is_drawn() {
        let now = Instant::now();
        let mut r = Reveal::at(0.0);
        r.go(true, 0.0, now, 20.0);
        let mid = later(now, 60);
        let drawn = r.value(mid);
        assert!(drawn > 0.0 && drawn < 1.0, "{drawn}");
        assert_eq!(r.grab(mid), (drawn, 1.0));
        assert!(r.is_held() && r.is_open());
        assert_eq!(r.value(later(now, 500)), drawn, "held, it does not move on");
        r.aim(true, mid, 20.0);
        assert!(
            !r.is_held() && (r.value(mid) - drawn).abs() < 1e-9,
            "a tap sends it on from there"
        );
    }

    #[test]
    fn a_flick_opens_a_reveal_short_of_the_fraction() {
        let now = Instant::now();
        let mut r = Reveal::held(0.1);
        assert!(
            r.release(5.0, now, 0.1, 1.0 / 3.0, 20.0),
            "projected past a third"
        );
        let mut r = Reveal::held(0.1);
        assert!(!r.release(0.0, now, 0.1, 1.0 / 3.0, 20.0));
        let mut r = Reveal::at(1.0);
        r.hold(0.9);
        assert!(
            !r.release(-10.0, now, 0.1, 1.0 / 3.0, 20.0),
            "a flick back closes it"
        );
    }

    #[test]
    fn a_reveal_lets_go_relative_to_where_it_was_heading() {
        let now = Instant::now();
        let mut closed = Reveal::held(0.5);
        let mut open = Reveal::at(1.0);
        open.hold(0.5);
        assert!(
            !closed.release(0.0, now, 0.1, 0.6, 20.0),
            "half way is not 0.6 of the way out"
        );
        assert!(
            open.release(0.0, now, 0.1, 0.6, 20.0),
            "nor 0.6 of the way back"
        );
    }

    #[test]
    fn a_reveal_carries_speed_only_from_within_its_ends() {
        let now = Instant::now();
        let mut r = Reveal::held(0.5);
        r.release(3.0, now, 0.1, 0.25, 20.0);
        assert!((r.slide.motion.velocity(now) - 3.0).abs() < 1e-9);
        let mut r = Reveal::held(1.05);
        r.release(3.0, now, 0.1, 0.25, 20.0);
        assert_eq!(r.slide.motion.velocity(now), 0.0);
        let mut r = Reveal::held(-0.05);
        r.release(-3.0, now, 0.1, 0.25, 20.0);
        assert_eq!(r.slide.motion.velocity(now), 0.0);
    }

    #[test]
    fn aiming_a_held_reveal_lets_go_of_it() {
        let now = Instant::now();
        let mut r = Reveal::held(0.4);
        r.aim(true, now, 20.0);
        assert!(!r.is_held() && r.is_moving() && r.is_open());
        assert!((r.value(now) - 0.4).abs() < 1e-9);
        assert!(r.value(later(now, 50)) > 0.4);
    }

    #[test]
    fn turning_a_reveal_around_keeps_its_speed() {
        let now = Instant::now();
        let mut r = Reveal::at(0.0);
        r.go(true, 0.0, now, 20.0);
        let mid = later(now, 40);
        let (value, velocity) = (r.value(mid), r.slide.motion.velocity(mid));
        assert!(velocity > 0.0);
        r.aim(false, mid, 20.0);
        assert!(!r.is_open());
        assert!(
            (r.value(mid) - value).abs() < 1e-9
                && (r.slide.motion.velocity(mid) - velocity).abs() < 1e-9
        );
    }

    #[test]
    fn curves_parse_as_in_css() {
        assert_eq!(
            parse_curve("0.25, 0.1, 0.25, 1"),
            Some([0.25, 0.1, 0.25, 1.0])
        );
        assert_eq!(parse_curve(" .3 0 .2 1 "), Some([0.3, 0.0, 0.2, 1.0]));
        assert_eq!(parse_curve("0.3, 0, 0.2"), None, "four numbers");
        assert_eq!(parse_curve("1.2, 0, 0.2, 1"), None, "x within 0..1");
        assert_eq!(named_curve("custom", "nope"), named_curve("glide", ""));
        assert_eq!(named_curve("spring", ""), None);
    }

    #[test]
    fn every_curve_runs_from_start_to_end_with_its_slope() {
        for name in [
            "glide",
            "smooth",
            "snappy",
            "overshoot",
            "expo_out",
            "quint_out",
            "back_out",
            "elastic_out",
            "bounce_out",
        ] {
            let curve = named_curve(name, "").unwrap();
            assert!(curve.at(0.0).0.abs() < 1e-9, "{name} starts at 0");
            assert!((curve.at(1.0).0 - 1.0).abs() < 2e-3, "{name} ends at 1");
            for i in 1..20 {
                let x = i as f64 / 20.0;
                let h = 1e-6;
                let numeric = (curve.at(x + h).0 - curve.at(x - h).0) / (2.0 * h);
                let (_, slope) = curve.at(x);
                assert!(
                    (numeric - slope).abs() < 1e-3 * slope.abs().max(1.0),
                    "{name} at {x}: {slope} vs {numeric}"
                );
            }
        }
        let past =
            |name| (1..100).any(|i| named_curve(name, "").unwrap().at(i as f64 / 100.0).0 > 1.0);
        assert!(
            past("back_out") && past("elastic_out") && !past("expo_out") && !past("bounce_out")
        );
    }

    #[test]
    fn an_eased_move_ends_on_time_where_it_rests() {
        let now = Instant::now();
        let ease = Ease {
            curve: named_curve("glide", "").unwrap(),
            seconds: 0.2,
        };
        let mut m = Motion::Still;
        m.shift_by(-100.0, now, Settle::Ease(ease));
        assert!((m.value(now) + 100.0).abs() < 1e-9);
        let later = |ms| now + std::time::Duration::from_millis(ms);
        let (a, b) = (m.value(later(50)), m.value(later(150)));
        assert!(-100.0 < a && a < b && b < 0.0, "{a} {b}");
        assert!(m.velocity(later(50)) > 0.0);
        assert!(m.tick(later(150), SETTLED_PX));
        assert!(!m.tick(later(200), SETTLED_PX));
        assert_eq!(m.value(later(200)), 0.0);
    }

    #[test]
    fn a_move_on_a_move_carries_on_from_what_is_on_screen() {
        let now = Instant::now();
        let ease = Ease {
            curve: named_curve("smooth", "").unwrap(),
            seconds: 0.3,
        };
        let mut m = Motion::Still;
        m.shift_by(-100.0, now, Settle::Ease(ease));
        let mid = now + std::time::Duration::from_millis(150);
        let (value, velocity) = (m.value(mid), m.velocity(mid));
        m.shift_by(-100.0, mid, Settle::Ease(ease));
        assert!((m.value(mid) - (value - 100.0)).abs() < 1e-9, "no jump");
        assert!(
            (m.velocity(mid) - velocity).abs() < 1.0,
            "no jolt: {} {velocity}",
            m.velocity(mid)
        );
    }

    #[test]
    fn a_throw_stays_a_spring() {
        let now = Instant::now();
        let ease = Ease {
            curve: named_curve("glide", "").unwrap(),
            seconds: 0.2,
        };
        let mut m = Motion::Drag { offset: -30.0 };
        m.release(-500.0, now, 20.0);
        m.shift_by(100.0, now, Settle::Ease(ease));
        assert!(matches!(m, Motion::Spring { thrown: true, .. }));
        assert!((m.value(now) - 70.0).abs() < 1e-9 && (m.velocity(now) + 500.0).abs() < 1e-9);
    }

    #[test]
    fn the_dip_draws_back_until_half_a_cell_is_left() {
        assert_eq!(dip(0.1, 2.0), 0.9);
        assert_eq!(dip(0.1, 0.5), 0.9);
        assert_eq!(dip(0.1, 0.0), 1.0);
        assert!((0.9..1.0).contains(&dip(0.1, 0.25)));
        let now = Instant::now();
        let mut c = Camera::new(1.0);
        c.dip_to(0.9, false, now, 20.0);
        assert!(
            (c.zoom(now) - 1.0).abs() < 1e-9 && c.is_moving(),
            "springs there"
        );
        c.dip_to(0.8, true, now, 20.0);
        assert!(
            (c.zoom(now) - 0.8).abs() < 1e-9 && (c.view_zoom(now) - 1.0).abs() < 1e-9,
            "held at once"
        );
    }

    #[test]
    fn a_landing_quickens_once_near_the_end_and_rests_within_its_reach() {
        let now = Instant::now();
        let at = |ms: u64| now + std::time::Duration::from_millis(ms);
        let landing = Landing {
            within: 0.002,
            quicken: 0.02,
            by: 3.0,
        };
        // From where it is as near as a landing quickens to its rest: the soft, nearly still end.
        let tail = |landing: Landing| {
            let mut c = Camera::new(0.5);
            c.aim((1.0, 0.0), now, 20.0);
            let near = (0..2000)
                .find(|&ms| (1.0 - c.view_zoom(at(ms))).abs() < 0.02)
                .unwrap();
            let rest = (0..2000).find(|&ms| !c.tick(at(ms), landing)).unwrap();
            assert_eq!(c.view_zoom(at(rest)), 1.0, "at rest exactly");
            (rest - near, c, rest)
        };
        let ((slow, ..), (fast, mut quick, rest)) = (tail(Landing::default()), tail(landing));
        assert!(
            fast * 2 < slow,
            "the end goes by sooner: {fast} ms against {slow} ms"
        );
        quick.aim((0.5, 0.0), at(rest), 20.0);
        assert!(
            quick.tick(at(rest), landing) && !quick.quick,
            "a new aim lands anew"
        );
    }

    /// The cells' move as `move_dip` drives the dip, on a 2560 wide display: the zoom at each 60 Hz
    /// frame and whether the dip's target had come to rest by then.
    fn dip_over_a_move(landing: Landing) -> Vec<(f64, bool)> {
        let start = Instant::now();
        let (width, omega) = (2560.0, 20.0);
        let mut cells = Motion::Still;
        cells.shift_by(-width, start, Settle::Spring(omega));
        let mut c = Camera::new(1.0);
        (1..40u32)
            .map(|frame| {
                let now = start + std::time::Duration::from_nanos(16_683_000) * frame;
                let to = dip(0.1, cells.value(now).abs() / width);
                c.dip_to(to, false, now, omega);
                c.tick(now, landing);
                cells.tick(now, SETTLED_PX);
                (c.zoom(now), (1.0 - to).abs() < landing.within)
            })
            .collect()
    }

    #[test]
    fn a_dip_never_hurries() {
        let edge = 1280.0;
        let landing = Landing {
            within: 1.5 / edge,
            quicken: 24.0 / edge,
            by: 3.0,
        };
        let plain = dip_over_a_move(Landing {
            within: landing.within,
            ..Landing::default()
        });
        let quick = dip_over_a_move(landing);
        for frame in 0..quick.len() {
            assert!(
                (quick[frame].0 - plain[frame].0).abs() < 1e-9,
                "frame {frame}: {} against {}",
                quick[frame].0,
                plain[frame].0
            );
        }
        let px = |frame: usize| (quick[frame].0 - quick[frame - 1].0) * edge;
        let landing_frames = quick.iter().position(|(_, resting)| *resting).unwrap();
        for frame in landing_frames..quick.len() {
            assert!(
                px(frame) <= px(frame - 1) + 0.5,
                "frame {frame} speeds up: {} after {}",
                px(frame),
                px(frame - 1)
            );
        }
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
