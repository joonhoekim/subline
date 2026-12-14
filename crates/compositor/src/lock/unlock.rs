//! The own lock's way out: the panel pulled up (or tapped, or a key), the password typed into a
//! buffer that is wiped when done with, checked off the compositor thread; a wrong one shakes the
//! dots and clears them, and too many in a row make it wait.

use std::time::{Duration, Instant};

use subline_gesture::VelocityTracker;

use crate::motion::{Reveal, SETTLED};

/// Longer than any password a person types; more is not kept.
const MAX_BYTES: usize = 256;
/// How long a wrong password shakes the dots, at full pace.
pub const SHAKE: Duration = Duration::from_millis(450);

/// The password as typed. Its bytes are overwritten when cleared, when a character is taken back,
/// and when it is dropped; it never grows past what it reserved, so no copy is left behind.
pub struct Secret(Vec<u8>);

impl Default for Secret {
    fn default() -> Self {
        Self(Vec::with_capacity(MAX_BYTES))
    }
}

impl Secret {
    pub fn from_text(text: &str) -> Self {
        let mut s = Self::default();
        s.push(text);
        s
    }

    /// Whether it fit.
    pub fn push(&mut self, text: &str) -> bool {
        if self.0.len() + text.len() > MAX_BYTES {
            return false;
        }
        self.0.extend_from_slice(text.as_bytes());
        true
    }

    /// The last character taken back.
    pub fn pop(&mut self) {
        let Ok(text) = std::str::from_utf8(&self.0) else {
            return self.clear();
        };
        let Some((at, _)) = text.char_indices().next_back() else {
            return;
        };
        wipe(&mut self.0[at..]);
        self.0.truncate(at);
    }

    pub fn clear(&mut self) {
        wipe(&mut self.0);
        self.0.clear();
    }

    pub fn bytes(&self) -> &[u8] {
        &self.0
    }

    pub fn chars(&self) -> usize {
        std::str::from_utf8(&self.0).map_or(0, |t| t.chars().count())
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Without a timing that tells how much of it matched.
    pub fn matches(&self, other: &Secret) -> bool {
        let (a, b) = (&self.0, &other.0);
        let mut diff = (a.len() != b.len()) as u8;
        for i in 0..a.len().max(b.len()) {
            diff |= a.get(i).copied().unwrap_or(0) ^ b.get(i).copied().unwrap_or(0);
        }
        diff == 0
    }
}

/// A copy is a `Secret` too, wiped on its own.
impl Clone for Secret {
    fn clone(&self) -> Self {
        let mut copy = Self::default();
        copy.0.extend_from_slice(&self.0);
        copy
    }
}

impl Drop for Secret {
    fn drop(&mut self) {
        wipe(&mut self.0);
    }
}

pub fn wipe(bytes: &mut [u8]) {
    for b in bytes.iter_mut() {
        // Safety: a plain write through a valid reference, kept by the compiler.
        unsafe { std::ptr::write_volatile(b, 0) };
    }
    std::sync::atomic::compiler_fence(std::sync::atomic::Ordering::SeqCst);
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Secret({} chars)", self.chars())
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Stage {
    /// The lock screen, nothing typed.
    Locked,
    Typing,
    /// `typed` characters went to be checked: the dots lit meanwhile.
    Checking {
        typed: usize,
    },
    /// Shaking from `at` with the dots of what was checked, then typing again, or waiting until
    /// `wait`.
    Wrong {
        at: Instant,
        wait: Option<Instant>,
        typed: usize,
    },
    Waiting {
        until: Instant,
    },
}

/// A finger pulling the panel up or down, in logical px.
struct Drag {
    slot: u32,
    from: f64,
    base: f64,
    travel: f64,
    moved: bool,
    velocity: VelocityTracker,
}

pub struct Unlock {
    pub stage: Stage,
    secret: Secret,
    /// 0 the lock screen, 1 the panel with the password up.
    pub pull: Reveal,
    pub tries: u32,
    drag: Option<Drag>,
}

impl Default for Unlock {
    fn default() -> Self {
        Self {
            stage: Stage::Locked,
            secret: Secret::default(),
            pull: Reveal::at(0.0),
            tries: 0,
            drag: None,
        }
    }
}

/// What a finger did to the panel.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Pulled {
    /// Followed it to this, 0..1.
    To(f64),
    /// Let go: open or not, and how fast it went (per second, 0..1 units).
    Released {
        open: bool,
        velocity: f64,
    },
    /// Let go without moving.
    Tapped,
    Nothing,
}

impl Unlock {
    /// Back to the lock screen, the password wiped.
    pub fn reset(&mut self) {
        self.secret.clear();
        self.drag = None;
        self.pull = Reveal::at(0.0);
        if !matches!(self.stage, Stage::Waiting { .. }) {
            self.stage = Stage::Locked;
        }
    }

    pub fn is_open(&self) -> bool {
        self.pull.is_open()
    }

    pub fn reveal(&self, now: Instant) -> f64 {
        self.pull.value(now).clamp(0.0, 1.0)
    }

    /// Up or down from where it is, keeping its speed.
    pub fn aim(&mut self, open: bool, now: Instant, omega: f64) {
        self.pull.aim(open, now, omega);
        self.opened(open);
    }

    fn opened(&mut self, open: bool) {
        if open {
            if self.stage == Stage::Locked {
                self.stage = Stage::Typing;
            }
        } else {
            self.secret.clear();
            if self.stage == Stage::Typing {
                self.stage = Stage::Locked;
            }
        }
    }

    pub fn takes_keys(&self) -> bool {
        matches!(self.stage, Stage::Locked | Stage::Typing)
    }

    /// Typed: whether it was taken.
    pub fn type_text(&mut self, text: &str) -> bool {
        if !self.takes_keys() || text.is_empty() {
            return false;
        }
        self.stage = Stage::Typing;
        self.secret.push(text)
    }

    pub fn backspace(&mut self) {
        if self.stage == Stage::Typing {
            self.secret.pop();
        }
    }

    pub fn clear(&mut self) {
        if self.stage == Stage::Typing {
            self.secret.clear();
        }
    }

    /// Enter: the password to check, if there is one; the buffer here is left empty.
    pub fn submit(&mut self) -> Option<Secret> {
        if self.stage != Stage::Typing || self.secret.is_empty() {
            return None;
        }
        self.stage = Stage::Checking {
            typed: self.secret.chars(),
        };
        let mut out = Secret::default();
        std::mem::swap(&mut out, &mut self.secret);
        Some(out)
    }

    /// The check came back wrong: shake, and every `retry` tries in a row wait `wait`.
    pub fn wrong(&mut self, now: Instant, retry: u32, wait: Duration) {
        self.tries += 1;
        let waits = retry > 0 && self.tries.is_multiple_of(retry) && !wait.is_zero();
        let typed = match self.stage {
            Stage::Checking { typed } | Stage::Wrong { typed, .. } => typed,
            Stage::Locked | Stage::Typing | Stage::Waiting { .. } => 0,
        };
        self.stage = Stage::Wrong {
            at: now,
            wait: waits.then(|| now + wait),
            typed,
        };
        self.secret.clear();
    }

    /// Moves on what time ends; whether anything changed on screen.
    pub fn tick(&mut self, now: Instant) -> bool {
        let before = self.stage;
        match self.stage {
            Stage::Wrong { at, wait, .. } if now >= at + SHAKE => {
                self.stage = match wait {
                    Some(until) if until > now => Stage::Waiting { until },
                    _ => Stage::Typing,
                };
            }
            Stage::Waiting { until } if now >= until => {
                self.stage = if self.is_open() {
                    Stage::Typing
                } else {
                    Stage::Locked
                }
            }
            Stage::Locked
            | Stage::Typing
            | Stage::Checking { .. }
            | Stage::Wrong { .. }
            | Stage::Waiting { .. } => {}
        }
        let moving = !self.pull.settled(now, SETTLED);
        moving || self.stage != before
    }

    pub fn animating(&self) -> bool {
        self.pull.is_moving() || matches!(self.stage, Stage::Wrong { .. })
    }

    /// The dots lit: what is typed, or what was while it is checked and shaken.
    pub fn typed(&self) -> usize {
        match self.stage {
            Stage::Checking { typed } | Stage::Wrong { typed, .. } => typed,
            Stage::Locked | Stage::Typing | Stage::Waiting { .. } => self.secret.chars(),
        }
    }

    /// Sideways offset of the dots, as a share of their size: a shake that dies down, sooner by
    /// the pace (the stage still waits out `SHAKE`).
    pub fn shake(&self, now: Instant) -> f64 {
        let Stage::Wrong { at, .. } = self.stage else {
            return 0.0;
        };
        let t = crate::motion::timed(now.saturating_duration_since(at).as_secs_f64())
            / SHAKE.as_secs_f64();
        if t >= 1.0 {
            return 0.0;
        }
        (t * std::f64::consts::TAU * 3.0).sin() * (1.0 - t)
    }

    /// Seconds left to wait, rounded up.
    pub fn waiting(&self, now: Instant) -> Option<u64> {
        match self.stage {
            Stage::Waiting { until }
            | Stage::Wrong {
                wait: Some(until), ..
            } => Some(until.saturating_duration_since(now).as_secs_f64().ceil() as u64),
            Stage::Locked
            | Stage::Typing
            | Stage::Checking { .. }
            | Stage::Wrong { wait: None, .. } => None,
        }
    }

    pub fn stage_name(&self) -> &'static str {
        match self.stage {
            Stage::Locked => "locked",
            Stage::Typing => "typing",
            Stage::Checking { .. } => "checking",
            Stage::Wrong { .. } => "wrong",
            Stage::Waiting { .. } => "waiting",
        }
    }

    pub fn dragging(&self) -> bool {
        self.drag.is_some()
    }

    /// A finger lands: the panel stops where it is drawn, and the finger may pull it by `travel`
    /// px for the whole way.
    pub fn grab(
        &mut self,
        slot: u32,
        y: f64,
        travel: f64,
        now: Instant,
        window_us: u64,
        t_us: u64,
    ) {
        let base = self.pull.grab(now).0.clamp(0.0, 1.0);
        let mut velocity = VelocityTracker::new(window_us);
        velocity.push(t_us, base);
        self.drag = Some(Drag {
            slot,
            from: y,
            base,
            travel: travel.max(1.0),
            moved: false,
            velocity,
        });
    }

    /// The finger at `y`; past `threshold` px it pulls.
    pub fn drag_to(&mut self, slot: u32, y: f64, threshold: f64, t_us: u64) -> Pulled {
        let Some(drag) = self.drag.as_mut().filter(|d| d.slot == slot) else {
            return Pulled::Nothing;
        };
        if !drag.moved && (y - drag.from).abs() < threshold {
            return Pulled::Nothing;
        }
        drag.moved = true;
        let value = (drag.base + (drag.from - y) / drag.travel).clamp(0.0, 1.0);
        drag.velocity.push(t_us, value);
        self.pull.hold(value);
        Pulled::To(value)
    }

    /// The finger lifts: open if its throw carries the panel past the commit; without moving it,
    /// the panel goes on where it was going. `px_per_mm`: the display's logical px in a millimetre.
    pub fn release(
        &mut self,
        slot: u32,
        now: Instant,
        config: &subline_gesture::Config,
        px_per_mm: f64,
    ) -> Pulled {
        let omega = config.spring_omega;
        let Some(drag) = self.drag.take_if(|d| d.slot == slot) else {
            return Pulled::Nothing;
        };
        if !drag.moved {
            self.pull.aim(self.pull.is_open(), now, omega);
            return Pulled::Tapped;
        }
        let velocity = drag.velocity.velocity();
        let commit = config.commit_of(drag.travel / px_per_mm);
        let open = self
            .pull
            .release(velocity, now, config.projection_decel_s, commit, omega);
        self.opened(open);
        Pulled::Released { open, velocity }
    }

    pub fn cancel(&mut self, now: Instant, omega: f64) {
        if let Some(drag) = self.drag.take() {
            if drag.moved {
                self.aim(self.is_open(), now, omega)
            } else {
                self.pull.aim(self.pull.is_open(), now, omega)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use subline_gesture::Config;

    #[test]
    fn a_secret_is_wiped_and_takes_back_whole_characters() {
        let mut s = Secret::default();
        assert!(s.push("pa"));
        assert!(s.push("ß"));
        assert_eq!(s.chars(), 3);
        s.pop();
        assert_eq!(s.bytes(), b"pa");
        assert!(
            !s.push(&"x".repeat(MAX_BYTES)),
            "never past what it reserved"
        );
        assert_eq!(s.0.capacity(), MAX_BYTES);
        let raw = s.0.as_ptr();
        s.clear();
        // Safety: the buffer is still allocated: clear keeps the capacity.
        assert_eq!(
            unsafe { std::slice::from_raw_parts(raw, 2) },
            [0, 0],
            "overwritten, not only emptied"
        );
        assert!(Secret::from_text("abc").matches(&Secret::from_text("abc")));
        assert!(!Secret::from_text("abc").matches(&Secret::from_text("abd")));
        assert!(!Secret::from_text("abc").matches(&Secret::from_text("ab")));
        assert_eq!(
            format!("{:?}", Secret::from_text("hunter2")),
            "Secret(7 chars)",
            "never shown"
        );
    }

    #[test]
    fn typing_then_a_wrong_password_shakes_clears_and_waits_after_too_many() {
        let now = Instant::now();
        let mut u = Unlock::default();
        assert!(u.type_text("a"));
        assert_eq!(u.stage, Stage::Typing);
        u.type_text("b");
        u.backspace();
        assert_eq!(u.typed(), 1);
        let secret = u.submit().expect("something to check");
        assert_eq!(secret.bytes(), b"a");
        assert_eq!((u.stage, u.typed()), (Stage::Checking { typed: 1 }, 1));
        assert!(!u.type_text("c"), "no typing while it is checked");
        u.wrong(now, 2, Duration::from_secs(30));
        assert!(u.shake(now + Duration::from_millis(40)).abs() > 0.1);
        assert_eq!(u.typed(), 1, "the dots shake before they go");
        u.tick(now + SHAKE);
        assert_eq!((u.stage, u.typed()), (Stage::Typing, 0));
        u.type_text("x");
        u.submit();
        let later = now + Duration::from_secs(1);
        u.wrong(later, 2, Duration::from_secs(30));
        assert_eq!(u.waiting(later), Some(30));
        u.tick(later + SHAKE);
        assert!(matches!(u.stage, Stage::Waiting { .. }));
        assert!(!u.type_text("y"), "not while it waits");
        u.tick(later + Duration::from_secs(31));
        assert_eq!(u.stage, Stage::Locked, "the panel was never pulled up");
        assert!(u.submit().is_none(), "nothing typed");
    }

    #[test]
    fn a_pull_follows_the_finger_and_springs_by_where_it_was_let_go() {
        let now = Instant::now();
        let mut u = Unlock::default();
        u.grab(0, 1000.0, 400.0, now, 100_000, 0);
        assert_eq!(
            u.drag_to(0, 995.0, 10.0, 10_000),
            Pulled::Nothing,
            "under the threshold"
        );
        assert_eq!(u.drag_to(0, 800.0, 10.0, 20_000), Pulled::To(0.5));
        assert_eq!(u.reveal(now), 0.5, "held where the finger is");
        assert_eq!(u.drag_to(0, 700.0, 10.0, 200_000), Pulled::To(0.75));
        assert!(matches!(
            u.release(0, now, &Config::default(), 100.0),
            Pulled::Released { open: true, .. }
        ));
        assert!(u.is_open() && u.stage == Stage::Typing);
        u.grab(1, 700.0, 400.0, now, 100_000, 300_000);
        assert_eq!(u.release(1, now, &Config::default(), 100.0), Pulled::Tapped);
        u.type_text("q");
        u.grab(2, 600.0, 400.0, now, 100_000, 400_000);
        u.drag_to(2, 1000.0, 10.0, 1_000_000);
        assert!(matches!(
            u.release(2, now, &Config::default(), 100.0),
            Pulled::Released { open: false, .. }
        ));
        assert_eq!(
            (u.stage, u.typed()),
            (Stage::Locked, 0),
            "pulled down, the password goes"
        );
    }

    #[test]
    fn a_finger_on_the_moving_panel_holds_it_and_a_tap_sends_it_on() {
        let now = Instant::now();
        let mut u = Unlock::default();
        u.aim(true, now, 20.0);
        let soon = now + Duration::from_millis(40);
        let drawn = u.reveal(soon);
        assert!(drawn > 0.05 && drawn < 0.95);
        u.grab(0, 500.0, 400.0, soon, 100_000, 0);
        assert_eq!(
            u.reveal(soon + Duration::from_secs(1)),
            drawn,
            "held where it was drawn"
        );
        assert_eq!(
            u.release(0, soon, &Config::default(), 100.0),
            Pulled::Tapped
        );
        assert!(u.is_open());
        assert!(
            u.reveal(soon + Duration::from_millis(30)) > drawn,
            "on its way up again"
        );
    }

    #[test]
    fn a_flick_short_of_half_opens_by_where_it_would_carry() {
        let now = Instant::now();
        let mut u = Unlock::default();
        u.grab(0, 1000.0, 400.0, now, 100_000, 0);
        u.drag_to(0, 920.0, 10.0, 100_000);
        assert_eq!(u.drag_to(0, 880.0, 10.0, 200_000), Pulled::To(0.3));
        assert!(
            matches!(
                u.release(0, now, &Config::default(), 100.0),
                Pulled::Released { open: true, .. }
            ),
            "0.3 thrown at 1/s carries past half"
        );

        let mut u = Unlock::default();
        u.grab(0, 1000.0, 400.0, now, 100_000, 0);
        u.drag_to(0, 880.0, 10.0, 100_000);
        u.drag_to(0, 880.0, 10.0, 300_000);
        u.drag_to(0, 880.0, 10.0, 400_000);
        assert!(
            matches!(
                u.release(0, now, &Config::default(), 100.0),
                Pulled::Released { open: false, .. }
            ),
            "held still at 0.3 it falls back"
        );
    }
}
