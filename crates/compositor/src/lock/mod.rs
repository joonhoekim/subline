//! The lock: one place, the modal, filled by the shell's own lock screen or by a lock client
//! (ext-session-lock). Locked, each display shows only the lock and every input goes to it; the
//! lock counts as shown once every display has shown a locked frame. Nothing gets past it: a
//! client that dies leaves the own lock standing in, and an own lock that fails leaves black.
//! The black is there from the first locked frame; what fills it fades in over it, and fades
//! away over the session once unlocked.

pub(crate) mod auth;
mod client;
mod clock;
mod dots;
pub(crate) mod draw;
mod glance;
mod model;
mod notes;
mod own;
mod pam;
mod power;
mod style;
mod thumb;
mod unlock;
mod user;

use std::time::{Duration, Instant};

use smithay::{
    backend::{input::InputTime, renderer::element::solid::SolidColorBuffer},
    output::Output,
    utils::SERIAL_COUNTER,
};

pub use client::Client;
pub use model::AppNotes;
pub use pam::Authenticator;
pub use unlock::{Secret, Unlock, wipe};

use crate::{render::ShellElement, state::Subline};

/// Today on the device's clock, as the calendars count days.
pub fn today() -> Option<subline_calendar::NaiveDate> {
    let now = crate::time::now();
    subline_calendar::NaiveDate::from_ymd_opt(now.year, now.month, now.day)
}

/// How long the shell waits for `lock.command`'s client to lock before its own lock stands in.
const CLIENT_WAIT: Duration = Duration::from_secs(5);

/// What fills the lock.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Holder {
    /// The shell's own lock screen.
    #[default]
    Own,
    Client,
    /// Black, while `lock.command` starts its client.
    Waiting,
    /// The own lock screen, where a client was meant to be or has died; a client may take over.
    StandingIn,
    /// Black: the own lock screen failed. Only logind's unlock, or ending the session, gets out.
    Broken,
}

impl Holder {
    fn name(self) -> &'static str {
        match self {
            Holder::Own => "own",
            Holder::Client => "client",
            Holder::Waiting => "waiting",
            Holder::StandingIn => "standing-in",
            Holder::Broken => "broken",
        }
    }

    /// The own lock screen shows and takes the password.
    pub fn own(self) -> bool {
        matches!(self, Holder::Own | Holder::StandingIn)
    }
}

pub struct Lock {
    phase: Phase,
    /// Since when; notifications that came after it are new.
    pub since: Instant,
    pub client: Client,
    pub unlock: Unlock,
    pub auth: Authenticator,
    /// The style that draws the own lock, kept from lock to lock.
    pub style: style::Styles,
    /// The plain colours the style drew last, kept for the next frame.
    solids: crate::draw::Solids,
    /// What the own lock screen wrote in its last frame, for IPC.
    texts: Vec<String>,
    /// Where the finger on the lock came down (logical).
    down_at: Option<smithay::utils::Point<f64, smithay::utils::Logical>>,
    /// The unlock panel was tapped for the keyboard, whatever is attached.
    keys_called: bool,
    /// The power menu in the corner of the own lock.
    power: power::PowerMenu,
    /// The on-screen keyboard typed Hangul before the lock, which types a password in Latin.
    language: Option<crate::languages::Kept>,
    /// The unlock panel's last touch, on the power policy's clock, and whether a timer waits to
    /// see it left alone (`lock.panel_idle`).
    panel_touched: Instant,
    panel_timer: bool,
    /// When the lock screen is next drawn anew by itself (its clock, a count down).
    wake: Option<Instant>,
    /// Where the password checks answer, tagged with the lock they were for.
    answers: Option<smithay::reexports::calloop::channel::Sender<(Instant, bool)>>,
    black: SolidColorBuffer,
}

enum Phase {
    Unlocked,
    /// Just unlocked: the lock as it was, fading away over the session.
    Leaving(Leaving),
    Locked(Held),
}

struct Held {
    holder: Holder,
    showing: Showing,
    /// How much of what fills the lock shows over its black.
    shown: crate::motion::Reveal,
}

enum Showing {
    /// Not on every display yet: those with a locked frame on its way to the screen, and those
    /// that showed one.
    Pending {
        queued: Vec<Output>,
        drawn: Vec<Output>,
    },
    Shown,
}

struct Leaving {
    /// The own lock's panel then, or None for black.
    panel: Option<model::Panel>,
    reveal: crate::motion::Reveal,
}

impl Default for Lock {
    fn default() -> Self {
        Self {
            phase: Phase::Unlocked,
            since: Instant::now(),
            client: Client::default(),
            unlock: Unlock::default(),
            auth: Authenticator::Refuse,
            style: style::Styles::default(),
            solids: Default::default(),
            texts: Vec::new(),
            down_at: None,
            keys_called: false,
            power: power::PowerMenu::default(),
            answers: None,
            wake: None,
            panel_touched: Instant::now(),
            panel_timer: false,
            language: None,
            black: SolidColorBuffer::default(),
        }
    }
}

impl Lock {
    pub fn locked(&self) -> bool {
        match self.phase {
            Phase::Locked(_) => true,
            Phase::Unlocked | Phase::Leaving(_) => false,
        }
    }

    /// What fills the lock, while locked.
    pub fn holder(&self) -> Option<Holder> {
        self.held().map(|h| h.holder)
    }

    fn held(&self) -> Option<&Held> {
        match &self.phase {
            Phase::Locked(held) => Some(held),
            Phase::Unlocked | Phase::Leaving(_) => None,
        }
    }

    fn held_mut(&mut self) -> Option<&mut Held> {
        match &mut self.phase {
            Phase::Locked(held) => Some(held),
            Phase::Unlocked | Phase::Leaving(_) => None,
        }
    }

    /// Locked, and filled by `holder` from now.
    fn hold_by(&mut self, holder: Holder) {
        if let Some(held) = self.held_mut() {
            held.holder = holder;
        }
    }

    fn holds(&self, holder: Holder) -> bool {
        self.holder() == Some(holder)
    }

    /// The own lock screen shows and takes the password.
    pub fn own(&self) -> bool {
        self.holder().is_some_and(Holder::own)
    }
}

#[derive(Debug, Default)]
pub struct LockState {
    pub holder: Option<String>,
    pub unlock: Option<String>,
    pub typed: usize,
    pub tries: u32,
    pub style: String,
    pub texts: Vec<String>,
}

impl Subline {
    /// The policy asked to lock: the own lock screen, or `lock.command`'s client with black until
    /// it locks.
    pub fn lock_start(&mut self) {
        if self.lock.locked() {
            return;
        }
        let command = self.settings.text("lock.command").to_owned();
        self.lock_take();
        self.lock.unlock.reset();
        self.lock.keys_called = false;
        self.lock.power.close();
        let omega = self.recognizer.config.spring_omega;
        if let Some(held) = self.lock.held_mut() {
            held.shown = crate::motion::Reveal::at(0.0);
            held.shown.aim(true, Instant::now(), omega);
        }
        if command.is_empty() {
            tracing::info!("session locked");
            self.lock.hold_by(Holder::Own);
        } else {
            tracing::info!(command, "session locked: waiting for the lock client");
            self.lock.hold_by(Holder::Waiting);
            match self.launched.output.shell(&command).spawn() {
                Ok(mut child) => drop(std::thread::spawn(move || child.wait())),
                Err(err) => tracing::warn!(%err, command, "lock.command"),
            }
            let since = self.lock.since;
            let _ = self.loop_handle.insert_source(
                smithay::reexports::calloop::timer::Timer::from_duration(CLIENT_WAIT),
                move |_, _, state| {
                    if state.lock.holds(Holder::Waiting) && state.lock.since == since {
                        tracing::warn!("the lock client did not lock: the own lock stands in");
                        state.lock.hold_by(Holder::StandingIn);
                        state.request_redraw();
                    }
                    smithay::reexports::calloop::timer::TimeoutAction::Drop
                },
            );
        }
        self.lock_await();
        self.osk.unpin();
        self.osk_aim();
        self.request_redraw();
    }

    /// Everything let go of before the lock covers it: a drag, fingers, the pointer's grab, the
    /// keyboard. The own lock holds it until told otherwise; a lock fading away is gone.
    fn lock_take(&mut self) {
        self.dnd_cancel();
        self.touch_cancel_all();
        self.ssh_menu_drop();
        // One lock may take over from another: what it kept stays.
        let language = self.languages_plain();
        self.candidates_drop();
        self.input.keys.repeat = None;
        self.lock.language.get_or_insert(language);
        self.lock.phase = Phase::Locked(Held {
            holder: Holder::Own,
            showing: Showing::Pending {
                queued: Vec::new(),
                drawn: Vec::new(),
            },
            shown: crate::motion::Reveal::at(1.0),
        });
        self.lock.since = Instant::now();
        self.relayout();
        // relayout gives the keyboard out only while there are displays.
        self.keyboard_focus_update();
        self.pointer_reset();
    }

    /// The lock waits to be shown on every display; with nothing on screen it is at once.
    fn lock_await(&mut self) {
        if self.displays.list.is_empty() || self.power.display_off {
            self.lock_confirm();
        }
    }

    /// The pointer lets go of what it held and goes by what is under it now, whether the cursor
    /// shows or not: no app keeps it past a lock.
    fn pointer_reset(&mut self) {
        let pointer = self.seat.get_pointer().unwrap();
        let time = InputTime::from_micros(self.input_now());
        pointer.unset_grab(self, SERIAL_COUNTER.next_serial(), time);
        self.pointer_retarget();
    }

    /// Locked, and the lock can be let go of the way it is meant to: Ctrl+Alt+Backspace does not
    /// end the session meanwhile. A lock left black (its client died, the own lock failed) can.
    pub fn lock_held(&self) -> bool {
        match self.lock.holder() {
            Some(Holder::Own | Holder::Waiting) => true,
            Some(Holder::Client) => self.lock.client.alive(),
            Some(Holder::StandingIn | Holder::Broken) | None => false,
        }
    }

    fn lock_confirm(&mut self) {
        let Some(held) = self
            .lock
            .held_mut()
            .filter(|h| matches!(h.showing, Showing::Pending { .. }))
        else {
            return;
        };
        held.showing = Showing::Shown;
        if let Some(locker) = self.lock.client.locker.take() {
            locker.lock();
        }
        self.power_event(subline_power::Event::LockShown);
    }

    /// Unlocked: by the password, the client that holds it, or logind.
    pub fn lock_release(&mut self) {
        let Some(&Held { holder, shown, .. }) = self.lock.held() else {
            return;
        };
        tracing::info!(?holder, "session unlocked");
        self.lock_untype();
        let language = self.lock.language.take();
        let auth = std::mem::replace(&mut self.lock.auth, Authenticator::Refuse);
        let (style, solids, answers, panel_timer) = (
            std::mem::take(&mut self.lock.style),
            std::mem::take(&mut self.lock.solids),
            self.lock.answers.take(),
            self.lock.panel_timer,
        );
        // A client's own picture goes with its surfaces.
        let phase = match holder {
            Holder::Client => Phase::Unlocked,
            Holder::Own | Holder::Waiting | Holder::StandingIn | Holder::Broken => {
                let now = Instant::now();
                let mut reveal = crate::motion::Reveal::at(shown.value(now).clamp(0.0, 1.0));
                reveal.aim(false, now, self.recognizer.config.spring_omega);
                Phase::Leaving(Leaving {
                    panel: holder.own().then(|| self.lock_panel()),
                    reveal,
                })
            }
        };
        let since = self.lock.since;
        self.lock = Lock {
            phase,
            auth,
            style,
            solids,
            answers,
            panel_timer,
            since,
            ..Lock::default()
        };
        self.osk.unpin();
        if let Some(language) = language {
            self.languages_back(&language);
        }
        self.request_redraw();
        self.relayout();
        self.keyboard_focus_update();
        self.pointer_reset();
        self.input_pad_settle();
        self.power_event(subline_power::Event::Unlocked);
    }

    /// logind's Unlock, or the headless hook: any lock but a live client's.
    pub fn lock_let_go(&mut self) {
        if self.lock.locked() && !(self.lock.holds(Holder::Client) && self.lock.client.alive()) {
            self.lock_release();
        }
    }

    /// The lock is not yet shown: what is still on some screen may be from before it.
    pub fn lock_pending(&self) -> bool {
        self.lock
            .held()
            .is_some_and(|h| matches!(h.showing, Showing::Pending { .. }))
    }

    /// `output` sent a frame to the screen, drawn locked if the lock is pending.
    pub fn lock_queued(&mut self, output: &Output) {
        if let Some(Held {
            showing: Showing::Pending { queued, .. },
            ..
        }) = self.lock.held_mut()
            && !queued.contains(output)
        {
            queued.push(output.clone());
        }
    }

    /// `output`'s frame reached the screen. Once every display, mirrors too, has shown a locked
    /// frame, the lock is shown; a frame that failed or was never sent (another VT has the
    /// screen) does not count.
    pub fn lock_shown(&mut self, output: &Output) {
        let Some(Held {
            showing: Showing::Pending { queued, drawn },
            ..
        }) = self.lock.held_mut()
        else {
            return;
        };
        if !queued.contains(output) {
            return;
        }
        if !drawn.contains(output) {
            drawn.push(output.clone());
        }
        let drawn = &*drawn;
        if self
            .displays
            .list
            .iter()
            .map(|d| &d.output)
            .chain(self.displays.mirrors.iter().map(|m| &m.output))
            .all(|o| drawn.contains(o))
        {
            self.lock_confirm();
        }
    }

    /// The screens went dark: nothing from before the lock shows any more.
    pub fn lock_dark(&mut self) {
        if self.lock.locked() {
            self.lock_confirm();
        }
        self.lock_screen_off();
    }

    /// A client that holds the lock and is gone leaves the own lock standing in.
    pub fn lock_check_client(&mut self) {
        if self.lock.holds(Holder::Client) && !self.lock.client.alive() {
            tracing::warn!("the lock client went without unlocking: the own lock stands in");
            self.lock.hold_by(Holder::StandingIn);
            self.lock_untype();
            self.lock.unlock.reset();
            self.keyboard_focus_update();
            self.request_redraw();
        }
    }

    /// The own lock failed: it stays locked, black, and takes no more input.
    fn lock_broke(&mut self, what: &str) {
        tracing::error!(
            what,
            "the lock screen failed: the session stays locked, black"
        );
        self.lock_untype();
        self.lock.hold_by(Holder::Broken);
        self.lock.unlock.reset();
        self.osk.unpin();
        self.osk_aim();
        self.request_redraw();
    }

    /// The headless hook: the own lock fails as a panic would.
    pub fn lock_break(&mut self) {
        if self.lock.locked() {
            self.lock_broke("asked to");
        }
    }

    /// Display `output` while locked: the lock client's surface, the own lock screen, or black.
    pub fn lock_elements<R>(
        &mut self,
        output: &Output,
        renderer: &mut R,
        scale: f64,
    ) -> Vec<ShellElement<R>>
    where
        R: crate::bake::Bake,
    {
        self.lock_check_client();
        let Some(view) = self.space.output_geometry(output) else {
            return Vec::new();
        };
        let Some(&Held { holder, shown, .. }) = self.lock.held() else {
            return Vec::new();
        };
        let shown = shown.value(self.frame).clamp(0.0, 1.0) as f32;
        let mut elements = match holder {
            Holder::Client => self
                .lock_client_elements(output, renderer, scale, shown)
                .unwrap_or_default(),
            Holder::Own | Holder::StandingIn => {
                let panel = self.lock_panel();
                let drawn = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    self.lock_own_elements(output, view, renderer, scale, panel, shown)
                }));
                match drawn {
                    Ok(elements) => elements,
                    Err(_) => {
                        self.lock_broke("drawing");
                        Vec::new()
                    }
                }
            }
            Holder::Waiting | Holder::Broken => Vec::new(),
        };
        elements.push(ShellElement::Solid(crate::draw::solid(
            &mut self.lock.black,
            view,
            [0.0, 0.0, 0.0, 1.0],
            scale,
            1.0,
        )));
        elements
    }

    /// Display `output` just unlocked: the lock as it was, fading away over the session.
    pub fn lock_leaving_elements<R>(
        &mut self,
        output: &Output,
        renderer: &mut R,
        scale: f64,
    ) -> Vec<ShellElement<R>>
    where
        R: crate::bake::Bake,
    {
        let Phase::Leaving(leaving) = &self.lock.phase else {
            return Vec::new();
        };
        let Some(view) = self.space.output_geometry(output) else {
            return Vec::new();
        };
        let shown = leaving.reveal.value(self.frame).clamp(0.0, 1.0) as f32;
        let mut elements = match leaving.panel.clone() {
            Some(panel) => match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                self.lock_own_elements(output, view, renderer, scale, panel, shown)
            })) {
                Ok(elements) => elements,
                Err(_) => {
                    self.lock.phase = Phase::Unlocked;
                    return Vec::new();
                }
            },
            None => Vec::new(),
        };
        elements.push(ShellElement::Solid(crate::draw::solid(
            &mut self.lock.black,
            view,
            [0.0, 0.0, 0.0, 1.0],
            scale,
            shown,
        )));
        elements
    }

    /// Unlocked, the lock still fades away.
    pub fn lock_leaving(&self) -> bool {
        match self.lock.phase {
            Phase::Leaving(_) => true,
            Phase::Unlocked | Phase::Locked(_) => false,
        }
    }

    /// How much of the lock shows, in thousandths: over its black while it comes, over the
    /// session while it goes.
    pub fn lock_presence(&self) -> u32 {
        let shown = match &self.lock.phase {
            Phase::Locked(held) => held.shown.value(self.frame),
            Phase::Leaving(leaving) => leaving.reveal.value(self.frame),
            Phase::Unlocked => 0.0,
        };
        (shown.clamp(0.0, 1.0) * 1000.0).round() as u32
    }

    /// The own lock as IPC tells it.
    pub fn lock_state(&self) -> LockState {
        let style = self.lock.style.name();
        let Some(holder) = self.lock.holder() else {
            return LockState {
                tries: self.lock.unlock.tries,
                style,
                ..LockState::default()
            };
        };
        let own = holder.own();
        LockState {
            holder: Some(holder.name().to_owned()),
            unlock: own.then(|| self.lock.unlock.stage_name().to_owned()),
            typed: self.lock.unlock.typed(),
            tries: self.lock.unlock.tries,
            style,
            texts: if own {
                self.lock.texts.clone()
            } else {
                Vec::new()
            },
        }
    }

    /// `lock.style` as the settings say now.
    pub fn lock_style_choose(&mut self) {
        let name = self.settings.text("lock.style");
        if self.lock.style.choose(name) && self.lock.locked() {
            self.request_redraw();
        }
    }

    /// A style file of one's own changed: drawn anew.
    pub fn lock_style_poll(&mut self) {
        if self.lock.style.poll() && self.lock.locked() {
            self.request_redraw();
        }
    }
}
