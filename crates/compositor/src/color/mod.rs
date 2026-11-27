//! The screen's colour: night light, grayscale, invert and the white point as one grade that
//! fades from one to the next, and where each display shows it: its CRTC's CTM and LUTs on the
//! device, else the screen shader. Clients' gamma ramps (wlr-gamma-control) go to the LUTs of
//! displays that have one.

pub mod drm;

use std::time::{Duration, Instant};
use subline_config::NightSchedule;

use smithay::{
    output::Output,
    reexports::calloop::timer::{TimeoutAction, Timer},
};
use subline_color::{Clock, Fade, Grade, Knobs, Schedule};

use crate::state::Subline;

/// How often night light's times are looked at.
const SCHEDULE_CHECK: Duration = Duration::from_secs(30);

/// Where a display shows the colour's matrix.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Path {
    /// Nothing to show.
    #[default]
    None,
    Ctm,
    Lut,
    Shader,
}

impl Path {
    pub fn name(self) -> &'static str {
        match self {
            Path::None => "none",
            Path::Ctm => "ctm",
            Path::Lut => "lut",
            Path::Shader => "shader",
        }
    }
}

/// Where a display shows the white point's curve: always before the matrix.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Curve {
    /// No curve to show.
    #[default]
    None,
    /// The degamma LUT, which the kernel applies before the CTM.
    Degamma,
    /// The gamma LUT, before the gains baked into it.
    Lut,
    Shader,
}

impl Curve {
    pub fn name(self) -> &'static str {
        match self {
            Curve::None => "none",
            Curve::Degamma => "degamma",
            Curve::Lut => "lut",
            Curve::Shader => "shader",
        }
    }
}

/// What a display can do with colour, as its backend found it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Hardware {
    pub ctm: bool,
    /// Entries per channel of its gamma LUT.
    pub lut: Option<u32>,
    /// Entries of its degamma LUT.
    pub degamma: Option<u32>,
}

impl Hardware {
    pub fn path(&self, grade: &Grade) -> Path {
        if grade.matrix.is_identity() {
            Path::None
        } else if self.ctm {
            Path::Ctm
        } else if self.lut.is_some() && grade.matrix.is_diagonal() {
            Path::Lut
        } else {
            Path::Shader
        }
    }

    /// Where the curve goes so that it comes before the matrix on its `path`. The place follows
    /// what the display has and whether the matrix is the shader's, not whether there is a
    /// matrix now: night light coming on does not move the curve.
    pub fn curve(&self, grade: &Grade) -> Curve {
        if !grade.has_curve() {
            Curve::None
        } else if self.path(grade) == Path::Shader {
            Curve::Shader
        } else if self.degamma.is_some() && (self.ctm || self.lut.is_some()) {
            Curve::Degamma
        } else if !self.ctm && self.lut.is_some() {
            Curve::Lut
        } else {
            Curve::Shader
        }
    }
}

struct Display {
    output: Output,
    hardware: Hardware,
    /// A client's gamma ramp, red then green then blue.
    ramp: Option<Vec<u16>>,
}

#[derive(Default)]
pub struct Color {
    knobs: Knobs,
    fade_length: Duration,
    fade: Option<Fade>,
    displays: Vec<Display>,
    checking: bool,
}

/// The time of day on the device's clock.
fn clock_now() -> Clock {
    let now = crate::time::now();
    Clock::at(now.hour, now.minute)
}

fn time_knob(s: &subline_config::Settings, key: &'static str) -> Clock {
    let text = s.text(key);
    Clock::parse(text).unwrap_or_else(|| {
        let fallback = subline_config::Knob::get(key).and_then(|k| match k.default {
            subline_config::Value::Text(t) => Clock::parse(t),
            _ => None,
        });
        tracing::warn!(key, text, "settings: not a time (HH:MM); the default holds");
        fallback.unwrap_or(Clock(0))
    })
}

impl Color {
    fn display(&mut self, output: &Output) -> &mut Display {
        match self.displays.iter().position(|d| &d.output == output) {
            Some(i) => &mut self.displays[i],
            None => {
                self.displays.push(Display {
                    output: output.clone(),
                    hardware: Hardware::default(),
                    ramp: None,
                });
                self.displays.last_mut().unwrap()
            }
        }
    }

    /// What the backend found `output` can do.
    pub fn set_hardware(&mut self, output: &Output, hardware: Hardware) {
        self.display(output).hardware = hardware;
    }

    pub fn hardware(&self, output: &Output) -> Hardware {
        self.displays
            .iter()
            .find(|d| &d.output == output)
            .map_or_else(Hardware::default, |d| d.hardware)
    }

    pub fn forget(&mut self, output: &Output) {
        self.displays.retain(|d| &d.output != output);
    }

    pub fn ramp(&self, output: &Output) -> Option<&[u16]> {
        self.displays
            .iter()
            .find(|d| &d.output == output)?
            .ramp
            .as_deref()
    }

    pub fn set_ramp(&mut self, output: &Output, ramp: Option<Vec<u16>>) {
        self.display(output).ramp = ramp;
    }

    pub fn grade(&self, now: Instant) -> Grade {
        self.fade.map_or_else(Grade::default, |f| f.value(now))
    }

    pub fn target(&self) -> Grade {
        self.fade.map_or_else(Grade::default, |f| f.target())
    }

    pub fn is_fading(&self, now: Instant) -> bool {
        self.fade.is_some_and(|f| f.is_moving(now))
    }

    /// Where `output` shows the matrix: the backend's choice, or on a GLES backend the shader.
    pub fn path(&self, output: &Output, grade: &Grade, shader: bool) -> Path {
        match self.hardware(output).path(grade) {
            Path::Shader if !shader => Path::None,
            path => path,
        }
    }

    /// Where `output` shows the white point's curve, as `path` for the matrix.
    pub fn curve(&self, output: &Output, grade: &Grade, shader: bool) -> Curve {
        match self.hardware(output).curve(grade) {
            Curve::Shader if !shader => Curve::None,
            curve => curve,
        }
    }
}

impl Subline {
    /// After the settings change: the colour they ask for, faded to.
    pub fn color_configure(&mut self) {
        let s = &self.settings;
        let schedule = match s.chosen("night.schedule") {
            NightSchedule::Times => Schedule::Times {
                from: time_knob(s, "night.from"),
                to: time_knob(s, "night.to"),
            },
            NightSchedule::Always => Schedule::Always,
        };
        self.color.knobs = Knobs {
            night: s.flag("night.enabled"),
            schedule,
            kelvin: s.number("night.temperature"),
            grayscale: s.flag("color.grayscale"),
            invert: s.flag("color.invert"),
            white: if s.flag("white_point.enabled") {
                s.number("white_point.level")
            } else {
                1.0
            },
        };
        self.color.fade_length = Duration::from_secs_f64(s.number("color.fade").max(0.0));
        self.color_aim();
        if !self.color.checking {
            self.color.checking = true;
            let _ = self.loop_handle.insert_source(
                Timer::from_duration(SCHEDULE_CHECK),
                |_, _, state| {
                    state.color_aim();
                    TimeoutAction::ToDuration(SCHEDULE_CHECK)
                },
            );
        }
    }

    /// Fades to what the knobs ask for now; the first grade (at start) shows at once.
    pub fn color_aim(&mut self) {
        let now = Instant::now();
        let target = self.color.knobs.target(clock_now());
        let length = self.color.fade_length;
        let fade = self
            .color
            .fade
            .get_or_insert_with(|| Fade::still(target, now));
        if fade.target() != target {
            tracing::info!(
                night = self.color.knobs.night_on(clock_now()),
                grayscale = self.color.knobs.grayscale,
                invert = self.color.knobs.invert,
                white = self.color.knobs.white,
                "colour"
            );
            fade.aim(target, length, now);
            self.request_redraw();
        }
    }

    pub fn color_fading(&self) -> bool {
        self.color.is_fading(self.frame)
    }

    /// Night light is on now, by the knobs and the clock.
    pub fn night_on(&self) -> bool {
        self.color.knobs.night_on(clock_now())
    }

    /// When night light comes on next, if it is enabled on a schedule and off now.
    pub fn night_from(&self) -> Option<Clock> {
        match self.color.knobs.schedule {
            Schedule::Times { from, .. } if self.color.knobs.night && !self.night_on() => {
                Some(from)
            }
            _ => None,
        }
    }

    pub fn color_state(&self) -> subline_ipc::ColorState {
        let now = self.frame;
        let grade = self.color.grade(now);
        let outputs = self
            .displays
            .list
            .iter()
            .map(|d| &d.output)
            .chain(self.displays.mirrors.iter().map(|m| &m.output));
        subline_ipc::ColorState {
            night: self.night_on(),
            kelvin: self.color.knobs.kelvin.round() as u32,
            matrix: grade.matrix.thousandths(),
            target: self.color.target().matrix.thousandths(),
            invert: (grade.invert * 1000.0).round() as u32,
            white: (grade.white * 1000.0).round() as u32,
            white_target: (self.color.target().white * 1000.0).round() as u32,
            fading: self.color.is_fading(now),
            displays: outputs
                .map(|o| {
                    let hardware = self.color.hardware(o);
                    subline_ipc::ColorDisplay {
                        name: o.name(),
                        path: self
                            .color
                            .path(o, &grade, self.caps.shader)
                            .name()
                            .to_owned(),
                        curve: self
                            .color
                            .curve(o, &grade, self.caps.shader)
                            .name()
                            .to_owned(),
                        ctm: hardware.ctm,
                        degamma: hardware.degamma.unwrap_or(0),
                        lut: hardware.lut.unwrap_or(0),
                        ramp: self.color.ramp(o).is_some(),
                    }
                })
                .collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use subline_color::Matrix;

    #[test]
    fn the_curve_goes_where_it_comes_before_the_matrix() {
        let grade = |matrix| Grade {
            matrix,
            white: 0.8,
            ..Grade::default()
        };
        let (plain, night, gray) = (
            grade(Matrix::IDENTITY),
            grade(Matrix::diagonal([1.0, 0.8, 0.6])),
            grade(Matrix::grayscale()),
        );
        let has = |ctm, lut: bool, degamma: bool| Hardware {
            ctm,
            lut: lut.then_some(256),
            degamma: degamma.then_some(129),
        };
        let places = |h: Hardware| [&plain, &night, &gray].map(|g| h.curve(g));
        assert_eq!(
            places(has(true, false, false)),
            [Curve::Shader; 3],
            "a CTM alone: the shader is before it"
        );
        assert_eq!(places(has(true, true, true)), [Curve::Degamma; 3]);
        assert_eq!(
            places(has(false, true, false)),
            [Curve::Lut, Curve::Lut, Curve::Shader],
            "with the matrix in the shader, there too"
        );
        assert_eq!(
            places(has(false, true, true)),
            [Curve::Degamma, Curve::Degamma, Curve::Shader]
        );
        assert_eq!(
            places(has(true, true, false)),
            [Curve::Shader; 3],
            "a gamma LUT is after the CTM"
        );
        assert_eq!(places(has(false, false, false)), [Curve::Shader; 3]);
        assert_eq!(
            places(has(false, false, true)),
            [Curve::Shader; 3],
            "a degamma LUT alone: the matrix is always the shader's"
        );
        assert_eq!(
            has(true, true, true).curve(&Grade {
                matrix: Matrix::diagonal([1.0, 0.8, 0.6]),
                ..Grade::default()
            }),
            Curve::None,
            "no curve, nowhere"
        );
        for h in [
            has(true, false, false),
            has(true, true, true),
            has(false, true, false),
            has(true, true, false),
        ] {
            assert_eq!(
                h.path(&night),
                h.path(&Grade {
                    white: 1.0,
                    ..night
                }),
                "the white point leaves the matrix where it is"
            );
        }
    }
}
