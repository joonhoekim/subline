use std::time::Instant;

use smithay::{
    backend::renderer::{Bind, damage::OutputDamageTracker, pixman::PixmanRenderer},
    output::{Mode, Output},
    reexports::{
        calloop::timer::{TimeoutAction, Timer},
        pixman::{FormatCode, Image},
    },
    utils::Transform,
};

use crate::{
    backend::{Outcome, Rendered},
    outputs::Head,
    render::CLEAR,
    state::{State, Subline},
};

/// Displays that are not there, drawn on the CPU each into an image of its own, each at its own
/// refresh as on a device.
#[derive(Default)]
pub struct Headless {
    canvases: Vec<(Output, Option<Canvas>)>,
}

/// A display that is not there, `size` in physical pixels; `scale` makes the logical size
/// smaller, as on a HiDPI panel. The first stands for the built-in panel. Besides its own size
/// it offers a few more modes to switch to.
fn plug(state: &mut Subline, name: String, size: (i32, i32), scale: f64, builtin: bool) {
    let mut modes = vec![Mode { size: size.into(), refresh: 60_000 }, Mode { size: size.into(), refresh: 30_000 }];
    for extra in [(1920, 1080), (1280, 720)] {
        if extra != size {
            modes.push(Mode { size: extra.into(), refresh: 60_000 });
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
    });
}

pub fn start(state: &mut State, outputs: &[((i32, i32), Option<f64>)], scale: f64) {
    for (i, &(size, own_scale)) in outputs.iter().enumerate() {
        let name = if i == 0 { "headless".to_owned() } else { format!("headless-{}", i + 1) };
        plug(state, name, size, own_scale.unwrap_or(if i == 0 { scale } else { 1.0 }), i == 0);
    }
    if let Err(err) = state.outputs_plugged() {
        tracing::warn!(%err, "displays");
    }
    state.request_redraw();
}

impl Headless {
    pub fn forget(&mut self, name: &str) {
        self.canvases.retain(|(o, _)| o.name() != name);
    }

    /// Draws `output`'s frame into its image; one that changed is shown a refresh later.
    pub fn render(&mut self, sub: &mut Subline, output: &Output) -> Rendered {
        if sub.displays.named(&output.name()).as_ref() != Some(output) {
            return Rendered::skipped();
        }
        let size = output.current_mode().map(|m| m.size);
        let i = match self.canvases.iter().position(|(o, c)| o == output && c.as_ref().map(|c| c.size) == size) {
            Some(i) => i,
            None => {
                self.canvases.retain(|(o, _)| o != output);
                self.canvases.push((output.clone(), Canvas::new(output)));
                self.canvases.len() - 1
            }
        };
        let Some(canvas) = &mut self.canvases[i].1 else { return Rendered::skipped() };
        let rendered = canvas.draw(sub, output);
        if rendered.outcome == Outcome::Submitted {
            let shown = output.clone();
            let _ = sub.loop_handle.insert_source(Timer::from_duration(sub.refresh_of(output)), move |_, _, state| {
                state.sub.frame_shown(&shown, None);
                TimeoutAction::Drop
            });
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
        let name = (2..).map(|n| format!("headless-{n}")).find(|n| !self.outputs.heads.iter().any(|h| h.name == *n)).unwrap();
        plug(self, name, (size[0], size[1]), scale.unwrap_or(1.0), false);
        self.outputs_plugged()
    }

    /// A display unplugged; the main one stays.
    pub fn headless_remove(&mut self, name: &str) -> Result<(), String> {
        if !self.caps.simulated {
            return Err("only headless displays can be removed".into());
        }
        if !self.outputs.heads.iter().any(|h| h.name == name && !h.builtin) {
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

/// A display's picture, drawn on the CPU so the drawing path is tested too.
struct Canvas {
    size: smithay::utils::Size<i32, smithay::utils::Physical>,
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
            damage: OutputDamageTracker::new(size, output.current_scale().fractional_scale(), Transform::Normal),
        })
    }

    fn draw(&mut self, state: &mut Subline, output: &Output) -> Rendered {
        let Ok(mut framebuffer) = self.renderer.bind(&mut self.image) else { return Rendered::skipped() };
        let started = Instant::now();
        let elements = state.output_elements(&mut self.renderer, output, output.current_scale().fractional_scale());
        let build = started.elapsed();
        let rendering = Instant::now();
        // The image keeps the last frame: only what changed is drawn again.
        let (drawn, states) = match self.damage.render_output(&mut self.renderer, &mut framebuffer, 1, &elements, CLEAR) {
            Ok(result) => (result.damage.is_some(), Some(result.states)),
            Err(_) => (false, None),
        };
        let outcome = if drawn { Outcome::Submitted } else { Outcome::Empty };
        Rendered { outcome, build, render: Some(rendering.elapsed()), submit: None, elements: elements.len(), states, turning: false }
    }
}
