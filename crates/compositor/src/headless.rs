use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use smithay::{
    backend::{
        allocator::{Fourcc, dmabuf::Dmabuf, gbm::GbmDevice},
        egl::{EGLContext, EGLDisplay},
        renderer::{
            Bind, ImportDma, Offscreen,
            damage::OutputDamageTracker,
            gles::{GlesRenderbuffer, GlesRenderer},
            pixman::PixmanRenderer,
        },
    },
    output::{Mode, Output},
    reexports::{
        calloop::timer::{TimeoutAction, Timer},
        pixman::{FormatCode, Image},
        wayland_protocols::wp::presentation_time::server::wp_presentation_feedback,
    },
    utils::{DeviceFd, Physical, Size, Transform},
};

use crate::{
    backend::{Outcome, Rendered},
    frame::Shown,
    gpu::{GpuFrame, GpuStages},
    outputs::Head,
    render::clear,
    rotation::Rotation,
    state::{State, Subline},
    turn::Turn,
};

/// Displays that are not there, each drawn into an image of its own at its own refresh as on a
/// device: on the CPU, or with `--gpu` on a GPU's render node, which needs no seat and so runs
/// beside a live session.
pub enum Headless {
    Cpu(Vec<(Output, Option<Canvas>)>),
    Gpu(Box<Gpu>),
}

impl Default for Headless {
    fn default() -> Self {
        Self::Cpu(Vec::new())
    }
}

/// The render node `--gpu` draws on: the one named, else the first there is.
pub fn render_node(named: Option<&str>) -> Result<PathBuf, String> {
    if let Some(path) = named {
        return Ok(PathBuf::from(path));
    }
    let mut nodes: Vec<PathBuf> = std::fs::read_dir("/dev/dri")
        .map_err(|e| format!("/dev/dri: {e}"))?
        .filter_map(|e| Some(e.ok()?.path()))
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("renderD"))
        })
        .collect();
    nodes.sort();
    nodes
        .into_iter()
        .next()
        .ok_or_else(|| "no render node in /dev/dri".into())
}

/// A display that is not there, `size` in physical pixels; `scale` makes the logical size
/// smaller, as on a HiDPI panel. The first stands for the built-in panel. Besides its own size
/// it offers a few more modes to switch to.
fn plug(state: &mut Subline, name: String, size: (i32, i32), scale: f64, builtin: bool) {
    let mut modes = vec![
        Mode {
            size: size.into(),
            refresh: 60_000,
        },
        Mode {
            size: size.into(),
            refresh: 30_000,
        },
        Mode {
            size: size.into(),
            refresh: 120_000,
        },
    ];
    for extra in [(1920, 1080), (1280, 720)] {
        if extra != size {
            modes.push(Mode {
                size: extra.into(),
                refresh: 60_000,
            });
        }
    }
    let serial = state.outputs.heads.len().to_string();
    state.head_added(Head {
        name,
        make: "subline".into(),
        model: "headless".into(),
        serial,
        size_mm: (0, 0),
        modes,
        preferred: 0,
        builtin,
        scale,
        transform: Transform::Normal,
        off: false,
        place: None,
    });
}

pub fn start(state: &mut State, outputs: &[((i32, i32), Option<f64>)], scale: f64) {
    for (i, &(size, own_scale)) in outputs.iter().enumerate() {
        let name = if i == 0 {
            "headless".to_owned()
        } else {
            format!("headless-{}", i + 1)
        };
        plug(
            state,
            name,
            size,
            own_scale.unwrap_or(if i == 0 { scale } else { 1.0 }),
            i == 0,
        );
    }
    if let Err(err) = state.outputs_plugged() {
        tracing::warn!(%err, "displays");
    }
    state.request_redraw();
}

impl Headless {
    /// Draws with GLES on the render node at `path`; clients may hand over dmabufs for it.
    pub fn gpu(sub: &mut Subline, path: &Path) -> Result<Self, Box<dyn std::error::Error>> {
        let file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(path)
            .map_err(|e| format!("{}: {e}", path.display()))?;
        let gbm = GbmDevice::new(DeviceFd::from(std::os::fd::OwnedFd::from(file)))?;
        // Safety: the display lives as long as the renderer that owns its context.
        let display = unsafe { EGLDisplay::new(gbm)? };
        let context = EGLContext::new(&display)?;
        let mut renderer = unsafe { GlesRenderer::new(context)? };
        let stages = GpuStages::new(&mut renderer)?;
        crate::gpu::dmabuf_global(sub, &renderer)?;
        tracing::info!(path = %path.display(), "headless on the GPU");
        Ok(Self::Gpu(Box::new(Gpu {
            renderer,
            stages,
            canvases: Vec::new(),
        })))
    }

    pub fn forget(&mut self, name: &str) {
        match self {
            Self::Cpu(canvases) => canvases.retain(|(o, _)| o.name() != name),
            Self::Gpu(gpu) => {
                let Gpu {
                    canvases, stages, ..
                } = &mut **gpu;
                for c in canvases.iter().filter(|c| c.output.name() == name) {
                    stages.shader.forget(&c.output);
                }
                canvases.retain(|c| c.output.name() != name);
            }
        }
    }

    pub fn renderer(&mut self) -> Option<&mut GlesRenderer> {
        match self {
            Self::Cpu(_) => None,
            Self::Gpu(gpu) => Some(&mut gpu.renderer),
        }
    }

    /// The renderer and the stages a frame goes through on it, on the GPU.
    pub fn staged(&mut self) -> Option<(&mut GlesRenderer, &mut GpuStages)> {
        match self {
            Self::Cpu(_) => None,
            Self::Gpu(gpu) => Some((&mut gpu.renderer, &mut gpu.stages)),
        }
    }

    pub fn capture_turn(&mut self, sub: &mut Subline, output: &Output, to: Rotation) {
        let Self::Gpu(gpu) = self else { return };
        if let Some(turn) = GpuStages::capture_turn(&mut gpu.renderer, sub, output, to)
            && let Some(canvas) = gpu.canvas(output)
        {
            canvas.turn = Some(turn);
        }
    }

    /// What `output`'s buffer holds, frame upon frame as they were drawn: in the display's own
    /// pixels, after the screen shader.
    pub fn shown(&mut self, output: &Output, path: &Path) -> Result<(), String> {
        let (rgba, size) = match self {
            Self::Cpu(canvases) => {
                let canvas = canvases
                    .iter()
                    .find(|(o, _)| o == output)
                    .and_then(|(_, c)| c.as_ref())
                    .ok_or("nothing drawn yet")?;
                (crate::screenshot::pixman_rgba(&canvas.image), canvas.size)
            }
            Self::Gpu(gpu) => {
                let Gpu {
                    renderer, canvases, ..
                } = &mut **gpu;
                let canvas = canvases
                    .iter_mut()
                    .find(|c| &c.output == output && !c.fresh)
                    .ok_or("nothing drawn yet")?;
                let target = renderer
                    .bind(&mut canvas.buffer)
                    .map_err(|e| e.to_string())?;
                (
                    crate::screenshot::gles_rgba(renderer, &target, canvas.size)?,
                    canvas.size,
                )
            }
        };
        crate::screenshot::save_png(path, &rgba, (size.w as u32, size.h as u32))
    }

    pub fn import_dmabuf(&mut self, dmabuf: &Dmabuf) -> bool {
        self.renderer()
            .is_some_and(|r| r.import_dmabuf(dmabuf, None).is_ok())
    }

    /// Draws `output`'s frame into its image; one that changed is shown at its next vblank.
    pub fn render(&mut self, sub: &mut Subline, output: &Output) -> Rendered {
        if sub.displays.named(&output.name()).as_ref() != Some(output) {
            return Rendered::skipped();
        }
        let rendered = match self {
            Self::Cpu(canvases) => {
                let size = output.current_mode().map(|m| m.size);
                let i = match canvases
                    .iter()
                    .position(|(o, c)| o == output && c.as_ref().map(|c| c.size) == size)
                {
                    Some(i) => i,
                    None => {
                        canvases.retain(|(o, _)| o != output);
                        canvases.push((output.clone(), Canvas::new(output)));
                        canvases.len() - 1
                    }
                };
                let Some(canvas) = &mut canvases[i].1 else {
                    return Rendered::skipped();
                };
                canvas.draw(sub, output)
            }
            Self::Gpu(gpu) => gpu.draw(sub, output),
        };
        if rendered.outcome == Outcome::Submitted {
            let shown = output.clone();
            // Its vblanks come every refresh whatever is drawn, as a CRTC's: the frame is shown at
            // the first after it was done.
            let (now, refresh) = (sub.monotonic(), sub.refresh_of(output));
            let seq = (now.as_nanos() / refresh.as_nanos()) as u64 + 1;
            let time = Duration::from_nanos(seq * refresh.as_nanos() as u64);
            let _ = sub.loop_handle.insert_source(
                Timer::from_duration(time - now),
                move |_, _, state| {
                    state.sub.frame_shown(
                        &shown,
                        Some(Shown {
                            time,
                            seq,
                            flags: wp_presentation_feedback::Kind::empty(),
                        }),
                    );
                    TimeoutAction::Drop
                },
            );
        }
        rendered
    }
}

impl State {
    /// A display plugged in, for testing what follows.
    pub fn headless_add(&mut self, size: [i32; 2], scale: Option<f64>) -> Result<(), String> {
        if !self.caps.simulated {
            return Err("only headless displays can be added".into());
        }
        if size[0] <= 0 || size[1] <= 0 {
            return Err(format!("bad size {}x{}", size[0], size[1]));
        }
        let name = (2..)
            .map(|n| format!("headless-{n}"))
            .find(|n| !self.outputs.heads.iter().any(|h| h.name == *n))
            .unwrap();
        plug(self, name, (size[0], size[1]), scale.unwrap_or(1.0), false);
        self.outputs_plugged()
    }

    /// A monitor with the same EDID as display `of`, plugged in through MST port path `mst` or
    /// on a connector of its own.
    pub fn headless_add_twin(&mut self, of: &str, mst: Option<String>) -> Result<(), String> {
        if !self.caps.simulated {
            return Err("only headless displays can be added".into());
        }
        let twin = self
            .outputs
            .heads
            .iter()
            .find(|h| h.name == of && !h.builtin)
            .cloned()
            .ok_or_else(|| format!("no monitor {of}"))?;
        let name = (2..)
            .map(|n| format!("headless-{n}"))
            .find(|n| !self.outputs.heads.iter().any(|h| h.name == *n))
            .unwrap();
        self.head_added(Head {
            name,
            off: false,
            place: mst.map(|p| format!("mst-{p}")),
            ..twin
        });
        self.outputs_plugged()
    }

    /// A display unplugged; the main one stays.
    pub fn headless_remove(&mut self, name: &str) -> Result<(), String> {
        if !self.caps.simulated {
            return Err("only headless displays can be removed".into());
        }
        if !self
            .outputs
            .heads
            .iter()
            .any(|h| h.name == name && !h.builtin)
        {
            return Err(format!("no display {name} to remove"));
        }
        if let Some(output) = self.displays.named(name) {
            self.remove_output(&output, false);
        }
        if let crate::backend::Backend::Headless(headless) = &mut self.backend {
            headless.forget(name);
        }
        self.head_removed(name);
        self.outputs_plugged()
    }
}

/// A display's picture, drawn on the CPU so the drawing path is tested too, in the display's
/// own pixels and turned as its transform says.
pub struct Canvas {
    size: Size<i32, Physical>,
    renderer: PixmanRenderer,
    image: Image<'static, 'static>,
    damage: OutputDamageTracker,
}

impl Canvas {
    fn new(output: &Output) -> Option<Self> {
        let size = output.current_mode()?.size;
        Some(Self {
            size,
            renderer: PixmanRenderer::new().ok()?,
            image: Image::new(FormatCode::A8R8G8B8, size.w as usize, size.h as usize, true).ok()?,
            damage: OutputDamageTracker::from_output(output),
        })
    }

    fn draw(&mut self, state: &mut Subline, output: &Output) -> Rendered {
        let Ok(mut framebuffer) = self.renderer.bind(&mut self.image) else {
            return Rendered::skipped();
        };
        let started = Instant::now();
        let elements = state.output_elements(
            &mut self.renderer,
            output,
            output.current_scale().fractional_scale(),
            subline_ipc::Rendition::AsShown,
        );
        let build = started.elapsed();
        let rendering = Instant::now();
        // The image keeps the last frame: only what changed is drawn again.
        let (drawn, states) = match self.damage.render_output(
            &mut self.renderer,
            &mut framebuffer,
            1,
            &elements,
            clear(),
        ) {
            Ok(result) => (result.damage.is_some(), Some(result.states)),
            Err(_) => (false, None),
        };
        let outcome = if drawn {
            Outcome::Submitted
        } else {
            Outcome::Empty
        };
        Rendered {
            outcome,
            build,
            render: Some(rendering.elapsed()),
            submit: None,
            elements: elements.len(),
            states,
            turning: false,
            scanout: Default::default(),
            feedback: None,
        }
    }
}

/// The GPU and each display's buffer on it.
pub struct Gpu {
    renderer: GlesRenderer,
    stages: GpuStages,
    canvases: Vec<GpuCanvas>,
}

/// A display's picture on the GPU, kept from frame to frame so only what changed is drawn again,
/// in the display's own pixels and turned as its transform says, as a CRTC would scan it out.
struct GpuCanvas {
    output: Output,
    size: Size<i32, Physical>,
    buffer: GlesRenderbuffer,
    damage: OutputDamageTracker,
    fresh: bool,
    turn: Option<Turn>,
}

impl Gpu {
    /// `output`'s canvas, made anew when its mode changed.
    fn canvas(&mut self, output: &Output) -> Option<&mut GpuCanvas> {
        let size = output.current_mode()?.size;
        let i = match self
            .canvases
            .iter()
            .position(|c| &c.output == output && c.size == size)
        {
            Some(i) => i,
            None => {
                let turn = self
                    .canvases
                    .iter_mut()
                    .find(|c| &c.output == output)
                    .and_then(|c| c.turn.take());
                self.canvases.retain(|c| &c.output != output);
                let buffer: GlesRenderbuffer = self
                    .renderer
                    .create_buffer(Fourcc::Xrgb8888, (size.w, size.h).into())
                    .inspect_err(|err| tracing::warn!(?err, "headless buffer"))
                    .ok()?;
                self.canvases.push(GpuCanvas {
                    output: output.clone(),
                    size,
                    buffer,
                    damage: OutputDamageTracker::from_output(output),
                    fresh: true,
                    turn,
                });
                self.canvases.len() - 1
            }
        };
        Some(&mut self.canvases[i])
    }

    /// `render` is issuing the GL calls; `submit` is waiting for the GPU to carry them out, where
    /// a device would hand the frame to the CRTC.
    fn draw(&mut self, sub: &mut Subline, output: &Output) -> Rendered {
        if self.canvas(output).is_none() {
            return Rendered::skipped();
        }
        let Gpu {
            renderer,
            stages,
            canvases,
        } = self;
        let Some(canvas) = canvases.iter_mut().find(|c| &c.output == output) else {
            return Rendered::skipped();
        };
        let GpuFrame {
            elements,
            build,
            shading,
            offscreen,
        } = stages.frame(renderer, sub, output, &mut canvas.turn);
        let rendering = Instant::now();
        let age = if canvas.fresh { 0 } else { 1 };
        let result = match renderer.bind(&mut canvas.buffer) {
            Ok(mut target) => canvas
                .damage
                .render_output(renderer, &mut target, age, &elements, clear())
                .map(|r| (r.damage.is_some(), r.states, r.sync))
                .map_err(|e| format!("{e:?}")),
            Err(err) => Err(err.to_string()),
        };
        let render = shading + rendering.elapsed();
        let turning = canvas.turn.is_some();
        match result {
            Ok((drawn, states, sync)) => {
                canvas.fresh = false;
                let finishing = Instant::now();
                if let Err(err) = sync.wait() {
                    tracing::warn!(?err, "headless frame");
                }
                let outcome = if drawn {
                    Outcome::Submitted
                } else {
                    Outcome::Empty
                };
                let submit = drawn.then(|| finishing.elapsed());
                Rendered {
                    outcome,
                    build,
                    render: Some(render),
                    submit,
                    elements: elements.len(),
                    states: Some(offscreen.unwrap_or(states)),
                    turning,
                    scanout: Default::default(),
                    feedback: None,
                }
            }
            Err(err) => {
                tracing::warn!(%err, "headless frame");
                canvas.fresh = true;
                Rendered {
                    outcome: Outcome::Empty,
                    build,
                    render: Some(render),
                    submit: None,
                    elements: elements.len(),
                    states: None,
                    turning,
                    scanout: Default::default(),
                    feedback: None,
                }
            }
        }
    }
}
