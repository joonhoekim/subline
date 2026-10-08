use std::time::Duration;

use smithay::{
    output::{Mode, Output, PhysicalProperties, Scale, Subpixel},
    reexports::calloop::{
        EventLoop,
        timer::{TimeoutAction, Timer},
    },
};

use crate::state::Subline;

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

    event_loop
        .handle()
        .insert_source(Timer::from_duration(FRAME), move |_, _, state| {
            state.tick_motion();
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
