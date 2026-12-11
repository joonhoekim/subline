//! Screen, lock and sleep as one state machine. The caller says what happened and when; the
//! policy says what the state is now and what is to be done. Nothing here reads a clock, waits
//! or talks to a service, so every rule is tested with a clock the test moves.

pub mod light;

/// The dimmest backlight (0..1 of its raw range) the slider, the keys, the dim and automatic
/// brightness go to. Below it only a value asked for exactly, and confirmed, goes.
pub const DIMMEST: f64 = 0.01;

use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    On,
    /// Dimmed ahead of going off; the brightness before is the caller's to keep.
    Dim,
    Off,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lock {
    Unlocked,
    /// Asked for; locked once the lock screen has reached every display.
    Locking,
    Locked,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sleep {
    Awake,
    /// logind said it is about to sleep; held off until the lock shows.
    Preparing,
    Asleep,
}

/// A lid closed with no other display on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LidAction {
    Suspend,
    Off,
    Nothing,
}

impl LidAction {
    pub fn of(name: &str) -> Option<Self> {
        Some(match name {
            "suspend" => Self::Suspend,
            "off" => Self::Off,
            "nothing" => Self::Nothing,
            _ => return None,
        })
    }
}

/// A short press of the power key while the screen is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyAction {
    OffLock,
    Off,
    Suspend,
}

impl KeyAction {
    pub fn of(name: &str) -> Option<Self> {
        Some(match name {
            "off-lock" => Self::OffLock,
            "off" => Self::Off,
            "suspend" => Self::Suspend,
            _ => return None,
        })
    }
}

/// What is done once the battery is all but empty.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EmptyAction {
    Suspend,
    PowerOff,
    Nothing,
}

impl EmptyAction {
    pub fn of(name: &str) -> Option<Self> {
        Some(match name {
            "suspend" => Self::Suspend,
            "poweroff" => Self::PowerOff,
            "nothing" => Self::Nothing,
            _ => return None,
        })
    }
}

/// Whether the shell keeps logind from acting on the power key (its `handle-power-key` block
/// inhibitor, which also stops logind's long press).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyLogind {
    /// Only where logind would act on a short press: `HandlePowerKey` is not `ignore`.
    Auto,
    Take,
    Leave,
}

impl KeyLogind {
    pub fn of(name: &str) -> Option<Self> {
        Some(match name {
            "auto" => Self::Auto,
            "take" => Self::Take,
            "leave" => Self::Leave,
            _ => return None,
        })
    }

    /// Whether to hold the inhibitor, given logind's `HandlePowerKey` (None: it could not be
    /// read, as logind's default `poweroff`).
    pub fn takes(self, handle_power_key: Option<&str>) -> bool {
        match self {
            Self::Take => true,
            Self::Leave => false,
            Self::Auto => handle_power_key != Some("ignore"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Knobs {
    /// How long before going off the screen dims; zero for never.
    pub dim_before: Duration,
    /// Idle this long, the screen goes off; None for never.
    pub off_after: Option<Duration>,
    /// Whether anything locks by itself (idle, the power key, sleep, the lid). Asked for by name
    /// (an action, logind) it locks anyway.
    pub lock: bool,
    /// Off this long, it locks; on again sooner, it is as it was.
    pub lock_after_off: Duration,
    pub lock_on_sleep: bool,
    /// Untouched this long on the lock screen, it goes off; None for never.
    pub locked_off_after: Option<Duration>,
    /// Idle this long, it sleeps: on battery, on the charger. None for never.
    pub suspend_battery: Option<Duration>,
    pub suspend_ac: Option<Duration>,
    pub lid: LidAction,
    pub key: KeyAction,
    /// What an all but empty battery does, a while after it is told.
    pub empty: EmptyAction,
}

impl Default for Knobs {
    fn default() -> Self {
        Self {
            dim_before: Duration::from_secs(30),
            off_after: Some(Duration::from_secs(300)),
            lock: true,
            lock_after_off: Duration::from_secs(5),
            lock_on_sleep: true,
            locked_off_after: Some(Duration::from_secs(30)),
            suspend_battery: Some(Duration::from_secs(15 * 60)),
            suspend_ac: None,
            lid: LidAction::Suspend,
            key: KeyAction::OffLock,
            empty: EmptyAction::Suspend,
        }
    }
}

/// How long after the machine wakes its power key is only the key that woke it.
const WAKE_KEY: Duration = Duration::from_millis(1500);
/// How long an all but empty battery is told before the machine sleeps or goes off for it.
pub(crate) const EMPTY_WAIT: Duration = Duration::from_secs(30);
/// How long after a suspend was turned down it is asked for again.
const SUSPEND_AGAIN: Duration = Duration::from_secs(300);

/// What happened. `IdleInhibit`, `SuspendInhibit` and `Ac` are only noted: they are told ahead of
/// another event (an input, the lid opened, a tick), which does what is due, so that someone back
/// after long counts first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    /// A key pressed, a touch, the pointer: the person is there.
    Input,
    /// Only time passed.
    Tick,
    /// Whether an app keeps the screen from idling (a visible idle-inhibit surface, the portal's
    /// idle inhibit).
    IdleInhibit(bool),
    /// Whether an app keeps the machine from sleeping by itself (the portal's suspend inhibit).
    SuspendInhibit(bool),
    Ac(bool),
    PowerKey,
    /// The screen turned off (as by the power key, then locking as idle does) or on, from outside.
    Screen(bool),
    /// `others_on`: another display shows a picture of its own.
    Lid {
        closed: bool,
        others_on: bool,
    },
    /// logind's PrepareForSleep.
    PrepareForSleep(bool),
    /// logind's Lock and Unlock of the session (`loginctl lock-session`).
    SessionLock,
    SessionUnlock,
    /// The `lock` and `suspend` actions.
    Lock,
    Suspend,
    /// The suspend asked for was turned down.
    SuspendFailed,
    /// The battery is all but empty and running down, or no longer.
    BatteryEmpty(bool),
    /// The lock screen reached every display.
    LockShown,
    /// The lock let go: the password, or the lock client unlocked.
    Unlocked,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Effect {
    Dim,
    /// The brightness from before dimming.
    Undim,
    ScreenOff,
    ScreenOn,
    Lock,
    /// Unlock if the lock is the shell's own; a lock client unlocks itself.
    Unlock,
    /// Tell logind whether the session is locked.
    LockedHint(bool),
    /// logind's delay inhibitor for sleep, held so the lock can show first.
    TakeDelay,
    ReleaseDelay,
    Suspend,
    /// The machine off, for a battery all but empty.
    PowerOff,
    /// The built-in panel off under a closed lid while another display shows, and back.
    PanelOff,
    PanelOn,
}

#[derive(Debug, Clone)]
pub struct Policy {
    pub screen: Screen,
    pub lock: Lock,
    pub sleep: Sleep,
    last_input: Instant,
    /// When the lock was asked for: the lock screen's own idle counts from it too.
    locked_at: Instant,
    off_since: Option<Instant>,
    idle_inhibited: bool,
    suspend_inhibited: bool,
    on_ac: bool,
    /// When what held every idle step off let go: they count from then, as from an input.
    idle_let_go: Option<Instant>,
    /// When what held only sleep off let go, or the charger was plugged in or pulled out: idle
    /// sleep counts from then.
    sleep_let_go: Option<Instant>,
    panel_held: bool,
    delay: bool,
    /// Asked to sleep by itself and not answered yet: not asked again until the person is back.
    suspend_asked: bool,
    /// When the machine last came out of sleep: the key that woke it may still be on its way.
    woke_at: Option<Instant>,
    /// When a suspend was last turned down: tried again only after a while.
    suspend_failed: Option<Instant>,
    /// The battery is all but empty.
    empty: bool,
    /// Since when it is waited out before the machine sleeps or goes off for it.
    empty_since: Option<Instant>,
}

impl Policy {
    pub fn new(now: Instant) -> Self {
        Self {
            screen: Screen::On,
            lock: Lock::Unlocked,
            sleep: Sleep::Awake,
            last_input: now,
            locked_at: now,
            off_since: None,
            idle_inhibited: false,
            suspend_inhibited: false,
            on_ac: false,
            idle_let_go: None,
            sleep_let_go: None,
            panel_held: false,
            delay: false,
            suspend_asked: false,
            woke_at: None,
            suspend_failed: None,
            empty: false,
            empty_since: None,
        }
    }

    /// The delay inhibitor follows `lock_on_sleep`; call at the start and when the knobs change.
    pub fn knobs_changed(&mut self, knobs: &Knobs) -> Vec<Effect> {
        let mut fx = Vec::new();
        let wanted = knobs.lock && knobs.lock_on_sleep;
        if wanted && !self.delay && self.sleep == Sleep::Awake {
            self.delay = true;
            fx.push(Effect::TakeDelay);
        } else if !wanted && self.delay && self.sleep == Sleep::Awake {
            self.delay = false;
            fx.push(Effect::ReleaseDelay);
        }
        fx
    }

    pub fn idle_for(&self, now: Instant) -> Duration {
        now.saturating_duration_since(self.last_input)
    }

    pub fn handle(&mut self, now: Instant, event: Event, knobs: &Knobs) -> Vec<Effect> {
        let mut fx = Vec::new();
        match event {
            Event::Input => self.wake(now, &mut fx),
            Event::Tick => {}
            Event::IdleInhibit(on) => {
                // Not behind the lock, where it held nothing any more.
                if self.idle_inhibited && !on && self.lock == Lock::Unlocked {
                    self.idle_let_go = Some(now);
                }
                self.idle_inhibited = on;
                return fx;
            }
            Event::SuspendInhibit(on) => {
                if self.suspend_inhibited && !on {
                    self.sleep_let_go = Some(now);
                }
                self.suspend_inhibited = on;
                return fx;
            }
            Event::Ac(on) => {
                if on != self.on_ac {
                    self.sleep_let_go = Some(now);
                }
                self.on_ac = on;
                return fx;
            }
            // The key that wakes the machine only wakes it: it may come before the sleep is
            // known to be over, or just after.
            Event::PowerKey
                if self.sleep != Sleep::Awake
                    || self
                        .woke_at
                        .is_some_and(|at| now.saturating_duration_since(at) < WAKE_KEY) =>
            {
                self.wake(now, &mut fx)
            }
            Event::PowerKey => match (self.screen, knobs.key) {
                (Screen::Off, _) => self.wake(now, &mut fx),
                (_, KeyAction::OffLock) => {
                    self.off(now, &mut fx);
                    if knobs.lock {
                        self.start_lock(now, &mut fx);
                    }
                }
                (_, KeyAction::Off) => self.off(now, &mut fx),
                (_, KeyAction::Suspend) => self.suspend(now, knobs, &mut fx),
            },
            Event::Screen(true) => self.wake(now, &mut fx),
            Event::Screen(false) => self.off(now, &mut fx),
            Event::Lid {
                closed: true,
                others_on: true,
            } => {
                if !self.panel_held {
                    self.panel_held = true;
                    fx.push(Effect::PanelOff);
                }
            }
            Event::Lid {
                closed: true,
                others_on: false,
            } => match knobs.lid {
                LidAction::Suspend => self.suspend(now, knobs, &mut fx),
                LidAction::Off => self.off(now, &mut fx),
                LidAction::Nothing => {}
            },
            Event::Lid { closed: false, .. } => {
                if std::mem::take(&mut self.panel_held) {
                    fx.push(Effect::PanelOn);
                }
                self.wake(now, &mut fx);
            }
            Event::PrepareForSleep(true) => {
                self.sleep = Sleep::Preparing;
                self.suspend_asked = false;
                if knobs.lock && knobs.lock_on_sleep {
                    self.start_lock(now, &mut fx);
                }
                if self.lock != Lock::Locking {
                    self.asleep(now, &mut fx);
                }
            }
            Event::BatteryEmpty(empty) => {
                self.empty_since = (empty && !self.empty)
                    .then_some(now)
                    .or(self.empty_since.filter(|_| empty));
                self.empty = empty;
            }
            Event::SuspendFailed => {
                self.suspend_asked = false;
                self.suspend_failed = Some(now);
            }
            Event::PrepareForSleep(false) => {
                self.sleep = Sleep::Awake;
                self.woke_at = Some(now);
                // Woken still empty, it goes back to sleep unless the charger comes.
                self.empty_since = self.empty.then_some(now);
                self.wake(now, &mut fx);
                fx.extend(self.knobs_changed(knobs));
            }
            Event::SessionLock | Event::Lock => self.start_lock(now, &mut fx),
            Event::SessionUnlock => {
                if self.lock != Lock::Unlocked {
                    fx.push(Effect::Unlock);
                }
            }
            Event::Suspend => self.suspend(now, knobs, &mut fx),
            Event::LockShown => {
                if self.lock == Lock::Locking {
                    self.lock = Lock::Locked;
                    fx.push(Effect::LockedHint(true));
                }
                if self.sleep == Sleep::Preparing {
                    self.asleep(now, &mut fx);
                }
            }
            Event::Unlocked => {
                if std::mem::replace(&mut self.lock, Lock::Unlocked) == Lock::Locked {
                    fx.push(Effect::LockedHint(false));
                }
                self.wake(now, &mut fx);
            }
        }
        self.idle(now, knobs, &mut fx);
        fx
    }

    /// When the next idle step is due, if any is to come.
    pub fn next_due(&self, knobs: &Knobs) -> Option<Instant> {
        if self.sleep != Sleep::Awake {
            return None;
        }
        let mut due: Vec<Instant> = Vec::new();
        if let Some(since) = self
            .empty_since
            .filter(|_| knobs.empty != EmptyAction::Nothing)
        {
            due.push(since + EMPTY_WAIT);
        }
        if self.lock != Lock::Unlocked {
            if self.screen != Screen::Off
                && let Some(d) = knobs.locked_off_after
            {
                due.push(self.last_input.max(self.locked_at) + d);
            }
        } else if !self.idle_inhibited
            && let Some(off) = knobs.off_after
        {
            if self.screen == Screen::On && !knobs.dim_before.is_zero() {
                due.push(self.idle_from() + off.saturating_sub(knobs.dim_before));
            }
            if self.screen != Screen::Off {
                due.push(self.idle_from() + off);
            }
        }
        if self.screen == Screen::Off
            && self.lock == Lock::Unlocked
            && knobs.lock
            && let Some(since) = self.off_since
        {
            due.push(since + knobs.lock_after_off);
        }
        if let Some(d) = self.suspend_after(knobs) {
            let again = self.suspend_failed.map(|at| at + SUSPEND_AGAIN);
            let at = self.sleep_idle_from() + d;
            due.push(again.map_or(at, |again| again.max(at)));
        }
        due.into_iter().min()
    }

    /// What the idle steps count from.
    fn idle_from(&self) -> Instant {
        self.idle_let_go
            .map_or(self.last_input, |at| at.max(self.last_input))
    }

    /// What idle sleep counts from.
    fn sleep_idle_from(&self) -> Instant {
        let from = self.idle_from();
        self.sleep_let_go.map_or(from, |at| at.max(from))
    }

    fn suspend_after(&self, knobs: &Knobs) -> Option<Duration> {
        if self.suspend_asked
            || self.suspend_inhibited
            || (self.idle_inhibited && self.lock == Lock::Unlocked)
        {
            return None;
        }
        if self.on_ac {
            knobs.suspend_ac
        } else {
            knobs.suspend_battery
        }
    }

    fn idle(&mut self, now: Instant, knobs: &Knobs, fx: &mut Vec<Effect>) {
        if self.sleep != Sleep::Awake {
            return;
        }
        if self
            .empty_since
            .is_some_and(|since| now.saturating_duration_since(since) >= EMPTY_WAIT)
        {
            self.empty_since = None;
            match knobs.empty {
                EmptyAction::Suspend => self.suspend(now, knobs, fx),
                EmptyAction::PowerOff => fx.push(Effect::PowerOff),
                EmptyAction::Nothing => {}
            }
        }
        let idle = now.saturating_duration_since(self.idle_from());
        if self.lock != Lock::Unlocked {
            let untouched = now.saturating_duration_since(self.last_input.max(self.locked_at));
            if self.screen != Screen::Off && knobs.locked_off_after.is_some_and(|d| untouched >= d)
            {
                self.off(now, fx);
            }
        } else if !self.idle_inhibited
            && let Some(off) = knobs.off_after
        {
            if self.screen == Screen::On
                && !knobs.dim_before.is_zero()
                && idle >= off.saturating_sub(knobs.dim_before)
                && idle < off
            {
                self.screen = Screen::Dim;
                fx.push(Effect::Dim);
            }
            if self.screen != Screen::Off && idle >= off {
                self.off(now, fx);
            }
        }
        if self.screen == Screen::Off
            && self.lock == Lock::Unlocked
            && knobs.lock
            && self
                .off_since
                .is_some_and(|since| now.saturating_duration_since(since) >= knobs.lock_after_off)
        {
            self.start_lock(now, fx);
        }
        let again = self
            .suspend_failed
            .is_none_or(|at| now.saturating_duration_since(at) >= SUSPEND_AGAIN);
        let untouched = now.saturating_duration_since(self.sleep_idle_from());
        if again && self.suspend_after(knobs).is_some_and(|d| untouched >= d) {
            self.suspend(now, knobs, fx);
        }
    }

    fn wake(&mut self, now: Instant, fx: &mut Vec<Effect>) {
        self.last_input = now;
        self.suspend_asked = false;
        self.suspend_failed = None;
        match self.screen {
            Screen::On => {}
            Screen::Dim => fx.push(Effect::Undim),
            Screen::Off => fx.push(Effect::ScreenOn),
        }
        self.screen = Screen::On;
        self.off_since = None;
    }

    /// Off first, then the brightness back: never a bright flash on the way out.
    fn off(&mut self, now: Instant, fx: &mut Vec<Effect>) {
        match self.screen {
            Screen::Off => return,
            Screen::Dim => fx.extend([Effect::ScreenOff, Effect::Undim]),
            Screen::On => fx.push(Effect::ScreenOff),
        }
        self.screen = Screen::Off;
        self.off_since = Some(now);
    }

    fn start_lock(&mut self, now: Instant, fx: &mut Vec<Effect>) {
        if self.lock == Lock::Unlocked {
            self.lock = Lock::Locking;
            self.locked_at = now;
            // Behind the lock it holds nothing off.
            if self.idle_inhibited {
                self.idle_let_go = Some(now);
            }
            fx.push(Effect::Lock);
        }
    }

    fn suspend(&mut self, now: Instant, knobs: &Knobs, fx: &mut Vec<Effect>) {
        if knobs.lock && knobs.lock_on_sleep {
            self.start_lock(now, fx);
        }
        self.suspend_asked = true;
        fx.push(Effect::Suspend);
    }

    /// The screen goes off before the machine sleeps: frozen on its way (systemd freezes the
    /// session first, and syncing the disks may take long), it would stay lit and deaf.
    fn asleep(&mut self, now: Instant, fx: &mut Vec<Effect>) {
        self.off(now, fx);
        self.sleep = Sleep::Asleep;
        if std::mem::take(&mut self.delay) {
            fx.push(Effect::ReleaseDelay);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Clock {
        start: Instant,
        policy: Policy,
        knobs: Knobs,
    }

    impl Clock {
        fn new(knobs: Knobs) -> Self {
            let start = Instant::now();
            let mut policy = Policy::new(start);
            policy.knobs_changed(&knobs);
            Self {
                start,
                policy,
                knobs,
            }
        }

        fn at(&self, s: f64) -> Instant {
            self.start + Duration::from_secs_f64(s)
        }

        fn on(&mut self, s: f64, event: Event) -> Vec<Effect> {
            let now = self.at(s);
            self.policy.handle(now, event, &self.knobs)
        }

        fn tick(&mut self, s: f64) -> Vec<Effect> {
            self.on(s, Event::Tick)
        }

        fn due(&self) -> Option<f64> {
            self.policy
                .next_due(&self.knobs)
                .map(|t| t.duration_since(self.start).as_secs_f64())
        }
    }

    use Effect::*;

    #[test]
    fn the_key_that_wakes_the_machine_does_not_turn_it_off_again() {
        for key in [KeyAction::OffLock, KeyAction::Suspend] {
            // The key heard before the sleep is known to be over, and just after it.
            for (key_at, awake_at) in [(10.0_f64, 10.2_f64), (10.5, 10.0)] {
                let mut bench = Clock::new(Knobs {
                    key,
                    ..Knobs::default()
                });
                bench.on(1.0, Event::Suspend);
                bench.on(2.0, Event::PrepareForSleep(true));
                let (first, second) = if key_at < awake_at {
                    (Event::PowerKey, Event::PrepareForSleep(false))
                } else {
                    (Event::PrepareForSleep(false), Event::PowerKey)
                };
                let mut fx = bench.on(key_at.min(awake_at), first);
                fx.extend(bench.on(key_at.max(awake_at), second));
                assert!(
                    !fx.contains(&ScreenOff) && !fx.contains(&Suspend),
                    "{key:?} {key_at} {awake_at}: {fx:?}"
                );
                assert_eq!(bench.policy.screen, Screen::On);
                let fx = bench.on(20.0, Event::PowerKey);
                assert!(
                    fx.contains(&ScreenOff) || fx.contains(&Suspend),
                    "later it is the power key again: {fx:?}"
                );
            }
        }
    }

    #[test]
    fn an_all_but_empty_battery_sleeps_after_its_warning_unless_the_charger_comes() {
        let mut c = Clock::new(Knobs::default());
        assert!(
            !c.on(1.0, Event::BatteryEmpty(true)).contains(&Suspend),
            "told first"
        );
        assert_eq!(c.due().map(|d| d.round()), Some(31.0));
        assert!(!c.on(20.0, Event::Input).contains(&Suspend));
        assert!(
            c.on(31.5, Event::Tick).contains(&Suspend),
            "whatever the person does meanwhile"
        );
        c.on(32.0, Event::PrepareForSleep(true));
        c.on(100.0, Event::PrepareForSleep(false));
        assert!(
            c.on(131.0, Event::Tick).contains(&Suspend),
            "woken still empty, back to sleep"
        );

        let mut c = Clock::new(Knobs::default());
        c.on(1.0, Event::BatteryEmpty(true));
        c.on(10.0, Event::BatteryEmpty(false));
        assert!(
            !c.on(40.0, Event::Tick).contains(&Suspend),
            "the charger came"
        );

        let mut c = Clock::new(Knobs {
            empty: EmptyAction::PowerOff,
            ..Knobs::default()
        });
        c.on(1.0, Event::BatteryEmpty(true));
        assert!(c.on(31.5, Event::Tick).contains(&PowerOff));
        let mut c = Clock::new(Knobs {
            empty: EmptyAction::Nothing,
            ..Knobs::default()
        });
        c.on(1.0, Event::BatteryEmpty(true));
        assert_eq!(c.on(31.5, Event::Tick), []);
    }

    #[test]
    fn a_suspend_turned_down_is_tried_again_after_a_while() {
        let mut bench = Clock::new(Knobs {
            suspend_battery: Some(Duration::from_secs(60)),
            ..Knobs::default()
        });
        bench.on(0.0, Event::Ac(false));
        let fx = bench.on(61.0, Event::Tick);
        assert!(fx.contains(&Suspend), "{fx:?}");
        assert!(
            !bench.on(62.0, Event::Tick).contains(&Suspend),
            "asked once"
        );
        bench.on(63.0, Event::SuspendFailed);
        assert!(
            !bench.on(64.0, Event::Tick).contains(&Suspend),
            "not at once"
        );
        let again = 63.0 + SUSPEND_AGAIN.as_secs_f64();
        assert!(
            bench.due().is_some_and(|d| d <= again + 0.01),
            "{:?}",
            bench.due()
        );
        assert!(bench.on(again + 1.0, Event::Tick).contains(&Suspend));
    }

    #[test]
    fn the_power_key_is_taken_from_logind_only_where_logind_would_act_on_it() {
        assert_eq!(KeyLogind::of("auto"), Some(KeyLogind::Auto));
        assert_eq!(KeyLogind::of("grab"), None);
        assert!(
            !KeyLogind::Auto.takes(Some("ignore")),
            "this tablet: logind leaves the short press, its long press stays"
        );
        assert!(KeyLogind::Auto.takes(Some("poweroff")));
        assert!(KeyLogind::Auto.takes(Some("suspend")));
        assert!(KeyLogind::Auto.takes(None), "unread, as logind's default");
        assert!(KeyLogind::Take.takes(Some("ignore")));
        assert!(!KeyLogind::Leave.takes(Some("poweroff")));
    }

    #[test]
    fn idle_dims_then_goes_off_then_locks() {
        let mut c = Clock::new(Knobs::default());
        assert_eq!(
            c.due(),
            Some(270.0),
            "dimmed thirty seconds before going off"
        );
        assert!(c.tick(269.0).is_empty());
        assert_eq!(c.tick(270.0), [Dim]);
        assert_eq!(c.policy.screen, Screen::Dim);
        assert_eq!(c.due(), Some(300.0));
        assert_eq!(
            c.tick(300.0),
            [ScreenOff, Undim],
            "off, then the brightness back behind it"
        );
        assert_eq!(c.due(), Some(305.0));
        assert!(c.tick(304.0).is_empty());
        assert_eq!(c.tick(305.0), [Lock]);
        assert_eq!(c.policy.lock, super::Lock::Locking);
        assert_eq!(c.on(305.1, Event::LockShown), [LockedHint(true)]);
        assert_eq!(c.policy.lock, super::Lock::Locked);
    }

    #[test]
    fn input_while_dim_or_soon_after_off_needs_no_password() {
        let mut c = Clock::new(Knobs::default());
        c.tick(280.0);
        assert_eq!(c.on(281.0, Event::Input), [Undim]);
        assert_eq!(c.policy.screen, Screen::On);
        assert_eq!(c.due(), Some(551.0), "idle counts again from the input");
        c.tick(581.0);
        assert_eq!(c.policy.screen, Screen::Off);
        assert_eq!(
            c.on(584.0, Event::Input),
            [ScreenOn],
            "within lock.after_off"
        );
        assert_eq!(c.policy.lock, super::Lock::Unlocked);
    }

    #[test]
    fn an_inhibitor_holds_the_idle_steps_off() {
        let mut c = Clock::new(Knobs::default());
        c.on(0.0, Event::IdleInhibit(true));
        assert_eq!(c.due(), None);
        assert!(c.tick(3600.0).is_empty(), "no dim, off, lock or sleep");
        c.on(3600.0, Event::IdleInhibit(false));
        assert!(c.tick(3600.0).is_empty(), "not as it lets go");
        assert_eq!(c.due(), Some(3870.0), "counted from then");
        assert_eq!(c.tick(3900.0), [ScreenOff]);
        assert_eq!(c.tick(3905.0), [Lock]);
        assert_eq!(c.tick(4500.0), [Suspend]);
    }

    #[test]
    fn locked_while_an_inhibitor_holds_the_idle_steps_count_from_the_lock() {
        let mut c = Clock::new(Knobs::default());
        c.on(0.0, Event::IdleInhibit(true));
        assert_eq!(c.on(3600.0, Event::SessionLock), [Lock], "and no sleep");
        c.on(3600.0, Event::LockShown);
        assert_eq!(c.tick(3630.0), [ScreenOff]);
        c.on(4000.0, Event::IdleInhibit(false));
        assert_eq!(
            c.due(),
            Some(4500.0),
            "let go behind the lock changes nothing"
        );
        assert_eq!(c.tick(4500.0), [Suspend]);
    }

    #[test]
    fn sleep_held_off_and_let_go_counts_from_then() {
        let mut c = Clock::new(Knobs::default());
        c.on(0.0, Event::SuspendInhibit(true));
        assert_eq!(c.tick(300.0), [ScreenOff]);
        assert_eq!(c.tick(305.0), [Lock]);
        c.on(305.0, Event::LockShown);
        assert!(c.tick(3600.0).is_empty());
        c.on(3600.0, Event::SuspendInhibit(false));
        assert!(c.tick(3600.0).is_empty(), "not as it lets go");
        assert_eq!(c.due(), Some(4500.0));
        assert_eq!(c.tick(4500.0), [Suspend]);
    }

    #[test]
    fn someone_back_after_what_held_sleep_off_let_go_unnoticed_is_not_met_by_sleep() {
        let back = [
            Event::Input,
            Event::Screen(true),
            Event::Lid {
                closed: false,
                others_on: false,
            },
        ];
        for (held, let_go) in [
            (Event::IdleInhibit(true), Event::IdleInhibit(false)),
            (Event::SuspendInhibit(true), Event::SuspendInhibit(false)),
            (Event::Ac(true), Event::Ac(false)),
        ] {
            for event in back {
                let mut c = Clock::new(Knobs {
                    off_after: None,
                    ..Knobs::default()
                });
                c.on(0.0, held);
                assert!(c.tick(2400.0).is_empty(), "{held:?}");
                let mut fx = c.on(2401.0, let_go);
                fx.extend(c.on(2401.0, event));
                assert!(fx.is_empty(), "{let_go:?} {event:?}: {fx:?}");
                assert_eq!(c.due(), Some(2401.0 + 900.0), "idle from then");
            }
        }
    }

    #[test]
    fn no_dimming_when_it_is_zero_and_no_off_when_idle_off_is_never() {
        let mut c = Clock::new(Knobs {
            dim_before: Duration::ZERO,
            ..Knobs::default()
        });
        assert_eq!(c.tick(300.0), [ScreenOff]);
        let mut c = Clock::new(Knobs {
            off_after: None,
            suspend_battery: None,
            ..Knobs::default()
        });
        assert_eq!(c.due(), None);
        assert!(c.tick(10_000.0).is_empty());
    }

    #[test]
    fn the_lock_screen_goes_off_sooner() {
        let mut c = Clock::new(Knobs::default());
        c.on(10.0, Event::Lock);
        c.on(10.0, Event::LockShown);
        assert_eq!(
            c.due(),
            Some(40.0),
            "lock.idle_off from the lock, not from the input before it"
        );
        assert_eq!(c.tick(40.0), [ScreenOff]);
        assert_eq!(c.on(50.0, Event::Input), [ScreenOn]);
        assert_eq!(c.tick(80.0), [ScreenOff], "and again once woken");
        c.on(85.0, Event::Input);
        assert_eq!(c.on(90.0, Event::Unlocked), [LockedHint(false)]);
        assert_eq!(c.due(), Some(360.0), "idle counts from the unlock");
    }

    #[test]
    fn the_power_key_goes_off_and_locks_or_wakes() {
        let mut c = Clock::new(Knobs::default());
        assert_eq!(c.on(1.0, Event::PowerKey), [ScreenOff, Lock]);
        assert_eq!(c.on(1.1, Event::LockShown), [LockedHint(true)]);
        assert_eq!(c.on(2.0, Event::PowerKey), [ScreenOn], "the lock screen");
        assert_eq!(c.policy.lock, super::Lock::Locked);
        let mut c = Clock::new(Knobs {
            key: KeyAction::Off,
            ..Knobs::default()
        });
        assert_eq!(c.on(1.0, Event::PowerKey), [ScreenOff]);
        assert_eq!(
            c.tick(6.0),
            [Lock],
            "then locks after lock.after_off like idle"
        );
        let mut c = Clock::new(Knobs {
            key: KeyAction::Suspend,
            ..Knobs::default()
        });
        assert_eq!(c.on(1.0, Event::PowerKey), [Lock, Suspend]);
        let mut c = Clock::new(Knobs {
            lock: false,
            ..Knobs::default()
        });
        assert_eq!(
            c.on(1.0, Event::PowerKey),
            [ScreenOff],
            "nothing locks by itself"
        );
        assert!(c.tick(100.0).is_empty());
        assert_eq!(
            c.on(101.0, Event::Lock),
            [Lock],
            "but a lock asked for still does"
        );
    }

    #[test]
    fn the_screen_turned_off_from_outside_locks_as_idle_does() {
        let mut c = Clock::new(Knobs::default());
        assert_eq!(c.on(1.0, Event::Screen(false)), [ScreenOff]);
        assert_eq!(
            c.on(3.0, Event::Screen(true)),
            [ScreenOn],
            "on again in time"
        );
        c.on(4.0, Event::Screen(false));
        assert_eq!(c.tick(9.0), [Lock]);
    }

    #[test]
    fn the_lid_turns_the_panel_off_beside_another_display_or_does_its_knob() {
        let mut c = Clock::new(Knobs::default());
        assert_eq!(
            c.on(
                1.0,
                Event::Lid {
                    closed: true,
                    others_on: true
                }
            ),
            [PanelOff]
        );
        assert_eq!(
            c.on(
                2.0,
                Event::Lid {
                    closed: false,
                    others_on: true
                }
            ),
            [PanelOn]
        );
        assert_eq!(
            c.on(
                3.0,
                Event::Lid {
                    closed: true,
                    others_on: false
                }
            ),
            [Lock, Suspend]
        );
        let mut c = Clock::new(Knobs {
            lid: LidAction::Off,
            ..Knobs::default()
        });
        assert_eq!(
            c.on(
                1.0,
                Event::Lid {
                    closed: true,
                    others_on: false
                }
            ),
            [ScreenOff]
        );
        assert_eq!(
            c.on(
                2.0,
                Event::Lid {
                    closed: false,
                    others_on: false
                }
            ),
            [ScreenOn]
        );
        let mut c = Clock::new(Knobs {
            lid: LidAction::Nothing,
            ..Knobs::default()
        });
        assert!(
            c.on(
                1.0,
                Event::Lid {
                    closed: true,
                    others_on: false
                }
            )
            .is_empty()
        );
    }

    #[test]
    fn sleep_waits_for_the_lock_to_show() {
        let mut c = Clock::new(Knobs::default());
        assert!(c.policy.delay);
        assert_eq!(c.on(1.0, Event::PrepareForSleep(true)), [Lock]);
        assert_eq!(c.policy.sleep, Sleep::Preparing);
        assert!(
            c.tick(400.0).is_empty(),
            "no idle steps on the way to sleep"
        );
        assert_eq!(
            c.on(400.0, Event::LockShown),
            [LockedHint(true), ScreenOff, ReleaseDelay],
            "off before it sleeps"
        );
        assert_eq!(c.policy.sleep, Sleep::Asleep);
        assert_eq!(
            c.on(500.0, Event::PrepareForSleep(false)),
            [ScreenOn, TakeDelay],
            "awake: on again, locked"
        );
        assert_eq!(c.policy.lock, super::Lock::Locked);
    }

    #[test]
    fn sleep_goes_at_once_when_already_locked_or_not_locking_for_it() {
        let mut c = Clock::new(Knobs::default());
        c.on(1.0, Event::Lock);
        c.on(1.0, Event::LockShown);
        assert_eq!(
            c.on(2.0, Event::PrepareForSleep(true)),
            [ScreenOff, ReleaseDelay]
        );
        let mut c = Clock::new(Knobs {
            lock_on_sleep: false,
            ..Knobs::default()
        });
        assert!(!c.policy.delay);
        assert_eq!(c.on(2.0, Event::PrepareForSleep(true)), [ScreenOff]);
        assert_eq!(c.policy.sleep, Sleep::Asleep);
    }

    #[test]
    fn the_screen_wakes_after_sleep() {
        let mut c = Clock::new(Knobs::default());
        c.on(1.0, Event::PowerKey);
        c.on(1.0, Event::LockShown);
        c.on(2.0, Event::PrepareForSleep(true));
        assert_eq!(
            c.on(9.0, Event::PrepareForSleep(false)),
            [ScreenOn, TakeDelay]
        );
    }

    #[test]
    fn idle_sleep_goes_by_the_charger() {
        let mut c = Clock::new(Knobs {
            off_after: None,
            ..Knobs::default()
        });
        assert_eq!(c.due(), Some(900.0));
        assert_eq!(c.tick(900.0), [Lock, Suspend]);
        assert!(c.tick(901.0).is_empty(), "asked once");
        c.on(902.0, Event::PrepareForSleep(true));
        assert_eq!(
            c.on(902.1, Event::LockShown),
            [LockedHint(true), ScreenOff, ReleaseDelay],
            "a lit screen goes off before it sleeps"
        );
        let mut c = Clock::new(Knobs {
            off_after: None,
            ..Knobs::default()
        });
        c.on(0.0, Event::Ac(true));
        assert_eq!(c.due(), None, "never on the charger by default");
        c.on(0.0, Event::SuspendInhibit(true));
        c.on(0.0, Event::Ac(false));
        assert!(c.tick(2000.0).is_empty(), "an app holds sleep off");
    }

    #[test]
    fn idle_sleep_on_the_battery_counts_from_the_charger_pulled_out() {
        let mut c = Clock::new(Knobs {
            off_after: None,
            ..Knobs::default()
        });
        c.on(0.0, Event::Ac(true));
        assert!(c.tick(2400.0).is_empty());
        c.on(2400.0, Event::Ac(false));
        assert!(c.tick(2400.0).is_empty(), "not as it is pulled out");
        assert_eq!(c.due(), Some(3300.0));
        assert_eq!(c.tick(3300.0), [Lock, Suspend]);
    }

    #[test]
    fn idle_sleep_on_the_charger_counts_from_it_plugged_in() {
        let mut c = Clock::new(Knobs {
            off_after: None,
            suspend_battery: None,
            suspend_ac: Some(Duration::from_secs(30 * 60)),
            ..Knobs::default()
        });
        assert!(c.tick(2400.0).is_empty());
        c.on(2400.0, Event::Ac(true));
        assert!(c.tick(2400.0).is_empty(), "not as it is plugged in");
        assert_eq!(c.due(), Some(4200.0));
        assert_eq!(c.tick(4200.0), [Lock, Suspend]);
    }

    #[test]
    fn logind_locks_and_unlocks() {
        let mut c = Clock::new(Knobs::default());
        assert_eq!(c.on(1.0, Event::SessionLock), [Lock]);
        assert!(c.on(1.5, Event::SessionLock).is_empty(), "once");
        assert_eq!(c.on(2.0, Event::SessionUnlock), [Unlock]);
        assert!(
            c.on(2.1, Event::Unlocked).is_empty(),
            "never shown, so never hinted"
        );
        assert!(
            c.on(3.0, Event::SessionUnlock).is_empty(),
            "nothing to unlock"
        );
    }

    #[test]
    fn the_delay_follows_the_knobs() {
        let mut c = Clock::new(Knobs::default());
        let off = Knobs {
            lock_on_sleep: false,
            ..Knobs::default()
        };
        assert_eq!(c.policy.knobs_changed(&off), [ReleaseDelay]);
        assert!(c.policy.knobs_changed(&off).is_empty());
        assert_eq!(c.policy.knobs_changed(&Knobs::default()), [TakeDelay]);
    }
}
