//! What every backend does around a display's frame: the animations move on once per turn of
//! the event loop, whichever display draws first, and after the frame the windows laid out on
//! that display hear it was shown.

use std::time::Duration;

use smithay::{
    output::Output,
    reexports::calloop::{
        RegistrationToken,
        timer::{TimeoutAction, Timer},
    },
};

use crate::{displays::VIEW_STRIDE, state::Subline};

/// Windows no display shows still hear about once a second, as niri does.
const THROTTLE: Duration = Duration::from_millis(995);

#[derive(Default)]
pub struct Frames {
    ticked: bool,
    /// Displays that drew nothing new, waiting for the vblank they would have had.
    waiting: Vec<(Output, RegistrationToken)>,
}

impl Subline {
    /// Moves the animations along to now, unless a display drew already this turn of the loop.
    pub fn frame_begin(&mut self) {
        if !std::mem::replace(&mut self.frames.ticked, true) {
            self.tick_motion();
        }
    }

    /// The event loop went round once.
    pub fn loop_turned(&mut self) {
        self.frames.ticked = false;
    }

    /// After `output` drew: its windows hear now if a frame went out, else at the vblank it would
    /// have had, so a client that commits nothing new waits a refresh as it would on screen.
    pub fn frame_done(&mut self, output: &Output, shown: bool) {
        if shown {
            if let Some(i) = self.frames.waiting.iter().position(|(o, _)| o == output) {
                let (_, token) = self.frames.waiting.remove(i);
                self.loop_handle.remove(token);
            }
            self.send_frames(output);
        } else if !self.frames.waiting.iter().any(|(o, _)| o == output) {
            let waiting = output.clone();
            let timer = Timer::from_duration(self.refresh_of(output));
            let token = self.loop_handle.insert_source(timer, move |_, _, state| {
                state.frames.waiting.retain(|(o, _)| *o != waiting);
                state.send_frames(&waiting);
                let _ = state.display_handle.flush_clients();
                TimeoutAction::Drop
            });
            if let Ok(token) = token {
                self.frames.waiting.push((output.clone(), token));
            }
        }
        self.space.refresh();
        self.popups.cleanup();
        let _ = self.display_handle.flush_clients();
    }

    /// Frame callbacks for the windows (with their popups) laid out around `output`'s view, and
    /// for those no display shows once they are overdue.
    fn send_frames(&self, output: &Output) {
        let time = self.start_time.elapsed();
        let view = self.space.output_geometry(output);
        for window in self.space.elements() {
            let here = view.zip(self.space.element_location(window)).is_some_and(|(v, at)| (at.x - v.loc.x).abs() < VIEW_STRIDE / 2);
            window.send_frame(output, time, Some(THROTTLE), |_, _| here.then(|| output.clone()));
        }
    }

    /// One refresh of `output`.
    pub fn refresh_of(&self, output: &Output) -> Duration {
        let mhz = output.current_mode().map_or(60_000, |m| m.refresh.max(1));
        Duration::from_nanos(1_000_000_000_000 / mhz as u64)
    }
}
