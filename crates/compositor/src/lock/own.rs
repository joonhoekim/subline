//! The shell's own lock screen: what it shows gathered from the shell and drawn in the style
//! asked for; fingers, keys and the on-screen keyboard work its unlock panel. A pull from the
//! bottom edge brings up the on-screen keyboard over a lock client's surface too.

use std::time::{Duration, Instant};

use smithay::{
    input::keyboard::{Keysym, ModifiersState},
    output::Output,
    reexports::calloop::{
        channel,
        timer::{TimeoutAction, Timer},
    },
    utils::{Logical, Rectangle},
};
use subline_calendar::{NaiveDate, NaiveTime};
use subline_gesture::TouchEvent;
use subline_i18n::tr;
use subline_osk_layout::code;
use subline_sysinfo::Charge;

use super::{
    Holder, Phase,
    auth::{Feedback, Layout},
    draw,
    model::{Event, Facts, Panel, Playing, model},
    notes,
    unlock::{Pulled, Stage},
};
use crate::{
    languages::{Press, accent},
    render::ShellElement,
    state::Subline,
    surfaces::Here,
};

/// The bottom edge's pull, apart from the touchscreen's slots.
const EDGE_SLOT: u32 = u32::MAX - 1;
/// How far a pull goes without the keyboard to follow, as a share of the display's height.
const TRAVEL: f64 = 0.3;

/// The person's name as the account gives it (its GECOS name, else the login).
fn person() -> String {
    static NAME: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    NAME.get_or_init(|| {
        // Safety: getpwuid_r writes only into the buffers given; the strings are read before
        // they go.
        unsafe {
            let mut pw = std::mem::zeroed::<libc::passwd>();
            let mut buf = vec![0 as libc::c_char; 4096];
            let mut out = std::ptr::null_mut();
            if libc::getpwuid_r(
                libc::getuid(),
                &mut pw,
                buf.as_mut_ptr(),
                buf.len(),
                &mut out,
            ) != 0
                || out.is_null()
            {
                return String::new();
            }
            let text = |p: *const libc::c_char| {
                if p.is_null() {
                    String::new()
                } else {
                    std::ffi::CStr::from_ptr(p).to_string_lossy().into_owned()
                }
            };
            let gecos = text(pw.pw_gecos);
            let name = gecos.split(',').next().unwrap_or("").trim().to_owned();
            if name.is_empty() {
                text(pw.pw_name)
            } else {
                name
            }
        }
    })
    .clone()
}

impl Subline {
    /// What the lock screen shows, gathered now. Notification titles only for the style that
    /// shows them, and only when `lock.notification_summary` asks for them; what plays only for it.
    /// What events and the song are called only while `lock.titles` is on.
    fn lock_facts(&self, panel: &Panel) -> Facts {
        let now = crate::time::now();
        let notes_style = self.lock.style.notes();
        let battery = self
            .providers
            .battery
            .map(|b| (b.percent, b.charge != Charge::Discharging));
        let facts = Facts {
            hour: now.hour,
            minute: now.minute,
            weekday: now.weekday,
            day: now.day,
            month: now.month,
            battery,
            user: person(),
            ..Facts::default()
        };
        if panel.reveal >= 1.0 {
            return facts;
        }
        let mut events = Vec::new();
        if let Some(day) = NaiveDate::from_ymd_opt(now.year, now.month, now.day) {
            let minutes = |t: NaiveTime| {
                t.signed_duration_since(NaiveTime::MIN)
                    .num_minutes()
                    .clamp(0, 1440) as u32
            };
            let agenda = &self.providers.calendar;
            for o in agenda.on(day) {
                let start = if o.start.date() < day {
                    0
                } else {
                    minutes(o.start.time())
                };
                let end = if o.end.date() > day {
                    1440
                } else {
                    minutes(o.end.time())
                };
                events.push(Event {
                    start,
                    end,
                    all_day: o.all_day,
                    title: o.title.clone(),
                    color: agenda.color(o),
                });
            }
        }
        let titles = notes_style && self.settings.flag("lock.notification_summary");
        let media = self
            .providers
            .active_player()
            .filter(|_| notes_style)
            .filter(|p| !p.title.is_empty())
            .map(|p| Playing {
                title: p.title.clone(),
                artist: p.artist.clone(),
                position: (p.position(self.frame).max(0) / 1_000_000) as u64,
                length: p.length.filter(|l| *l > 0).map(|l| (l / 1_000_000) as u64),
                playing: p.playing(),
            });
        let facts = Facts {
            wifi: crate::status::wifi(&self.providers.network),
            events,
            notes: self.notes.per_app(self.lock.since, self.frame, titles),
            media,
            ..facts
        };
        if self.settings.flag("lock.titles") {
            facts
        } else {
            facts.untitled()
        }
    }

    /// The panel's state as the style draws it.
    pub(super) fn lock_panel(&self) -> Panel {
        let (frame, unlock) = (self.frame, &self.lock.unlock);
        Panel {
            reveal: unlock.reveal(frame),
            typed: unlock.typed(),
            shake: unlock.shake(frame),
            feedback: if let Some(seconds) = unlock.waiting(frame) {
                Feedback::Busy(tr!("lock-wait", seconds = seconds))
            } else {
                match unlock.stage {
                    Stage::Checking { .. } => Feedback::Busy(tr!("lock-checking")),
                    Stage::Wrong { .. } => Feedback::Error(tr!("lock-wrong-password")),
                    Stage::Locked | Stage::Typing | Stage::Waiting { .. } => Feedback::Ready,
                }
            },
            keys_top: self.osk_top().filter(|_| self.lock_keys_follow()),
            layout: self.languages.layout_mark(),
        }
    }

    /// The own lock with the unlock panel as `panel`, at `alpha`.
    pub(super) fn lock_own_elements<R>(
        &mut self,
        output: &Output,
        view: Rectangle<i32, Logical>,
        renderer: &mut R,
        scale: f64,
        mut panel: Panel,
        alpha: f32,
    ) -> Vec<ShellElement<R>>
    where
        R: crate::bake::Bake,
    {
        if self.displays.index(output) != self.osk_shown() {
            panel.keys_top = None;
        }
        let m = model(&self.lock_facts(&panel), panel);
        // The next minute's clock, a count down's next step or a player's next second: one timer
        // at a time.
        let now = self.frame;
        let next = match (
            self.lock.unlock.waiting(self.frame),
            m.media.as_ref().is_some_and(|p| p.playing),
        ) {
            (Some(_), _) => now + Duration::from_millis(250),
            (None, true) => now + Duration::from_secs(1),
            (None, false) => now + Duration::from_secs(60 - crate::time::now().second as u64),
        };
        if self.lock.wake.is_none_or(|at| at <= now || next < at) {
            self.lock.wake = Some(next);
            self.wake_at(next);
        }
        let mut items = self.lock.style.layout(&m, view);
        self.lock.texts = draw::texts(&items);
        if self.lock_power_menu_on() {
            let mut menu = super::power::items(&self.lock.power, view, self.frame, 1.0);
            menu.append(&mut items);
            items = menu;
        }
        if let Some(button) = self.lock_turn_button(view) {
            let mut turn = super::power::turn_items(button, self.lock_turn(), 1.0);
            turn.append(&mut items);
            items = turn;
        }
        let items = items
            .into_iter()
            .map(|(item, a)| (item, a * alpha))
            .collect();
        let blur = self.settings.flag("lock.blur");
        let Subline {
            paint,
            icons,
            lock,
            displays,
            settings,
            loop_handle,
            ..
        } = self;
        let desk = displays
            .list
            .iter_mut()
            .find(|d| d.output == *output)
            .map(|d| &mut d.desk.wallpaper);
        let mut wallpaper = desk.map(|w| {
            move |renderer: &mut R, rect: Rectangle<i32, Logical>, alpha: f32| {
                w.element(renderer, settings, loop_handle, rect, scale, alpha)
            }
        });
        let mut none = |_: &mut R, _: Rectangle<i32, Logical>, _: f32| None;
        let wallpaper: &mut draw::Wallpaper<'_, R> = match wallpaper.as_mut() {
            Some(w) => w,
            None => &mut none,
        };
        let mut tools = draw::Tools {
            paint,
            icons,
            solids: &mut lock.solids,
            wallpaper,
            blur,
        };
        draw::elements(items, &mut tools, renderer, scale)
    }

    /// The display at hand's lock: from the bottom of its view to the keyboard's top, or a share
    /// of its height.
    fn lock_travel(&self, view: Rectangle<i32, Logical>) -> f64 {
        let bottom = (view.loc.y + view.size.h) as f64;
        match self.osk_top().filter(|_| self.lock_keys_follow()) {
            Some(top) if (top as f64) < bottom => bottom - top as f64,
            _ => view.size.h as f64 * TRAVEL,
        }
    }

    /// Whether the on-screen keyboard comes up with the unlock panel: over a lock client where
    /// the shell has a keyboard (`shell.osk`), over the own lock unless a physical keyboard types
    /// instead, or once the panel is tapped for it. The own lock has no other keyboard to be
    /// typed into: it does not follow `shell.osk`.
    pub fn lock_keys_follow(&self) -> bool {
        match self.lock.holder() {
            Some(Holder::Client) => self.settings.flag("shell.osk"),
            Some(Holder::Own | Holder::Waiting | Holder::StandingIn | Holder::Broken) | None => {
                self.lock.keys_called || self.osk_auto() || !self.input.keyboard_attached
            }
        }
    }

    /// The own lock takes what is typed now.
    pub fn lock_typing(&self) -> bool {
        self.lock.own() && self.lock.unlock.is_open()
    }

    /// Whether the keyboard is wanted up for the lock: its panel is up.
    pub fn lock_wants_keys(&self) -> bool {
        self.lock.unlock.is_open()
            && self.lock_keys_follow()
            && matches!(
                self.lock.holder(),
                Some(Holder::Own | Holder::StandingIn | Holder::Client)
            )
    }

    /// A finger on the lock, not on the keyboard.
    pub fn lock_touch(&mut self, here: Option<&Here>, t_us: u64, event: TouchEvent) {
        match self.lock.holder() {
            Some(Holder::Client) => self.forward_touch(t_us, event),
            Some(Holder::Own | Holder::StandingIn) => {
                if let Some(here) = here {
                    let done = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        self.lock_own_touch(here, t_us, event)
                    }));
                    if done.is_err() {
                        self.lock_broke("a touch");
                    }
                }
            }
            Some(Holder::Waiting | Holder::Broken) | None => {}
        }
    }

    fn lock_own_touch(&mut self, here: &Here, t_us: u64, event: TouchEvent) {
        self.lock_panel_touched();
        if self.lock_corner_touch(here, event) {
            return;
        }
        let now = Instant::now();
        let (window, omega, threshold) = (
            self.recognizer.config.velocity_window_us,
            self.recognizer.config.spring_omega,
            here.mm(self.recognizer.config.move_threshold_mm),
        );
        match event {
            TouchEvent::Down { slot, x, y } => {
                if self.lock.unlock.dragging() {
                    return;
                }
                let at = here.at(x, y);
                self.lock.down_at = Some(at);
                let travel = self.lock_travel(here.viewport);
                self.lock.unlock.grab(slot, at.y, travel, now, window, t_us);
            }
            TouchEvent::Motion { slot, x, y } => {
                let pulled = self
                    .lock
                    .unlock
                    .drag_to(slot, here.at(x, y).y, threshold, t_us);
                self.lock_pulled(pulled);
            }
            TouchEvent::Up { slot } => {
                let pulled =
                    self.lock
                        .unlock
                        .release(slot, now, &self.recognizer.config, here.mm(1.0));
                if pulled == Pulled::Tapped && !self.lock.unlock.is_open() {
                    if !self.lock_media_tap(here.viewport) {
                        self.lock_open();
                    }
                } else if pulled == Pulled::Tapped {
                    let keys = self
                        .osk_top()
                        .filter(|_| here.osk && self.lock_keys_follow());
                    let layout = Layout::new(here.viewport, keys)
                        .unlocking(self.lock.unlock.reveal(self.frame));
                    let on = |rect: Rectangle<i32, Logical>| {
                        self.lock.style.shared_panel()
                            && self
                                .lock
                                .down_at
                                .is_some_and(|at| rect.to_f64().contains(at))
                    };
                    if on(layout.button) {
                        self.lock_submit();
                    } else if self.languages.has_layouts() && on(layout.layout_mark()) {
                        self.languages_next_layout();
                    } else {
                        self.lock.keys_called = true;
                        self.osk_wake();
                    }
                } else {
                    self.lock_pulled(pulled);
                }
            }
            TouchEvent::Cancel => {
                self.lock.unlock.cancel(now, omega);
                self.osk_let_go(0.0);
            }
            TouchEvent::Frame => {}
        }
        self.request_redraw();
    }

    /// A tap on a player's control in a style that shows it: the player told, the lock left as
    /// it is.
    fn lock_media_tap(&mut self, view: Rectangle<i32, Logical>) -> bool {
        let Some(at) = self.lock.down_at.take() else {
            return false;
        };
        if !self.lock.style.notes() {
            return false;
        }
        let panel = self.lock_panel();
        let m = model(&self.lock_facts(&panel), panel);
        let hit = notes::media_hits(&m, view)
            .into_iter()
            .find(|(r, _)| r.to_f64().contains(at))
            .map(|(_, c)| c);
        let Some(command) = hit else { return false };
        self.providers.media_command(command);
        true
    }

    /// The panel, and the keyboard with it, where the finger left it.
    fn lock_pulled(&mut self, pulled: Pulled) {
        match pulled {
            Pulled::To(value) => {
                if self.lock_keys_follow() {
                    self.osk.recall();
                    self.osk_follow(value);
                }
            }
            Pulled::Released { open, velocity } => {
                if !open {
                    self.lock_untype();
                    self.lock.unlock.clear();
                    self.lock.keys_called = false;
                }
                self.lock_client_keys(open);
                self.osk_let_go(velocity);
            }
            Pulled::Tapped | Pulled::Nothing => {}
        }
    }

    /// Over a lock client the keyboard stays up once pulled, as if called up by hand.
    fn lock_client_keys(&mut self, open: bool) {
        if self.lock.holds(Holder::Client) {
            self.osk.keep(open);
        }
    }

    /// The bottom edge pulled while locked: the panel follows, over a client only the keyboard.
    pub fn lock_edge(&mut self, t_us: u64, progress: Option<f64>, end: bool) {
        if !matches!(
            self.lock.holder(),
            Some(Holder::Own | Holder::StandingIn | Holder::Client)
        ) {
            return;
        }
        let Some(view) = self.viewport() else { return };
        self.lock_panel_touched();
        let bottom = (view.loc.y + view.size.h) as f64;
        let now = Instant::now();
        let config = &self.recognizer.config;
        let window = config.velocity_window_us;
        if end {
            let px_per_mm = self.mm(1.0);
            let pulled =
                self.lock
                    .unlock
                    .release(EDGE_SLOT, now, &self.recognizer.config, px_per_mm);
            if pulled == Pulled::Tapped {
                self.lock_open();
            } else {
                self.lock_pulled(pulled);
            }
        } else if let Some(progress) = progress {
            let y = bottom - progress * view.size.h as f64;
            if !self.lock.unlock.dragging() {
                let travel = self.lock_travel(view);
                self.lock
                    .unlock
                    .grab(EDGE_SLOT, bottom, travel, now, window, t_us);
            }
            let pulled = self.lock.unlock.drag_to(EDGE_SLOT, y, 0.5, t_us);
            self.lock_pulled(pulled);
        }
        self.request_redraw();
    }

    /// Up: the panel, the keyboard if it follows.
    fn lock_open(&mut self) {
        let omega = self.recognizer.config.spring_omega;
        self.lock.unlock.aim(true, Instant::now(), omega);
        self.osk.recall();
        self.lock_client_keys(true);
        self.osk_aim();
        self.request_redraw();
    }

    /// What was begun of a password goes with what was typed of it. Before the lock does: an
    /// accent waiting is not the app's behind it.
    pub(super) fn lock_untype(&mut self) {
        self.typed_into_over();
    }

    fn lock_close(&mut self) {
        self.lock_untype();
        let omega = self.recognizer.config.spring_omega;
        self.lock.unlock.aim(false, Instant::now(), omega);
        self.lock_client_keys(false);
        self.osk_aim();
        self.request_redraw();
    }

    /// A key pressed while the own lock holds: never the app's. Any key brings the panel up.
    pub fn lock_key(&mut self, evdev: u32, mods: &ModifiersState, sym: Keysym) {
        if !self.lock.own() {
            return;
        }
        let done = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            self.lock_own_key(evdev, mods, sym)
        }));
        if done.is_err() {
            self.lock_broke("a key");
        }
    }

    fn lock_own_key(&mut self, evdev: u32, mods: &ModifiersState, sym: Keysym) {
        self.lock_panel_touched();
        // The first key of a password brings the panel up, an accent's too.
        if accent::begins(sym) && !self.lock.unlock.is_open() {
            self.lock_open();
        }
        if self.compose(&Press::of_key(evdev, mods, sym)) {
            return self.request_redraw();
        }
        match evdev {
            code::ESC => return self.lock_close(),
            code::ENTER => return self.lock_submit(),
            code::BACKSPACE => self.lock.unlock.backspace(),
            _ if mods.ctrl || mods.alt || mods.logo => {}
            _ => {
                if let Some(c) = sym.key_char().filter(|c| !c.is_control()) {
                    let mut buf = [0u8; 4];
                    self.lock.unlock.type_text(c.encode_utf8(&mut buf));
                    buf.fill(0);
                }
            }
        }
        if !self.lock.unlock.is_open() {
            self.lock_open();
        }
        self.request_redraw();
    }

    /// Text the on-screen keyboard typed.
    pub fn lock_type(&mut self, text: &str) {
        self.lock_panel_touched();
        if self.lock.unlock.type_text(text) {
            self.request_redraw();
        }
    }

    /// Enter: the password goes to be checked, never the compositor thread.
    fn lock_submit(&mut self) {
        let Some(secret) = self.lock.unlock.submit() else {
            return;
        };
        let since = self.lock.since;
        let answers = self.lock_answers();
        // Each check answers once on its own channel, tagged with its lock; one that closes
        // unanswered (its thread not made, or dead) is a wrong password.
        let (tx, rx) = channel::channel();
        let mut answered = false;
        let inserted = self.loop_handle.insert_source(rx, move |event, _, _| {
            let ok = match event {
                channel::Event::Msg(ok) => ok,
                channel::Event::Closed if !answered => false,
                channel::Event::Closed => return,
            };
            answered = true;
            let _ = answers.send((since, ok));
        });
        if let Err(err) = inserted {
            tracing::warn!(err = %err.error, "lock: a channel the loop did not take");
            self.lock_checked(since, false);
            return;
        }
        self.lock.auth.check(secret, tx);
        self.request_redraw();
    }

    /// Where the checks' answers come back to.
    fn lock_answers(&mut self) -> channel::Sender<(Instant, bool)> {
        if let Some(tx) = &self.lock.answers {
            return tx.clone();
        }
        let tx = crate::state::to_loop(&self.loop_handle, |state, (since, ok)| {
            state.lock_checked(since, ok);
        });
        self.lock.answers = Some(tx.clone());
        tx
    }

    /// The answer for the lock begun at `since`: right unlocks, wrong shakes once.
    fn lock_checked(&mut self, since: Instant, ok: bool) {
        if !self.lock.locked()
            || self.lock.since != since
            || !matches!(self.lock.unlock.stage, Stage::Checking { .. })
        {
            return;
        }
        if ok {
            self.cue(crate::feedback::Cue::Done);
            self.lock_release();
            return;
        }
        let (retry, wait) = (
            self.settings.number("lock.retry") as u32,
            Duration::from_secs_f64(self.settings.number("lock.retry_wait")),
        );
        self.lock.unlock.wrong(Instant::now(), retry, wait);
        self.cue(crate::feedback::Cue::Refused);
        self.request_redraw();
    }

    pub fn lock_tick(&mut self, now: Instant) {
        if self.lock.locked() && self.lock.unlock.tick(now) {
            self.osk_aim();
        }
        match &mut self.lock.phase {
            Phase::Locked(held) => {
                held.shown.settled(now, crate::motion::SETTLED);
            }
            Phase::Leaving(leaving) => {
                if leaving.reveal.settled(now, crate::motion::SETTLED) {
                    self.lock.phase = Phase::Unlocked;
                }
            }
            Phase::Unlocked => {}
        }
    }

    pub fn lock_animating(&self) -> bool {
        match &self.lock.phase {
            Phase::Locked(held) => {
                self.lock.unlock.animating() || held.shown.is_moving() || self.lock.power.holding()
            }
            Phase::Leaving(_) => true,
            Phase::Unlocked => false,
        }
    }

    /// The person is at the panel: `lock.panel_idle` counts again, a timer waits to see it out.
    fn lock_panel_touched(&mut self) {
        self.lock.panel_touched = self.power_now();
        self.lock_panel_arm();
    }

    fn lock_panel_idle_for(&self) -> Option<Duration> {
        let idle = self.settings.number("lock.panel_idle");
        (idle > 0.0).then(|| Duration::from_secs_f64(idle))
    }

    fn lock_panel_arm(&mut self) {
        let Some(idle) = self.lock_panel_idle_for() else {
            return;
        };
        if self.lock.panel_timer {
            return;
        }
        let left = (self.lock.panel_touched + idle).saturating_duration_since(self.power_now());
        self.lock.panel_timer = true;
        let _ = self
            .loop_handle
            .insert_source(Timer::from_duration(left), |_, _, state| {
                state.lock.panel_timer = false;
                state.lock_panel_idle();
                TimeoutAction::Drop
            });
    }

    /// The panel left up and untouched for `lock.panel_idle` goes down, and what was typed with
    /// it; not while a password is being checked or shaken off.
    pub fn lock_panel_idle(&mut self) {
        let Some(idle) = self.lock_panel_idle_for() else {
            return;
        };
        let unlock = &self.lock.unlock;
        if !self.lock.own() || !unlock.is_open() || unlock.dragging() {
            return;
        }
        if matches!(unlock.stage, Stage::Checking { .. } | Stage::Wrong { .. }) {
            // Counted again from the answer.
            self.lock_panel_touched();
        } else if self.power_now() >= self.lock.panel_touched + idle {
            self.lock_close();
        } else {
            self.lock_panel_arm();
        }
    }

    /// The screen went off: the panel goes down and what was typed with it.
    pub fn lock_screen_off(&mut self) {
        if self.lock.locked() {
            self.lock_untype();
            self.lock.unlock.reset();
            self.lock_client_keys(false);
            self.osk_aim();
        }
    }
}
