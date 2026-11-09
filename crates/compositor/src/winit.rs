use smithay::{
    backend::{
        renderer::{damage::OutputDamageTracker, gles::GlesRenderer},
        winit::{self, WinitEvent, WinitGraphicsBackend},
    },
    output::{Mode, Output, Scale},
    reexports::{calloop::EventLoop, winit::monitor::Fullscreen},
    utils::{Rectangle, Transform},
};

use crate::{
    backend::{Backend, Outcome, Rendered, make_output},
    outputs::{Head, Target},
    render::clear,
    state::{State, Subline},
};

const REFRESH_MHZ: i32 = 60_000;
const NAME: &str = "winit";

/// A window in another desktop, which is one display that can be neither turned off nor given
/// another mode.
pub struct Winit {
    backend: WinitGraphicsBackend<GlesRenderer>,
    output: Option<(Output, OutputDamageTracker)>,
    shader: crate::shader::Stage,
}

smithay::backend::renderer::element::render_elements! {
    WinitElement<=GlesRenderer>;
    Shell = crate::render::OutputElement<GlesRenderer>,
    Shaded = crate::shader::ShaderElement,
}

pub fn init(event_loop: &mut EventLoop<'static, State>, fullscreen: bool) -> Result<Backend, Box<dyn std::error::Error>> {
    let (backend, winit) = winit::init::<GlesRenderer>()?;
    if fullscreen {
        backend.window().set_fullscreen(Some(Fullscreen::Borderless(None)));
    }
    event_loop.handle().insert_source(winit, move |event, _, state| match event {
        WinitEvent::Resized { size, scale_factor } => {
            if let Some(output) = state.displays.named(NAME) {
                output.change_current_state(Some(Mode { size, refresh: REFRESH_MHZ }), None, Some(Scale::Fractional(scale_factor)), None);
                state.relayout();
            }
        }
        WinitEvent::Input(event) => state.process_input_event(event),
        WinitEvent::Redraw => {
            if let Some(output) = state.displays.named(NAME) {
                state.queue_redraw(&output);
            }
        }
        WinitEvent::CloseRequested => state.loop_signal.stop(),
        _ => {}
    })?;
    Ok(Backend::Winit(Box::new(Winit { backend, output: None, shader: Default::default() })))
}

/// The window comes on as the built-in panel.
pub fn start(state: &mut State) {
    let State { backend: Backend::Winit(winit), sub } = state else { return };
    if let Err(err) = crate::gpu::dmabuf_global(sub, winit.backend.renderer()) {
        tracing::info!(%err, "no dmabuf: clients draw in shared memory");
    }
    let mode = Mode { size: winit.backend.window_size(), refresh: REFRESH_MHZ };
    let head = Head {
        name: NAME.into(),
        make: "subline".into(),
        model: "winit".into(),
        serial: "0".into(),
        size_mm: (0, 0),
        modes: vec![mode],
        preferred: 0,
        builtin: true,
        scale: winit.backend.scale_factor(),
        transform: Transform::Flipped180,
        off: false,
        place: None,
    };
    state.head_added(head);
    if let Err(err) = state.outputs_plugged() {
        tracing::warn!(%err, "displays");
    }
}

impl Winit {
    pub fn import_dmabuf(&mut self, dmabuf: &smithay::backend::allocator::dmabuf::Dmabuf) -> bool {
        use smithay::backend::renderer::ImportDma;
        self.backend.renderer().import_dmabuf(dmabuf, None).is_ok()
    }

    pub fn renderer(&mut self) -> &mut GlesRenderer {
        self.backend.renderer()
    }

    pub fn enable(&mut self, head: &Head, target: &Target) -> Result<Output, String> {
        match &self.output {
            Some((output, _)) if output.name() == head.name => Ok(output.clone()),
            None if head.name == NAME => {
                let output = make_output(head, target);
                self.output = Some((output.clone(), OutputDamageTracker::from_output(&output)));
                Ok(output)
            }
            _ => Err("cannot be turned on here".into()),
        }
    }

    pub fn render(&mut self, sub: &mut Subline, output: &Output) -> Rendered {
        let Some((_, damage)) = self.output.as_mut().filter(|(o, _)| o == output) else { return Rendered::skipped() };
        let size = self.backend.window_size();
        let scale = output.current_scale().fractional_scale();
        let (build, render, count, states, drawn) = {
            let age = self.backend.buffer_age().unwrap_or(0);
            let started = std::time::Instant::now();
            let renderer = self.backend.renderer();
            let shell = sub.output_elements(renderer, output, scale);
            let pass = sub.shader_pass(output, scale);
            let (elements, offscreen): (Vec<WinitElement>, _) = match self.shader.apply(renderer, pass, output, scale, &shell) {
                Some((shaded, states)) => (vec![WinitElement::Shaded(shaded)], Some(states)),
                None => (shell.into_iter().map(WinitElement::Shell).collect(), None),
            };
            if let Some(compiled) = self.shader.compiled.take() {
                sub.shader_compiled(&compiled);
            }
            let build = started.elapsed();
            let Ok((renderer, mut framebuffer)) = self.backend.bind() else { return Rendered::skipped() };
            let rendering = std::time::Instant::now();
            match damage.render_output(renderer, &mut framebuffer, age, &elements, clear()) {
                Ok(result) => (build, rendering.elapsed(), elements.len(), Some(offscreen.unwrap_or(result.states)), result.damage.is_some()),
                Err(err) => {
                    tracing::warn!(?err, "render");
                    (build, rendering.elapsed(), elements.len(), None, false)
                }
            }
        };
        let mut submit = None;
        let outcome = match drawn {
            true => {
                let submitting = std::time::Instant::now();
                match self.backend.submit(Some(&[Rectangle::from_size(size)])) {
                    Ok(()) => {
                        submit = Some(submitting.elapsed());
                        // The host shows it at its next refresh, which the swap waited for.
                        let shown = output.clone();
                        sub.loop_handle.insert_idle(move |state| state.sub.frame_shown(&shown, None));
                        Outcome::Submitted
                    }
                    Err(err) => {
                        tracing::warn!(?err, "submit");
                        Outcome::Empty
                    }
                }
            }
            false => Outcome::Empty,
        };
        Rendered { outcome, build, render: Some(render), submit, elements: count, states, turning: false, scanout: Default::default(), feedback: None }
    }
}
