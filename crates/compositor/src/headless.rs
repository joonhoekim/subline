use std::{
    cell::Cell,
    rc::Rc,
    time::{Duration, Instant},
};

use smithay::{
    backend::renderer::{Bind, damage::OutputDamageTracker, pixman::PixmanRenderer},
    output::{Mode, Output, PhysicalProperties, Scale, Subpixel},
    reexports::{
        calloop::{
            EventLoop, ping,
            timer::{TimeoutAction, Timer},
        },
        pixman::{FormatCode, Image},
    },
    utils::Transform,
};

use crate::{
    outputs::{Head, Target},
    perf::Presented,
    render::CLEAR,
    state::Subline,
};

const FRAME: Duration = Duration::from_millis(16);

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

struct Backend;

impl crate::outputs::Backend for Backend {
    fn enable(&mut self, _state: &mut Subline, head: &Head, target: &Target) -> Result<Output, String> {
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
        output.change_current_state(Some(target.mode), Some(target.transform), Some(Scale::Fractional(target.scale)), Some((0, 0).into()));
        output.set_preferred(head.preferred_mode());
        Ok(output)
    }

    fn disable(&mut self, _state: &mut Subline, _name: &str) {}

    fn set_mode(&mut self, _state: &mut Subline, output: &Output, mode: Mode) -> Result<(), String> {
        output.change_current_state(Some(mode), None, None, None);
        Ok(())
    }
}

pub fn init(event_loop: &mut EventLoop<Subline>, state: &mut Subline, outputs: &[((i32, i32), Option<f64>)], scale: f64) {
    state.headless = true;
    state.cursor.drawn = true;
    state.outputs.backend = Some(Box::new(Backend));
    for (i, &(size, own_scale)) in outputs.iter().enumerate() {
        let name = if i == 0 { "headless".to_owned() } else { format!("headless-{}", i + 1) };
        plug(state, name, size, own_scale.unwrap_or(if i == 0 { scale } else { 1.0 }), i == 0);
    }
    if let Err(err) = state.outputs_plugged() {
        tracing::warn!(%err, "displays");
    }

    let wanted = Rc::new(Cell::new(true));
    let (ping, wake) = ping::make_ping().expect("ping");
    let w = wanted.clone();
    event_loop.handle().insert_source(wake, move |(), _, _| w.set(true)).unwrap();
    state.redraw = Some(ping);

    // Each display's next vblank; the timer wakes for the earliest.
    let mut due: Vec<(Output, Instant)> = Vec::new();
    // Displays asked for a frame since they last drew.
    let mut asked: Vec<Output> = Vec::new();
    let mut canvases: Vec<(Output, Option<Canvas>)> = Vec::new();
    event_loop
        .handle()
        .insert_source(Timer::from_duration(FRAME), move |_, _, state| {
            let now = Instant::now();
            let outputs: Vec<Output> = state.displays.list.iter().map(|s| s.output.clone()).collect();
            due.retain(|(o, _)| outputs.contains(o));
            canvases.retain(|(o, _)| outputs.contains(o));
            if wanted.replace(false) {
                asked = outputs.clone();
            }
            asked.retain(|o| outputs.contains(o));
            for output in outputs {
                let at = match due.iter_mut().find(|(o, _)| *o == output) {
                    Some((_, at)) => at,
                    None => {
                        due.push((output.clone(), now));
                        &mut due.last_mut().unwrap().1
                    }
                };
                if *at > now {
                    continue;
                }
                let refresh = state.refresh_of(&output);
                *at += refresh;
                if *at <= now {
                    *at = now + refresh;
                }
                state.frame_begin();
                // As on a device: a frame when something asked for one, and on while anything moves.
                let draw = asked.iter().position(|o| *o == output).map(|i| asked.remove(i)).is_some() || state.is_animating();
                if draw {
                    let size = output.current_mode().map(|m| m.size);
                    let i = match canvases.iter().position(|(o, c)| *o == output && c.as_ref().map(|c| c.size) == size) {
                        Some(i) => i,
                        None => {
                            canvases.retain(|(o, _)| *o != output);
                            canvases.push((output.clone(), Canvas::new(&output)));
                            canvases.len() - 1
                        }
                    };
                    if let Some(canvas) = &mut canvases[i].1 {
                        state.perf_shown(&output, Instant::now());
                        canvas.draw(state, &output);
                    }
                }
                state.frame_done(&output, draw);
            }
            if due.is_empty() {
                state.frame_begin();
                return TimeoutAction::ToDuration(FRAME);
            }
            TimeoutAction::ToInstant(due.iter().map(|(_, at)| *at).min().unwrap())
        })
        .unwrap();
}

impl Subline {
    /// A display plugged in, for testing what follows.
    pub fn headless_add(&mut self, size: [i32; 2], scale: Option<f64>) -> Result<(), String> {
        if !self.headless {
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
        if !self.headless {
            return Err("only headless displays can be removed".into());
        }
        if !self.outputs.heads.iter().any(|h| h.name == name && !h.builtin) {
            return Err(format!("no display {name} to remove"));
        }
        if let Some(output) = self.displays.named(name) {
            self.remove_output(&output, false);
        }
        self.head_removed(name);
        self.outputs_plugged()
    }
}

/// Headless draws nothing, except while frames are being timed: then each frame is built and drawn
/// on the CPU, so recording can be tested.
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

    fn draw(&mut self, state: &mut Subline, output: &Output) {
        let Ok(mut framebuffer) = self.renderer.bind(&mut self.image) else { return };
        let primary = state.is_primary(output);
        let elements = state.output_elements(&mut self.renderer, output, output.current_scale().fractional_scale());
        let rendering = std::time::Instant::now();
        let queued = self.damage.render_output(&mut self.renderer, &mut framebuffer, 0, &elements, CLEAR).is_ok_and(|r| r.damage.is_some());
        let render = rendering.elapsed();
        if primary {
            state.paint.end_frame();
        }
        state.perf_frame(output, Presented { render: Some(render), submit: None, elements: elements.len(), queued });
    }
}
