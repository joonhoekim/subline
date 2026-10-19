//! A brief level shown at the top when a system key changes it: volume, brightness, the mic.

use std::time::{Duration, Instant};

use smithay::{
    backend::renderer::{ImportAll, ImportMem, Renderer},
    reexports::calloop::timer::{TimeoutAction, Timer},
    utils::{Logical, Point, Rectangle},
};

use subline_i18n::tr;

use crate::look::pal;
use crate::{
    input::DeviceKey,
    providers::{Providers, SystemCommand},
    render::ShellElement,
    state::Subline,
    surfaces::{Cx, Draw},
};

const SHOWN: Duration = Duration::from_millis(1500);
const FADE: f64 = 0.3;
const STEP: f64 = 0.05;
/// What the brightness cycle key steps through.
const CYCLE: [f64; 4] = [0.25, 0.5, 0.75, 1.0];
/// As the control thread keeps it: a black screen shows no way back.
const DIMMEST: f64 = 0.02;
/// Presses closer together than this sound once, after the last.
const FEEDBACK_QUIET: Duration = Duration::from_millis(150);
const W: i32 = 280;
const H: i32 = 52;
const ICON: i32 = 24;
const TRACK_H: i32 = 6;
const DOT: i32 = 7;
const DOT_PITCH: i32 = 11;
const NUMERAL_PITCH: f64 = 3.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OsdKind {
    #[default]
    Volume,
    Brightness,
    Mic,
}

impl OsdKind {
    pub fn name(self) -> &'static str {
        match self {
            OsdKind::Volume => "volume",
            OsdKind::Brightness => "brightness",
            OsdKind::Mic => "mic",
        }
    }
}

#[derive(Default)]
pub struct Osd {
    until: Option<Instant>,
    /// The last volume key press, which sounds once no other follows it.
    pressed: Option<Instant>,
    kind: OsdKind,
}

impl Osd {
    /// What it shows, while it does.
    pub fn showing(&self, now: Instant) -> Option<OsdKind> {
        self.until.filter(|u| *u > now).map(|_| self.kind)
    }
}

/// The brightness a key brings `now` (0..1) to.
fn brightness_after(key: DeviceKey, now: f64) -> f64 {
    match key {
        DeviceKey::BrightnessUp => (now + STEP).min(1.0),
        DeviceKey::BrightnessDown => (now - STEP).max(DIMMEST),
        _ => CYCLE.into_iter().find(|&c| c > now + 1e-3).unwrap_or(CYCLE[0]),
    }
}

impl Subline {
    pub fn volume_key(&mut self, key: DeviceKey) {
        let audio = &mut self.providers.audio;
        match key {
            DeviceKey::Mute => {
                audio.muted = !audio.muted;
                self.cc_command(SystemCommand::ToggleMute);
            }
            key => {
                let step = if key == DeviceKey::VolumeUp { STEP } else { -STEP };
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
        self.osd_show(OsdKind::Volume);
    }

    /// The built-in panel's backlight; nothing without one.
    pub fn brightness_key(&mut self, key: DeviceKey) {
        let Some(now) = self.providers.brightness() else { return };
        self.providers.set_brightness(brightness_after(key, now));
        self.osd_show(OsdKind::Brightness);
    }

    pub fn mic_key(&mut self) {
        let audio = &mut self.providers.audio;
        audio.mic_muted = Some(!audio.mic_muted.unwrap_or(false));
        self.cc_command(SystemCommand::ToggleMicMute);
        self.osd_show(OsdKind::Mic);
    }

    fn osd_show(&mut self, kind: OsdKind) {
        let until = Instant::now() + SHOWN;
        self.osd.until = Some(until);
        self.osd.kind = kind;
        self.wake_at(until);
        self.request_redraw();
    }
}

impl Osd {
    pub fn animating(&self, frame: Instant) -> bool {
        self.until.is_some_and(|u| u > frame)
    }

    pub fn render<R>(&mut self, cx: &Cx, draw: &mut Draw<R>, providers: &Providers) -> Vec<ShellElement<R>>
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
        let alpha = (left * crate::motion::pace() / FADE).min(1.0) as f32;
        let audio = &providers.audio;
        let (level, icon_name) = match self.kind {
            OsdKind::Volume => {
                let (volume, muted) = (audio.volume.unwrap_or(0.0), audio.muted);
                let icon = match (muted, volume) {
                    (true, _) => "audio-volume-muted-symbolic",
                    (_, v) if v < 0.34 => "audio-volume-low-symbolic",
                    (_, v) if v < 0.67 => "audio-volume-medium-symbolic",
                    _ => "audio-volume-high-symbolic",
                };
                (Some(if muted { 0.0 } else { volume }), icon)
            }
            OsdKind::Brightness => (Some(providers.brightness().unwrap_or(0.0)), "display-brightness-symbolic"),
            OsdKind::Mic if audio.mic_muted == Some(true) => (None, "microphone-sensitivity-muted-symbolic"),
            OsdKind::Mic => (None, "audio-input-microphone-symbolic"),
        };
        let area = cx.work_area();
        let rect = Rectangle::<i32, Logical>::new((area.loc.x + (area.size.w - W) / 2, area.loc.y + 12).into(), (W, H).into());
        let mut elements = Vec::new();
        let icon = Rectangle::new(rect.loc + Point::from((16, (H - ICON) / 2)), (ICON, ICON).into());
        if let Some(i) = icons.named(icon_name, (ICON as f64 * scale).round() as u32).ready() {
            elements.extend(i.shell(renderer, icon, scale, alpha));
        }
        let Some(level) = level else {
            let text = if audio.mic_muted == Some(true) { tr!("osd-mic-off") } else { tr!("osd-mic-on") };
            let label = paint.label(&text, 14.0, pal().white, scale);
            let text_at = Point::from((icon.loc.x + ICON + 14, rect.loc.y + (H - label.size.h) / 2));
            elements.extend(label.shell(renderer, text_at, scale, alpha));
            elements.extend(crate::parts::card(paint, renderer, rect, H / 2, pal().osd_bg, scale, alpha));
            return elements;
        };
        let value = format!("{:.0}", level * 100.0);
        if crate::parts::figured() {
            let size = crate::parts::numeral_size(&value, NUMERAL_PITCH);
            let at = Point::from((rect.loc.x + W - 16 - size.w, rect.loc.y + (H - size.h) / 2));
            elements.extend(crate::parts::numeral(paint, renderer, &value, NUMERAL_PITCH, pal().lit, at, scale, alpha));
        } else {
            let percent = paint.label(&format!("{value}%"), 14.0, pal().white, scale);
            let text_at = Point::from((rect.loc.x + W - 16 - percent.size.w, rect.loc.y + (H - percent.size.h) / 2));
            elements.extend(percent.shell(renderer, text_at, scale, alpha));
        }
        let track = Rectangle::new((icon.loc.x + ICON + 14, rect.loc.y + (H - TRACK_H) / 2).into(), (W - 16 - ICON - 14 - 14 - 44, TRACK_H).into());
        if crate::parts::meter_dots() {
            let n = crate::parts::count(track.size.w, DOT_PITCH);
            let row = Rectangle::new((track.loc.x, rect.loc.y + (H - DOT) / 2).into(), (n as i32 * DOT_PITCH, DOT).into());
            elements.extend(crate::parts::dots(paint, renderer, row, &crate::parts::lit(n, level), scale, alpha));
        } else {
            elements.extend(crate::draw::progress_fill(paint, renderer, track, TRACK_H / 2, pal().accent, level, scale, alpha));
            elements.extend(paint.rounded(track.size, TRACK_H / 2, pal().track, scale).shell(renderer, track.loc, scale, alpha));
        }
        elements.extend(crate::parts::card(paint, renderer, rect, H / 2, pal().osd_bg, scale, alpha));
        elements
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn brightness_keys_step_and_cycle() {
        assert!((brightness_after(DeviceKey::BrightnessUp, 0.5) - 0.55).abs() < 1e-9);
        assert_eq!(brightness_after(DeviceKey::BrightnessUp, 0.98), 1.0);
        assert_eq!(brightness_after(DeviceKey::BrightnessDown, 0.04), DIMMEST);
        assert_eq!(brightness_after(DeviceKey::BrightnessCycle, 0.3), 0.5);
        assert_eq!(brightness_after(DeviceKey::BrightnessCycle, 0.5), 0.75);
        assert_eq!(brightness_after(DeviceKey::BrightnessCycle, 1.0), 0.25);
    }
}
