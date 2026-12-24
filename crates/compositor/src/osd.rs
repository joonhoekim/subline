//! A brief level shown at the top when a system key changes it: volume, brightness, the mic.

use std::time::{Duration, Instant};

use smithay::{
    reexports::calloop::timer::{TimeoutAction, Timer},
    utils::{Logical, Point, Rectangle},
};

use subline_i18n::tr;
use subline_power::DIMMEST;

use crate::look::pal;
use crate::{
    input::DeviceKey,
    motion::{Reveal, SETTLED, Slide},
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
/// Presses closer together than this sound once, after the last.
const FEEDBACK_QUIET: Duration = Duration::from_millis(150);
const W: i32 = 280;
const H: i32 = 52;
const ICON: i32 = 24;
const TRACK_H: i32 = 6;
const DOT: i32 = 7;
const DOT_PITCH: i32 = 11;
const NUMERAL_PITCH: f64 = 3.0;
/// How far above its place it comes down from.
const DROP: f64 = 12.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OsdKind {
    #[default]
    Volume,
    Brightness,
    Mic,
    /// The user's shaders set aside (false) or back.
    Shaders(bool),
    /// The input language switched to.
    Language,
}

impl OsdKind {
    pub fn name(self) -> &'static str {
        match self {
            OsdKind::Volume => "volume",
            OsdKind::Brightness => "brightness",
            OsdKind::Mic => "mic",
            OsdKind::Shaders(_) => "shaders",
            OsdKind::Language => "language",
        }
    }
}

#[derive(Default)]
pub struct Osd {
    until: Option<Instant>,
    /// The last volume key press, which sounds once no other follows it.
    pressed: Option<Instant>,
    kind: OsdKind,
    /// Its coming in; going, it fades on a timer.
    reveal: Reveal,
    /// The bar as drawn, on its way to the level.
    level: Option<Slide>,
    /// The language's name.
    pub language: String,
}

impl Osd {
    /// What it shows, while it does.
    pub fn showing(&self, now: Instant) -> Option<OsdKind> {
        self.until.filter(|u| *u > now).map(|_| self.kind)
    }

    fn fade(&self, now: Instant) -> f64 {
        let left = self
            .until
            .map_or(0.0, |u| u.saturating_duration_since(now).as_secs_f64());
        if crate::motion::off() {
            return if left > 0.0 { 1.0 } else { 0.0 };
        }
        (left * crate::motion::pace() / FADE).min(1.0)
    }

    /// How much of it shows, 0..1.
    pub fn shown(&self, now: Instant) -> f64 {
        self.fade(now).min(self.reveal.value(now).clamp(0.0, 1.0))
    }

    /// Where its bar is drawn, while it shows one.
    pub fn level(&self, now: Instant) -> Option<f64> {
        self.showing(now).and(self.level).map(|l| l.value(now))
    }

    fn show(&mut self, kind: OsdKind, level: Option<f64>, now: Instant, omega: f64) {
        let shown = self.showing(now).is_some();
        if self.fade(now) < 1.0 {
            self.reveal = Reveal::at(self.shown(now));
        }
        self.reveal.aim(true, now, omega);
        match (&mut self.level, level) {
            (Some(slide), Some(level)) if shown => slide.aim(level, now, omega),
            (slide, level) => *slide = level.map(Slide::at),
        }
        self.until = Some(now + SHOWN);
        self.kind = kind;
    }
}

/// The level `kind` shows now, if it has one.
fn level_of(kind: OsdKind, providers: &Providers) -> Option<f64> {
    let audio = &providers.audio;
    match kind {
        OsdKind::Volume if audio.muted => Some(0.0),
        OsdKind::Volume => Some(audio.volume.unwrap_or(0.0)),
        OsdKind::Brightness => Some(providers.brightness().unwrap_or(0.0)),
        OsdKind::Mic | OsdKind::Shaders(_) | OsdKind::Language => None,
    }
}

/// The level in percent; brightness below the dimmest the keys reach shows its hundredths.
fn percent(kind: OsdKind, level: f64) -> String {
    match kind {
        OsdKind::Brightness if level < DIMMEST - 1e-9 => format!("{:.2}", level * 100.0),
        _ => format!("{:.0}", level * 100.0),
    }
}

/// The brightness a key brings `now` (0..1) to.
fn brightness_after(key: DeviceKey, now: f64) -> f64 {
    match key {
        DeviceKey::BrightnessUp => (now + STEP).min(1.0),
        DeviceKey::BrightnessDown => (now - STEP).max(DIMMEST.min(now)),
        _ => CYCLE
            .into_iter()
            .find(|&c| c > now + 1e-3)
            .unwrap_or(CYCLE[0]),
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
                let step = if key == DeviceKey::VolumeUp {
                    STEP
                } else {
                    -STEP
                };
                let was = audio.volume;
                audio.volume = audio.volume.map(|v| (v + step).clamp(0.0, 1.0));
                let ended = audio
                    .volume
                    .is_some_and(|v| (v <= 0.0 || v >= 1.0) && was != Some(v));
                self.cc_command(SystemCommand::VolumeStep(step));
                if ended {
                    self.cue(crate::feedback::Cue::Tick);
                }
                let at = Instant::now();
                self.osd.pressed = Some(at);
                let _ = self.loop_handle.insert_source(
                    Timer::from_duration(FEEDBACK_QUIET),
                    move |_, _, state| {
                        if state.osd.pressed == Some(at) {
                            state.cue(crate::feedback::Cue::VolumeChange);
                        }
                        TimeoutAction::Drop
                    },
                );
            }
        }
        self.osd_show(OsdKind::Volume);
    }

    /// The built-in panel's backlight; nothing without one.
    pub fn brightness_key(&mut self, key: DeviceKey) {
        let Some(now) = self.providers.brightness() else {
            return;
        };
        let after = brightness_after(key, now);
        self.providers.set_brightness(after);
        if key != DeviceKey::BrightnessCycle && (after >= 1.0 || after <= DIMMEST) && after != now {
            self.cue(crate::feedback::Cue::Tick);
        }
        self.osd_show(OsdKind::Brightness);
    }

    pub fn mic_key(&mut self) {
        let audio = &mut self.providers.audio;
        audio.mic_muted = Some(!audio.mic_muted.unwrap_or(false));
        self.cc_command(SystemCommand::ToggleMicMute);
        self.osd_show(OsdKind::Mic);
    }

    pub fn osd_show(&mut self, kind: OsdKind) {
        let now = Instant::now();
        self.osd.show(
            kind,
            level_of(kind, &self.providers),
            now,
            self.recognizer.config.spring_omega,
        );
        self.wake_at(now + SHOWN);
        self.request_redraw();
    }
}

impl Osd {
    pub fn animating(&self, frame: Instant) -> bool {
        self.until.is_some_and(|u| u > frame)
    }

    pub fn render<R>(
        &mut self,
        cx: &Cx,
        draw: &mut Draw<R>,
        providers: &Providers,
    ) -> Vec<ShellElement<R>>
    where
        R: crate::bake::Bake,
    {
        let now = cx.frame;
        if self.showing(now).is_none() {
            (self.until, self.level) = (None, None);
            return Vec::new();
        }
        let Draw {
            renderer,
            paint,
            icons,
            scale,
        } = draw;
        let (renderer, scale) = (&mut **renderer, *scale);
        let alpha = self.shown(now) as f32;
        let audio = &providers.audio;
        let target = level_of(self.kind, providers);
        match (&mut self.level, target) {
            (Some(slide), Some(level)) if slide.target != level => {
                slide.aim(level, now, cx.config.spring_omega)
            }
            (slide @ None, Some(level)) => *slide = Some(Slide::at(level)),
            _ => {}
        }
        let icon_name = match self.kind {
            OsdKind::Volume => match (audio.muted, audio.volume.unwrap_or(0.0)) {
                (true, _) => "audio-volume-muted-symbolic",
                (_, v) if v < 0.34 => "audio-volume-low-symbolic",
                (_, v) if v < 0.67 => "audio-volume-medium-symbolic",
                _ => "audio-volume-high-symbolic",
            },
            OsdKind::Brightness => "display-brightness-symbolic",
            OsdKind::Mic if audio.mic_muted == Some(true) => {
                "microphone-sensitivity-muted-symbolic"
            }
            OsdKind::Mic => "audio-input-microphone-symbolic",
            OsdKind::Shaders(_) => "video-display-symbolic",
            OsdKind::Language => "input-keyboard-symbolic",
        };
        let coming = self.reveal.value(now).clamp(0.0, 1.0);
        self.reveal.settled(now, SETTLED);
        let drop = if crate::motion::reduced() {
            0
        } else {
            ((1.0 - coming) * DROP).round() as i32
        };
        let area = cx.work_area();
        let rect = Rectangle::<i32, Logical>::new(
            (area.loc.x + (area.size.w - W) / 2, area.loc.y + 12 - drop).into(),
            (W, H).into(),
        );
        let mut elements = Vec::new();
        let icon = Rectangle::new(
            rect.loc + Point::from((16, (H - ICON) / 2)),
            (ICON, ICON).into(),
        );
        if let Some(i) = icons
            .named(icon_name, (ICON as f64 * scale).round() as u32)
            .ready()
        {
            elements.extend(i.shell(renderer, icon, scale, alpha));
        }
        let Some(target) = target else {
            let text = match self.kind {
                OsdKind::Shaders(true) => tr!("osd-shaders-on"),
                OsdKind::Shaders(false) => tr!("osd-shaders-off"),
                OsdKind::Language => self.language.clone(),
                _ if audio.mic_muted == Some(true) => tr!("osd-mic-off"),
                _ => tr!("osd-mic-on"),
            };
            let label = paint.label(&text, 14.0, pal().white, scale);
            let text_at =
                Point::from((icon.loc.x + ICON + 14, rect.loc.y + (H - label.size.h) / 2));
            elements.extend(label.shell(renderer, text_at, scale, alpha));
            let card = crate::parts::card(paint, renderer, rect, H / 2, pal().osd_bg, scale, alpha);
            elements.extend(crate::parts::glassed(
                rect,
                H / 2,
                pal().osd_bg,
                scale,
                alpha,
                card,
            ));
            return elements;
        };
        let level = self.level.as_mut().map_or(target, |slide| {
            let at = slide.value(now).clamp(0.0, 1.0);
            slide.settled(now, SETTLED);
            at
        });
        let value = percent(self.kind, target);
        if crate::parts::figured() {
            let size = crate::parts::numeral_size(&value, NUMERAL_PITCH);
            let at = Point::from((rect.loc.x + W - 16 - size.w, rect.loc.y + (H - size.h) / 2));
            elements.extend(crate::parts::numeral(
                paint,
                renderer,
                &value,
                NUMERAL_PITCH,
                pal().lit,
                at,
                scale,
                alpha,
            ));
        } else {
            let percent = paint.label(&format!("{value}%"), 14.0, pal().white, scale);
            let text_at = Point::from((
                rect.loc.x + W - 16 - percent.size.w,
                rect.loc.y + (H - percent.size.h) / 2,
            ));
            elements.extend(percent.shell(renderer, text_at, scale, alpha));
        }
        let track = Rectangle::new(
            (icon.loc.x + ICON + 14, rect.loc.y + (H - TRACK_H) / 2).into(),
            (W - 16 - ICON - 14 - 14 - 44, TRACK_H).into(),
        );
        if crate::parts::meter_dots() {
            let n = crate::parts::count(track.size.w, DOT_PITCH);
            let row = Rectangle::new(
                (track.loc.x, rect.loc.y + (H - DOT) / 2).into(),
                (n as i32 * DOT_PITCH, DOT).into(),
            );
            elements.extend(crate::parts::dots(
                paint,
                renderer,
                row,
                &crate::parts::lit(n, level),
                scale,
                alpha,
            ));
        } else {
            elements.extend(crate::draw::progress_fill(
                paint,
                renderer,
                track,
                TRACK_H / 2,
                pal().accent,
                level,
                scale,
                alpha,
            ));
            elements.extend(
                paint
                    .rounded(track.size, TRACK_H / 2, pal().track, scale)
                    .shell(renderer, track.loc, scale, alpha),
            );
        }
        let card = crate::parts::card(paint, renderer, rect, H / 2, pal().osd_bg, scale, alpha);
        elements.extend(crate::parts::glassed(
            rect,
            H / 2,
            pal().osd_bg,
            scale,
            alpha,
            card,
        ));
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
        assert_eq!(
            brightness_after(DeviceKey::BrightnessDown, 0.001),
            0.001,
            "below the dimmest, down stays"
        );
        assert_eq!(brightness_after(DeviceKey::BrightnessDown, 0.0), 0.0);
        assert!((brightness_after(DeviceKey::BrightnessUp, 0.0) - STEP).abs() < 1e-9);
    }

    #[test]
    fn brightness_below_the_dimmest_shows_hundredths() {
        assert_eq!(percent(OsdKind::Brightness, 0.5), "50");
        assert_eq!(percent(OsdKind::Brightness, DIMMEST), "1");
        assert_eq!(percent(OsdKind::Brightness, 0.0042), "0.42");
        assert_eq!(percent(OsdKind::Brightness, 0.0), "0.00");
        assert_eq!(percent(OsdKind::Volume, 0.004), "0");
    }

    #[test]
    fn it_comes_in_and_its_bar_springs_to_each_level() {
        let t0 = Instant::now();
        let at = |ms: u64| t0 + Duration::from_millis(ms);
        let mut osd = Osd::default();
        osd.show(OsdKind::Brightness, Some(0.55), t0, 20.0);
        assert_eq!(osd.shown(t0), 0.0, "it comes in");
        assert!((0.0..1.0).contains(&osd.shown(at(50))));
        assert!(osd.shown(at(800)) > 0.999);
        assert_eq!(
            osd.level(at(50)),
            Some(0.55),
            "shown anew, the bar starts at the level"
        );

        osd.show(OsdKind::Brightness, Some(0.40), at(800), 20.0);
        assert!(
            osd.shown(at(800)) > 0.999,
            "up already, a key does not bring it in again"
        );
        assert!(
            (osd.level(at(800)).unwrap() - 0.55).abs() < 1e-9,
            "the bar does not jump"
        );
        let between = osd.level(at(850)).unwrap();
        assert!(between > 0.40 && between < 0.55, "{between}");
        assert!((osd.level(at(1600)).unwrap() - 0.40).abs() < 1e-3);

        let fading = at(800 + 1500 - 150);
        let half = osd.shown(fading);
        assert!(half > 0.3 && half < 0.7, "{half}");
        osd.show(OsdKind::Volume, Some(0.2), fading, 20.0);
        assert!(
            (osd.shown(fading) - half).abs() < 1e-9,
            "taken back from where its fade was"
        );
        assert!(osd.shown(fading + Duration::from_millis(800)) > 0.999);
        assert!(
            (osd.level(fading).unwrap() - 0.40).abs() < 1e-3,
            "another kind's bar goes on from where it was"
        );

        let later = fading + Duration::from_secs(3);
        assert_eq!((osd.showing(later), osd.level(later)), (None, None));
        osd.show(OsdKind::Volume, Some(0.7), later, 20.0);
        assert_eq!(osd.level(later), Some(0.7));
    }
}
