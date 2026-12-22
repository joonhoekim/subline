//! Each display's frame, decided here and carried out by the backend. A display asked to redraw
//! (`queue_redraw`) draws at most once per vblank, and as late before its vblank as its frames
//! lately took to draw allows (`pacing.rs`), so that what clients commit and input moves until
//! then is in the frame; where its vblanks are not known (it rested, or its refresh varies) it
//! draws once the event loop has gone round. A frame is
//! stages that need it (a rotation's capture, a screenshot, copies for clients) → its
//! elements (through the screen shader, if one is on) → the screen
//! → at the vblank, its windows' frame callbacks and presentation feedback. The animations
//! move on once per turn of the loop, whichever display draws first.

use std::time::{Duration, Instant};

use smithay::{
    backend::renderer::element::{Id, RenderElementStates},
    desktop::utils::{OutputPresentationFeedback, surface_presentation_feedback_flags_from_states},
    output::Output,
    reexports::{
        calloop::{
            RegistrationToken,
            ping::Ping,
            timer::{TimeoutAction, Timer},
        },
        wayland_protocols::wp::presentation_time::server::wp_presentation_feedback,
    },
    utils::{Clock, Monotonic},
    wayland::presentation::Refresh,
};

use crate::{
    backend::{Outcome, Rendered},
    displays::VIEW_STRIDE,
    pacing::{Answers, Begin, Pace},
    perf::Presented,
    state::{State, Subline},
};

/// A window whose display draws no frames still hears about once a second, at the others' frames.
const THROTTLE: Duration = Duration::from_millis(995);

/// A display that showed nothing for this long has vblanks no longer told from its last.
const VBLANKS_KNOWN: Duration = Duration::from_millis(250);

/// Where a display's frame stands.
struct OutputFrame {
    output: Output,
    stage: Stage,
    /// Nothing new was drawn: the timer at the vblank the frame would have had, when its
    /// windows hear, so a client that commits nothing new waits a refresh as it would on screen.
    idle_vblank: Option<RegistrationToken>,
    /// A try halfway to the vblank is scheduled after a frame with nothing new.
    retry: bool,
    last: Option<Instant>,
    /// When its last frame was shown, on the monotonic clock.
    vblank: Option<Duration>,
    /// The vblank the frame being drawn or on its way is for, where one could be told.
    target: Option<Duration>,
    /// That frame was drawn while the shell moved, and begun later than at the flip before.
    moving: bool,
    late: bool,
    /// When that frame was begun and how long it took.
    began: Duration,
    work: Duration,
    /// When its windows last heard of a frame.
    told: Option<Duration>,
    /// They hear of the frame just shown when this timer fires (`display.late_frame_callbacks`).
    tell: Option<RegistrationToken>,
    /// How long after they last heard a window of its last committed, and what that was lately.
    answered: Option<Duration>,
    answers: Answers,
    pace: Pace,
}

enum Stage {
    /// Nothing asked of it.
    Idle,
    /// Draws when the timer fires, late before its vblank.
    Latched(RegistrationToken),
    /// Draws when the loop next goes round.
    Due,
    /// A frame went to the screen; the next waits for its vblank. `again`: asked to draw
    /// meanwhile. `feedback`: what the windows on it are told once it is shown.
    Flipping {
        again: bool,
        feedback: Option<OutputPresentationFeedback>,
    },
}

/// When a frame reached the screen.
pub struct Shown {
    pub time: Duration,
    pub seq: u64,
    pub flags: wp_presentation_feedback::Kind,
}

pub struct Frames {
    ticked: bool,
    /// Wakes the loop when a display is queued, so it goes round to draw it.
    wake: Option<Ping>,
    outputs: Vec<OutputFrame>,
    pub clock: Clock<Monotonic>,
    /// Counts redraw requests and layout changes: a layout kept for this frame holds until it moves.
    layouts: u64,
    /// A relayout asked for by input that comes faster than frames, done once at the next.
    relayout: bool,
    /// Input came since the clients were last flushed.
    input: bool,
}

impl Frames {
    /// A frame was begun since the loop last went round.
    pub fn ticked(&self) -> bool {
        self.ticked
    }
}

impl Default for Frames {
    fn default() -> Self {
        Self {
            ticked: false,
            wake: None,
            outputs: Vec::new(),
            clock: Clock::new(),
            layouts: 0,
            relayout: false,
            input: false,
        }
    }
}

impl Frames {
    pub fn input_heard(&mut self) {
        self.input = true;
    }

    pub fn set_wake(&mut self, ping: Ping) {
        self.wake = Some(ping);
    }

    fn of(&mut self, output: &Output) -> &mut OutputFrame {
        match self.outputs.iter().position(|f| &f.output == output) {
            Some(i) => &mut self.outputs[i],
            None => {
                self.outputs.push(OutputFrame {
                    output: output.clone(),
                    stage: Stage::Idle,
                    idle_vblank: None,
                    retry: false,
                    last: None,
                    vblank: None,
                    target: None,
                    moving: false,
                    late: false,
                    began: Duration::ZERO,
                    work: Duration::ZERO,
                    told: None,
                    tell: None,
                    answered: None,
                    answers: Answers::default(),
                    pace: Pace::default(),
                });
                self.outputs.last_mut().unwrap()
            }
        }
    }

    fn due(&self) -> Vec<Output> {
        self.outputs
            .iter()
            .filter(|f| matches!(f.stage, Stage::Due))
            .map(|f| f.output.clone())
            .collect()
    }
}

impl State {
    /// Draws every display queued; the event loop calls it each time round.
    pub fn redraw_queued(&mut self) {
        for output in self.sub.frames.due() {
            self.redraw(&output);
        }
    }

    /// One frame of `output`: the stages it has, its elements, the screen.
    fn redraw(&mut self, output: &Output) {
        let State { backend, sub } = self;
        // Neither with the screen off nor with the session elsewhere is anything drawn, and the
        // shell stands still meanwhile.
        let off = sub.power.display_off;
        if off || !backend.live() {
            if off {
                backend.blank(output);
            }
            sub.frame_rendered(output, Rendered::skipped(), Duration::ZERO);
            return;
        }
        let began = Instant::now();
        sub.frame_begin();
        if let Some(rotation) = sub.turn_due(output) {
            backend.capture_turn(sub, output, rotation);
            sub.apply_rotation(rotation);
        }
        if let Some((shot, path)) = sub.screenshot_due(output) {
            let rendition = if sub.settings.flag("capture.shader") {
                subline_ipc::Rendition::AsShown
            } else {
                subline_ipc::Rendition::Clean { cursor: false }
            };
            let taken = backend.shot(sub, &shot, rendition);
            match taken {
                Ok((rgba, size)) => sub.screenshot_save(path, rgba, size),
                Err(err) => sub.screenshot_done(path, Err(err)),
            }
        }
        if sub.picker_snap_due(output) {
            let taken = backend.shot(
                sub,
                &crate::screenshot::Shot::Display(output.clone()),
                subline_ipc::Rendition::Clean { cursor: false },
            );
            sub.picker_snapped(taken);
        }
        if sub.chooser_thumb_due(output) {
            backend.chooser_thumb(sub, output);
        }
        let captures = sub.captures_due(output);
        if !captures.is_empty() {
            backend.capture(sub, output, captures);
        }
        sub.suspended_follow();
        sub.frame_aim(output);
        let rendered = backend.render(sub, output);
        sub.frame_rendered(output, rendered, began.elapsed());
    }

    /// Sessions switched away: frames on their way are not coming back.
    pub fn frames_paused(&mut self) {
        for f in &mut self.sub.frames.outputs {
            if let Stage::Flipping { .. } = f.stage {
                f.stage = Stage::Idle;
                f.target = None;
            }
        }
    }
}

impl Subline {
    /// `output` draws again soon, and every display mirroring it.
    pub fn queue_redraw(&mut self, output: &Output) {
        self.frames.layouts += 1;
        let mirrors: Vec<Output> = self
            .displays
            .mirrors
            .iter()
            .filter(|m| &m.source == output)
            .map(|m| m.output.clone())
            .collect();
        for o in std::iter::once(output).chain(&mirrors) {
            if let Stage::Flipping { again, .. } = &mut self.frames.of(o).stage {
                *again = true;
            }
            self.frame_schedule(o);
        }
    }

    /// Whether the shell moves by itself: an animation, a turn, a shader that runs. Those frames
    /// take longest and vary most, and gain nothing from being drawn late (they show where the
    /// clock is, not where a hand is): each has its whole refresh.
    fn frame_animating(&self) -> bool {
        self.is_animating() || self.shader_animated() || self.rotation.turning
    }

    /// Whether `output`'s frames are of a moving shell: by itself, or its view under a finger.
    fn frame_moving(&self, output: &Output) -> bool {
        self.frame_animating() || self.view_moving(output)
    }

    /// Sets when `output` draws the frame it is asked for: late before its next vblank where
    /// that is known, the shell does not move by itself and `display.late_latch` is on, else as
    /// the loop next goes round. A frame on its way to the screen is waited for first.
    fn frame_schedule(&mut self, output: &Output) {
        let moving = self.frame_moving(output);
        let (now, refresh) = (self.monotonic(), self.refresh_of(output));
        let late = self.settings.flag("display.late_latch") && !self.frame_animating();
        let vblank = if late { self.next_vblank(output) } else { None };
        let fixed = crate::outputs::vrr_of(output) != Some(true);
        let f = self.frames.of(output);
        if let Stage::Flipping { .. } = f.stage {
            return;
        }
        // A window that took longer than a refresh to draw heard of its last frame that long
        // ago: it hears now, not at the flip of the frame this one will be in, or it would draw
        // every other refresh.
        if f.idle_vblank.is_none()
            && f.tell.is_none()
            && f.told
                .is_none_or(|told| now.saturating_sub(told) >= refresh)
        {
            self.frames_told(output);
        }
        let f = self.frames.of(output);
        match f.stage {
            Stage::Idle => {}
            Stage::Latched(_) | Stage::Due | Stage::Flipping { .. } => return,
        }
        let begin = f.pace.begin(moving, now, vblank, refresh, fixed);
        // Too late for the next vblank: no frame is shown at it, and the windows hear then all
        // the same, to draw their next while this one waits.
        if let (Begin::At(at), Some(vblank)) = (begin, vblank)
            && at > vblank
        {
            self.idle_vblank_after(output, vblank.saturating_sub(now));
        }
        if let Begin::At(at) = begin {
            let waiting = output.clone();
            let token = self.loop_handle.insert_source(
                Timer::from_duration(at.saturating_sub(now)),
                move |_, _, state| {
                    if let Some(f) = state
                        .sub
                        .frames
                        .outputs
                        .iter_mut()
                        .find(|f| f.output == waiting)
                        && let Stage::Latched(_) = f.stage
                    {
                        f.stage = Stage::Due;
                    }
                    TimeoutAction::Drop
                },
            );
            if let Ok(token) = token {
                self.frames.of(output).stage = Stage::Latched(token);
                return;
            }
        }
        self.frames.of(output).stage = Stage::Due;
        if let Some(ping) = &self.frames.wake {
            ping.ping();
        }
    }

    /// The vblank the frame of `output` about to be drawn is for: the next it can make.
    fn frame_aim(&mut self, output: &Output) {
        let moving = self.frame_moving(output);
        let (now, refresh) = (self.monotonic(), self.refresh_of(output));
        // A refresh that varies shows a late frame late by as much, not a vblank later: no target.
        let vblank = self
            .next_vblank(output)
            .filter(|_| crate::outputs::vrr_of(output) != Some(true));
        let f = self.frames.of(output);
        f.moving = moving;
        f.began = now;
        f.late = vblank
            .is_some_and(|vblank| vblank.saturating_sub(now) + Duration::from_millis(1) < refresh);
        f.target = vblank.map(|vblank| f.pace.target(moving, now, vblank, refresh));
    }

    /// How long before its vblank `output` begins a resting frame, and the margin in it.
    pub fn frame_lead(&mut self, output: &Output) -> Option<(Duration, Duration)> {
        let refresh = self.refresh_of(output);
        let pace = &self.frames.of(output).pace;
        Some((pace.lead(false, refresh)?.min(refresh), pace.margin(false)))
    }

    /// The one display that draws `window`: the one it is laid out on, unless it is lifted by a
    /// finger, which may carry it anywhere.
    pub fn display_showing(&self, window: &smithay::desktop::Window) -> Option<Output> {
        if self.lifted().and_then(crate::tile::Tile::window) == Some(window) {
            return None;
        }
        let at = self.space.element_location(window)?;
        self.displays
            .list
            .iter()
            .map(|d| &d.output)
            .find(|o| {
                self.space
                    .output_geometry(o)
                    .is_some_and(|v| (at.x - v.loc.x).abs() < VIEW_STRIDE / 2)
            })
            .cloned()
    }

    /// The displays input acts on draw again: the one at hand, the pointer's, the on-screen
    /// keyboard's and the input pad's. With one display, every display.
    pub fn redraw_where_input_is(&mut self) {
        if self.displays.list.len() < 2 {
            self.request_redraw();
            return;
        }
        let pointer = self
            .seat
            .get_pointer()
            .and_then(|p| self.output_at(p.current_location()));
        let shown = |i: Option<usize>| {
            i.and_then(|i| self.displays.list.get(i))
                .map(|d| d.output.clone())
        };
        let mut outputs: Vec<Output> = [
            self.current_output().cloned(),
            pointer,
            shown(self.osk_shown()),
            shown(self.input_pad_display()),
        ]
        .into_iter()
        .flatten()
        .collect();
        outputs.dedup();
        for output in &outputs {
            self.queue_redraw(output);
        }
    }

    /// Every display draws again soon.
    pub fn request_redraw(&mut self) {
        let outputs: Vec<Output> = self
            .displays
            .list
            .iter()
            .map(|d| d.output.clone())
            .chain(self.displays.mirrors.iter().map(|m| m.output.clone()))
            .collect();
        let loop_handle = &self.loop_handle;
        self.frames.outputs.retain(|f| {
            let known = outputs.contains(&f.output);
            if !known {
                let latch = match f.stage {
                    Stage::Latched(token) => Some(token),
                    Stage::Idle | Stage::Due | Stage::Flipping { .. } => None,
                };
                for token in latch.into_iter().chain(f.idle_vblank) {
                    loop_handle.remove(token);
                }
            }
            known
        });
        for output in &outputs {
            self.queue_redraw(output);
        }
    }

    /// Now on the monotonic clock, which input events and vblanks are stamped with.
    pub fn monotonic(&self) -> Duration {
        self.frames.clock.now().into()
    }

    /// What input sent the clients goes out before anything is drawn: a client hears of a pen's
    /// sample when it is read, not a frame later.
    pub fn input_flush(&mut self) {
        if std::mem::take(&mut self.frames.input) {
            self.flush_clients();
        }
    }

    /// What is waiting for the clients goes out to them.
    pub fn flush_clients(&mut self) {
        let _ = self.display_handle.flush_clients();
        if self.perf.on {
            self.perf.input.flushed(self.frames.clock.now().into());
        }
    }

    /// `output`'s next vblank, told from its last while it keeps showing frames. With a refresh
    /// that varies it is the soonest the display shows another frame, a refresh after its last;
    /// none once that has passed (a frame is shown as it is queued).
    pub fn next_vblank(&mut self, output: &Output) -> Option<Duration> {
        let now = self.monotonic();
        let refresh = self.refresh_of(output);
        let last = self.frames.of(output).vblank?;
        if crate::outputs::vrr_of(output) == Some(true) {
            return Some(last + refresh).filter(|soonest| *soonest > now);
        }
        let since = now.checked_sub(last).filter(|s| *s < VBLANKS_KNOWN)?;
        Some(now - Duration::from_nanos((since.as_nanos() % refresh.as_nanos()) as u64) + refresh)
    }

    /// Something the surfaces lay out changed without asking for a redraw (yet).
    pub fn layouts_changed(&mut self) {
        self.frames.layouts += 1;
    }

    pub fn layout_stamp(&self) -> crate::surfaces::Stamp {
        (self.frame, self.frames.layouts)
    }

    pub fn frame_begin(&mut self) {
        if !std::mem::replace(&mut self.frames.ticked, true) {
            if std::mem::take(&mut self.frames.relayout) {
                self.relayout();
            }
            self.tick_motion();
            self.dnd_follow();
        }
    }

    /// Laid out anew once before the next frame: for a finger that moves faster than frames,
    /// whose every step would otherwise configure the windows it resizes.
    pub fn relayout_soon(&mut self) {
        self.frames.relayout = true;
        self.request_redraw();
    }

    /// The top bar's clock turns over each minute: every display draws just past it, not every
    /// 20 s.
    pub fn frames_each_minute(
        &self,
    ) -> Result<(), smithay::reexports::calloop::InsertError<Timer>> {
        let to_minute =
            || Duration::from_millis((60 - crate::time::now().second.min(59) as u64) * 1000 + 50);
        self.loop_handle
            .insert_source(Timer::from_duration(to_minute()), move |_, _, state| {
                state.request_redraw();
                TimeoutAction::ToDuration(to_minute())
            })?;
        Ok(())
    }

    /// The event loop went round once.
    pub fn loop_turned(&mut self) {
        self.frames.ticked = false;
    }

    /// The turn a rotation request asks of `output`, if it is the display that turns and can.
    fn turn_due(&mut self, output: &Output) -> Option<crate::rotation::Rotation> {
        let turns = self.caps.turn && self.displays.get(output).is_some_and(|d| d.builtin);
        if turns {
            self.rotation.request.take()
        } else {
            None
        }
    }

    /// Whether the turn is still on the screen that turns; a frame it skips shows none.
    fn turning_shown(&mut self, output: &Output, turning: bool) {
        if self.caps.turn && self.displays.get(output).is_some_and(|d| d.builtin) {
            self.rotation.turning = turning;
        }
    }

    /// After `output` drew, taking `work`: the log and perf hear how it went. Its windows hear
    /// when the frame is shown; if nothing went out, at the vblank it would have had, so a
    /// client that commits nothing new waits a refresh as it would on screen.
    pub fn frame_rendered(&mut self, output: &Output, rendered: Rendered, work: Duration) {
        let shown = rendered.outcome == Outcome::Submitted;
        let f = self.frames.of(output);
        f.stage = if shown {
            Stage::Flipping {
                again: false,
                feedback: None,
            }
        } else {
            Stage::Idle
        };
        if rendered.outcome == Outcome::Skipped {
            f.target = None;
            self.turning_shown(output, false);
            return;
        }
        let now = Instant::now();
        let gap = self.frames.of(output).last.replace(now).map(|t| now - t);
        tracing::debug!(
            output = output.name(),
            elements = rendered.elements,
            build_us = rendered.build.as_micros() as u64,
            render_us = rendered.render.unwrap_or_default().as_micros() as u64,
            gap_ms = gap.map(|g| g.as_millis() as u64),
            queued = shown,
            "frame"
        );
        self.perf_frame(
            output,
            Presented {
                render: rendered.render,
                submit: rendered.submit,
                elements: rendered.elements,
                scanout: rendered.scanout,
                queued: shown,
            },
        );
        let displays: Vec<String> = self
            .displays
            .list
            .iter()
            .map(|d| d.output.name())
            .chain(self.displays.mirrors.iter().map(|m| m.output.name()))
            .collect();
        self.paint.end_frame(&output.name(), &displays);
        // Giving memory back walks every arena: not inside a frame, only once things rest.
        if self.paint.trim_wanted() {
            let _ = self.loop_handle.insert_source(
                Timer::from_duration(Duration::from_secs(1)),
                |_, _, state| {
                    if state.sub.is_animating() {
                        return TimeoutAction::ToDuration(Duration::from_secs(1));
                    }
                    state.sub.paint.trim();
                    TimeoutAction::Drop
                },
            );
        }
        self.turning_shown(output, rendered.turning);

        if shown {
            self.lock_queued(output);
            let feedback = rendered
                .states
                .as_ref()
                .map(|states| self.take_feedback(output, states));
            if let (Some(states), Some(dmabuf)) = (&rendered.states, &rendered.feedback) {
                self.send_dmabuf_feedback(output, states, dmabuf);
            }
            let f = self.frames.of(output);
            // The windows waiting for a vblank that showed nothing hear at this frame's.
            if let Some(token) = f.idle_vblank.take() {
                self.loop_handle.remove(token);
            }
            let f = self.frames.of(output);
            if let Stage::Flipping {
                feedback: on_its_way,
                ..
            } = &mut f.stage
            {
                *on_its_way = feedback;
            }
            f.work = work;
            f.pace.worked(f.moving, work);
            if self.perf.on {
                self.perf.input.submitted(&output.name());
                self.perf.content.submitted(&output.name());
            }
        } else {
            let (now, refresh) = (self.monotonic(), self.refresh_of(output));
            let vblank = self.next_vblank(output);
            self.frames.of(output).target = None;
            self.idle_vblank_after(output, vblank.map_or(refresh, |v| v.saturating_sub(now)));
            // A spring that moved less than a pixel this frame still has frames to go: another
            // try halfway to the vblank, so a frame that does move still makes it.
            if self.is_animating() {
                self.retry_frame(output, self.refresh_of(output) / 2);
            }
        }
        self.space.refresh();
        self.protocols.popups.cleanup();
        self.flush_clients();
    }

    /// The first frame in a mode just set failed: the displays decide what now, after this frame.
    pub fn display_unfit(&mut self, output: &Output, proving: crate::outputs::Proving) {
        let output = output.clone();
        self.loop_handle
            .insert_idle(move |state| state.outputs_unfit(&output, proving));
    }

    /// `output`'s frame did not reach the screen: it draws again a refresh later.
    pub fn frame_failed(&mut self, output: &Output) {
        self.retry_frame(output, self.refresh_of(output));
    }

    /// `output` draws again `after` from now, unless it already will.
    fn retry_frame(&mut self, output: &Output, after: Duration) {
        if std::mem::replace(&mut self.frames.of(output).retry, true) {
            return;
        }
        let again = output.clone();
        let _ = self
            .loop_handle
            .insert_source(Timer::from_duration(after), move |_, _, state| {
                if let Some(f) = state
                    .sub
                    .frames
                    .outputs
                    .iter_mut()
                    .find(|f| f.output == again)
                {
                    f.retry = false;
                    state.sub.queue_redraw(&again);
                }
                TimeoutAction::Drop
            });
    }

    /// `output`'s windows hear of a frame `after` from now, at a vblank that shows none, unless
    /// they will already.
    fn idle_vblank_after(&mut self, output: &Output, after: Duration) {
        if self.frames.of(output).idle_vblank.is_some() {
            return;
        }
        let waiting = output.clone();
        let token =
            self.loop_handle
                .insert_source(Timer::from_duration(after), move |_, _, state| {
                    state.sub.idle_vblank(&waiting);
                    TimeoutAction::Drop
                });
        self.frames.of(output).idle_vblank = token.ok();
    }

    /// The vblank a display that drew nothing new would have had.
    fn idle_vblank(&mut self, output: &Output) {
        let Some(f) = self.frames.outputs.iter_mut().find(|f| &f.output == output) else {
            return;
        };
        f.idle_vblank = None;
        self.frames_told(output);
        self.flush_clients();
    }

    /// `output`'s windows hear of a frame now.
    fn frames_told(&mut self, output: &Output) {
        let now = self.monotonic();
        let f = self.frames.of(output);
        f.told = Some(now);
        if let Some(took) = f.answered.take() {
            f.answers.answered(took);
        }
        if let Some(token) = f.tell.take() {
            self.loop_handle.remove(token);
        }
        self.send_frames(output);
        self.frames.input_heard();
    }

    /// A window `output` shows committed: how long after its windows last heard of a frame.
    pub fn frame_answered(&mut self, output: &Output) {
        let now = self.monotonic();
        let f = self.frames.of(output);
        if let Some(told) = f.told {
            f.answered = Some(now.saturating_sub(told));
        }
    }

    /// `output`'s windows hear of the frame shown at `flip`: at once, or with
    /// `display.late_frame_callbacks` as late as leaves them the time they lately took before
    /// the next frame is begun, so that what they draw waits less for its vblank. At once while
    /// the shell moves by itself (the next frame is begun now), where frames are not begun late,
    /// and on a display whose refresh varies.
    fn frames_told_of(&mut self, output: &Output, flip: Duration) {
        let late = self.settings.flag("display.late_frame_callbacks")
            && self.settings.flag("display.late_latch")
            && !self.frame_animating()
            && crate::outputs::vrr_of(output) != Some(true);
        let moving = self.frame_moving(output);
        let (now, refresh) = (self.monotonic(), self.refresh_of(output));
        let f = self.frames.of(output);
        let after = late
            .then(|| {
                f.answers
                    .tell_after(now, flip, refresh, f.pace.lead(moving, refresh))
            })
            .flatten();
        let Some(after) = after else {
            self.frames_told(output);
            return;
        };
        let waiting = output.clone();
        let token =
            self.loop_handle
                .insert_source(Timer::from_duration(after), move |_, _, state| {
                    if let Some(f) = state
                        .sub
                        .frames
                        .outputs
                        .iter_mut()
                        .find(|f| f.output == waiting)
                    {
                        f.tell = None;
                        state.sub.frames_told(&waiting);
                        state.sub.flush_clients();
                    }
                    TimeoutAction::Drop
                });
        match token {
            Ok(token) => self.frames.of(output).tell = Some(token),
            Err(_) => self.frames_told(output),
        }
    }

    /// `output`'s frame reached the screen: the windows hear that it did and when, to draw their
    /// next with the whole refresh ahead, and it draws again if asked meanwhile or something
    /// moves on its own (not otherwise: a client drawing at 60 Hz on a faster panel would be
    /// built for twice).
    pub fn frame_shown(&mut self, output: &Output, shown: Option<Shown>) {
        let shown = shown.unwrap_or_else(|| Shown {
            time: self.frames.clock.now().into(),
            seq: 0,
            flags: wp_presentation_feedback::Kind::empty(),
        });
        self.perf_shown(output, shown.time);
        self.lock_shown(output);
        let refresh = self.refresh_of(output);
        let moving = self.frame_moving(output);
        let Some(f) = self.frames.outputs.iter_mut().find(|f| &f.output == output) else {
            return;
        };
        f.vblank = Some(shown.time);
        let missed = f.target.take().map(|target| {
            let missed = shown.time > target + refresh / 2;
            if missed {
                tracing::debug!(
                    output = output.name(),
                    moving = f.moving,
                    late = f.late,
                    began_before_us = target.saturating_sub(f.began).as_micros() as u64,
                    work_us = f.work.as_micros() as u64,
                    lead_us = f.pace.lead(f.moving, refresh).map(|l| l.as_micros() as u64),
                    "frame missed its vblank"
                );
            }
            missed
        });
        // A frame begun at the flip that still missed took a refresh to draw: no margin helps.
        match missed {
            Some(true) if f.late => f.pace.missed(f.moving, refresh),
            Some(false) => f.pace.made(f.moving),
            _ => {}
        }
        let (flipped, again, feedback) = match std::mem::replace(&mut f.stage, Stage::Idle) {
            Stage::Flipping { again, feedback } => (true, again || moving, feedback),
            stage @ (Stage::Idle | Stage::Latched(_) | Stage::Due) => {
                f.stage = stage;
                (false, false, None)
            }
        };
        if let Some(mut feedback) = feedback {
            // With variable refresh the mode's rate is the fastest the display goes.
            let rate = if crate::outputs::vrr_of(output) == Some(true) {
                Refresh::Variable(refresh)
            } else {
                Refresh::fixed(refresh)
            };
            feedback.presented::<_, Monotonic>(shown.time, rate, shown.seq, shown.flags);
        }
        if missed == Some(true) {
            self.perf.missed();
        }
        if self.perf.on {
            self.perf.input.shown(&output.name(), shown.time);
            self.perf.content.shown(&output.name(), shown.time);
        }
        if flipped {
            self.frames_told_of(output, shown.time);
            if again {
                self.frame_schedule(output);
            }
        }
        self.flush_clients();
    }

    /// The presentation feedback of the windows laid out around `output`'s view whose surfaces
    /// were in its frame.
    fn take_feedback(
        &self,
        output: &Output,
        states: &RenderElementStates,
    ) -> OutputPresentationFeedback {
        let mut feedback = OutputPresentationFeedback::new(output);
        let view = self.space.output_geometry(output);
        for window in self.space.elements() {
            let here = view
                .zip(self.space.element_location(window))
                .is_some_and(|(v, at)| (at.x - v.loc.x).abs() < VIEW_STRIDE / 2);
            if !here {
                continue;
            }
            window.take_presentation_feedback(
                &mut feedback,
                |surface, _| {
                    states
                        .element_render_state(Id::from(surface))
                        .map(|_| output.clone())
                },
                |surface, _| surface_presentation_feedback_flags_from_states(surface, None, states),
            );
        }
        for layer in smithay::desktop::layer_map_for_output(output).layers() {
            layer.take_presentation_feedback(
                &mut feedback,
                |surface, _| {
                    states
                        .element_render_state(Id::from(surface))
                        .map(|_| output.clone())
                },
                |surface, _| surface_presentation_feedback_flags_from_states(surface, None, states),
            );
        }
        feedback
    }

    /// The windows laid out around `output`'s view are told the buffers that would put them on
    /// a plane while they are on one or could be, else the render node's.
    fn send_dmabuf_feedback(
        &self,
        output: &Output,
        states: &RenderElementStates,
        feedback: &crate::gpu::Feedback,
    ) {
        let view = self.space.output_geometry(output);
        for window in self.space.elements() {
            let here = view
                .zip(self.space.element_location(window))
                .is_some_and(|(v, at)| (at.x - v.loc.x).abs() < VIEW_STRIDE / 2);
            if here {
                window.send_dmabuf_feedback(
                    output,
                    |surface, _| {
                        states
                            .element_render_state(Id::from(surface))
                            .map(|_| output.clone())
                    },
                    |surface, _| {
                        smithay::backend::renderer::element::utils::select_dmabuf_feedback(
                            surface,
                            states,
                            &feedback.render,
                            &feedback.scanout,
                        )
                    },
                );
            }
        }
    }

    /// Frame callbacks for the windows (with their popups) laid out around `output`'s view, and
    /// for those of the other displays once they are overdue; for its layer surfaces and lock surface.
    fn send_frames(&self, output: &Output) {
        let time = self.start_time.elapsed();
        let view = self.space.output_geometry(output);
        for window in self.space.elements().filter(|w| !self.pip_paused(w)) {
            let here = view
                .zip(self.space.element_location(window))
                .is_some_and(|(v, at)| (at.x - v.loc.x).abs() < VIEW_STRIDE / 2);
            window.send_frame(output, time, Some(THROTTLE), |_, _| {
                here.then(|| output.clone())
            });
        }
        for window in self.captured_frames(output) {
            window.send_frame(output, time, Some(THROTTLE), |_, _| Some(output.clone()));
        }
        self.input_popup_frames(output, time, THROTTLE);
        self.layers_send_frames(output, time, THROTTLE);
        self.lock_send_frames(output, time);
        self.dnd_send_frames(output, time);
    }

    /// One refresh of `output`.
    pub fn refresh_of(&self, output: &Output) -> Duration {
        let mhz = output.current_mode().map_or(60_000, |m| m.refresh.max(1));
        Duration::from_nanos(1_000_000_000_000 / mhz as u64)
    }
}
