//! The top bar's status indicators: the monitor's readings, and Bluetooth, Wi-Fi and the battery as
//! vector glyphs, chosen from the providers' snapshot and rasterized once per state and scale.

use smithay::utils::{Logical, Rectangle, Size};
use subline_sysinfo::Charge;

use crate::theme::SPACE_XS;
use crate::{
    languages::Short,
    look::pal,
    providers::{Bluetooth, MonitorSample, Network, Providers},
    text::{Label, Paint},
    theme::{FONT, FONT_LABEL, FONT_SMALL, SPACE_M},
};

/// Under this much charge, off the charger, the battery is shown red.
pub const LOW: u8 = 15;
/// The share of the wedge left dim under the bars.
const DIM: f64 = 0.3;
/// How big the marks that are the shell's own icons are drawn.
const OWN: i32 = 15;
const GLYPH_GAP: i32 = 7;
const PERCENT_GAP: i32 = 3;
/// A frame around readings: how high, and its corners where the look's are round.
const FRAME_H: i32 = 22;
pub const FRAME_R: i32 = 7;
const RULE_H: i32 = 12;
/// The SSH mark: its letters, and how high its outline is.
pub const SSH: &str = "SSH";
const SSH_H: i32 = 16;
/// The share of the top bar's width the right side may take before the monitor leaves out readings.
const ROOM: f64 = 0.4;

/// What `top_bar.monitor_items` can name, in the order the top bar shows them.
pub const MONITOR_ITEMS: [&str; 5] = ["cpu", "ram", "disk", "net", "gpu"];

/// One of the monitor's readings: its value in the middle of a box as wide as the widest it
/// commonly is, so neither its picture nor its end moves as it changes.
#[derive(Debug, Clone, PartialEq)]
pub struct Reading {
    pub name: &'static str,
    pub icon: Option<Glyph>,
    pub text: String,
    pub widest: &'static str,
}

/// What is drawn around the monitor's readings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Frame {
    None,
    Each,
    Group,
}

impl Frame {
    pub fn named(name: &str) -> Self {
        match name {
            "none" => Frame::None,
            "each" => Frame::Each,
            _ => Frame::Group,
        }
    }

    /// Inside a frame's sides, and between two readings.
    fn spacing(self) -> (i32, i32) {
        match self {
            Frame::None => (0, 8),
            Frame::Each => (5, 4),
            Frame::Group => (6, 13),
        }
    }
}

/// The readings `items` names that the sample has; the temperature only with `temperature`.
pub fn readings(sample: &MonitorSample, items: &str, temperature: bool) -> Vec<Reading> {
    let wanted: Vec<&str> = items.split([',', ' ']).filter(|w| !w.is_empty()).collect();
    let percent = |used: u64, total: u64| {
        (total > 0).then(|| format!("{:.0}%", used as f64 / total as f64 * 100.0))
    };
    MONITOR_ITEMS
        .iter()
        .filter(|item| wanted.contains(item))
        .filter_map(|&item| {
            let (icon, text, widest) = match item {
                "cpu" => {
                    let cpu = sample.cpu.as_ref()?.total.percent?;
                    let hot = temperature.then(|| cpu_temperature(sample)).flatten();
                    (
                        Some(Glyph::Cpu),
                        hot.map_or_else(|| format!("{cpu:.0}%"), |t| format!("{cpu:.0}% {t:.0}°")),
                        if hot.is_some() { "99% 99°" } else { "99%" },
                    )
                }
                "ram" => (
                    Some(Glyph::Ram),
                    sample
                        .memory
                        .as_ref()
                        .and_then(|m| percent(m.used(), m.total))?,
                    "99%",
                ),
                "disk" => {
                    let share = sample.disk_shown()?.space.share();
                    (Some(Glyph::Disk), format!("{:.0}%", share * 100.0), "99%")
                }
                "net" => {
                    let (down, up) = sample.network_rates()?;
                    (
                        None,
                        format!("↑{} ↓{}", short_rate(up), short_rate(down)),
                        "↑999K ↓999K",
                    )
                }
                _ => (
                    Some(Glyph::Gpu),
                    format!("{:.0}%", sample.gpu_device()?.usage.percent()?),
                    "99%",
                ),
            };
            Some(Reading {
                name: item,
                icon,
                text,
                widest,
            })
        })
        .collect()
}

/// The hottest of the processor's sensors, else of all.
fn cpu_temperature(sample: &MonitorSample) -> Option<f64> {
    let all = &sample.sensors.as_ref()?.temperatures;
    let cpu =
        |t: &&subline_sysinfo::sensors::Temperature| subline_sysinfo::sensors::is_cpu(&t.source);
    let hottest = |it: &mut dyn Iterator<Item = &subline_sysinfo::sensors::Temperature>| {
        it.map(|t| t.celsius).max_by(f64::total_cmp)
    };
    hottest(&mut all.iter().filter(cpu)).or_else(|| hottest(&mut all.iter()))
}

/// Bytes a second in at most four characters: "512B", "9.5K", "118M".
fn short_rate(b: f64) -> String {
    let (mut v, mut unit) = (b.max(0.0), 0);
    while v >= 999.5 && unit < 3 {
        v /= 1024.0;
        unit += 1;
    }
    let unit = ["B", "K", "M", "G"][unit];
    if v < 9.95 && unit != "B" {
        format!("{v:.1}{unit}")
    } else {
        format!("{v:.0}{unit}")
    }
}

/// How wide the top bar's right side may be on a display `width` wide.
pub fn room(width: i32) -> i32 {
    (width as f64 * ROOM) as i32
}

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
    Battery {
        level: u8,
        power: Power,
    },
    Wifi(Wifi),
    Bluetooth {
        connected: bool,
    },
    /// Every radio off.
    Airplane,
    /// Do not disturb: banners are held back.
    Quiet,
    /// The lock held off: the session does not lock by itself.
    LockHeld,
    /// Kept awake: the screen does not go off by itself.
    Awake,
    /// The microphone is muted.
    MicMuted,
    /// The power saver is on.
    Saver,
    /// This machine is up as a Wi-Fi access point.
    Hotspot,
    /// A VPN is up.
    Vpn,
    /// The sound: off, or how loud in 0..=3 waves.
    Volume {
        level: u8,
        muted: bool,
    },
    /// The screen being recorded.
    Recording,
    /// A remote desktop server drives the session (a virtual pointer is there).
    Remote,
    /// A secured network's, beside its wedge.
    Lock,
    /// Opens the clipboard history.
    Clipboard,
    /// The monitor's readings: a chip, a memory module, a drive, a graphics card.
    Cpu,
    Ram,
    Disk,
    Gpu,
    /// The on-screen keyboard's language key, in its ink (premultiplied), `size` logical px.
    Globe {
        color: [u8; 4],
        size: u8,
    },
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
    (bluetooth.on == Some(true)).then_some(Glyph::Bluetooth {
        connected: bluetooth.connected,
    })
}

/// Hidden where the volume cannot be read.
pub fn volume(audio: &crate::providers::Audio) -> Option<Glyph> {
    let v = audio.volume?;
    let level = if v <= 0.0 {
        0
    } else if v <= 1.0 / 3.0 {
        1
    } else if v <= 2.0 / 3.0 {
        2
    } else {
        3
    };
    Some(Glyph::Volume {
        level,
        muted: audio.muted,
    })
}

/// What a mouse's click on one of the right side's pieces opens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Spot {
    Sound,
    Wifi,
    Hotspot,
    Bluetooth,
    Vpn,
    Power,
    /// A mark with no detail of its own: control center, where its tile is.
    Mark,
    /// The logins from other machines: their menu.
    Ssh,
    /// The input language: the next one.
    Language,
    Clock,
}

impl Spot {
    /// As the IPC's state names it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Sound => "sound",
            Self::Wifi => "wifi",
            Self::Hotspot => "hotspot",
            Self::Bluetooth => "bluetooth",
            Self::Vpn => "vpn",
            Self::Power => "power",
            Self::Mark => "mark",
            Self::Ssh => "ssh",
            Self::Language => "language",
            Self::Clock => "clock",
        }
    }
}

pub fn battery(battery: &subline_sysinfo::Battery) -> Glyph {
    let power = match battery.charge {
        Charge::Charging => Power::Charging,
        Charge::Discharging => Power::Battery,
        Charge::Full | Charge::NotCharging => Power::Plugged,
    };
    Glyph::Battery {
        level: battery.percent.round().clamp(0.0, 100.0) as u8,
        power,
    }
}

impl Glyph {
    /// Its box, logical.
    pub fn size(self) -> Size<i32, Logical> {
        match self {
            Glyph::Battery { .. } => (26, 14),
            Glyph::Wifi(_) => (18, 14),
            Glyph::Bluetooth { .. } => (14, 16),
            Glyph::Airplane
            | Glyph::Quiet
            | Glyph::LockHeld
            | Glyph::Awake
            | Glyph::MicMuted
            | Glyph::Saver
            | Glyph::Hotspot
            | Glyph::Vpn => (OWN, OWN),
            Glyph::Volume { .. } => (17, 14),
            Glyph::Recording => (12, 12),
            Glyph::Remote => (16, 14),
            Glyph::Lock => (9, 11),
            Glyph::Clipboard => (13, 16),
            Glyph::Cpu | Glyph::Ram | Glyph::Disk | Glyph::Gpu => (14, 14),
            Glyph::Globe { size, .. } => (size as i32, size as i32),
        }
        .into()
    }

    /// What a click on it opens; none for what has a click of its own (the clipboard) or none.
    fn spot(self) -> Option<Spot> {
        Some(match self {
            Glyph::Volume { .. } | Glyph::MicMuted => Spot::Sound,
            Glyph::Wifi(_) => Spot::Wifi,
            Glyph::Hotspot => Spot::Hotspot,
            Glyph::Bluetooth { .. } => Spot::Bluetooth,
            Glyph::Vpn => Spot::Vpn,
            Glyph::Battery { .. } | Glyph::Saver => Spot::Power,
            Glyph::Airplane
            | Glyph::Quiet
            | Glyph::LockHeld
            | Glyph::Awake
            | Glyph::Recording
            | Glyph::Remote => Spot::Mark,
            _ => return None,
        })
    }

    /// The shell's own icon it is, where control center's tile is the same drawing.
    fn own(self) -> Option<&'static str> {
        Some(match self {
            Glyph::Airplane => "subline-airplane-symbolic",
            Glyph::Quiet => "subline-quiet-symbolic",
            Glyph::LockHeld => "subline-lock-hold-symbolic",
            Glyph::Awake => "subline-keep-awake-symbolic",
            Glyph::MicMuted => "subline-mic-muted-symbolic",
            Glyph::Saver => "subline-saver-symbolic",
            Glyph::Hotspot => "subline-hotspot-symbolic",
            Glyph::Vpn => "subline-vpn-symbolic",
            _ => return None,
        })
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
            Glyph::Quiet => "quiet".into(),
            Glyph::LockHeld => "lock-held".into(),
            Glyph::Awake => "awake".into(),
            Glyph::MicMuted => "mic-muted".into(),
            Glyph::Saver => "saver".into(),
            Glyph::Hotspot => "hotspot".into(),
            Glyph::Vpn => "vpn".into(),
            Glyph::Volume { muted: true, .. } => "volume-muted".into(),
            Glyph::Volume { level, .. } => format!("volume-{level}"),
            Glyph::Recording => "recording".into(),
            Glyph::Remote => "remote".into(),
            Glyph::Lock => "lock".into(),
            Glyph::Clipboard => "clipboard".into(),
            Glyph::Cpu => "cpu".into(),
            Glyph::Ram => "ram".into(),
            Glyph::Disk => "disk".into(),
            Glyph::Gpu => "gpu".into(),
            Glyph::Globe { .. } => "globe".into(),
        }
    }

    /// In the glyph's own box, logical units.
    pub fn svg(self) -> String {
        let white = rgb([pal().white[0], pal().white[1], pal().white[2]]);
        let dim = rgb3(pal().dim_cool);
        if let Some(own) = self.own() {
            return crate::icons::own_svg(own, OWN, &white).unwrap_or_default();
        }
        let body = match self {
            Glyph::Battery { level, power } => {
                let fill = match power {
                    Power::Charging => rgb3(crate::look::role(crate::look::Role::StatusCharging)),
                    _ if self.low() => rgb3(pal().red),
                    _ => white.clone(),
                };
                let w = if level == 0 {
                    0.0
                } else {
                    (16.0 * level as f64 / 100.0).max(1.5)
                };
                let bolt = "M12.5 1.5 6.5 7.8h3.8l-1 4.7 6.2-6.3h-3.8z";
                let mark = match power {
                    Power::Battery => String::new(),
                    Power::Charging => format!(
                        r#"<path d="{bolt}" fill="{white}" stroke="black" stroke-width="2" stroke-linejoin="round" paint-order="stroke"/>"#
                    ),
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
                    format!(
                        "M9 {apex}L{:.3} {:.3}A{r} {r} 0 0 1 {:.3} {:.3}Z",
                        9.0 - d,
                        apex - d,
                        9.0 + d,
                        apex - d
                    )
                };
                let dim = format!(
                    r#"<path d="{}" fill="{white}" fill-opacity="{DIM}"/>"#,
                    wedge(12.5, 13.25)
                );
                match state {
                    Wifi::Disconnected => format!(
                        r#"<path d="{}" fill="none" stroke="{white}" stroke-width="1.5" stroke-linejoin="round"/>"#,
                        wedge(11.0, 12.5)
                    ),
                    Wifi::Connecting => {
                        let dots: String = [5.25, 9.0, 12.75]
                            .iter()
                            .map(|x| format!(r#"<circle cx="{x}" cy="8" r="1.3" fill="{white}"/>"#))
                            .collect();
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
                let dots = if connected {
                    format!(
                        r#"<circle cx="1.3" cy="8" r="1.2" fill="{white}"/><circle cx="12.7" cy="8" r="1.2" fill="{white}"/>"#
                    )
                } else {
                    String::new()
                };
                format!(
                    r#"<path d="M3.5 4.75 10.5 11.25 7 14.5V1.5l3.5 3.25-7 6.5" fill="none" stroke="{white}" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"/>{dots}"#
                )
            }
            Glyph::Airplane
            | Glyph::Quiet
            | Glyph::LockHeld
            | Glyph::Awake
            | Glyph::MicMuted
            | Glyph::Saver
            | Glyph::Hotspot
            | Glyph::Vpn => String::new(),
            Glyph::Volume { level, muted } => {
                let speaker = format!(
                    r#"<path d="M1 4.800h2.600L7.500 1.500v11L3.600 9.200H1z" fill="{white}" stroke="{white}" stroke-width="1" stroke-linejoin="round"/>"#
                );
                let wave = |i: u8, d: &str| {
                    format!(
                        r#"<path d="{d}" fill="none" stroke="{white}" stroke-width="1.400" stroke-linecap="round" stroke-opacity="{}"/>"#,
                        if i <= level { 1.0 } else { DIM }
                    )
                };
                if muted {
                    format!(
                        r#"{speaker}<path d="M10.500 4.500l5 5M15.500 4.500l-5 5" stroke="{white}" stroke-width="1.500" stroke-linecap="round"/>"#
                    )
                } else {
                    format!(
                        "{speaker}{}{}{}",
                        wave(1, "M9.800 5.200a2.600 2.600 0 0 1 0 3.600"),
                        wave(2, "M11.800 3.400a5.200 5.200 0 0 1 0 7.200"),
                        wave(3, "M13.800 1.600a7.800 7.800 0 0 1 0 10.800")
                    )
                }
            }
            Glyph::Recording => format!(
                r#"<circle cx="6" cy="6" r="5" fill="{}"/>"#,
                rgb3(pal().red)
            ),
            Glyph::Remote => {
                let amber = rgb3(pal().amber);
                format!(
                    r#"<rect x="1" y="1" width="14" height="9" rx="1.5" fill="none" stroke="{amber}" stroke-width="1.5"/><path d="M5 13h6M8 10v3" stroke="{amber}" stroke-width="1.5" stroke-linecap="round"/><path d="M6 3.5 10 5.5 8 6l-.5 2z" fill="{amber}"/>"#
                )
            }
            Glyph::Lock => format!(
                r#"<path d="M2.5 5V3.5a2 2 0 0 1 4 0V5" fill="none" stroke="{white}" stroke-width="1.4"/><rect x="0.5" y="5" width="8" height="6" rx="1.2" fill="{white}"/>"#
            ),
            Glyph::Clipboard => format!(
                r#"<path d="M3.8 3H2.5A1.5 1.5 0 0 0 1 4.5v9A1.5 1.5 0 0 0 2.5 15h8a1.5 1.5 0 0 0 1.5-1.5v-9A1.5 1.5 0 0 0 10.5 3H9.2" fill="none" stroke="{white}" stroke-width="1.5" stroke-linejoin="round"/><rect x="4.4" y="1.2" width="4.2" height="3.3" rx="1" fill="none" stroke="{white}" stroke-width="1.3"/><path d="M4 8.5h5M4 11.5h3.5" stroke="{white}" stroke-width="1.4" stroke-linecap="round"/>"#
            ),
            Glyph::Cpu => format!(
                r#"<rect x="3" y="3" width="8" height="8" rx="1.6" fill="none" stroke="{dim}" stroke-width="1.3"/><rect x="5.6" y="5.6" width="2.8" height="2.8" rx="0.5" fill="{dim}"/><path d="M5 .8v2.2M9 .8v2.2M5 11v2.2M9 11v2.2M.8 5h2.2M.8 9h2.2M11 5h2.2M11 9h2.2" stroke="{dim}" stroke-width="1.2" stroke-linecap="round"/>"#
            ),
            Glyph::Ram => format!(
                r#"<rect x="0.9" y="3.2" width="12.2" height="6.2" rx="1.2" fill="none" stroke="{dim}" stroke-width="1.3"/><path d="M4 5.3v2M7 5.3v2M10 5.3v2" stroke="{dim}" stroke-width="1.5" stroke-linecap="round"/><path d="M3 9.6v2.2M5.7 9.6v2.2M8.3 9.6v2.2M11 9.6v2.2" stroke="{dim}" stroke-width="1.2" stroke-linecap="round"/>"#
            ),
            Glyph::Disk => format!(
                r#"<ellipse cx="7" cy="3.6" rx="5" ry="2.1" fill="none" stroke="{dim}" stroke-width="1.3"/><path d="M2 3.6v6.8c0 1.2 2.2 2.1 5 2.1s5-.9 5-2.1V3.6M2 7c0 1.2 2.2 2.1 5 2.1s5-.9 5-2.1" fill="none" stroke="{dim}" stroke-width="1.3"/>"#
            ),
            Glyph::Gpu => format!(
                r#"<rect x="0.9" y="2.6" width="12.2" height="7.2" rx="1.2" fill="none" stroke="{dim}" stroke-width="1.3"/><circle cx="4.8" cy="6.2" r="1.9" fill="none" stroke="{dim}" stroke-width="1.2"/><path d="M9 4.9h2.2M9 7.5h2.2" stroke="{dim}" stroke-width="1.2" stroke-linecap="round"/><path d="M3 10v2M6 10v2" stroke="{dim}" stroke-width="1.2" stroke-linecap="round"/>"#
            ),
            Glyph::Globe { color, size } => {
                let a = color[3];
                let straight = |v: u8| {
                    if a == 0 {
                        0
                    } else {
                        (u32::from(v) * 255 / u32::from(a)).min(255) as u8
                    }
                };
                let ink = rgb([straight(color[0]), straight(color[1]), straight(color[2])]);
                let opacity = f64::from(a) / 255.0;
                format!(
                    r#"<g transform="scale({k:.4})" fill="none" stroke="{ink}" stroke-opacity="{opacity:.3}" stroke-width="1.5"><circle cx="10" cy="10" r="8.25"/><ellipse cx="10" cy="10" rx="3.6" ry="8.25"/><path d="M1.75 10h16.5M3.2 5.6h13.6M3.2 14.4h13.6"/></g>"#,
                    k = f64::from(size) / 20.0
                )
            }
        };
        let size = self.size();
        format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="{}" height="{}">{body}</svg>"#,
            size.w, size.h
        )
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

/// Whether someone is logged in from another machine, as the SSH mark tells it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ssh {
    Connected,
    Idle,
}

/// A mark beside the radios: a glyph, or the letters that tell of logins from other machines.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    Glyph(Glyph),
    Ssh(Ssh),
}

impl Mark {
    fn name(self) -> String {
        match self {
            Mark::Glyph(glyph) => glyph.name(),
            Mark::Ssh(Ssh::Connected) => "ssh".into(),
            Mark::Ssh(Ssh::Idle) => "ssh-idle".into(),
        }
    }

    fn piece<'a>(self) -> Piece<'a> {
        match self {
            Mark::Glyph(glyph) => Piece::Glyph(glyph),
            Mark::Ssh(ssh) => Piece::Ssh(ssh),
        }
    }
}

/// The top bar's right side: the monitor's readings, the marks, the input language, the clipboard's button, Bluetooth,
/// Wi-Fi, the battery and its percent, the clock.
#[derive(Debug, Clone, PartialEq)]
pub struct Status {
    pub monitor: Vec<Reading>,
    pub frame: Frame,
    pub clipboard: bool,
    /// Before the rest: recording, a remote, SSH, airplane mode, do not disturb.
    pub marks: Vec<Mark>,
    /// The input language, where there are several.
    pub language: Option<Short>,
    pub volume: Option<Glyph>,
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
    /// The outline around the monitor's readings.
    Frame,
    /// The line between two readings in one frame.
    Rule,
    /// The SSH mark: its letters in an outline.
    Ssh(Ssh),
    /// The input language's short name.
    Language(&'a Short),
}

/// What the top bar marks beside the radios.
#[derive(Debug, Clone, Copy, Default)]
pub struct Marks {
    pub recording: bool,
    pub remote: bool,
    /// The SSH mark, where it shows.
    pub ssh: Option<Ssh>,
    pub quiet: bool,
    pub lock_held: bool,
    pub awake: bool,
    pub mic_muted: bool,
    pub saver: bool,
    pub hotspot: bool,
    pub vpn: bool,
    /// The sound's glyph is wanted.
    pub volume: bool,
}

/// The top bar's numbers in dots: the clock, and the battery's percent.
const CLOCK_PITCH: f64 = 2.2;
const PERCENT_PITCH: f64 = 1.8;

impl Status {
    pub fn new(
        providers: &Providers,
        clock: String,
        shown: Marks,
        monitor: (Vec<Reading>, Frame),
        clipboard: bool,
        language: Option<Short>,
    ) -> Self {
        let (monitor, frame) = monitor;
        let Marks {
            recording,
            remote,
            ssh,
            quiet,
            lock_held,
            awake,
            mic_muted,
            saver,
            hotspot,
            vpn,
            volume: sound,
        } = shown;
        let glyphs = |glyphs: Vec<Option<Glyph>>| glyphs.into_iter().flatten().map(Mark::Glyph);
        let marks = glyphs(vec![
            recording.then_some(Glyph::Recording),
            remote.then_some(Glyph::Remote),
        ])
        .chain(ssh.map(Mark::Ssh))
        .chain(glyphs(vec![
            airplane(&providers.network),
            quiet.then_some(Glyph::Quiet),
            lock_held.then_some(Glyph::LockHeld),
            awake.then_some(Glyph::Awake),
            mic_muted.then_some(Glyph::MicMuted),
            saver.then_some(Glyph::Saver),
            hotspot.then_some(Glyph::Hotspot),
            vpn.then_some(Glyph::Vpn),
        ]))
        .collect();
        Self {
            monitor,
            frame,
            clipboard,
            marks,
            language,
            volume: sound.then(|| volume(&providers.audio)).flatten(),
            bluetooth: bluetooth(&providers.bluetooth),
            wifi: wifi(&providers.network),
            battery: providers
                .battery
                .map(|b| (battery(&b), format!("{:.0}%", b.percent))),
            clock,
        }
    }

    /// What each glyph shows, for IPC.
    pub fn names(&self) -> Vec<String> {
        let glyphs = self
            .clipboard
            .then_some(Glyph::Clipboard)
            .iter()
            .chain(&self.volume)
            .chain(&self.bluetooth)
            .chain(&self.wifi)
            .chain(self.battery.as_ref().map(|(g, _)| g))
            .map(|g| g.name())
            .collect::<Vec<_>>();
        let language = self.language.iter().map(|l| format!("language:{}", l.text));
        let marks = self.marks.iter().map(|m| m.name());
        marks.chain(language).chain(glyphs).collect()
    }

    /// Each piece and its box, left to right from 0, centered in a row `h` high from `y`, how wide
    /// they are together and how wide the monitor's readings first. The readings that would make
    /// them wider than `room` are left out, the last first; the SSH mark takes none of it, so that
    /// a login coming or going changes no reading.
    pub fn place(&self, paint: &mut Paint, y: i32, h: i32, room: i32) -> Placed<'_> {
        let mut pieces: Vec<(Piece, i32)> = Vec::new();
        let language = self.language.iter().map(Piece::Language);
        for piece in self.marks.iter().map(|m| m.piece()).chain(language).chain(
            self.clipboard
                .then_some(Glyph::Clipboard)
                .into_iter()
                .chain(
                    [self.volume, self.bluetooth, self.wifi]
                        .into_iter()
                        .flatten(),
                )
                .map(Piece::Glyph),
        ) {
            pieces.push((piece, GLYPH_GAP));
        }
        if let Some((glyph, percent)) = &self.battery {
            pieces.push((Piece::Glyph(*glyph), PERCENT_GAP));
            let piece = if crate::parts::figured() {
                Piece::Numeral(percent, PERCENT_PITCH, pal().lit)
            } else {
                Piece::Text(percent, FONT_LABEL, pal().white)
            };
            pieces.push((piece, SPACE_M));
        } else if let Some(last) = pieces.last_mut() {
            last.1 = SPACE_M;
        }
        let clock = if crate::parts::figured() {
            Piece::Numeral(&self.clock, CLOCK_PITCH, pal().lit)
        } else {
            Piece::Text(&self.clock, FONT, pal().white)
        };
        pieces.push((clock, 0));
        let mut size_of = |piece: &Piece| {
            let line = crate::text::Block {
                width: 0,
                lines: 1,
                bold: false,
            };
            match *piece {
                Piece::Glyph(g) => g.size(),
                Piece::Text(text, font, _) => paint.measure(text, font, line),
                Piece::Numeral(text, pitch, _) => crate::parts::numeral_size(text, pitch),
                Piece::Ssh(_) => ssh_size(paint),
                Piece::Language(short) => short
                    .all
                    .iter()
                    .map(|name| paint.measure(name, FONT_LABEL, line))
                    .fold((0, 0).into(), |a: Size<i32, Logical>, b| {
                        (a.w.max(b.w), a.h.max(b.h)).into()
                    }),
                Piece::Frame | Piece::Rule => (0, 0).into(),
            }
        };
        let sized: Vec<_> = pieces
            .into_iter()
            .map(|(piece, gap)| (size_of(&piece), piece, gap))
            .collect();
        let width: i32 = sized
            .iter()
            .filter(|(_, piece, _)| !matches!(piece, Piece::Ssh(_)))
            .map(|(s, _, gap)| s.w + gap)
            .sum();
        let (pad, between) = self.frame.spacing();
        let (each, group) = (
            if self.frame == Frame::Each {
                2 * pad
            } else {
                0
            },
            if self.frame == Frame::Group { pad } else { 0 },
        );
        let centered = |size: Size<i32, Logical>, x: i32| {
            Rectangle::new((x, y + (h - size.h) / 2).into(), size)
        };
        let (mut placed, mut monitor_w) = (Vec::new(), 0);
        for reading in &self.monitor {
            let line = crate::text::Block {
                width: 0,
                lines: 1,
                bold: false,
            };
            let (now, widest) = (
                paint.measure(&reading.text, FONT_SMALL, line),
                paint.measure(reading.widest, FONT_SMALL, line),
            );
            let icon = reading.icon.map(Glyph::size);
            let value = now.w.max(widest.w);
            let inner = icon.map_or(0, |i| i.w + SPACE_XS) + value;
            let start = if monitor_w == 0 {
                group
            } else {
                monitor_w - group + between
            };
            let w = start + each + inner + group;
            if width + w + SPACE_M > room {
                break;
            }
            if self.frame == Frame::Group && monitor_w > 0 {
                placed.push((
                    Piece::Rule,
                    centered(
                        (crate::parts::edge(), RULE_H).into(),
                        start - (between + crate::parts::edge() + 1) / 2,
                    ),
                ));
            }
            if self.frame == Frame::Each {
                placed.push((
                    Piece::Frame,
                    centered((each + inner, FRAME_H).into(), start),
                ));
            }
            let x = start + each / 2;
            if let (Some(glyph), Some(size)) = (reading.icon, icon) {
                placed.push((Piece::Glyph(glyph), centered(size, x)));
            }
            placed.push((
                Piece::Text(&reading.text, FONT_SMALL, pal().dim_cool),
                centered(now, x + inner - value + (value - now.w) / 2),
            ));
            monitor_w = w;
        }
        if self.frame == Frame::Group && monitor_w > 0 {
            placed.push((Piece::Frame, centered((monitor_w, FRAME_H).into(), 0)));
        }
        let mut at = if monitor_w > 0 {
            monitor_w + SPACE_M
        } else {
            0
        };
        for (size, piece, gap) in sized {
            placed.push((piece, centered(size, at)));
            at += size.w + gap;
        }
        Placed {
            pieces: placed,
            width: at,
            monitor: monitor_w,
        }
    }

    /// How wide the side is, and where its parts with a place of their own are in it.
    pub fn width(&self, paint: &mut Paint, room: i32) -> Width {
        self.place(paint, 0, 0, room).width()
    }
}

/// The right side placed: each piece and its box, how wide they are together, and how wide the
/// monitor's readings first.
pub struct Placed<'a> {
    pub pieces: Vec<(Piece<'a>, Rectangle<i32, Logical>)>,
    pub width: i32,
    pub monitor: i32,
}

impl Placed<'_> {
    pub fn width(&self) -> Width {
        Width {
            width: self.width,
            monitor: self.monitor,
            clipboard: clipboard_at(&self.pieces),
            ssh: ssh_at(&self.pieces),
            language: language_at(&self.pieces),
        }
    }
}

/// The right side as measured: how wide it is and how wide its readings are first, and where in
/// it the clipboard's button, the SSH mark and the input language are (x and width).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Width {
    pub width: i32,
    pub monitor: i32,
    pub clipboard: Option<(i32, i32)>,
    pub ssh: Option<(i32, i32)>,
    pub language: Option<(i32, i32)>,
}

/// The SSH mark's box: its letters with room either side.
fn ssh_size(paint: &mut Paint) -> Size<i32, Logical> {
    let text = paint.measure(
        SSH,
        FONT_SMALL,
        crate::text::Block {
            width: 0,
            lines: 1,
            bold: true,
        },
    );
    (text.w + 2 * SPACE_XS, SSH_H).into()
}

/// What a click opens among placed pieces, each from its left end to the next piece's: the
/// battery's percent with its glyph, the clock last.
pub fn spots(pieces: &[(Piece<'_>, Rectangle<i32, Logical>)]) -> Vec<(Spot, i32, i32)> {
    let mut spots: Vec<(Spot, i32, i32)> = Vec::new();
    let last = pieces.len().saturating_sub(1);
    for (i, (piece, rect)) in pieces.iter().enumerate() {
        let spot = match piece {
            Piece::Glyph(glyph) => glyph.spot(),
            Piece::Ssh(_) => Some(Spot::Ssh),
            Piece::Language(_) => Some(Spot::Language),
            Piece::Text(..) | Piece::Numeral(..) if i == last => Some(Spot::Clock),
            Piece::Text(..) | Piece::Numeral(..) => spots
                .last()
                .filter(|(s, _, end)| {
                    *s == Spot::Power
                        && *end <= rect.loc.x
                        && matches!(pieces[i - 1].0, Piece::Glyph(Glyph::Battery { .. }))
                })
                .map(|_| Spot::Power),
            _ => None,
        };
        if let Some(spot) = spot {
            spots.push((spot, rect.loc.x, rect.loc.x + rect.size.w));
        }
    }
    spots
}

/// The clipboard's button among placed pieces: x and width.
pub fn clipboard_at(pieces: &[(Piece<'_>, Rectangle<i32, Logical>)]) -> Option<(i32, i32)> {
    pieces
        .iter()
        .find(|(p, _)| matches!(p, Piece::Glyph(Glyph::Clipboard)))
        .map(|(_, r)| (r.loc.x, r.size.w))
}

/// The SSH mark among placed pieces: x and width.
pub fn ssh_at(pieces: &[(Piece<'_>, Rectangle<i32, Logical>)]) -> Option<(i32, i32)> {
    pieces
        .iter()
        .find(|(p, _)| matches!(p, Piece::Ssh(_)))
        .map(|(_, r)| (r.loc.x, r.size.w))
}

/// The input language among placed pieces: x and width.
fn language_at(pieces: &[(Piece<'_>, Rectangle<i32, Logical>)]) -> Option<(i32, i32)> {
    pieces
        .iter()
        .find(|(p, _)| matches!(p, Piece::Language(_)))
        .map(|(_, r)| (r.loc.x, r.size.w))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn net(
        wifi: Option<bool>,
        wireless: bool,
        up: bool,
        signal: Option<u8>,
        connecting: bool,
    ) -> Network {
        Network {
            wifi,
            connection: None,
            wifi_up: up,
            wireless,
            signal,
            connecting,
            airplane: None,
            ..Network::default()
        }
    }

    #[test]
    fn wifi_follows_the_radio_and_the_connection() {
        assert_eq!(
            wifi(&net(Some(false), true, false, None, false)),
            None,
            "off"
        );
        assert_eq!(
            wifi(&net(Some(true), false, false, None, false)),
            None,
            "no Wi-Fi device"
        );
        assert_eq!(
            wifi(&net(Some(true), true, false, None, false)),
            Some(Glyph::Wifi(Wifi::Disconnected))
        );
        assert_eq!(
            wifi(&net(Some(true), true, false, None, true)),
            Some(Glyph::Wifi(Wifi::Connecting))
        );
        assert_eq!(
            wifi(&net(Some(true), true, true, Some(62), false)),
            Some(Glyph::Wifi(Wifi::Bars(3)))
        );
        assert_eq!(
            wifi(&net(None, true, true, None, false)),
            Some(Glyph::Wifi(Wifi::Bars(4))),
            "sysfs without a signal"
        );
        assert_eq!(
            wifi(&net(None, true, false, None, false)),
            Some(Glyph::Wifi(Wifi::Disconnected)),
            "sysfs, the interface down"
        );
        assert_eq!(
            [0, 5, 6, 31, 56, 81, 100].map(|s| bars(Some(s))),
            [0, 0, 1, 2, 3, 4, 4]
        );
    }

    fn sample() -> MonitorSample {
        use subline_sysinfo::{
            cpu::Core,
            disk::{Mount, Space},
            gpu::{GpuDevice, Usage},
            net::Interface,
            sensors::Temperature,
        };
        let at = std::time::Instant::now();
        let core = Core {
            id: None,
            busy: 0,
            all: 0,
            percent: Some(23.4),
            khz: None,
        };
        let temp = |source: &str, celsius| Temperature {
            source: source.into(),
            label: "temp1".into(),
            celsius,
        };
        let iface = Interface {
            name: "wlan0".into(),
            received: 0,
            sent: 0,
            receive_rate: Some(1.3 * 1024.0 * 1024.0),
            send_rate: Some(12.0 * 1024.0),
            up: true,
            wireless: true,
            signal: None,
        };
        MonitorSample {
            at: Some(at),
            cpu: Some(subline_sysinfo::Cpu {
                total: core,
                cores: Vec::new(),
            }),
            memory: Some(subline_sysinfo::Memory {
                total: 1000,
                available: 390,
                swap_total: 0,
                swap_free: 0,
            }),
            disks: Some(subline_sysinfo::Disks {
                at,
                devices: Vec::new(),
                mounts: vec![Mount {
                    device: "/dev/sda2".into(),
                    path: "/".into(),
                    fstype: "ext4".into(),
                    space: Space {
                        total: 100,
                        used: 72,
                        available: 28,
                    },
                }],
            }),
            network: Some(subline_sysinfo::Network {
                at,
                interfaces: vec![iface],
            }),
            sensors: Some(subline_sysinfo::Sensors {
                temperatures: vec![
                    temp("batt_thermal", 51.0),
                    temp("cpu_0_0_0_thermal", 48.2),
                    temp("cpu_1_0_0_thermal", 44.0),
                ],
            }),
            gpu: Some(subline_sysinfo::Gpu {
                devices: vec![GpuDevice {
                    name: "gpu".into(),
                    usage: Usage::Unknown,
                    hz: Some(300_000_000),
                    max_hz: None,
                    memory: None,
                }],
            }),
        }
    }

    #[test]
    fn readings_are_short_and_only_what_is_known() {
        let texts = |items, temperature| {
            readings(&sample(), items, temperature)
                .into_iter()
                .map(|r| format!("{} {}", r.name, r.text))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            texts("cpu ram disk net gpu", true),
            ["cpu 23% 48°", "ram 61%", "disk 72%", "net ↑12K ↓1.3M"],
            "the processor's hottest, and no GPU from a clock alone"
        );
        assert_eq!(
            texts("gpu,net cpu", false),
            ["cpu 23%", "net ↑12K ↓1.3M"],
            "the top bar's order whatever the setting's"
        );
        assert_eq!(texts("", true), Vec::<String>::new());
        let gpu = |usage| {
            let mut s = sample();
            s.gpu.as_mut().unwrap().devices[0].usage = usage;
            readings(&s, "gpu", true).pop().map(|r| r.text)
        };
        use subline_sysinfo::gpu::Usage;
        assert_eq!(gpu(Usage::Percent(36.6)).as_deref(), Some("37%"));
        assert_eq!(gpu(Usage::Measuring), None);
        assert_eq!(
            readings(&sample(), "cpu net", true)
                .iter()
                .map(|r| r.icon)
                .collect::<Vec<_>>(),
            [Some(Glyph::Cpu), None],
            "the arrows are the network's picture"
        );
        assert_eq!(
            [
                0.0,
                512.0,
                999.0,
                1000.0,
                9.4 * 1024.0,
                118.0 * 1024.0 * 1024.0
            ]
            .map(short_rate),
            ["0B", "512B", "999B", "1.0K", "9.4K", "118M"]
        );
    }

    #[test]
    fn the_ssh_mark_leaves_out_no_reading() {
        let mut paint = Paint::default();
        let mut readings_w = |ssh: Option<Ssh>, room: i32| {
            let status = Status {
                monitor: readings(&sample(), "cpu ram disk net gpu", true),
                frame: Frame::Group,
                clipboard: true,
                marks: ssh.map(Mark::Ssh).into_iter().collect(),
                language: None,
                volume: None,
                bluetooth: None,
                wifi: None,
                battery: None,
                clock: "09:41".into(),
            };
            status.width(&mut paint, room).monitor
        };
        let mut widths = Vec::new();
        for room in (0..800).step_by(5) {
            let without = readings_w(None, room);
            for ssh in [Ssh::Idle, Ssh::Connected] {
                assert_eq!(readings_w(Some(ssh), room), without, "{ssh:?} in {room}");
            }
            widths.push(without);
        }
        widths.dedup();
        assert!(widths.len() > 2, "more readings in more room: {widths:?}");
    }

    #[test]
    fn bluetooth_is_hidden_while_off() {
        assert_eq!(
            bluetooth(&Bluetooth {
                on: None,
                connected: false,
                ..Bluetooth::default()
            }),
            None
        );
        assert_eq!(
            bluetooth(&Bluetooth {
                on: Some(false),
                connected: true,
                ..Bluetooth::default()
            }),
            None
        );
        assert_eq!(
            bluetooth(&Bluetooth {
                on: Some(true),
                connected: false,
                ..Bluetooth::default()
            }),
            Some(Glyph::Bluetooth { connected: false })
        );
        assert_eq!(
            bluetooth(&Bluetooth {
                on: Some(true),
                connected: true,
                ..Bluetooth::default()
            })
            .map(Glyph::name)
            .as_deref(),
            Some("bluetooth-connected")
        );
    }

    #[test]
    fn battery_level_power_and_low() {
        let b = |percent, charge| {
            battery(&subline_sysinfo::Battery {
                percent,
                charge,
                plugged: None,
            })
        };
        assert_eq!(b(80.0, Charge::Discharging).name(), "battery-80");
        assert_eq!(b(15.0, Charge::Discharging).name(), "battery-15-low");
        assert_eq!(b(16.0, Charge::Discharging).name(), "battery-16");
        assert_eq!(
            b(10.0, Charge::Charging).name(),
            "battery-10-charging",
            "not red while charging"
        );
        assert_eq!(b(100.0, Charge::Full).name(), "battery-100-plugged");
        assert_eq!(b(80.0, Charge::NotCharging).name(), "battery-80-plugged");
    }

    /// Opaque-ish pixels in the fill's row, right of the outline.
    fn filled(glyph: Glyph, scale: f64) -> usize {
        let svg = glyph.svg();
        let tree = resvg::usvg::Tree::from_str(&svg, &Default::default()).unwrap();
        let size = glyph.size();
        let (w, h) = (
            (size.w as f64 * scale).round() as u32,
            (size.h as f64 * scale).round() as u32,
        );
        let mut pixmap = resvg::tiny_skia::Pixmap::new(w, h).unwrap();
        resvg::render(
            &tree,
            resvg::tiny_skia::Transform::from_scale(
                w as f32 / size.w as f32,
                h as f32 / size.h as f32,
            ),
            &mut pixmap.as_mut(),
        );
        let row = (7.0 * scale) as u32;
        (((2.5 * scale) as u32)..((20.0 * scale) as u32))
            .filter(|x| pixmap.pixel(*x, row).unwrap().alpha() > 128)
            .count()
    }

    #[test]
    fn the_fill_grows_with_the_charge_at_any_scale() {
        for scale in [1.0, 1.25, 2.0] {
            let fills: Vec<usize> = [0, 25, 50, 100]
                .iter()
                .map(|&level| {
                    filled(
                        Glyph::Battery {
                            level,
                            power: Power::Battery,
                        },
                        scale,
                    )
                })
                .collect();
            assert!(
                fills.windows(2).all(|w| w[0] < w[1]),
                "{fills:?} at {scale}"
            );
            assert_eq!(fills[0], 0, "empty at 0 %");
            for glyph in [
                Glyph::Wifi(Wifi::Connecting),
                Glyph::Bluetooth { connected: true },
                Glyph::Battery {
                    level: 5,
                    power: Power::Plugged,
                },
            ] {
                let label = glyph.raster(scale);
                assert_eq!(label.size, glyph.size());
            }
        }
    }
}
