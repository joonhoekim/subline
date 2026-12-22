//! ext-image-copy-capture-v1 with ext-image-capture-source-v1: newer grim and
//! xdg-desktop-portal-wlr copy a display, or one window named by ext-foreign-toplevel-list,
//! through it. Smithay keeps the sessions; copies are made at a display's frame (`capture.rs`).
//! Copies wait for damage after the first of each session; the cursor is drawn into a display's
//! copy when the session asks for it (paint_cursors) and is not offered alone.

use smithay::{
    desktop::Window,
    output::{Output, WeakOutput},
    utils::IsAlive,
    wayland::{
        foreign_toplevel_list::ForeignToplevelHandle,
        image_capture_source::{
            ImageCaptureSource, ImageCaptureSourceHandler, OutputCaptureSourceHandler,
            OutputCaptureSourceState, ToplevelCaptureSourceHandler, ToplevelCaptureSourceState,
        },
        image_copy_capture::{
            BufferConstraints, Frame, FrameRef, ImageCopyCaptureHandler, ImageCopyCaptureState,
            Session, SessionRef,
        },
    },
};

use crate::{
    capture::{Capture, Reply, Source},
    state::Subline,
};

pub struct ImageCopyCapture {
    pub copy: ImageCopyCaptureState,
    pub outputs: OutputCaptureSourceState,
    pub toplevels: ToplevelCaptureSourceState,
    /// Dropping a session tells its client it stopped.
    sessions: Vec<Session>,
}

/// A session's number in `Captures`, for what its copies saw.
struct SessionKey(u64);

impl ImageCopyCapture {
    pub fn new(dh: &smithay::reexports::wayland_server::DisplayHandle) -> Self {
        Self {
            copy: ImageCopyCaptureState::new_with_filter::<Subline, _>(dh, super::unrestricted),
            outputs: OutputCaptureSourceState::new_with_filter::<Subline, _>(
                dh,
                super::unrestricted,
            ),
            toplevels: ToplevelCaptureSourceState::new_with_filter::<Subline, _>(
                dh,
                super::unrestricted,
            ),
            sessions: Vec::new(),
        }
    }

    /// The windows copied through a session.
    pub fn windows(&self) -> impl Iterator<Item = Window> {
        self.sessions
            .iter()
            .filter_map(|s| match Subline::capture_source(&s.source())? {
                Source::Window(window) => Some(window),
                Source::Output(_) => None,
            })
    }
}

impl Subline {
    fn capture_source(source: &ImageCaptureSource) -> Option<Source> {
        if let Some(output) = source
            .user_data()
            .get::<WeakOutput>()
            .and_then(|o| o.upgrade())
        {
            return Some(Source::Output(output));
        }
        source
            .user_data()
            .get::<ForeignToplevelHandle>()
            .and_then(Subline::foreign_toplevel_window)
            .filter(|w| w.alive())
            .map(Source::Window)
    }

    /// Sessions whose display or window is gone are stopped.
    pub fn image_capture_drop_gone(&mut self) {
        let outputs: Vec<Output> = self
            .displays
            .list
            .iter()
            .map(|d| d.output.clone())
            .chain(self.displays.mirrors.iter().map(|m| m.output.clone()))
            .collect();
        self.protocols.image_copy_capture.sessions.retain(|s| {
            match Subline::capture_source(&s.source()) {
                Some(Source::Output(o)) => outputs.contains(&o),
                Some(Source::Window(_)) => true,
                None => false,
            }
        });
    }
}

impl ImageCaptureSourceHandler for Subline {}

impl OutputCaptureSourceHandler for Subline {
    fn output_capture_source_state(&mut self) -> &mut OutputCaptureSourceState {
        &mut self.protocols.image_copy_capture.outputs
    }

    fn output_source_created(&mut self, source: ImageCaptureSource, output: &Output) {
        source
            .user_data()
            .insert_if_missing_threadsafe(|| output.downgrade());
    }
}

impl ToplevelCaptureSourceHandler for Subline {
    fn toplevel_capture_source_state(&mut self) -> &mut ToplevelCaptureSourceState {
        &mut self.protocols.image_copy_capture.toplevels
    }

    fn toplevel_source_created(
        &mut self,
        source: ImageCaptureSource,
        toplevel: ForeignToplevelHandle,
    ) {
        source.user_data().insert_if_missing(|| toplevel);
    }
}

impl ImageCopyCaptureHandler for Subline {
    fn image_copy_capture_state(&mut self) -> &mut ImageCopyCaptureState {
        &mut self.protocols.image_copy_capture.copy
    }

    fn capture_constraints(&mut self, source: &ImageCaptureSource) -> Option<BufferConstraints> {
        let source = Subline::capture_source(source)?;
        Some(self.captures.constraints(self.capture_size(&source)?))
    }

    fn new_session(&mut self, session: Session) {
        let key = self.captures.key();
        session.user_data().insert_if_missing(|| SessionKey(key));
        self.protocols.image_copy_capture.sessions.push(session);
    }

    fn frame(&mut self, session: &SessionRef, frame: Frame) {
        let Some(source) = Subline::capture_source(&session.source()) else {
            frame.fail(smithay::wayland::image_copy_capture::CaptureFailureReason::Stopped);
            return;
        };
        let Some(size) = self.capture_size(&source) else {
            frame.fail(smithay::wayland::image_copy_capture::CaptureFailureReason::Unknown);
            return;
        };
        let key = session.user_data().get::<SessionKey>().map(|k| k.0);
        let buffer = frame.buffer();
        self.capture(Capture {
            source,
            buffer,
            region: smithay::utils::Rectangle::from_size(size),
            damage: key,
            cursor: session.draw_cursor(),
            reply: Reply::Ext(frame, session.clone()),
        });
    }

    fn frame_aborted(&mut self, frame: FrameRef) {
        self.captures.abandon_ext(&frame);
    }

    fn session_destroyed(&mut self, session: SessionRef) {
        if let Some(key) = session.user_data().get::<SessionKey>() {
            self.captures.forget(key.0);
        }
        self.protocols
            .image_copy_capture
            .sessions
            .retain(|s| **s != session);
    }
}
