//! A brief level shown at the top when a hardware button changes it (volume).

use std::time::{Duration, Instant};

use smithay::{
    backend::renderer::{ImportAll, ImportMem, Renderer},
    reexports::calloop::timer::{TimeoutAction, Timer},
    utils::{Logical, Point, Rectangle},
};

use crate::theme::{ACCENT, OSD_BG, TRACK, WHITE};
use crate::{
    providers::{Audio, SystemCommand},
    render::ShellElement,
    state::Subline,
    surfaces::{Cx, Draw},
};

const SHOWN: Duration = Duration::from_millis(1500);
const FADE: f64 = 0.3;
const STEP: f64 = 0.05;
/// Presses closer together than this sound once, after the last.
const FEEDBACK_QUIET: Duration = Duration::from_millis(150);
const W: i32 = 280;
const H: i32 = 52;
const ICON: i32 = 24;
const TRACK_H: i32 = 6;

#[derive(Default)]
pub struct Osd {
    until: Option<Instant>,
    /// The last volume key press, which sounds once no other follows it.
    pressed: Option<Instant>,
}

impl Subline {
    pub fn volume_key(&mut self, evdev: u32) {
        let audio = &mut self.providers.audio;
        match evdev {
            113 => {
                audio.muted = !audio.muted;
                self.cc_command(SystemCommand::ToggleMute);
            }
            code => {
                let step = if code == 115 { STEP } else { -STEP };
                audio.volume = audio.volume.map(|v| (v + step).clamp(0.0, 1.0));
                self.cc_command(SystemCommand::VolumeStep(step));
                let at = Instant::now();
                self.osd.pressed = Some(at);
                let _ = self.loop_handle.insert_source(Timer::from_duration(FEEDBACK_QUIET), move |_, _, state| {
                    if state.osd.pressed == Some(at) {
                        state.volume_feedback();
                    }
                    TimeoutAction::Drop
                });
            }
        }
        let until = Instant::now() + SHOWN;
        self.osd.until = Some(until);
        self.wake_at(until);
        self.request_redraw();
    }
}

impl Osd {
    pub fn animating(&self, frame: Instant) -> bool {
        self.until.is_some_and(|u| u > frame)
    }

    pub fn render<R>(&mut self, cx: &Cx, draw: &mut Draw<R>, audio: &Audio) -> Vec<ShellElement<R>>
    where
        R: Renderer + ImportAll + ImportMem,
        R::TextureId: Clone + Send + 'static,
    {
        let Some(until) = self.until else { return Vec::new() };
        let left = until.saturating_duration_since(cx.frame).as_secs_f64();
        if left <= 0.0 {
            self.until = None;
            return Vec::new();
        }
        let Draw { renderer, paint, icons, scale } = draw;
        let (renderer, scale) = (&mut **renderer, *scale);
        let alpha = (left / FADE).min(1.0) as f32;
        let (volume, muted) = (audio.volume.unwrap_or(0.0), audio.muted);
        let area = cx.work_area();
        let rect = Rectangle::<i32, Logical>::new((area.loc.x + (area.size.w - W) / 2, area.loc.y + 12).into(), (W, H).into());
        let mut elements = Vec::new();
        let icon_name = match (muted, volume) {
            (true, _) => "audio-volume-muted-symbolic",
            (_, v) if v < 0.34 => "audio-volume-low-symbolic",
            (_, v) if v < 0.67 => "audio-volume-medium-symbolic",
            _ => "audio-volume-high-symbolic",
        };
        let icon = Rectangle::new(rect.loc + Point::from((16, (H - ICON) / 2)), (ICON, ICON).into());
        if let Some(i) = icons.named(icon_name, (ICON as f64 * scale).round() as u32).ready() {
            elements.extend(i.shell(renderer, icon, scale, alpha));
        }
        let percent = paint.label(&format!("{:.0}%", if muted { 0.0 } else { volume * 100.0 }), 14.0, WHITE, scale);
        let text_at = Point::from((rect.loc.x + W - 16 - percent.size.w, rect.loc.y + (H - percent.size.h) / 2));
        elements.extend(percent.shell(renderer, text_at, scale, alpha));
        let track = Rectangle::new((icon.loc.x + ICON + 14, rect.loc.y + (H - TRACK_H) / 2).into(), (W - 16 - ICON - 14 - 14 - 44, TRACK_H).into());
        let level = if muted { 0.0 } else { volume };
        elements.extend(crate::draw::progress_fill(paint, renderer, track, TRACK_H / 2, ACCENT, level, scale, alpha));
        elements.extend(paint.rounded(track.size, TRACK_H / 2, TRACK, scale).shell(renderer, track.loc, scale, alpha));
        elements.extend(paint.rounded(rect.size, H / 2, OSD_BG, scale).shell(renderer, rect.loc, scale, alpha));
        elements
    }
}
