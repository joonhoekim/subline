//! What drives the displays: the device (DRM and libinput), or nothing at all for tests. The
//! backend only carries out what common code decides: turning displays on and off, drawing a
//! display's frame, and the frame's stages that need its renderer.

use std::{path::Path, time::Duration};

use smithay::{
    backend::{allocator::dmabuf::Dmabuf, renderer::element::RenderElementStates},
    output::{Mode, Output, PhysicalProperties, Scale, Subpixel},
};

use crate::{
    headless::Headless,
    outputs::{Head, HeadTarget},
    rotation::Rotation,
    state::Subline,
    udev::Udev,
};

pub enum Backend {
    Udev(Box<Udev>),
    Headless(Headless),
}

/// What the backend can do and what it is, set once when it starts.
#[derive(Debug, Clone, Copy, Default)]
pub struct BackendCaps {
    /// Displays are simulated: tests may plug and unplug them.
    pub simulated: bool,
    /// Drives the displays itself (KMS): the built-in panel's scale is subline's to choose.
    pub drm: bool,
    /// Input comes from libinput, which says which touchscreens there are.
    pub libinput: bool,
    /// Can animate a rotation (a GLES shader over a capture).
    pub turn: bool,
    /// Draws with GLES: a screen shader can run.
    pub shader: bool,
    /// Takes clients' dmabufs.
    pub dmabuf: bool,
    /// Haptics motors may be there.
    pub haptics: bool,
}

/// How a display's frame went.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// Not drawn: the screen is off, the session elsewhere, or the display gone.
    Skipped,
    /// Drawn, but nothing changed: nothing went to the screen.
    Empty,
    /// A frame went to the screen; it is shown at the next vblank.
    Submitted,
}

/// What the backend measured of a frame.
pub struct Rendered {
    pub outcome: Outcome,
    pub build: Duration,
    pub render: Option<Duration>,
    pub submit: Option<Duration>,
    pub elements: usize,
    /// What became of each element, for presentation feedback.
    pub states: Option<RenderElementStates>,
    /// A rotation is being animated on this display.
    pub turning: bool,
    pub scanout: crate::perf::Scanout,
    /// The buffers a surface on the display is told of (on the device).
    pub feedback: Option<crate::gpu::Feedback>,
}

impl Rendered {
    pub fn skipped() -> Self {
        Self {
            outcome: Outcome::Skipped,
            build: Duration::ZERO,
            render: None,
            submit: None,
            elements: 0,
            states: None,
            turning: false,
            scanout: Default::default(),
            feedback: None,
        }
    }
}

/// An output for `head`, set up as `target` asks: the same for every backend.
pub fn make_output(head: &Head, target: &HeadTarget) -> Output {
    let output = Output::new(
        head.name.clone(),
        PhysicalProperties {
            size: head.size_mm.into(),
            subpixel: Subpixel::Unknown,
            make: head.make.clone(),
            model: head.model.clone(),
            serial_number: head.serial.clone(),
        },
    );
    output.change_current_state(
        Some(target.mode),
        Some(target.transform),
        Some(Scale::Fractional(target.scale)),
        None,
    );
    output.set_preferred(head.preferred_mode());
    output
        .user_data()
        .insert_if_missing(|| crate::displays::DisplayId(head.id()));
    output
}

impl Backend {
    /// The event source holding the seat open, where there is one.
    pub fn seat_source(&self) -> Option<smithay::reexports::calloop::RegistrationToken> {
        match self {
            Self::Udev(udev) => Some(udev.seat_source()),
            _ => None,
        }
    }

    pub fn caps(&self) -> BackendCaps {
        match self {
            Self::Udev(_) => BackendCaps {
                drm: true,
                libinput: true,
                turn: true,
                shader: true,
                dmabuf: true,
                haptics: true,
                ..Default::default()
            },
            Self::Headless(Headless::Gpu(_)) => BackendCaps {
                simulated: true,
                turn: true,
                shader: true,
                dmabuf: true,
                ..Default::default()
            },
            Self::Headless(_) => BackendCaps {
                simulated: true,
                ..Default::default()
            },
        }
    }

    /// Drives the head with this set-up: an output made for it, to be shown.
    pub fn enable(&mut self, head: &Head, target: &HeadTarget) -> Result<Output, String> {
        match self {
            Self::Udev(udev) => udev.enable(head, target),
            Self::Headless(_) => Ok(make_output(head, target)),
        }
    }

    /// What `output`'s CRTC can do with colour.
    pub fn color_hardware(&self, output: &Output) -> crate::color::Hardware {
        match self {
            Self::Udev(udev) => udev.color_hardware(output),
            _ => Default::default(),
        }
    }

    /// Stops driving it; its output is to be shown no more.
    pub fn disable(&mut self, name: &str) -> Result<(), String> {
        match self {
            Self::Udev(udev) => {
                udev.disable(name);
                Ok(())
            }
            Self::Headless(headless) => {
                headless.forget(name);
                Ok(())
            }
        }
    }

    /// Displays in a leaner layout go back to the one gbm picks: another went away.
    pub fn retile(&mut self) {
        if let Self::Udev(udev) = self {
            udev.retile();
        }
    }

    /// A display drawn in its next leaner layout, if it has one.
    pub fn redo_lean(&mut self, output: &Output, proving: Option<crate::outputs::Proving>) -> bool {
        match self {
            Self::Udev(udev) => udev.redo_lean(output, proving),
            _ => false,
        }
    }

    pub fn set_mode(&mut self, output: &Output, mode: Mode) -> Result<(), String> {
        match self {
            Self::Udev(udev) => udev.set_mode(output, mode),
            Self::Headless(_) => {
                output.change_current_state(Some(mode), None, None, None);
                Ok(())
            }
        }
    }

    /// Whether frames reach the screen now: not while the session is elsewhere.
    pub fn live(&self) -> bool {
        match self {
            Self::Udev(udev) => udev.live(),
            Self::Headless(_) => true,
        }
    }

    /// The screen is off: what `output` showed is let go of.
    pub fn blank(&mut self, output: &Output) {
        match self {
            Self::Udev(udev) => udev.blank(output),
            Self::Headless(_) => {}
        }
    }

    /// Builds `output`'s frame and sends it to the screen if anything changed.
    pub fn render(&mut self, sub: &mut Subline, output: &Output) -> Rendered {
        match self {
            Self::Udev(udev) => udev.render(sub, output),
            Self::Headless(headless) => headless.render(sub, output),
        }
    }

    /// Captures `output` as it stands before it turns to `to`, for the turn to start from.
    pub fn capture_turn(&mut self, sub: &mut Subline, output: &Output, to: Rotation) {
        match self {
            Self::Udev(udev) => udev.capture_turn(sub, output, to),
            Self::Headless(headless) => headless.capture_turn(sub, output, to),
        }
    }

    /// `shot` as the screen is drawn now, with the renderer that draws it: RGBA rows from the
    /// top, and its size. As shown, through the frame's last stage on the GPU, so the screen
    /// shader shows as on the screen.
    pub fn shot(
        &mut self,
        sub: &mut Subline,
        shot: &crate::screenshot::Shot,
        rendition: subline_ipc::Rendition,
    ) -> Result<(Vec<u8>, (u32, u32)), String> {
        if rendition == subline_ipc::Rendition::AsShown {
            let staged = match self {
                Self::Udev(udev) => Some(udev.staged()),
                Self::Headless(headless) => headless.staged(),
            };
            if let Some((renderer, stages)) = staged {
                return sub.shot_staged(renderer, stages, shot);
            }
        }
        match self {
            Self::Udev(udev) => sub.shot_with(udev.renderer(), shot, rendition),
            Self::Headless(headless) => match headless.renderer() {
                Some(renderer) => sub.shot_with(renderer, shot, rendition),
                None => sub.shot_cpu(shot, rendition),
            },
        }
    }

    /// `output` as shown, written to `path`: headless reads what its buffer holds, the frames
    /// drawn so far damage by damage; a device draws it as shown anew.
    pub fn shown(&mut self, sub: &mut Subline, output: &Output, path: &Path) -> Result<(), String> {
        match self {
            Self::Headless(headless) => headless.shown(output, path),
            Self::Udev(_) => self
                .shot(
                    sub,
                    &crate::screenshot::Shot::Display(output.clone()),
                    subline_ipc::Rendition::AsShown,
                )
                .and_then(|(rgba, size)| crate::screenshot::save_png(path, &rgba, size)),
        }
    }

    /// The screen sharing picker's picture of `output`, made with the renderer that draws it.
    pub fn chooser_thumb(&mut self, sub: &mut Subline, output: &Output) {
        match self {
            Self::Udev(udev) => sub.chooser_thumb_with(udev.renderer(), output),
            Self::Headless(headless) => match headless.renderer() {
                Some(renderer) => sub.chooser_thumb_with(renderer, output),
                None => match smithay::backend::renderer::pixman::PixmanRenderer::new() {
                    Ok(mut renderer) => sub.chooser_thumb_with(&mut renderer, output),
                    Err(err) => tracing::warn!(?err, "screen share picker"),
                },
            },
        }
    }

    /// Copies clients asked for, made with the renderer that draws `output`.
    pub fn capture(
        &mut self,
        sub: &mut Subline,
        output: &Output,
        captures: Vec<crate::capture::Capture>,
    ) {
        match self {
            Self::Udev(udev) => sub.capture_with(udev.renderer(), output, captures),
            Self::Headless(headless) => match headless.renderer() {
                Some(renderer) => sub.capture_with(renderer, output, captures),
                None => match smithay::backend::renderer::pixman::PixmanRenderer::new() {
                    Ok(mut renderer) => sub.capture_with(&mut renderer, output, captures),
                    Err(err) => tracing::warn!(?err, "screen capture"),
                },
            },
        }
    }

    pub fn import_dmabuf(&mut self, dmabuf: &Dmabuf) -> bool {
        match self {
            Self::Udev(udev) => udev.import_dmabuf(dmabuf),
            Self::Headless(headless) => headless.import_dmabuf(dmabuf),
        }
    }
}
