//! The strip's status indicators: Bluetooth, Wi-Fi and the battery as vector glyphs, chosen from
//! the providers' snapshot and rasterized once per state and scale.

use smithay::utils::{Logical, Rectangle, Size};
use subline_sysinfo::Charge;

use crate::{
    providers::{Bluetooth, Network, Providers},
    text::{Label, Paint},
    theme::{FONT, FONT_LABEL}, look::pal,
};

/// Under this much charge, off the charger, the battery is shown red.
pub const LOW: u8 = 15;
/// The share of the wedge left dim under the bars.
const DIM: f64 = 0.3;
const GLYPH_GAP: i32 = 7;
const PERCENT_GAP: i32 = 3;
const CLOCK_GAP: i32 = 14;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Power {
    Battery,
    Charging,
    /// On the charger without charging: full, or held at a limit.
    Plugged,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Wifi {
    /// On, connected to nothing: the wedge's outline.
    Disconnected,
    /// The dim wedge with three dots.
    Connecting,
    /// Connected, 0..=4 bars.
    Bars(u8),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Glyph {
    Battery { level: u8, power: Power },
    Wifi(Wifi),
    Bluetooth { connected: bool },
    /// Every radio off.
    Airplane,
    /// The screen being recorded.
    Recording,
    /// A secured network's, beside its wedge.
    Lock,
}

/// Bars from a 0..100 signal, by GNOME's steps; full where nothing tells the signal.
pub fn bars(signal: Option<u8>) -> u8 {
    match signal {
        None => 4,
        Some(s) if s > 80 => 4,
        Some(s) if s > 55 => 3,
        Some(s) if s > 30 => 2,
        Some(s) if s > 5 => 1,
        Some(_) => 0,
    }
}

/// Hidden while the radio is off or there is no Wi-Fi device.
pub fn wifi(network: &Network) -> Option<Glyph> {
    if network.wifi == Some(false) || !network.wireless && !network.wifi_up {
        return None;
    }
    Some(Glyph::Wifi(if network.wifi_up {
        Wifi::Bars(bars(network.signal))
    } else if network.connecting {
        Wifi::Connecting
    } else {
        Wifi::Disconnected
    }))
}

pub fn airplane(network: &Network) -> Option<Glyph> {
    (network.airplane == Some(true)).then_some(Glyph::Airplane)
}

/// Hidden while off, as on Android.
pub fn bluetooth(bluetooth: &Bluetooth) -> Option<Glyph> {
    (bluetooth.on == Some(true)).then_some(Glyph::Bluetooth { connected: bluetooth.connected })
}

pub fn battery(battery: &subline_sysinfo::Battery) -> Glyph {
    let power = match battery.charge {
        Charge::Charging => Power::Charging,
        Charge::Discharging => Power::Battery,
        Charge::Full | Charge::NotCharging => Power::Plugged,
    };
    Glyph::Battery { level: battery.percent.round().clamp(0.0, 100.0) as u8, power }
}

impl Glyph {
    /// Its box, logical.
    pub fn size(self) -> Size<i32, Logical> {
        match self {
            Glyph::Battery { .. } => (26, 14),
            Glyph::Wifi(_) => (18, 14),
            Glyph::Bluetooth { .. } => (14, 16),
            Glyph::Airplane => (16, 16),
            Glyph::Recording => (12, 12),
            Glyph::Lock => (9, 11),
        }
        .into()
    }

    pub fn low(self) -> bool {
        matches!(self, Glyph::Battery { level, power: Power::Battery } if level <= LOW)
    }

    /// What it shows, for IPC.
    pub fn name(self) -> String {
        match self {
            Glyph::Battery { level, power } => {
                let power = match power {
                    Power::Battery if self.low() => "-low",
                    Power::Battery => "",
                    Power::Charging => "-charging",
                    Power::Plugged => "-plugged",
                };
                format!("battery-{level}{power}")
            }
            Glyph::Wifi(Wifi::Disconnected) => "wifi-disconnected".into(),
            Glyph::Wifi(Wifi::Connecting) => "wifi-connecting".into(),
            Glyph::Wifi(Wifi::Bars(n)) => format!("wifi-{n}"),
            Glyph::Bluetooth { connected: true } => "bluetooth-connected".into(),
            Glyph::Bluetooth { connected: false } => "bluetooth".into(),
            Glyph::Airplane => "airplane".into(),
            Glyph::Recording => "recording".into(),
            Glyph::Lock => "lock".into(),
        }
    }

    /// In the glyph's own box, logical units.
    pub fn svg(self) -> String {
        let white = rgb([pal().white[0], pal().white[1], pal().white[2]]);
        let body = match self {
            Glyph::Battery { level, power } => {
                let fill = match power {
                    Power::Charging => rgb3(crate::look::role(crate::look::Role::StatusCharging)),
                    _ if self.low() => rgb3(pal().red),
                    _ => white.clone(),
                };
                let w = if level == 0 { 0.0 } else { (16.0 * level as f64 / 100.0).max(1.5) };
                let bolt = "M12.5 1.5 6.5 7.8h3.8l-1 4.7 6.2-6.3h-3.8z";
                let mark = match power {
                    Power::Battery => String::new(),
                    Power::Charging => format!(r#"<path d="{bolt}" fill="{white}" stroke="black" stroke-width="2" stroke-linejoin="round" paint-order="stroke"/>"#),
                    Power::Plugged => format!(
                        r#"<path d="{bolt}" fill="none" stroke="black" stroke-width="3.2" stroke-linejoin="round"/><path d="{bolt}" fill="none" stroke="{white}" stroke-width="1.2" stroke-linejoin="round"/>"#
                    ),
                };
                format!(
                    r#"<path fill-rule="evenodd" fill="{white}" d="M3.5 1h15a3.5 3.5 0 0 1 3.5 3.5v5a3.5 3.5 0 0 1-3.5 3.5h-15a3.5 3.5 0 0 1-3.5-3.5v-5a3.5 3.5 0 0 1 3.5-3.5zM3.5 2.5a2 2 0 0 0-2 2v5a2 2 0 0 0 2 2h15a2 2 0 0 0 2-2v-5a2 2 0 0 0-2-2z"/><rect x="23" y="4.5" width="2.5" height="5" rx="1.2" fill="{white}"/><rect x="3" y="4" width="{w:.2}" height="6" rx="1" fill="{fill}"/>{mark}"#
                )
            }
            Glyph::Wifi(state) => {
                let wedge = |r: f64, apex: f64| {
                    let d = r * std::f64::consts::FRAC_1_SQRT_2;
                    format!("M9 {apex}L{:.3} {:.3}A{r} {r} 0 0 1 {:.3} {:.3}Z", 9.0 - d, apex - d, 9.0 + d, apex - d)
                };
                let dim = format!(r#"<path d="{}" fill="{white}" fill-opacity="{DIM}"/>"#, wedge(12.5, 13.25));
                match state {
                    Wifi::Disconnected => format!(r#"<path d="{}" fill="none" stroke="{white}" stroke-width="1.5" stroke-linejoin="round"/>"#, wedge(11.0, 12.5)),
                    Wifi::Connecting => {
                        let dots: String = [5.25, 9.0, 12.75].iter().map(|x| format!(r#"<circle cx="{x}" cy="8" r="1.3" fill="{white}"/>"#)).collect();
                        format!("{dim}{dots}")
                    }
                    Wifi::Bars(0) => dim,
                    Wifi::Bars(n) => {
                        let r = 12.5 * [0.42, 0.62, 0.81, 1.0][n.clamp(1, 4) as usize - 1];
                        format!(r#"{dim}<path d="{}" fill="{white}"/>"#, wedge(r, 13.25))
                    }
                }
            }
            Glyph::Bluetooth { connected } => {
                let dots = if connected { format!(r#"<circle cx="1.3" cy="8" r="1.2" fill="{white}"/><circle cx="12.7" cy="8" r="1.2" fill="{white}"/>"#) } else { String::new() };
                format!(r#"<path d="M3.5 4.75 10.5 11.25 7 14.5V1.5l3.5 3.25-7 6.5" fill="none" stroke="{white}" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"/>{dots}"#)
            }
            Glyph::Airplane => format!(r#"<path d="M8 1c.8 0 1.2.9 1.2 1.8V6l5.8 3.4v1.6L9.2 9.2v3.2l1.8 1.4V15L8 14.1 5 15v-1.2l1.8-1.4V9.2L1 11V9.4L6.8 6V2.8C6.8 1.9 7.2 1 8 1z" fill="{white}"/>"#),
            Glyph::Recording => format!(r#"<circle cx="6" cy="6" r="5" fill="{}"/>"#, rgb3(pal().red)),
            Glyph::Lock => format!(r#"<path d="M2.5 5V3.5a2 2 0 0 1 4 0V5" fill="none" stroke="{white}" stroke-width="1.4"/><rect x="0.5" y="5" width="8" height="6" rx="1.2" fill="{white}"/>"#),
        };
        let size = self.size();
        format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="{}" height="{}">{body}</svg>"#, size.w, size.h)
    }

    /// Drawn at `scale`, for a buffer of its own.
    pub fn raster(self, scale: f64) -> Label {
        Label::from_svg(&self.svg(), self.size(), scale)
    }
}

fn rgb3([r, g, b, _]: [u8; 4]) -> String {
    rgb([r, g, b])
}

fn rgb([r, g, b]: [u8; 3]) -> String {
    format!("rgb({r},{g},{b})")
}

/// The strip's right side: Bluetooth, Wi-Fi, the battery and its percent, the clock.
#[derive(Debug, Clone, PartialEq)]
pub struct Status {
    /// Before the rest: recording, airplane mode.
    pub marks: Vec<Glyph>,
    pub bluetooth: Option<Glyph>,
    pub wifi: Option<Glyph>,
    pub battery: Option<(Glyph, String)>,
    pub clock: String,
}

pub enum Piece<'a> {
    Glyph(Glyph),
    Text(&'a str, f32, [u8; 4]),
    /// In dot numerals, this pitch apart.
    Numeral(&'a str, f64, [u8; 4]),
}

/// The strip's numbers in dots: the clock, and the battery's percent.
const CLOCK_PITCH: f64 = 2.2;
const PERCENT_PITCH: f64 = 1.8;

impl Status {
    pub fn new(providers: &Providers, clock: String, recording: bool) -> Self {
        let marks = recording.then_some(Glyph::Recording).into_iter().chain(airplane(&providers.network)).collect();
        Self {
            marks,
            bluetooth: bluetooth(&providers.bluetooth),
            wifi: wifi(&providers.network),
            battery: providers.battery.map(|b| (battery(&b), format!("{:.0}%", b.percent))),
            clock,
        }
    }

    /// What each glyph shows, for IPC.
    pub fn names(&self) -> Vec<String> {
        self.marks.iter().chain(&self.bluetooth).chain(&self.wifi).chain(self.battery.as_ref().map(|(g, _)| g)).map(|g| g.name()).collect()
    }

    /// Each piece and its box, left to right from 0, centered in a row `h` high from `y`, and how
    /// wide they are together.
    pub fn place(&self, paint: &mut Paint, y: i32, h: i32) -> (Vec<(Piece<'_>, Rectangle<i32, Logical>)>, i32) {
        let mut pieces: Vec<(Piece, i32)> = Vec::new();
        for glyph in self.marks.iter().copied().chain([self.bluetooth, self.wifi].into_iter().flatten()) {
            pieces.push((Piece::Glyph(glyph), GLYPH_GAP));
        }
        if let Some((glyph, percent)) = &self.battery {
            pieces.push((Piece::Glyph(*glyph), PERCENT_GAP));
            let piece = if crate::parts::figured() { Piece::Numeral(percent, PERCENT_PITCH, pal().lit) } else { Piece::Text(percent, FONT_LABEL, pal().white) };
            pieces.push((piece, CLOCK_GAP));
        } else if let Some(last) = pieces.last_mut() {
            last.1 = CLOCK_GAP;
        }
        let clock = if crate::parts::figured() { Piece::Numeral(&self.clock, CLOCK_PITCH, pal().lit) } else { Piece::Text(&self.clock, FONT, pal().white) };
        pieces.push((clock, 0));
        let mut at = 0;
        let placed: Vec<_> = pieces
            .into_iter()
            .map(|(piece, gap)| {
                let size = match piece {
                    Piece::Glyph(g) => g.size(),
                    Piece::Text(text, font, _) => paint.measure(text, font, crate::text::Block { width: 0, lines: 1, bold: false }),
                    Piece::Numeral(text, pitch, _) => crate::parts::numeral_size(text, pitch),
                };
                let rect = Rectangle::new((at, y + (h - size.h) / 2).into(), size);
                at += size.w + gap;
                (piece, rect)
            })
            .collect();
        let width = placed.last().map_or(0, |(_, r)| r.loc.x + r.size.w);
        (placed, width)
    }

    pub fn width(&self, paint: &mut Paint) -> i32 {
        self.place(paint, 0, 0).1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn net(wifi: Option<bool>, wireless: bool, up: bool, signal: Option<u8>, connecting: bool) -> Network {
        Network { wifi, connection: None, wifi_up: up, wireless, signal, connecting, airplane: None }
    }

    #[test]
    fn wifi_follows_the_radio_and_the_connection() {
        assert_eq!(wifi(&net(Some(false), true, false, None, false)), None, "off");
        assert_eq!(wifi(&net(Some(true), false, false, None, false)), None, "no Wi-Fi device");
        assert_eq!(wifi(&net(Some(true), true, false, None, false)), Some(Glyph::Wifi(Wifi::Disconnected)));
        assert_eq!(wifi(&net(Some(true), true, false, None, true)), Some(Glyph::Wifi(Wifi::Connecting)));
        assert_eq!(wifi(&net(Some(true), true, true, Some(62), false)), Some(Glyph::Wifi(Wifi::Bars(3))));
        assert_eq!(wifi(&net(None, true, true, None, false)), Some(Glyph::Wifi(Wifi::Bars(4))), "sysfs without a signal");
        assert_eq!(wifi(&net(None, true, false, None, false)), Some(Glyph::Wifi(Wifi::Disconnected)), "sysfs, the interface down");
        assert_eq!([0, 5, 6, 31, 56, 81, 100].map(|s| bars(Some(s))), [0, 0, 1, 2, 3, 4, 4]);
    }

    #[test]
    fn bluetooth_is_hidden_while_off() {
        assert_eq!(bluetooth(&Bluetooth { on: None, connected: false, ..Bluetooth::default() }), None);
        assert_eq!(bluetooth(&Bluetooth { on: Some(false), connected: true, ..Bluetooth::default() }), None);
        assert_eq!(bluetooth(&Bluetooth { on: Some(true), connected: false, ..Bluetooth::default() }), Some(Glyph::Bluetooth { connected: false }));
        assert_eq!(bluetooth(&Bluetooth { on: Some(true), connected: true, ..Bluetooth::default() }).map(Glyph::name).as_deref(), Some("bluetooth-connected"));
    }

    #[test]
    fn battery_level_power_and_low() {
        let b = |percent, charge| battery(&subline_sysinfo::Battery { percent, charge });
        assert_eq!(b(80.0, Charge::Discharging).name(), "battery-80");
        assert_eq!(b(15.0, Charge::Discharging).name(), "battery-15-low");
        assert_eq!(b(16.0, Charge::Discharging).name(), "battery-16");
        assert_eq!(b(10.0, Charge::Charging).name(), "battery-10-charging", "not red while charging");
        assert_eq!(b(100.0, Charge::Full).name(), "battery-100-plugged");
        assert_eq!(b(80.0, Charge::NotCharging).name(), "battery-80-plugged");
    }

    /// Opaque-ish pixels in the fill's row, right of the outline.
    fn filled(glyph: Glyph, scale: f64) -> usize {
        let svg = glyph.svg();
        let tree = resvg::usvg::Tree::from_str(&svg, &Default::default()).unwrap();
        let size = glyph.size();
        let (w, h) = ((size.w as f64 * scale).round() as u32, (size.h as f64 * scale).round() as u32);
        let mut pixmap = resvg::tiny_skia::Pixmap::new(w, h).unwrap();
        resvg::render(&tree, resvg::tiny_skia::Transform::from_scale(w as f32 / size.w as f32, h as f32 / size.h as f32), &mut pixmap.as_mut());
        let row = (7.0 * scale) as u32;
        (((2.5 * scale) as u32)..((20.0 * scale) as u32)).filter(|x| pixmap.pixel(*x, row).unwrap().alpha() > 128).count()
    }

    #[test]
    fn the_fill_grows_with_the_charge_at_any_scale() {
        for scale in [1.0, 1.25, 2.0] {
            let fills: Vec<usize> = [0, 25, 50, 100].iter().map(|&level| filled(Glyph::Battery { level, power: Power::Battery }, scale)).collect();
            assert!(fills.windows(2).all(|w| w[0] < w[1]), "{fills:?} at {scale}");
            assert_eq!(fills[0], 0, "empty at 0 %");
            for glyph in [Glyph::Wifi(Wifi::Connecting), Glyph::Bluetooth { connected: true }, Glyph::Battery { level: 5, power: Power::Plugged }] {
                let label = glyph.raster(scale);
                assert_eq!(label.size, glyph.size());
            }
        }
    }
}
