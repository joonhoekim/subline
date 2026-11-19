//! Each display's frame, decided here and carried out by the backend. A display asked to redraw
//! (`queue_redraw`) draws once the event loop has gone round, at most once per vblank:
//! stages that need this frame (a rotation's capture, a screenshot, copies for clients) → its
//! elements (through the screen shader, if one is on) → the screen
//! → its windows' frame callbacks and, at the vblank, their presentation feedback. The animations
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
    perf::Presented,
    state::{State, Subline},
};

/// Windows no display shows still hear about once a second, as niri does.
const THROTTLE: Duration = Duration::from_millis(995);

/// A display that showed nothing for this long has vblanks no longer told from its last.
const VBLANKS_KNOWN: Duration = Duration::from_millis(250);

/// Where a display's frame stands.
#[derive(Debug)]
pub enum Redraw {
    Idle,
    /// To be drawn once the loop has gone round.
    Queued,
    /// A frame went to the screen; the next waits for its vblank. `queued`: asked for meanwhile.
    WaitingForVblank { queued: bool },
    /// Nothing new was drawn: the windows hear at the vblank it would have had. Asked for
    /// meanwhile, it draws at once, as a frame that does change makes the next vblank.
    WaitingForEstimatedVblank { token: RegistrationToken, queued: bool },
}

struct OutputFrame {
    output: Output,
    redraw: Redraw,
    /// A try halfway to the vblank is scheduled after a frame with nothing new.
    retry: bool,
    /// What the windows on it are told once the frame on its way is shown.
    feedback: Option<OutputPresentationFeedback>,
    last: Option<Instant>,
    /// When its last frame was shown, on the monotonic clock.
    vblank: Option<Duration>,
    /// The vblank the frame on its way was drawn for, where one could be told.
    target: Option<Duration>,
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
        Self { ticked: false, wake: None, outputs: Vec::new(), clock: Clock::new(), layouts: 0, relayout: false, input: false }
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
                self.outputs.push(OutputFrame { output: output.clone(), redraw: Redraw::Idle, retry: false, feedback: None, last: None, vblank: None, target: None });
                self.outputs.last_mut().unwrap()
            }
        }
    }

    fn due(&self) -> Vec<Output> {
        self.outputs
            .iter()
            .filter(|f| matches!(f.redraw, Redraw::Queued | Redraw::WaitingForEstimatedVblank { queued: true, .. }))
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
        if !backend.live(sub) {
            let rendered = backend.render(sub, output);
            sub.frame_rendered(output, rendered);
            return;
        }
        sub.frame_begin();
        if let Some(rotation) = sub.turn_due(output) {
            backend.capture_turn(sub, output, rotation);
            sub.apply_rotation(rotation);
        }
        if let Some((shot, path)) = sub.screenshot_due(output) {
            let taken = if sub.settings.flag("capture.shader") { backend.shot_shaded(sub, &shot) } else { backend.shot(sub, &shot) };
            match taken {
                Ok((rgba, size)) => sub.screenshot_save(path, rgba, size),
                Err(err) => sub.screenshot_done(path, Err(err)),
            }
        }
        if sub.picker_snap_due(output) {
            sub.picker.snapping = true;
            let taken = backend.shot(sub, &crate::screenshot::Shot::Display(output.clone()));
            sub.picker.snapping = false;
            sub.picker_snapped(taken);
        }
        if sub.chooser_thumb_due(output) {
            backend.chooser_thumb(sub, output);
        }
        let captures = sub.captures_due(output);
        if !captures.is_empty() {
            backend.capture(sub, output, captures);
        }
        let target = sub.next_vblank(output);
        sub.frames.of(output).target = target;
        let rendered = backend.render(sub, output);
        sub.frame_rendered(output, rendered);
    }

    /// Sessions switched away: frames on their way are not coming back.
    pub fn frames_paused(&mut self) {
        for f in &mut self.sub.frames.outputs {
            if let Redraw::WaitingForVblank { .. } = f.redraw {
                f.redraw = Redraw::Idle;
                f.feedback = None;
            }
        }
    }
}

impl Subline {
    /// `output` draws again soon, and every display mirroring it.
    pub fn queue_redraw(&mut self, output: &Output) {
        self.frames.layouts += 1;
        let mirrors: Vec<Output> = self.displays.mirrors.iter().filter(|m| &m.source == output).map(|m| m.output.clone()).collect();
        for o in std::iter::once(output).chain(&mirrors) {
            let f = self.frames.of(o);
            let wake = match &mut f.redraw {
                Redraw::Idle => {
                    f.redraw = Redraw::Queued;
                    true
                }
                Redraw::Queued => false,
                Redraw::WaitingForVblank { queued } => {
                    *queued = true;
                    false
                }
                Redraw::WaitingForEstimatedVblank { queued, .. } => !std::mem::replace(queued, true),
            };
            if wake && let Some(ping) = &self.frames.wake {
                ping.ping();
            }
        }
    }

    /// The one display that draws `window`: the one it is laid out on, unless it is lifted by a
    /// finger, which may carry it anywhere.
    pub fn display_showing(&self, window: &smithay::desktop::Window) -> Option<Output> {
        if self.lifted().and_then(crate::tile::Tile::window) == Some(window) {
            return None;
        }
        let at = self.space.element_location(window)?;
        self.displays.list.iter().map(|d| &d.output).find(|o| self.space.output_geometry(o).is_some_and(|v| (at.x - v.loc.x).abs() < VIEW_STRIDE / 2)).cloned()
    }

    /// Every display draws again soon.
    /// The displays input acts on draw again: the one at hand, the pointer's, the on-screen
    /// keyboard's and the input pad's. With one display, every display.
    pub fn redraw_where_input_is(&mut self) {
        if self.displays.list.len() < 2 {
            self.request_redraw();
            return;
        }
        let pointer = self.seat.get_pointer().and_then(|p| self.output_at(p.current_location()));
        let shown = |i: Option<usize>| i.and_then(|i| self.displays.list.get(i)).map(|d| d.output.clone());
        let mut outputs: Vec<Output> = [self.current_output().cloned(), pointer, shown(self.osk_shown()), shown(self.input_pad_display())].into_iter().flatten().collect();
        outputs.dedup();
        for output in &outputs {
            self.queue_redraw(output);
        }
    }

    pub fn request_redraw(&mut self) {
        let outputs: Vec<Output> = self.displays.list.iter().map(|d| d.output.clone()).chain(self.displays.mirrors.iter().map(|m| m.output.clone())).collect();
        let loop_handle = &self.loop_handle;
        self.frames.outputs.retain(|f| {
            let known = outputs.contains(&f.output);
            if !known && let Redraw::WaitingForEstimatedVblank { token, .. } = f.redraw {
                loop_handle.remove(token);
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

    /// `output`'s next vblank, told from its last while it keeps showing frames at a fixed rate.
    pub fn next_vblank(&mut self, output: &Output) -> Option<Duration> {
        if crate::outputs::vrr_of(output) == Some(true) {
            return None;
        }
        let now = self.monotonic();
        let refresh = self.refresh_of(output);
        let since = now.checked_sub(self.frames.of(output).vblank?).filter(|s| *s < VBLANKS_KNOWN)?;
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

    /// The event loop went round once.
    pub fn loop_turned(&mut self) {
        self.frames.ticked = false;
    }

    /// The turn a rotation request asks of `output`, if it is the display that turns and can.
    fn turn_due(&mut self, output: &Output) -> Option<crate::rotation::Rotation> {
        let turns = self.caps.turn && self.displays.get(output).is_some_and(|d| d.builtin);
        if turns { self.rotation.request.take() } else { None }
    }

    /// Whether the turn is still on the screen that turns; a frame it skips shows none.
    fn turning_shown(&mut self, output: &Output, turning: bool) {
        if self.caps.turn && self.displays.get(output).is_some_and(|d| d.builtin) {
            self.rotation.turning = turning;
        }
    }

    /// After `output` drew: the log and perf hear how it went, its windows hear now if a frame
    /// went out, else at the vblank it would have had, so a client that commits nothing new waits
    /// a refresh as it would on screen.
    pub fn frame_rendered(&mut self, output: &Output, rendered: Rendered) {
        if rendered.outcome == Outcome::Skipped {
            let f = self.frames.of(output);
            if let Redraw::Queued = f.redraw {
                f.redraw = Redraw::Idle;
            } else if let Redraw::WaitingForEstimatedVblank { queued, .. } = &mut f.redraw {
                *queued = false;
            }
            self.turning_shown(output, false);
            return;
        }
        let shown = rendered.outcome == Outcome::Submitted;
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
        self.perf_frame(output, Presented { render: rendered.render, submit: rendered.submit, elements: rendered.elements, scanout: rendered.scanout, queued: shown });
        let displays: Vec<String> = self.displays.list.iter().map(|d| d.output.name()).chain(self.displays.mirrors.iter().map(|m| m.output.name())).collect();
        self.paint.end_frame(&output.name(), &displays);
        // Giving memory back walks every arena: not inside a frame, only once things rest.
        if self.paint.trim_wanted() {
            let _ = self.loop_handle.insert_source(Timer::from_duration(Duration::from_secs(1)), |_, _, state| {
                if state.sub.is_animating() {
                    return TimeoutAction::ToDuration(Duration::from_secs(1));
                }
                state.sub.paint.trim();
                TimeoutAction::Drop
            });
        }
        self.turning_shown(output, rendered.turning);

        if shown {
            self.lock_queued(output);
            let feedback = rendered.states.as_ref().map(|states| self.take_feedback(output, states));
            if let (Some(states), Some(dmabuf)) = (&rendered.states, &rendered.feedback) {
                self.send_dmabuf_feedback(output, states, dmabuf);
            }
            let f = self.frames.of(output);
            if let Redraw::WaitingForEstimatedVblank { token, .. } = f.redraw {
                self.loop_handle.remove(token);
            }
            let f = self.frames.of(output);
            f.redraw = Redraw::WaitingForVblank { queued: false };
            f.feedback = feedback;
            if self.perf.on {
                self.perf.input.submitted(&output.name());
            }
            self.send_frames(output);
        } else {
            let f = self.frames.of(output);
            match &mut f.redraw {
                Redraw::WaitingForEstimatedVblank { queued, .. } => *queued = false,
                _ => {
                    let waiting = output.clone();
                    let timer = Timer::from_duration(self.refresh_of(output));
                    let token = self.loop_handle.insert_source(timer, move |_, _, state| {
                        state.sub.estimated_vblank(&waiting);
                        TimeoutAction::Drop
                    });
                    let f = self.frames.of(output);
                    f.redraw = match token {
                        Ok(token) => Redraw::WaitingForEstimatedVblank { token, queued: false },
                        Err(_) => Redraw::Idle,
                    };
                }
            }
            // A spring that moved less than a pixel this frame still has frames to go: another
            // try halfway to the vblank, so a frame that does move still makes it.
            if self.is_animating() {
                self.retry_frame(output, self.refresh_of(output) / 2);
            }
        }
        self.space.refresh();
        self.popups.cleanup();
        self.flush_clients();
    }

    /// `output`'s frame did not reach the screen: it draws again a refresh later.
    /// The first frame in a mode just set failed: the displays decide what now, after this frame.
    pub fn display_unfit(&mut self, output: &Output, proving: crate::outputs::Proving) {
        let output = output.clone();
        self.loop_handle.insert_idle(move |state| state.outputs_unfit(&output, proving));
    }

    pub fn frame_failed(&mut self, output: &Output) {
        self.retry_frame(output, self.refresh_of(output));
    }

    /// `output` draws again `after` from now, unless it already will.
    fn retry_frame(&mut self, output: &Output, after: Duration) {
        if std::mem::replace(&mut self.frames.of(output).retry, true) {
            return;
        }
        let again = output.clone();
        let _ = self.loop_handle.insert_source(Timer::from_duration(after), move |_, _, state| {
            if let Some(f) = state.sub.frames.outputs.iter_mut().find(|f| f.output == again) {
                f.retry = false;
                state.sub.queue_redraw(&again);
            }
            TimeoutAction::Drop
        });
    }

    /// The vblank a display that drew nothing new would have had.
    fn estimated_vblank(&mut self, output: &Output) {
        let Some(f) = self.frames.outputs.iter_mut().find(|f| &f.output == output) else { return };
        let Redraw::WaitingForEstimatedVblank { queued, .. } = f.redraw else { return };
        f.redraw = if queued { Redraw::Queued } else { Redraw::Idle };
        self.send_frames(output);
        self.flush_clients();
    }

    /// `output`'s frame reached the screen: the windows that were in it hear when, and it draws
    /// again to see whether anything moved meanwhile.
    pub fn frame_shown(&mut self, output: &Output, shown: Option<Shown>) {
        let shown = shown.unwrap_or_else(|| Shown { time: self.frames.clock.now().into(), seq: 0, flags: wp_presentation_feedback::Kind::empty() });
        self.perf_shown(output, shown.time.into());
        self.lock_shown(output);
        let refresh = self.refresh_of(output);
        let f = self.frames.of(output);
        f.vblank = Some(shown.time);
        if f.target.take().is_some_and(|target| shown.time > target + refresh / 2) {
            self.perf.missed();
        }
        if self.perf.on {
            self.perf.input.shown(&output.name(), shown.time);
        }
        let moving = self.is_animating() || self.shader_animated();
        let Some(f) = self.frames.outputs.iter_mut().find(|f| &f.output == output) else { return };
        if let Some(mut feedback) = f.feedback.take() {
            // With variable refresh the mode's rate is the fastest the display goes.
            let rate = if crate::outputs::vrr_of(output) == Some(true) { Refresh::Variable(refresh) } else { Refresh::fixed(refresh) };
            feedback.presented::<_, Monotonic>(shown.time, rate, shown.seq, shown.flags);
        }
        // The next frame only if one was asked for meanwhile or something moves on its own: a
        // client drawing at 60 Hz on a faster panel would otherwise be built for twice.
        if let Redraw::WaitingForVblank { queued } = f.redraw {
            if queued || moving {
                f.redraw = Redraw::Queued;
                if let Some(ping) = &self.frames.wake {
                    ping.ping();
                }
            } else {
                f.redraw = Redraw::Idle;
            }
        }
        self.flush_clients();
    }

    /// The presentation feedback of the windows laid out around `output`'s view whose surfaces
    /// were in its frame.
    fn take_feedback(&self, output: &Output, states: &RenderElementStates) -> OutputPresentationFeedback {
        let mut feedback = OutputPresentationFeedback::new(output);
        let view = self.space.output_geometry(output);
        for window in self.space.elements() {
            let here = view.zip(self.space.element_location(window)).is_some_and(|(v, at)| (at.x - v.loc.x).abs() < VIEW_STRIDE / 2);
            if !here {
                continue;
            }
            window.take_presentation_feedback(
                &mut feedback,
                |surface, _| states.element_render_state(Id::from(surface)).map(|_| output.clone()),
                |surface, _| surface_presentation_feedback_flags_from_states(surface, None, states),
            );
        }
        for layer in smithay::desktop::layer_map_for_output(output).layers() {
            layer.take_presentation_feedback(
                &mut feedback,
                |surface, _| states.element_render_state(Id::from(surface)).map(|_| output.clone()),
                |surface, _| surface_presentation_feedback_flags_from_states(surface, None, states),
            );
        }
        feedback
    }

    /// The windows laid out around `output`'s view are told the buffers that would put them on
    /// a plane while they are on one or could be, else the render node's.
    fn send_dmabuf_feedback(&self, output: &Output, states: &RenderElementStates, feedback: &crate::gpu::Feedback) {
        let view = self.space.output_geometry(output);
        for window in self.space.elements() {
            let here = view.zip(self.space.element_location(window)).is_some_and(|(v, at)| (at.x - v.loc.x).abs() < VIEW_STRIDE / 2);
            if here {
                window.send_dmabuf_feedback(
                    output,
                    |surface, _| states.element_render_state(Id::from(surface)).map(|_| output.clone()),
                    |surface, _| smithay::backend::renderer::element::utils::select_dmabuf_feedback(surface, states, &feedback.render, &feedback.scanout),
                );
            }
        }
    }

    /// Frame callbacks for the windows (with their popups) laid out around `output`'s view, and
    /// for those no display shows once they are overdue; for its layer surfaces and lock surface.
    fn send_frames(&self, output: &Output) {
        let time = self.start_time.elapsed();
        let view = self.space.output_geometry(output);
        for window in self.space.elements().filter(|w| !self.pip_paused(w)) {
            let here = view.zip(self.space.element_location(window)).is_some_and(|(v, at)| (at.x - v.loc.x).abs() < VIEW_STRIDE / 2);
            window.send_frame(output, time, Some(THROTTLE), |_, _| here.then(|| output.clone()));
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
