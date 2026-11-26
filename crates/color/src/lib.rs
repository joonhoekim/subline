//! The screen's colour: night light (a colour temperature as RGB gains), grayscale and invert,
//! put together as one matrix and an invert amount, the white point's curve before the matrix,
//! the times night light keeps, and the fade from one to the next. What the hardware takes is
//! made here too: a CTM in S31.32, a gamma LUT and a degamma LUT.

pub mod picked;

use std::time::{Duration, Instant};

/// A colour matrix, rows by output channel: `out[r] = m[r][0]·r + m[r][1]·g + m[r][2]·b`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Matrix(pub [[f64; 3]; 3]);

/// Rec. 709 luma.
const LUMA: [f64; 3] = [0.2126, 0.7152, 0.0722];

impl Matrix {
    pub const IDENTITY: Self = Self([[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]);

    pub fn diagonal(gains: [f64; 3]) -> Self {
        Self([
            [gains[0], 0.0, 0.0],
            [0.0, gains[1], 0.0],
            [0.0, 0.0, gains[2]],
        ])
    }

    pub fn grayscale() -> Self {
        Self([LUMA; 3])
    }

    /// `self` after `then`: `(self · then)(c) = self(then(c))`.
    pub(crate) fn mul(&self, then: &Self) -> Self {
        let (a, b) = (self.0, then.0);
        Self(std::array::from_fn(|r| {
            std::array::from_fn(|c| (0..3).map(|k| a[r][k] * b[k][c]).sum())
        }))
    }

    pub fn apply(&self, c: [f64; 3]) -> [f64; 3] {
        std::array::from_fn(|r| (0..3).map(|k| self.0[r][k] * c[k]).sum())
    }

    pub fn lerp(&self, to: &Self, t: f64) -> Self {
        Self(std::array::from_fn(|r| {
            std::array::from_fn(|c| self.0[r][c] + (to.0[r][c] - self.0[r][c]) * t)
        }))
    }

    fn off_diagonal(&self) -> f64 {
        (0..3)
            .flat_map(|r| (0..3).filter(move |c| *c != r).map(move |c| (r, c)))
            .map(|(r, c)| self.0[r][c].abs())
            .fold(0.0, f64::max)
    }

    pub fn is_diagonal(&self) -> bool {
        self.off_diagonal() < 1e-6
    }

    pub fn is_identity(&self) -> bool {
        self.is_diagonal() && (0..3).all(|i| (self.0[i][i] - 1.0).abs() < 1e-6)
    }

    pub fn gains(&self) -> [f64; 3] {
        [self.0[0][0], self.0[1][1], self.0[2][2]]
    }

    /// As the kernel's `drm_color_ctm` takes it: S31.32 sign-magnitude, row by row.
    pub fn ctm(&self) -> [u64; 9] {
        let mut out = [0u64; 9];
        for (i, v) in self.0.iter().flatten().enumerate() {
            let magnitude = (v.abs() * (1u64 << 32) as f64).round() as u64 & !(1 << 63);
            out[i] = magnitude | if *v < 0.0 { 1 << 63 } else { 0 };
        }
        out
    }

    /// Thousandths, row by row, for a state that compares as integers.
    pub fn thousandths(&self) -> [i32; 9] {
        let mut out = [0; 9];
        for (i, v) in self.0.iter().flatten().enumerate() {
            out[i] = (v * 1000.0).round() as i32;
        }
        out
    }
}

/// The neutral colour temperature: gains of 1.
pub(crate) const NEUTRAL_K: f64 = 6500.0;

/// RGB of a black body at `kelvin`, 0..1 (Tanner Helland's fit, 1000–40000 K).
fn black_body(kelvin: f64) -> [f64; 3] {
    let t = kelvin.clamp(1000.0, 40000.0) / 100.0;
    let r = if t <= 66.0 {
        255.0
    } else {
        329.698727446 * (t - 60.0).powf(-0.1332047592)
    };
    let g = if t <= 66.0 {
        99.4708025861 * t.ln() - 161.1195681661
    } else {
        288.1221695283 * (t - 60.0).powf(-0.0755148492)
    };
    let b = if t >= 66.0 {
        255.0
    } else if t <= 19.0 {
        0.0
    } else {
        138.5177312231 * (t - 10.0).ln() - 305.0447927307
    };
    [r, g, b].map(|c| c.clamp(0.0, 255.0) / 255.0)
}

/// The gains that turn white into `kelvin`'s white: 1 at 6500 K, never above.
pub fn temperature(kelvin: f64) -> [f64; 3] {
    let (at, neutral) = (black_body(kelvin), black_body(NEUTRAL_K));
    std::array::from_fn(|i| (at[i] / neutral[i]).min(1.0))
}

/// A time of day, in minutes from midnight.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Clock(pub u16);

impl Clock {
    /// `"HH:MM"` (or `"H:MM"`), 00:00–23:59.
    pub fn parse(text: &str) -> Option<Self> {
        let (h, m) = text.trim().split_once(':')?;
        let (h, m): (u16, u16) = (h.parse().ok()?, m.parse().ok()?);
        (h < 24 && m < 60 && text.trim().len() <= 5).then_some(Self(h * 60 + m))
    }

    pub fn at(hour: u32, minute: u32) -> Self {
        Self(((hour % 24) * 60 + minute % 60) as u16)
    }
}

impl std::fmt::Display for Clock {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:02}:{:02}", self.0 / 60, self.0 % 60)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Schedule {
    Always,
    /// On from `from` until `to`, across midnight if `to` comes first; never when they are equal.
    Times {
        from: Clock,
        to: Clock,
    },
}

impl Schedule {
    pub(crate) fn on_at(&self, now: Clock) -> bool {
        match *self {
            Schedule::Always => true,
            Schedule::Times { from, to } if from <= to => from <= now && now < to,
            Schedule::Times { from, to } => now >= from || now < to,
        }
    }
}

/// How far below white the curve's knee lies, in units of how far white is lowered: 2 would end
/// the curve flat, 4 would press dark colours too.
const KNEE: f64 = 3.0;

/// The level at which the knee comes to black: lower than this the curve of this level is
/// scaled down whole, dark colours with it.
const KNEE_AT_BLACK: f64 = 1.0 - 1.0 / KNEE;

/// The white point's curve for white shown at `level` (1: no curve), as its knee, one over the
/// knee's distance from white, how far the bend lowers white, and a gain over it all:
/// `gain · (x − lowered · ((x − knee) · over)²)` above the knee, `gain · x` below.
pub fn white_curve(level: f64) -> [f64; 4] {
    let level = level.clamp(0.0, 1.0);
    let bent = level.max(KNEE_AT_BLACK);
    let lowered = 1.0 - bent;
    let knee = (1.0 - KNEE * lowered).max(0.0);
    [
        knee,
        if knee < 1.0 { 1.0 / (1.0 - knee) } else { 0.0 },
        lowered,
        level / bent,
    ]
}

/// A channel's value with white shown at `level`: as it is up to the knee, bent down to `level`
/// above it, always rising.
pub fn white(x: f64, level: f64) -> f64 {
    let [knee, over, lowered, gain] = white_curve(level);
    let t = ((x - knee) * over).clamp(0.0, 1.0);
    gain * (x - lowered * t * t)
}

/// What the colour knobs ask for.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Knobs {
    pub night: bool,
    pub schedule: Schedule,
    pub kelvin: f64,
    pub grayscale: bool,
    pub invert: bool,
    /// How bright white is shown; 1 with the white point not reduced.
    pub white: f64,
}

impl Default for Knobs {
    fn default() -> Self {
        Self {
            night: false,
            schedule: Schedule::Always,
            kelvin: 3500.0,
            grayscale: false,
            invert: false,
            white: 1.0,
        }
    }
}

impl Knobs {
    /// Night light is on at `now`.
    pub fn night_on(&self, now: Clock) -> bool {
        self.night && self.schedule.on_at(now)
    }

    /// The screen's colour at `now`: night light after grayscale after the white point after
    /// invert.
    pub fn target(&self, now: Clock) -> Grade {
        let night = if self.night_on(now) {
            Matrix::diagonal(temperature(self.kelvin))
        } else {
            Matrix::IDENTITY
        };
        let gray = if self.grayscale {
            Matrix::grayscale()
        } else {
            Matrix::IDENTITY
        };
        Grade {
            matrix: night.mul(&gray),
            invert: if self.invert { 1.0 } else { 0.0 },
            white: self.white.clamp(0.0, 1.0),
        }
    }
}

/// The screen's colour: `matrix · white(mix(c, 1 − c, invert))`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Grade {
    pub matrix: Matrix,
    pub invert: f64,
    /// How bright white is shown: the level of the white point's curve, 1 for none.
    pub white: f64,
}

impl Default for Grade {
    fn default() -> Self {
        Self {
            matrix: Matrix::IDENTITY,
            invert: 0.0,
            white: 1.0,
        }
    }
}

impl Grade {
    pub fn is_plain(&self) -> bool {
        self.matrix.is_identity() && self.invert == 0.0 && !self.has_curve()
    }

    /// The white point is reduced.
    pub fn has_curve(&self) -> bool {
        self.white < 1.0
    }

    pub fn lerp(&self, to: &Self, t: f64) -> Self {
        Self {
            matrix: self.matrix.lerp(&to.matrix, t),
            invert: self.invert + (to.invert - self.invert) * t,
            white: self.white + (to.white - self.white) * t,
        }
    }

    /// What `c` (0..1) is shown as.
    pub fn apply(&self, c: [f64; 3]) -> [f64; 3] {
        let inverted = c.map(|v| v + (1.0 - 2.0 * v) * self.invert);
        self.matrix
            .apply(inverted.map(|v| white(v, self.white)))
            .map(|v| v.clamp(0.0, 1.0))
    }
}

/// The colour on its way from one grade to another.
#[derive(Debug, Clone, Copy)]
pub struct Fade {
    from: Grade,
    to: Grade,
    start: Instant,
    length: Duration,
}

impl Fade {
    pub fn still(grade: Grade, now: Instant) -> Self {
        Self {
            from: grade,
            to: grade,
            start: now,
            length: Duration::ZERO,
        }
    }

    pub fn value(&self, now: Instant) -> Grade {
        let t = if self.length.is_zero() {
            1.0
        } else {
            (now.saturating_duration_since(self.start).as_secs_f64() / self.length.as_secs_f64())
                .clamp(0.0, 1.0)
        };
        if t >= 1.0 {
            return self.to;
        }
        self.from.lerp(&self.to, t * t * (3.0 - 2.0 * t))
    }

    pub fn target(&self) -> Grade {
        self.to
    }

    pub fn is_moving(&self, now: Instant) -> bool {
        now.saturating_duration_since(self.start) < self.length
    }

    /// Off to `to` over `length`, from what shows at `now`; the same target keeps its way.
    pub fn aim(&mut self, to: Grade, length: Duration, now: Instant) {
        if to == self.to {
            return;
        }
        *self = Self {
            from: self.value(now),
            to,
            start: now,
            length,
        };
    }
}

/// A gamma LUT of `size` entries per channel (red, then green, then blue, as wlr-gamma-control
/// and the kernel's order): the white point's curve at `level`, then `ramp` (a client's, or
/// straight) read where the curve comes to, scaled by `gains`.
pub fn lut(size: usize, gains: [f64; 3], ramp: Option<&[u16]>, level: f64) -> Vec<u16> {
    let last = (size.max(2) - 1) as f64;
    let mut out = Vec::with_capacity(size * 3);
    for (channel, gain) in gains.iter().enumerate() {
        let ramp = ramp
            .filter(|r| r.len() == size * 3)
            .map(|r| &r[channel * size..(channel + 1) * size]);
        for i in 0..size {
            let at = white(i as f64 / last, level) * last;
            let base = match ramp {
                Some(r) => {
                    let (low, part) = ((at.floor() as usize).min(size - 1), at.fract());
                    let high = (low + 1).min(size - 1);
                    r[low] as f64 + (r[high] as f64 - r[low] as f64) * part
                }
                None => at / last * u16::MAX as f64,
            };
            out.push((base * gain.clamp(0.0, 1.0)).round() as u16);
        }
    }
    out
}

/// A degamma LUT of `size` entries, the same for each channel: the white point's curve at
/// `level`.
pub fn degamma(size: usize, level: f64) -> Vec<u16> {
    let last = (size.max(2) - 1) as f64;
    (0..size)
        .map(|i| (white(i as f64 / last, level) * u16::MAX as f64).round() as u16)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(a: [f64; 3], b: [f64; 3]) -> bool {
        a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-3)
    }

    #[test]
    fn neutral_is_no_change_and_warmer_takes_blue_first() {
        assert!(near(temperature(6500.0), [1.0, 1.0, 1.0]));
        let warm = temperature(3500.0);
        assert_eq!(warm[0], 1.0);
        assert!(warm[2] < warm[1] && warm[1] < 1.0, "{warm:?}");
        let warmer = temperature(2000.0);
        assert!(warmer[1] < warm[1] && warmer[2] < warm[2]);
        assert_eq!(temperature(1500.0)[2], 0.0, "no blue at all by then");
        assert!(
            temperature(9000.0).iter().all(|g| *g <= 1.0),
            "cooler never brightens"
        );
        let mut last = temperature(1000.0);
        for k in (1100..=6500).step_by(100) {
            let g = temperature(k as f64);
            assert!(
                g.iter().zip(last).all(|(a, b)| *a + 1e-9 >= b),
                "gains only grow toward 6500 K: {k}"
            );
            last = g;
        }
    }

    #[test]
    fn matrices_compose_in_order() {
        let night = Matrix::diagonal([1.0, 0.8, 0.5]);
        let gray = Matrix::grayscale();
        let both = night.mul(&gray);
        let c = [0.2, 0.4, 0.9];
        assert!(near(both.apply(c), night.apply(gray.apply(c))));
        let y = LUMA.iter().zip(c).map(|(w, v)| w * v).sum::<f64>();
        assert!(
            near(gray.apply(c), [y; 3]),
            "gray is the luma in every channel"
        );
        assert!(near(both.apply(c), [y, 0.8 * y, 0.5 * y]), "a warm gray");
        assert!(!both.is_diagonal());
        assert!(night.is_diagonal() && !night.is_identity());
        assert!(Matrix::IDENTITY.mul(&night) == night && night.mul(&Matrix::IDENTITY) == night);
        assert!(
            gray.0
                .iter()
                .all(|row| (row.iter().sum::<f64>() - 1.0).abs() < 1e-9),
            "white stays white"
        );
    }

    #[test]
    fn the_ctm_is_sign_magnitude_s31_32() {
        let m = Matrix([[1.0, -0.5, 0.0], [0.25, 2.0, 0.0], [0.0, 0.0, 0.0]]);
        let ctm = m.ctm();
        assert_eq!(ctm[0], 1 << 32);
        assert_eq!(ctm[1], (1 << 63) | (1 << 31));
        assert_eq!(ctm[3], 1 << 30);
        assert_eq!(ctm[4], 2 << 32);
        assert_eq!(ctm[8], 0);
        assert_eq!(
            Matrix::IDENTITY.ctm(),
            [1 << 32, 0, 0, 0, 1 << 32, 0, 0, 0, 1 << 32]
        );
    }

    #[test]
    fn times_parse_and_cross_midnight() {
        assert_eq!(Clock::parse("20:00"), Some(Clock(1200)));
        assert_eq!(Clock::parse(" 7:05 "), Some(Clock(425)));
        assert_eq!(Clock::parse("24:00"), None);
        assert_eq!(Clock::parse("12:60"), None);
        assert_eq!(Clock::parse("noon"), None);
        assert_eq!(Clock::parse("1:2:3"), None);
        assert_eq!(Clock(425).to_string(), "07:05");
        let night = Schedule::Times {
            from: Clock::at(20, 0),
            to: Clock::at(7, 0),
        };
        assert!(
            night.on_at(Clock::at(23, 59))
                && night.on_at(Clock::at(0, 0))
                && night.on_at(Clock::at(6, 59))
                && night.on_at(Clock::at(20, 0))
        );
        assert!(
            !night.on_at(Clock::at(7, 0))
                && !night.on_at(Clock::at(12, 0))
                && !night.on_at(Clock::at(19, 59))
        );
        let day = Schedule::Times {
            from: Clock::at(9, 0),
            to: Clock::at(10, 0),
        };
        assert!(
            day.on_at(Clock::at(9, 41))
                && !day.on_at(Clock::at(10, 0))
                && !day.on_at(Clock::at(8, 59))
        );
        assert!(
            !Schedule::Times {
                from: Clock(600),
                to: Clock(600)
            }
            .on_at(Clock(600)),
            "an empty span is never"
        );
        assert!(Schedule::Always.on_at(Clock(0)));
    }

    #[test]
    fn the_knobs_make_one_grade() {
        let mut k = Knobs {
            night: true,
            kelvin: 3500.0,
            ..Knobs::default()
        };
        assert!(Grade::default().is_plain());
        assert!(Knobs::default().target(Clock(0)).is_plain());
        let night = k.target(Clock(0));
        assert!(near(night.matrix.gains(), temperature(3500.0)) && night.matrix.is_diagonal());
        k.schedule = Schedule::Times {
            from: Clock::at(20, 0),
            to: Clock::at(7, 0),
        };
        assert!(k.target(Clock::at(12, 0)).is_plain(), "out of its times");
        k.grayscale = true;
        k.invert = true;
        let grade = k.target(Clock::at(21, 0));
        assert_eq!(grade.invert, 1.0);
        assert!(
            near(grade.apply([1.0, 1.0, 1.0]), [0.0; 3]),
            "white turns black"
        );
        let black = grade.apply([0.0, 0.0, 0.0]);
        assert!(
            near(black, temperature(3500.0)),
            "black turns to night light's white: {black:?}"
        );
    }

    #[test]
    fn a_fade_goes_smoothly_and_turns_back_from_where_it_is() {
        let t0 = Instant::now();
        let s = Duration::from_secs(1);
        let warm = Grade {
            matrix: Matrix::diagonal([1.0, 0.6, 0.2]),
            ..Grade::default()
        };
        let mut fade = Fade::still(Grade::default(), t0);
        assert!(!fade.is_moving(t0));
        fade.aim(warm, 2 * s, t0);
        assert!(fade.is_moving(t0) && fade.value(t0) == Grade::default());
        let mid = fade.value(t0 + s).matrix.gains();
        assert!(near(mid, [1.0, 0.8, 0.6]), "halfway at half time: {mid:?}");
        let early = fade.value(t0 + s / 10).matrix.gains()[2];
        assert!(early > 0.98, "slow to start: {early}");
        assert_eq!(fade.value(t0 + 3 * s), warm);
        assert!(!fade.is_moving(t0 + 2 * s));
        fade.aim(Grade::default(), 2 * s, t0 + s);
        assert!(
            near(fade.value(t0 + s).matrix.gains(), mid),
            "turns back from what shows"
        );
        let again = fade;
        fade.aim(Grade::default(), 2 * s, t0 + s + s / 2);
        assert_eq!(
            fade.value(t0 + 2 * s),
            again.value(t0 + 2 * s),
            "the same target keeps its way"
        );
        let mut instant = Fade::still(Grade::default(), t0);
        instant.aim(warm, Duration::ZERO, t0);
        assert_eq!(instant.value(t0), warm);
    }

    #[test]
    fn a_lut_scales_a_straight_ramp_or_the_clients() {
        let straight = lut(4, [1.0, 0.5, 0.0], None, 1.0);
        assert_eq!(
            straight,
            [0, 21845, 43690, 65535, 0, 10923, 21845, 32768, 0, 0, 0, 0]
        );
        let client: Vec<u16> = (0..12).map(|i| i * 1000).collect();
        let scaled = lut(4, [1.0, 0.5, 1.0], Some(&client), 1.0);
        assert_eq!(
            scaled,
            [
                0, 1000, 2000, 3000, 2000, 2500, 3000, 3500, 8000, 9000, 10000, 11000
            ]
        );
        assert_eq!(
            lut(4, [1.0; 3], Some(&client[..5]), 1.0),
            lut(4, [1.0; 3], None, 1.0),
            "a ramp of the wrong size is not used"
        );
    }

    #[test]
    fn the_white_points_curve_keeps_the_dark_and_bends_the_bright_down() {
        let at = |x: f64, level: f64| (white(x, level) * 1e4).round() / 1e4;
        assert_eq!(
            [
                at(0.2, 0.8),
                at(0.4, 0.8),
                at(0.5, 0.8),
                at(0.87, 0.8),
                at(1.0, 0.8)
            ],
            [0.2, 0.4, 0.4944, 0.7473, 0.8]
        );
        assert_eq!(
            [at(0.2, 0.5), at(1.0, 0.5), at(1.0, 0.1)],
            [0.14, 0.5, 0.1],
            "below two thirds the whole curve is scaled down"
        );
        let third = 2.0 / 3.0;
        assert!(
            (white(0.4, third - 1e-9) - white(0.4, third + 1e-9)).abs() < 1e-6,
            "one curve where the two meet"
        );
        assert!((white_curve(0.9)[0] - 0.7).abs() < 1e-12);
        for x in [0.0, 0.3, 0.999, 1.0] {
            assert_eq!(white(x, 1.0), x, "no curve at 1");
        }
        for level in (10..=100).map(|l| l as f64 / 100.0) {
            let mut last = -1.0;
            for i in 0..=1024 {
                let y = white(i as f64 / 1024.0, level);
                assert!(y > last, "rises all the way: {level} at {i}");
                last = y;
            }
            assert!((white(1.0, level) - level).abs() < 1e-12);
        }
        for x in [0.3, 0.6, 0.9, 1.0] {
            let mut last = x + 1e-12;
            for level in (10..=100).rev().map(|l| l as f64 / 100.0) {
                let y = white(x, level);
                assert!(y <= last, "a lower level never brightens: {x} at {level}");
                last = y;
            }
        }
    }

    #[test]
    fn the_curve_comes_before_the_matrix_and_fades_by_its_level() {
        let night = Matrix::diagonal([1.0, 0.75, 0.5]);
        let grade = Grade {
            matrix: night,
            white: 0.8,
            ..Grade::default()
        };
        assert!(
            near(grade.apply([1.0; 3]), [0.8, 0.6, 0.4]),
            "dimmed white keeps night light's colour"
        );
        assert!(
            near(grade.apply([0.2; 3]), [0.2, 0.15, 0.1]),
            "dark colours as without it"
        );
        let inverted = Grade {
            invert: 1.0,
            white: 0.8,
            ..Grade::default()
        };
        assert!(
            near(inverted.apply([0.0; 3]), [0.8; 3]),
            "the curve is after the invert"
        );
        assert!(grade.has_curve() && !Grade::default().has_curve());
        assert!(
            !Grade {
                white: 0.8,
                ..Grade::default()
            }
            .is_plain()
        );
        let half = Grade::default().lerp(
            &Grade {
                white: 0.8,
                ..Grade::default()
            },
            0.5,
        );
        assert!((half.white - 0.9).abs() < 1e-12);
        let knobs = Knobs {
            white: 0.7,
            ..Knobs::default()
        };
        assert_eq!(knobs.target(Clock::at(12, 0)).white, 0.7);
    }

    #[test]
    fn a_lut_takes_the_curve_before_the_ramp_and_the_gains() {
        let curved = lut(5, [1.0, 0.5, 1.0], None, 0.8);
        let expect = |x: f64, gain: f64| (white(x, 0.8) * gain * 65535.0).round() as u16;
        assert_eq!(
            curved[..5],
            [0.0, 0.25, 0.5, 0.75, 1.0].map(|x| expect(x, 1.0))
        );
        assert_eq!(
            curved[5..10],
            [0.0, 0.25, 0.5, 0.75, 1.0].map(|x| expect(x, 0.5))
        );
        // A client's ramp that halves blue: white's blue is half of dimmed white, the ramp read
        // where the curve comes to.
        let client: Vec<u16> = (0..15)
            .map(|i| {
                if i < 10 {
                    (i % 5) * 16000
                } else {
                    (i % 5) * 8000
                }
            })
            .collect();
        let both = lut(5, [1.0; 3], Some(&client), 0.8);
        assert_eq!(both[4], (0.8f64 * 4.0 * 16000.0).round() as u16);
        assert_eq!(both[14], (0.8f64 * 4.0 * 8000.0).round() as u16);
        assert_eq!(both[1], 16000, "below the knee the ramp as it is");
        let d = degamma(129, 0.8);
        assert_eq!(
            (d.len(), d[0], d[128]),
            (129, 0, (0.8f64 * 65535.0).round() as u16)
        );
        assert!(
            d.windows(2).all(|w| w[1] > w[0]),
            "a degamma LUT never falls"
        );
        assert_eq!(degamma(3, 1.0), [0, 32768, 65535]);
    }
}
