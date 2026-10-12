use std::time::Duration;

use smithay::{
    backend::renderer::{Bind, damage::OutputDamageTracker, pixman::PixmanRenderer},
    output::{Mode, Output, PhysicalProperties, Scale, Subpixel},
    reexports::{
        calloop::{
            EventLoop,
            timer::{TimeoutAction, Timer},
        },
        pixman::{FormatCode, Image},
    },
    utils::Transform,
};

use crate::{perf::Presented, render::CLEAR, state::Subline};

const FRAME: Duration = Duration::from_millis(16);

/// `size` is in physical pixels; `scale` makes the logical size smaller, as on a HiDPI panel.
pub fn init(event_loop: &mut EventLoop<Subline>, state: &mut Subline, size: (i32, i32), scale: f64) {
    let output = Output::new(
        "headless".to_string(),
        PhysicalProperties {
            size: (0, 0).into(),
            subpixel: Subpixel::Unknown,
            make: "subline".into(),
            model: "headless".into(),
            serial_number: "0".into(),
        },
    );
    let _global = output.create_global::<Subline>(&state.display_handle);
    let mode = Mode { size: size.into(), refresh: 60_000 };
    output.change_current_state(Some(mode), None, Some(Scale::Fractional(scale)), Some((0, 0).into()));
    output.set_preferred(mode);
    state.space.map_output(&output, (0, 0));
    state.relayout();

    let mut canvas: Option<Option<Canvas>> = None;
    event_loop
        .handle()
        .insert_source(Timer::from_duration(FRAME), move |_, _, state| {
            state.tick_motion();
            if state.perf.on {
                if let Some(canvas) = canvas.get_or_insert_with(|| Canvas::new(size, scale)) {
                    state.perf.shown(std::time::Instant::now());
                    canvas.draw(state, scale);
                }
            } else {
                canvas = None;
            }
            for window in state.space.elements() {
                window.send_frame(&output, state.start_time.elapsed(), Some(Duration::ZERO), |_, _| {
                    Some(output.clone())
                });
            }
            state.space.refresh();
            state.popups.cleanup();
            let _ = state.display_handle.flush_clients();
            TimeoutAction::ToDuration(FRAME)
        })
        .unwrap();
}

/// Headless draws nothing, except while frames are being timed: then each frame is built and drawn
/// on the CPU, so recording can be tested.
struct Canvas {
    renderer: PixmanRenderer,
    image: Image<'static, 'static>,
    damage: OutputDamageTracker,
}

impl Canvas {
    fn new(size: (i32, i32), scale: f64) -> Option<Self> {
        Some(Self {
            renderer: PixmanRenderer::new().ok()?,
            image: Image::new(FormatCode::A8R8G8B8, size.0 as usize, size.1 as usize, true).ok()?,
            damage: OutputDamageTracker::new(size, scale, Transform::Normal),
        })
    }

    fn draw(&mut self, state: &mut Subline, scale: f64) {
        let Ok(mut framebuffer) = self.renderer.bind(&mut self.image) else { return };
        let elements = state.render_elements(&mut self.renderer, scale);
        let rendering = std::time::Instant::now();
        let queued = self.damage.render_output(&mut self.renderer, &mut framebuffer, 0, &elements, CLEAR).is_ok_and(|r| r.damage.is_some());
        let render = rendering.elapsed();
        state.paint.end_frame();
        state.perf.frame(Presented { render: Some(render), submit: None, elements: elements.len(), queued });
    }
}
