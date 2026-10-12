//! A brief level shown at the top when a hardware button changes it (volume).

use std::time::{Duration, Instant};

use smithay::{
    backend::renderer::{ImportAll, ImportMem, Renderer},
    reexports::calloop::timer::{TimeoutAction, Timer},
    utils::{Logical, Point, Rectangle},
};

use crate::{render::ShellElement, state::Subline, strip::STRIP_H, system::SystemCommand};

const SHOWN: Duration = Duration::from_millis(1500);
const FADE: f64 = 0.3;
const STEP: f64 = 0.05;
/// Presses closer together than this sound once, after the last.
const FEEDBACK_QUIET: Duration = Duration::from_millis(150);
const W: i32 = 280;
const H: i32 = 52;
const ICON: i32 = 24;
const TRACK_H: i32 = 6;
const BG: [u8; 4] = [33, 36, 41, 245];
const TRACK: [u8; 4] = [70, 72, 78, 255];
const FILL: [u8; 4] = [53, 132, 228, 255];
const WHITE: [u8; 4] = [235, 235, 235, 255];

#[derive(Default)]
pub struct Osd {
    until: Option<Instant>,
    /// The last volume key press, which sounds once no other follows it.
    pressed: Option<Instant>,
}

impl Subline {
    pub fn volume_key(&mut self, evdev: u32) {
        let system = &mut self.cc.system;
        match evdev {
            113 => {
                system.muted = !system.muted;
                self.cc_command(SystemCommand::ToggleMute);
            }
            code => {
                let step = if code == 115 { STEP } else { -STEP };
                system.volume = system.volume.map(|v| (v + step).clamp(0.0, 1.0));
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

    pub fn osd_animating(&self) -> bool {
        self.osd.until.is_some_and(|u| u > self.frame)
    }

    pub fn osd_elements<R>(&mut self, renderer: &mut R, scale: f64) -> Vec<ShellElement<R>>
    where
        R: Renderer + ImportAll + ImportMem,
        R::TextureId: Clone + Send + 'static,
    {
        let (Some(until), Some(view)) = (self.osd.until, self.view()) else { return Vec::new() };
        let left = until.saturating_duration_since(self.frame).as_secs_f64();
        if left <= 0.0 {
            self.osd.until = None;
            return Vec::new();
        }
        let alpha = (left / FADE).min(1.0) as f32;
        let (volume, muted) = (self.cc.system.volume.unwrap_or(0.0), self.cc.system.muted);
        let rect = Rectangle::<i32, Logical>::new((view.loc.x + (view.size.w - W) / 2, view.loc.y + STRIP_H + 12).into(), (W, H).into());
        let mut elements = Vec::new();
        let icon_name = match (muted, volume) {
            (true, _) => "audio-volume-muted-symbolic",
            (_, v) if v < 0.34 => "audio-volume-low-symbolic",
            (_, v) if v < 0.67 => "audio-volume-medium-symbolic",
            _ => "audio-volume-high-symbolic",
        };
        let icon = Rectangle::new(rect.loc + Point::from((16, (H - ICON) / 2)), (ICON, ICON).into());
        if let Some(i) = self.icons.named(icon_name, (ICON as f64 * scale).round() as u32).ready() {
            elements.extend(i.element(renderer, icon, scale, alpha).map(ShellElement::Memory));
        }
        let percent = self.paint.label(&format!("{:.0}%", if muted { 0.0 } else { volume * 100.0 }), 14.0, WHITE, scale);
        let text_at = Point::from((rect.loc.x + W - 16 - percent.size.w, rect.loc.y + (H - percent.size.h) / 2));
        elements.extend(percent.element(renderer, text_at, scale, alpha).map(ShellElement::Memory));
        let track = Rectangle::new((icon.loc.x + ICON + 14, rect.loc.y + (H - TRACK_H) / 2).into(), (W - 16 - ICON - 14 - 14 - 44, TRACK_H).into());
        let level = if muted { 0.0 } else { volume };
        elements.extend(crate::render::progress_fill(&mut self.paint, renderer, track, TRACK_H / 2, FILL, level, scale, alpha));
        elements.extend(self.paint.rounded(track.size, TRACK_H / 2, TRACK, scale).element(renderer, track.loc, scale, alpha).map(ShellElement::Memory));
        elements.extend(self.paint.rounded(rect.size, H / 2, BG, scale).element(renderer, rect.loc, scale, alpha).map(ShellElement::Memory));
        elements
    }
}
