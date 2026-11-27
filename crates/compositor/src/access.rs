//! Text size, cursor size and reduced motion: the shell's own (its text, its cursor, its springs)
//! and, as the accent is, told to apps through gsettings when `appearance.sync_apps` is on.

use crate::state::Subline;
use subline_config::MotionLevel;

/// What `appearance.motion = "reduced"` (and `"off"`, for what still moves) makes of the shell's springs.
const REDUCED_PACE: f64 = 3.0;

#[derive(Debug, Clone, Copy, PartialEq)]
struct Told {
    text_scale: f64,
    cursor_size: u32,
    animations: bool,
}

#[derive(Default)]
pub struct Access {
    told: Option<Told>,
    pub cursor_size: u32,
}

impl Subline {
    /// After the settings change: the shell follows at once, apps when told.
    pub fn access_apply(&mut self) {
        let s = &self.settings;
        let (text_scale, cursor_size, motion) = (
            s.number("appearance.text_scale"),
            s.number("appearance.cursor_size").round() as u32,
            s.chosen::<MotionLevel>("appearance.motion"),
        );
        let reduce = motion != MotionLevel::Full;
        subline_motion::set_pace(if reduce { REDUCED_PACE } else { 1.0 });
        subline_motion::set_off(motion == MotionLevel::Off);
        if self.paint.set_text_scale(text_scale) {
            self.osk.baked.forget();
            self.home.forget_apps();
            self.layouts_changed();
            self.request_redraw();
        }
        self.access.cursor_size = cursor_size;
        // Not the greeter: telling waits for the session, as the accent's does.
        if !self.accent.tell || !self.settings.flag("appearance.sync_apps") {
            return;
        }
        let told = Told {
            text_scale,
            cursor_size,
            animations: !reduce,
        };
        if self.access.told == Some(told) {
            return;
        }
        self.access.told = Some(told);
        std::thread::spawn(move || {
            crate::accent::gsettings_set(
                "text-scaling-factor",
                &format!("{:?}", (told.text_scale * 100.0).round() / 100.0),
            );
            crate::accent::gsettings_set("cursor-size", &told.cursor_size.to_string());
            crate::accent::gsettings_set(
                "enable-animations",
                if told.animations { "true" } else { "false" },
            );
        });
    }
}
