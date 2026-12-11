//! Power: the policy (subline-power) hears input, idle time, the power key, the lid, logind and
//! the lock and says what to do; this does it. The screen off drops touches; the power key or a
//! key brings it back. Battery warnings are here too.

use std::{
    collections::HashSet,
    sync::mpsc,
    time::{Duration, Instant},
};

use smithay::reexports::{
    calloop::{
        RegistrationToken,
        timer::{TimeoutAction, Timer},
    },
    wayland_server::{Resource, protocol::wl_surface::WlSurface},
};
use subline_i18n::tr;
use subline_ipc::PowerHook;
use subline_power::{
    Effect, Event, KeyAction, KeyLogind, Knobs, LidAction, Lock, Policy, Screen, Sleep,
};
use subline_sysinfo::Charge;

use crate::{
    providers::{Consumer, SystemCommand, logind},
    state::Subline,
};

const BATTERY_CHECK: Duration = Duration::from_secs(10);

/// Battery levels warned about once each per discharge [%].
const BATTERY_WARNINGS: [u8; 2] = [15, 5];

/// Dimmed, the backlight goes to this share of where it was.
const DIM: f64 = 0.4;

pub struct Power {
    policy: Policy,
    knobs: Knobs,
    pub display_off: bool,
    /// Started: the greeter never is, and never locks.
    on: bool,
    /// The idle steps run by themselves (a real session, headless); in a window of another
    /// desktop only what is asked for happens.
    idle: bool,
    /// How far tests moved the policy's clock on.
    ahead: Duration,
    /// The timer for the next idle step, and when it fires.
    armed: Option<(Instant, RegistrationToken)>,
    last_input: Instant,
    /// The owner's last input, of any kind; `last_input` also restarts when the screen goes on
    /// or off.
    touched: Instant,
    pub inhibitors: HashSet<WlSurface>,
    inhibited: bool,
    /// When the idle steps were last let go: idle notifications count from then too.
    let_go: Instant,
    /// The portal's suspend inhibit, as last told to the policy.
    suspend_inhibited: bool,
    on_ac: Option<bool>,
    /// Said by a test.
    ac_told: Option<bool>,
    dimmed_from: Option<f64>,
    logind: Option<mpsc::Sender<logind::Command>>,
    /// What logind was told of the power key.
    key_logind: Option<KeyLogind>,
    /// Asked of logind, or of nobody headless.
    delay: bool,
    suspends: u32,
    /// The last of restart and power off asked for.
    pub system: Option<&'static str>,
    /// The logind session heard from.
    session: Option<String>,
    warned: Option<u8>,
    /// The power saver where no power-profiles-daemon keeps it.
    saving: bool,
    /// The saver was turned on by the low battery, and goes off with the charger.
    saver_auto: bool,
    /// The battery is below `power.saver_auto` on this discharge, turned on or not.
    saver_low: bool,
    /// The battery is below `power.critical_percent` and running down: told to the policy.
    empty: bool,
    /// When the screen, off, was last touched: a second touch soon after wakes it.
    pub tapped_off: Option<Instant>,
    /// The source of power (true on the battery) and its `power.profile_*` last followed, and
    /// whether power-profiles-daemon was there to be told.
    profile_told: Option<(bool, &'static str, bool)>,
    /// Nothing locks by itself until turned off or locked by name; for the session only.
    pub lock_hold: bool,
    /// The screen does not go off by itself, nor the machine to sleep, until turned off.
    pub keep_awake: bool,
    /// When each turns itself off, as `lock.hold_min` and `power.keep_awake_min` say.
    lock_hold_until: Option<Instant>,
    keep_awake_until: Option<Instant>,
}

impl Default for Power {
    fn default() -> Self {
        let now = Instant::now();
        Self {
            policy: Policy::new(now),
            // Until the settings are read (never, for the greeter): nothing by itself, no lock.
            knobs: Knobs {
                off_after: None,
                lock: false,
                lock_on_sleep: false,
                locked_off_after: None,
                suspend_battery: None,
                suspend_ac: None,
                lid: LidAction::Nothing,
                key: KeyAction::Off,
                ..Knobs::default()
            },
            display_off: false,
            on: false,
            idle: false,
            ahead: Duration::ZERO,
            armed: None,
            last_input: now,
            touched: now,
            inhibitors: HashSet::new(),
            inhibited: false,
            let_go: now,
            suspend_inhibited: false,
            on_ac: None,
            ac_told: None,
            dimmed_from: None,
            logind: None,
            key_logind: None,
            delay: false,
            suspends: 0,
            system: None,
            session: None,
            warned: None,
            saving: false,
            saver_auto: false,
            saver_low: false,
            empty: false,
            tapped_off: None,
            profile_told: None,
            lock_hold: false,
            keep_awake: false,
            lock_hold_until: None,
            keep_awake_until: None,
        }
    }
}

impl Power {
    /// How far tests moved the policy's clock on.
    pub fn ahead(&self) -> Duration {
        self.ahead
    }

    /// Neither dimmed nor off.
    pub fn screen_on(&self) -> bool {
        self.policy.screen == Screen::On && !self.display_off
    }
}

/// The knobs as the policy reads them; without `idle` nothing happens by itself but what is asked.
fn knobs(s: &subline_config::Settings, idle: bool) -> Knobs {
    let secs = |key| Duration::from_secs_f64(s.number(key).max(0.0));
    let some = |d: Duration| (!d.is_zero()).then_some(d);
    let minutes = |key| some(Duration::from_secs_f64(s.number(key).max(0.0) * 60.0));
    Knobs {
        dim_before: secs("display.dim_after"),
        off_after: minutes("display.idle_off_min").filter(|_| idle),
        lock: s.flag("lock.enabled"),
        lock_after_off: secs("lock.after_off"),
        lock_on_sleep: s.flag("lock.on_sleep"),
        locked_off_after: some(secs("lock.idle_off")).filter(|_| idle),
        suspend_battery: minutes("power.suspend_idle_min_battery").filter(|_| idle),
        suspend_ac: minutes("power.suspend_idle_min_ac").filter(|_| idle),
        lid: LidAction::of(s.choice("power.lid")).unwrap_or(LidAction::Suspend),
        key: KeyAction::of(s.choice("power.key")).unwrap_or(KeyAction::OffLock),
        empty: subline_power::EmptyAction::of(s.choice("power.critical_action"))
            .unwrap_or(subline_power::EmptyAction::Suspend),
    }
}

fn key_logind(s: &subline_config::Settings) -> KeyLogind {
    KeyLogind::of(s.choice("power.key_logind")).unwrap_or(KeyLogind::Auto)
}

impl Subline {
    /// `idle`: the idle steps run by themselves. `logind`: a real session's, whose signals and
    /// sleep come from logind (and whose battery is warned about).
    pub fn power_start(&mut self, idle: bool, logind: bool) {
        self.power.on = true;
        self.power.idle = idle;
        self.saver_battery();
        self.lock.auth = crate::lock::Authenticator::for_session(self.caps.simulated);
        if logind {
            let tx = crate::state::to_loop(&self.loop_handle, |state, signal| {
                state.power_logind(signal);
            });
            self.power.logind = Some(logind::start(tx, logind::Role::Session));
            self.providers_watch(Consumer::BatteryWarning, 1);
            let _ = self.loop_handle.insert_source(
                Timer::from_duration(BATTERY_CHECK),
                |_, _, state| {
                    state.power_battery_check();
                    TimeoutAction::ToDuration(BATTERY_CHECK)
                },
            );
        }
        self.power_settings();
    }

    /// The login screen's: nothing idles or locks, and the power key sleeps where the session's
    /// would lock. With `logind` the key is taken from logind as in the session, and the sleep is
    /// heard so the key that wakes the machine only wakes it.
    pub fn power_greeter(&mut self, logind: bool) {
        let k = knobs(&self.settings, false);
        let key = match k.key {
            KeyAction::OffLock | KeyAction::Suspend => KeyAction::Suspend,
            KeyAction::Off => KeyAction::Off,
        };
        self.power.knobs = Knobs {
            lock: false,
            key,
            ..k
        };
        if logind {
            let tx = crate::state::to_loop(&self.loop_handle, |state, signal| {
                state.power_logind(signal);
            });
            self.power.logind = Some(logind::start(tx, logind::Role::Greeter));
            let key = key_logind(&self.settings);
            self.power.key_logind = Some(key);
            self.power_logind_do(logind::Command::PowerKey(key));
        }
    }

    /// The knobs read again.
    pub fn power_settings(&mut self) {
        if !self.power.on {
            return;
        }
        self.power.knobs = knobs(&self.settings, self.power.idle);
        if self.power.lock_hold {
            self.power.knobs.lock = false;
        }
        let key = key_logind(&self.settings);
        if self.power.logind.is_some() && self.power.key_logind != Some(key) {
            self.power.key_logind = Some(key);
            self.power_logind_do(logind::Command::PowerKey(key));
        }
        let fx = self.power.policy.knobs_changed(&self.power.knobs);
        self.power_do(fx);
        self.power_event(Event::Tick);
    }

    pub fn lock_hold_set(&mut self, on: bool) {
        if self.power.lock_hold == on || (on && self.lock.locked()) {
            return;
        }
        tracing::info!(on, "lock held off");
        self.power.lock_hold = on;
        self.power.lock_hold_until = self.toggle_timer(on, "lock.hold_min");
        self.power_settings();
        self.request_redraw();
    }

    pub fn keep_awake_set(&mut self, on: bool) {
        if self.power.keep_awake == on {
            return;
        }
        tracing::info!(on, "kept awake");
        self.power.keep_awake = on;
        self.power.keep_awake_until = self.toggle_timer(on, "power.keep_awake_min");
        self.power_event(Event::Tick);
        self.request_redraw();
    }

    /// A toggle turned on ends itself after the minutes `knob` says, none for until turned off.
    fn toggle_timer(&mut self, on: bool, knob: &str) -> Option<Instant> {
        let minutes = self.settings.number(knob);
        if !on || minutes <= 0.0 {
            return None;
        }
        let after = Duration::from_secs_f64(minutes * 60.0);
        let _ = self
            .loop_handle
            .insert_source(Timer::from_duration(after), |_, _, state| {
                state.power_event(Event::Tick);
                TimeoutAction::Drop
            });
        Some(self.power_now() + after)
    }

    /// The policy's clock: now, and as far on as tests moved it.
    pub fn power_now(&self) -> Instant {
        Instant::now() + self.power.ahead
    }

    /// What the policy hears from outside the input: inhibitors, the charger. Told before
    /// each event, which then does what is due.
    fn power_sync(&mut self) {
        let now = self.power_now();
        let inhibited = self.power_inhibited();
        if inhibited != self.power.inhibited {
            if !inhibited {
                self.power.let_go = Instant::now();
            }
            self.power.inhibited = inhibited;
            self.power
                .policy
                .handle(now, Event::IdleInhibit(inhibited), &self.power.knobs);
        }
        // A sleeping machine cannot ring: idle sleep waits while a timer runs.
        let suspend = self.portal.inhibits.suspend()
            || self.power.keep_awake
            || self.countdowns.model.running();
        if suspend != self.power.suspend_inhibited {
            self.power.suspend_inhibited = suspend;
            self.power
                .policy
                .handle(now, Event::SuspendInhibit(suspend), &self.power.knobs);
        }
        let ac = self
            .power
            .ac_told
            .unwrap_or_else(|| self.providers.battery.is_none_or(|b| b.on_ac()));
        if self.power.on_ac != Some(ac) {
            self.power.on_ac = Some(ac);
            self.power
                .policy
                .handle(now, Event::Ac(ac), &self.power.knobs);
        }
    }

    /// What holds the idle steps off changed: the policy hears once this dispatch is over.
    pub fn power_look_again(&self) {
        self.loop_handle
            .insert_idle(|state| state.power_event(Event::Tick));
    }

    pub fn power_event(&mut self, event: Event) {
        let now = self.power_now();
        if self.power.lock_hold_until.is_some_and(|u| now >= u) {
            self.lock_hold_set(false);
        }
        if self.power.keep_awake_until.is_some_and(|u| now >= u) {
            self.keep_awake_set(false);
        }
        if matches!(event, Event::Lock | Event::SessionLock)
            && self.power.lock_hold
            && self.settings.flag("lock.hold_ends_on_lock")
        {
            self.lock_hold_set(false);
        }
        self.power_sync();
        let now = self.power_now();
        let fx = self.power.policy.handle(now, event, &self.power.knobs);
        if fx
            .iter()
            .any(|e| matches!(e, Effect::Lock | Effect::Suspend))
            && self.providers.torch_on
        {
            self.providers.set_torch(false);
        }
        if fx
            .iter()
            .any(|e| matches!(e, Effect::Lock | Effect::Suspend | Effect::PowerOff))
        {
            let idle_s = self.power.policy.idle_for(now).as_secs();
            tracing::info!(?event, idle_s, ac = ?self.power.on_ac, ?fx, "power");
        } else if !fx.is_empty() {
            tracing::debug!(?event, ?fx, "power");
        }
        self.power_do(fx);
        self.power_arm();
        self.brightness_claim_sync();
        if event == Event::PrepareForSleep(false) {
            self.countdowns_again();
        }
    }

    fn power_do(&mut self, fx: Vec<Effect>) {
        for effect in fx {
            match effect {
                Effect::Dim => {
                    if let Some(b) = self.providers.brightness() {
                        self.power.dimmed_from = Some(b);
                        self.providers
                            .set_brightness((b * DIM).max(subline_power::DIMMEST.min(b)));
                        self.request_redraw();
                    }
                }
                Effect::Undim => {
                    if let Some(b) = self.power.dimmed_from.take() {
                        self.providers.set_brightness(b);
                        self.request_redraw();
                    }
                }
                Effect::ScreenOff => self.set_display(false),
                Effect::ScreenOn => self.set_display(true),
                Effect::Lock => self.lock_start(),
                Effect::Unlock => self.lock_let_go(),
                Effect::LockedHint(locked) => {
                    self.portal_locked(locked);
                    self.power_logind_do(logind::Command::LockedHint(locked));
                }
                Effect::TakeDelay => {
                    self.power.delay = true;
                    self.power_logind_do(logind::Command::TakeDelay);
                }
                Effect::ReleaseDelay => {
                    self.power.delay = false;
                    self.power_logind_do(logind::Command::ReleaseDelay);
                }
                Effect::PowerOff => {
                    self.session_save_now();
                    self.cc_system(SystemCommand::PowerOff);
                }
                Effect::Suspend => {
                    self.power.suspends += 1;
                    if self.power.logind.is_some() {
                        self.power_logind_do(logind::Command::Suspend);
                    } else {
                        tracing::info!("suspend asked for; no logind here, so it does not sleep");
                    }
                }
                // The displays' plan holds the panel off under the lid already (`outputs_plugged`).
                Effect::PanelOff | Effect::PanelOn => {}
            }
        }
    }

    fn power_logind_do(&self, command: logind::Command) {
        if let Some(tx) = &self.power.logind {
            let _ = tx.send(command);
        }
    }

    fn power_logind(&mut self, signal: logind::Signal) {
        if let logind::Signal::SuspendFailed(why) = &signal {
            self.notes_warn(&tr!("control-power"), &tr!("power-suspend-failed"), why);
        }
        self.power_event(match signal {
            logind::Signal::PrepareForSleep(going) => Event::PrepareForSleep(going),
            logind::Signal::PrepareForShutdown(going) => {
                self.session_ending(going);
                self.power_logind_do(logind::Command::ShutdownDelay(!going));
                return;
            }
            logind::Signal::SuspendFailed(_) => Event::SuspendFailed,
            logind::Signal::Lock => Event::SessionLock,
            logind::Signal::Unlock => Event::SessionUnlock,
            logind::Signal::Session(id) => {
                self.power.session = id;
                return;
            }
        });
    }

    /// A timer for the next idle step. One already set for sooner stays: when it fires it sees
    /// what is due then.
    fn power_arm(&mut self) {
        let Some(due) = self.power.policy.next_due(&self.power.knobs) else {
            return;
        };
        let at = due
            .checked_sub(self.power.ahead)
            .unwrap_or_else(Instant::now)
            .max(Instant::now());
        if self.power.armed.is_some_and(|(armed, _)| armed <= at) {
            return;
        }
        if let Some((_, token)) = self.power.armed.take() {
            self.loop_handle.remove(token);
        }
        let token = self
            .loop_handle
            .insert_source(Timer::from_deadline(at), |_, _, state| {
                state.power.armed = None;
                state.power_event(Event::Tick);
                TimeoutAction::Drop
            });
        self.power.armed = token.ok().map(|t| (at, t));
    }

    /// The headless hooks: the clock, logind, the charger and the own lock.
    pub fn power_hook(&mut self, hook: PowerHook) {
        match hook {
            PowerHook::Advance { ms } => {
                self.power.ahead += Duration::from_millis(ms);
                self.power_event(Event::Tick);
                self.countdowns_again();
                self.lock_panel_idle();
            }
            PowerHook::PrepareForSleep(going) => self.power_event(Event::PrepareForSleep(going)),
            PowerHook::PrepareForShutdown(going) => self.session_ending(going),
            PowerHook::SessionLock => self.power_event(Event::SessionLock),
            PowerHook::SessionUnlock => self.power_event(Event::SessionUnlock),
            PowerHook::Ac(on) => {
                self.power.ac_told = Some(on);
                self.power_event(Event::Tick);
            }
            PowerHook::Unlock => {
                if self.lock.holder() != Some(crate::lock::Holder::Client) {
                    self.lock_let_go();
                }
            }
            PowerHook::Break => self.lock_break(),
        }
    }

    pub fn power_state(&self) -> subline_ipc::PowerState {
        let p = &self.power.policy;
        let crate::lock::LockState {
            holder,
            unlock,
            typed,
            tries,
            style,
            texts,
        } = self.lock_state();
        subline_ipc::PowerState {
            screen: match p.screen {
                Screen::On => "on",
                Screen::Dim => "dim",
                Screen::Off => "off",
            }
            .into(),
            lock: match p.lock {
                Lock::Unlocked => "unlocked",
                Lock::Locking => "locking",
                Lock::Locked => "locked",
            }
            .into(),
            sleep: match p.sleep {
                Sleep::Awake => "awake",
                Sleep::Preparing => "preparing",
                Sleep::Asleep => "asleep",
            }
            .into(),
            holder,
            unlock,
            typed,
            tries,
            style,
            texts,
            lock_shown: self.lock_presence(),
            sleep_delay: self.power.delay,
            suspends: self.power.suspends,
            system: self.power.system.map(str::to_owned),
            session: self.power.session.clone(),
            inhibitors: self.portal.inhibits.names(),
            lock_hold: self.power.lock_hold,
            keep_awake: self.power.keep_awake,
        }
    }

    fn power_battery_check(&mut self) {
        let Some(battery) = self.providers.battery else {
            return;
        };
        let level = battery.percent.round() as u8;
        if battery.charge != Charge::Discharging {
            self.power.warned = None;
            return;
        }
        let due = BATTERY_WARNINGS.into_iter().filter(|w| level <= *w).min();
        if let Some(w) = due.filter(|w| self.power.warned.is_none_or(|warned| *w < warned)) {
            self.power.warned = Some(w);
            let summary = tr!("power-battery-left", level = level);
            let body = if w <= 5 {
                tr!("power-charge-now")
            } else {
                tr!("power-charge")
            };
            if w <= 5 {
                self.notes_alarm(
                    &tr!("power-battery"),
                    &summary,
                    &body,
                    Some("battery-caution-symbolic".into()),
                );
            } else {
                self.notes_post(
                    &tr!("power-battery"),
                    &summary,
                    &body,
                    Some("battery-caution-symbolic".into()),
                );
            }
        }
    }

    /// The power saver: power-profiles-daemon's power-saver profile where it runs, so its other
    /// clients agree, else the shell's own.
    pub fn saving(&self) -> bool {
        self.providers.power.saver.unwrap_or(self.power.saving)
    }

    /// From the tile: the low battery no longer owns it.
    pub fn saver_toggle(&mut self) {
        self.power.saver_auto = false;
        self.saver_set(!self.saving());
    }

    /// A power mode picked by hand in control center: as the saver's tile, the low battery no
    /// longer owns the saver, and the shell's own saving follows the profile.
    pub fn profile_pick(&mut self, profile: &'static str) {
        let saving = profile == "power-saver";
        self.power.saver_auto = false;
        self.power.saving = saving;
        self.providers.power.saver = Some(saving);
        self.providers.power.profile = Some(profile.to_owned());
        self.providers.send(SystemCommand::PowerProfile(profile));
        self.saver_follow();
    }

    fn saver_set(&mut self, on: bool) {
        self.power.saving = on;
        if self.providers.power.saver.is_some() {
            self.providers.power.saver = Some(on);
            self.providers.send(SystemCommand::PowerSaver(on));
        }
        self.saver_follow();
    }

    /// The knobs the saver covers read as it is now.
    pub fn saver_follow(&mut self) {
        let on = self.saving();
        if self.settings.saving() != on {
            tracing::info!(on, "power saver");
            self.settings.set_saving(on);
            self.settings_apply();
        }
    }

    /// The power mode picked for the source of power (`power.profile_ac`, `power.profile_battery`)
    /// is set when the source changes, at the first reading of it (and of power-profiles-daemon,
    /// which may be read later), and when the pick changes. What is set by hand in between stays
    /// until then.
    pub fn profile_follow(&mut self) {
        let Some(battery) = self.providers.battery.filter(|_| self.power.on) else {
            return;
        };
        let on_battery = battery.charge == Charge::Discharging;
        let pick = self.settings.choice(if on_battery {
            "power.profile_battery"
        } else {
            "power.profile_ac"
        });
        let daemon = self.providers.power.saver.is_some();
        if self.power.profile_told == Some((on_battery, pick, daemon)) {
            return;
        }
        self.power.profile_told = Some((on_battery, pick, daemon));
        if pick == "keep" {
            return;
        }
        tracing::info!(on_battery, pick, "power mode for the source of power");
        let saving = pick == "power-saver";
        self.power.saver_auto = false;
        self.power.saving = saving;
        if daemon {
            self.providers.power.saver = Some(saving);
            self.providers.send(SystemCommand::PowerProfile(pick));
        }
        self.saver_follow();
    }

    /// Below `power.critical_percent` while discharging: the arrangement is saved, the person is
    /// told, and the policy does `power.critical_action` half a minute on unless the charger comes.
    fn battery_empty_follow(&mut self) {
        let Some(battery) = self.providers.battery.filter(|_| self.power.on) else {
            return;
        };
        let limit = self.settings.number("power.critical_percent") * 100.0;
        let empty =
            limit > 0.0 && battery.charge == Charge::Discharging && battery.percent <= limit;
        if std::mem::replace(&mut self.power.empty, empty) == empty {
            return;
        }
        if empty {
            self.session_save_now();
            let body = match knobs(&self.settings, false).empty {
                subline_power::EmptyAction::Suspend => tr!("power-empty-suspend"),
                subline_power::EmptyAction::PowerOff => tr!("power-empty-poweroff"),
                subline_power::EmptyAction::Nothing => tr!("power-charge-now"),
            };
            self.notes_alarm(
                &tr!("power-battery"),
                &tr!("power-battery-left", level = battery.percent.round() as u8),
                &body,
                Some("battery-caution-symbolic".into()),
            );
        }
        self.power_event(Event::BatteryEmpty(empty));
    }

    /// Below `power.saver_auto` while discharging the saver goes on, once a discharge; the
    /// charger takes back only what that turned on.
    pub fn saver_battery(&mut self) {
        self.profile_follow();
        self.battery_empty_follow();
        let Some(battery) = self.providers.battery.filter(|_| self.power.on) else {
            return;
        };
        if battery.charge != Charge::Discharging {
            self.power.saver_low = false;
            if std::mem::take(&mut self.power.saver_auto) && self.saving() {
                self.saver_set(false);
            }
            return;
        }
        let limit = self.settings.number("power.saver_auto") * 100.0;
        if limit <= 0.0 || battery.percent > limit || self.power.saver_low {
            return;
        }
        self.power.saver_low = true;
        if !self.saving() {
            self.power.saver_auto = true;
            self.saver_set(true);
            let level = battery.percent.round() as u8;
            self.notes_post(
                &tr!("power-battery"),
                &tr!("power-saver-on"),
                &tr!("power-battery-left", level = level),
                Some("power-profile-power-saver-symbolic".into()),
            );
        }
    }

    /// Whether what the shell shows can be seen: the displays on, and not locked.
    pub fn shell_seen(&self) -> bool {
        !self.power.display_off && !self.lock.locked()
    }

    /// A dimmed backlight goes back before the session does: the next one would take the dim
    /// for the brightness chosen.
    pub fn power_undim(&mut self) {
        if let Some(b) = self.power.dimmed_from.take() {
            self.providers.set_brightness(b);
        }
    }

    /// The policy's screen, carried out.
    pub fn set_display(&mut self, on: bool) {
        if self.power.display_off == !on {
            return;
        }
        tracing::info!(on, "display");
        self.power.display_off = !on;
        self.power.last_input = Instant::now();
        if !on {
            self.dnd_cancel();
            self.captures_fail_all();
            self.lock_dark();
        }
        // A screen off draws no frame to stop the panel's readings from.
        self.pages_watch(Instant::now());
        self.rotation_sensor_follow();
        self.request_redraw();
    }

    /// The person is there: a press, a touch, the pointer moving.
    pub fn power_input(&mut self) {
        self.power.last_input = Instant::now();
        self.power_touched();
        self.power_event(Event::Input);
    }

    /// Something came from the person that keeps nothing awake by itself (a lift, a release).
    pub fn power_touched(&mut self) {
        self.power.touched = Instant::now();
        self.idle_activity();
    }

    pub fn untouched_for(&self) -> Duration {
        self.power.touched.elapsed()
    }

    pub fn power_idle_for(&self) -> Duration {
        self.power.last_input.elapsed()
    }

    /// Since the last input or, if later, since the idle steps were let go; None while held off.
    pub fn power_quiet_for(&mut self) -> Option<Duration> {
        self.power_sync();
        (!self.power.inhibited).then(|| self.power.last_input.max(self.power.let_go).elapsed())
    }

    /// A window, an app through the portal or keep awake keeps the screen from going idle,
    /// except behind the lock.
    pub fn power_inhibited(&mut self) -> bool {
        self.power.inhibitors.retain(|s| s.is_alive());
        // Behind the lock no window is seen to keep the screen on, and the portal's idle
        // inhibit, which apps take for the same video, holds as little.
        (!self.power.inhibitors.is_empty() || self.portal.inhibits.idle() || self.power.keep_awake)
            && !self.lock.locked()
    }
}
