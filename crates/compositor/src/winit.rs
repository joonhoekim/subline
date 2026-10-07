use std::time::Duration;

use smithay::{
    backend::{
        renderer::{damage::OutputDamageTracker, gles::GlesRenderer},
        winit::{self, WinitEvent},
    },
    desktop::space::render_output,
    output::{Mode, Output, PhysicalProperties, Scale, Subpixel},
    reexports::{calloop::EventLoop, winit::monitor::Fullscreen},
    utils::{Rectangle, Transform},
};

use crate::{action::ModKey, state::Subline};

const REFRESH_MHZ: i32 = 60_000;

pub fn init(
    event_loop: &mut EventLoop<Subline>,
    state: &mut Subline,
    fullscreen: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    let (mut backend, winit) = winit::init::<GlesRenderer>()?;
    // The host compositor grabs Super combinations before they reach the nested window.
    state.mod_key = ModKey::Alt;
    state.synthesize_touch_frames = true;
    if fullscreen {
        backend.window().set_fullscreen(Some(Fullscreen::Borderless(None)));
    }

    let output = Output::new(
        "winit".to_string(),
        PhysicalProperties {
            size: (0, 0).into(),
            subpixel: Subpixel::Unknown,
            make: "subline".into(),
            model: "winit".into(),
            serial_number: "0".into(),
        },
    );
    let _global = output.create_global::<Subline>(&state.display_handle);
    let mode = Mode { size: backend.window_size(), refresh: REFRESH_MHZ };
    output.change_current_state(
        Some(mode),
        Some(Transform::Flipped180),
        Some(Scale::Fractional(backend.scale_factor())),
        Some((0, 0).into()),
    );
    output.set_preferred(mode);
    state.space.map_output(&output, (0, 0));
    state.relayout();

    let mut damage_tracker = OutputDamageTracker::from_output(&output);

    event_loop.handle().insert_source(winit, move |event, _, state| match event {
        WinitEvent::Resized { size, scale_factor } => {
            output.change_current_state(
                Some(Mode { size, refresh: REFRESH_MHZ }),
                None,
                Some(Scale::Fractional(scale_factor)),
                None,
            );
            state.relayout();
        }
        WinitEvent::Input(event) => state.process_input_event(event),
        WinitEvent::Redraw => {
            state.tick_motion();
            let size = backend.window_size();
            let scale = output.current_scale().fractional_scale();
            let overlay = state.indicator_elements(scale);
            {
                let (renderer, mut framebuffer) = backend.bind().unwrap();
                render_output::<_, _, _, _>(
                    &output,
                    renderer,
                    &mut framebuffer,
                    scale as f32,
                    0,
                    [&state.space],
                    &overlay,
                    &mut damage_tracker,
                    [0.05, 0.05, 0.05, 1.0],
                )
                .unwrap();
            }
            backend.submit(Some(&[Rectangle::from_size(size)])).unwrap();

            for window in state.space.elements() {
                window.send_frame(&output, state.start_time.elapsed(), Some(Duration::ZERO), |_, _| {
                    Some(output.clone())
                });
            }
            state.space.refresh();
            state.popups.cleanup();
            let _ = state.display_handle.flush_clients();
            backend.window().request_redraw();
        }
        WinitEvent::CloseRequested => state.loop_signal.stop(),
        _ => {}
    })?;

    Ok(())
}
