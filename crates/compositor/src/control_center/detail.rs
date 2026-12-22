//! A detail inside the panel, opened by a tile's long press or a slider's ›: the Wi-Fi networks,
//! the Bluetooth devices, the sound devices, the screen shader's presets, when the keyboard
//! comes up, what else makes the screen brighter or dimmer. Each is a table row: its title, its
//! switch, and the rows made from the providers' snapshot.

use smithay::utils::{Logical, Point, Rectangle};
use subline_config::Settings;
use subline_config::{KeyboardShow, NightSchedule};
use subline_i18n::tr;
use subline_services::wifi::Security;

use super::items::Slider;
use super::model::Hit;
use super::tiles::Tile;
use super::view::{
    Body, Canvas, DrawFrom, IconMark, Text, line_h, switch, two_lines_at, two_lines_h,
};
use crate::look::{Role, role};
use crate::theme::{ROW_TALL, SPACE_L, SPACE_S, SPACE_XS};
use crate::{
    awake::Keeper,
    look::pal,
    providers::{BluetoothOp, Providers, SystemCommand},
    status::Glyph,
    surfaces::{Cx, Fx},
    theme::{FONT, FONT_SMALL},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Detail {
    Wifi,
    Bluetooth,
    Sound,
    Shaders,
    Keyboard,
    Haptics,
    WhitePoint,
    Display,
    Power,
    Vpn,
    Motion,
    Hotspot,
    KeepAwake,
}

pub(super) struct DetailRow {
    pub detail: Detail,
    pub id: &'static str,
    pub title: fn() -> String,
    /// The tile whose state its switch shows and whose tap it is.
    pub switch: Option<Tile>,
    /// The sliders over its rows: what the detail is about is turned here too.
    pub sliders: &'static [Slider],
    pub rows: fn(&Providers, &Settings) -> Vec<Row>,
}

#[rustfmt::skip]
pub(super) static DETAILS: [DetailRow; 13] = [
    DetailRow { detail: Detail::Wifi, id: "wifi", title: || tr!("control-wifi"), switch: Some(Tile::Wifi), sliders: &[], rows: wifi_rows },
    DetailRow { detail: Detail::Bluetooth, id: "bluetooth", title: || tr!("control-bluetooth"), switch: Some(Tile::Bluetooth), sliders: &[], rows: bluetooth_rows },
    DetailRow { detail: Detail::Sound, id: "sound", title: || tr!("control-sound"), switch: None, sliders: &[Slider::Volume], rows: sound_rows },
    DetailRow { detail: Detail::Shaders, id: "shaders", title: || tr!("control-screen-shader"), switch: Some(Tile::ScreenShader), sliders: &[], rows: shader_rows },
    DetailRow { detail: Detail::Keyboard, id: "keyboard", title: || tr!("control-keyboard"), switch: Some(Tile::Keyboard), sliders: &[], rows: keyboard_rows },
    DetailRow { detail: Detail::Haptics, id: "haptics", title: || tr!("control-haptics"), switch: Some(Tile::Haptics), sliders: &[], rows: haptics_rows },
    DetailRow { detail: Detail::WhitePoint, id: "white_point", title: || tr!("control-white-point"), switch: Some(Tile::WhitePoint), sliders: &[], rows: white_rows },
    DetailRow { detail: Detail::Display, id: "display", title: || tr!("control-display"), switch: None, sliders: &[Slider::Brightness, Slider::KeyboardBacklight], rows: display_rows },
    DetailRow { detail: Detail::Power, id: "power", title: || tr!("control-power"), switch: None, sliders: &[], rows: power_rows },
    DetailRow { detail: Detail::Vpn, id: "vpn", title: || tr!("control-vpn"), switch: Some(Tile::Vpn), sliders: &[], rows: vpn_rows },
    DetailRow { detail: Detail::Motion, id: "motion", title: || tr!("control-motion"), switch: None, sliders: &[], rows: motion_rows },
    DetailRow { detail: Detail::Hotspot, id: "hotspot", title: || tr!("control-hotspot"), switch: Some(Tile::Hotspot), sliders: &[], rows: hotspot_rows },
    DetailRow { detail: Detail::KeepAwake, id: "keep_awake", title: || tr!("control-keep-awake"), switch: Some(Tile::KeepAwake), sliders: &[], rows: |_, _| vec![Row::more("power")] },
];

impl Detail {
    pub(super) fn row(self) -> &'static DetailRow {
        let row = &DETAILS[self as usize];
        debug_assert_eq!(row.detail, self);
        row
    }

    pub fn id(self) -> &'static str {
        self.row().id
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(super) enum Kind {
    Section,
    Item,
    /// A line of words where the list is empty.
    Note,
    /// To the settings app's page.
    More,
    /// A value with a − and a + beside it.
    Step,
    /// The hotspot's QR code.
    Qr,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Mark {
    None,
    Wifi {
        bars: u8,
        locked: bool,
    },
    Icon(&'static str),
    /// The default device.
    Check,
}

#[derive(Debug, Clone, PartialEq)]
pub(super) enum RowAct {
    Wifi(subline_services::wifi::Network),
    /// A new secured network, by key: the card that asks its password.
    Password(String),
    /// A network that does not tell its name: the card that asks it all.
    Hidden,
    Bluetooth {
        path: String,
        name: String,
        op: BluetoothOp,
    },
    Node(u32),
    /// A shader preset, by name.
    Preset(String),
    /// A choice of the settings: its knob and value.
    Choice(&'static str, &'static str),
    /// A number of the settings: its knob and value.
    Number(&'static str, f64),
    /// A switch of the settings: its knob and what it is turned to.
    Flag(&'static str, bool),
    /// power-profiles-daemon's profile, by its name.
    Profile(&'static str),
    /// A saved VPN up, or down by its active connection.
    Vpn {
        path: String,
        active: Option<String>,
    },
    /// The white point reduced to this level, turned on if it was off.
    White(f64),
    Settings(&'static str),
    /// What a tap on this tile does.
    Tile(Tile),
    /// This display's scale, set once the steps have stopped coming.
    Scale(f64),
    /// The hotspot's password shown as it is, or as dots again.
    HotspotPeek,
    /// The card that asks the hotspot's name and password anew.
    HotspotChange,
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct Row {
    pub key: String,
    pub kind: Kind,
    pub name: String,
    pub sub: String,
    pub mark: Mark,
    pub act: Option<RowAct>,
    /// Connected, or the default.
    pub on: bool,
    /// A step row's − and +: what each does, none at that end or while the row is held off.
    pub steps: [Option<RowAct>; 2],
}

impl Row {
    fn item(
        key: String,
        name: String,
        sub: String,
        mark: Mark,
        act: Option<RowAct>,
        on: bool,
    ) -> Self {
        Self {
            key,
            kind: Kind::Item,
            name,
            sub,
            mark,
            act,
            on,
            steps: [None, None],
        }
    }

    fn line(kind: Kind, name: String) -> Self {
        Self {
            key: format!("{kind:?}:{name}"),
            kind,
            name,
            sub: String::new(),
            mark: Mark::None,
            act: None,
            on: false,
            steps: [None, None],
        }
    }

    /// A switch of the settings: tapped, it is written the other way.
    fn flag(settings: &Settings, key: &'static str, name: String, sub: String) -> Self {
        let on = settings.flag(key);
        Self::item(
            key.to_owned(),
            name,
            sub,
            if on { Mark::Check } else { Mark::None },
            Some(RowAct::Flag(key, !on)),
            on,
        )
    }

    /// A number of the settings (what the file says) stepped by `step` within the knob's range,
    /// shown as `text` writes it; `live` false, it is held off: what it belongs to is off.
    fn step(
        settings: &Settings,
        key: &'static str,
        name: String,
        step: f64,
        text: fn(f64) -> String,
        live: bool,
    ) -> Self {
        let (min, max) = match subline_config::Knob::get(key).map(|k| &k.kind) {
            Some(subline_config::Kind::Number { min, max }) => (*min, *max),
            _ => (f64::MIN, f64::MAX),
        };
        let now = settings.number(key);
        // From a value between two steps, the nearest step that way; written without the
        // error steps of a tenth gather.
        let snap = |v: f64| ((v / step).round() * step * 1e6).round() / 1e6;
        let (down, up) = (
            snap(((now / step) - 1e-6).ceil() * step - step).max(min),
            snap(((now / step) + 1e-6).floor() * step + step).min(max),
        );
        let act = |to: f64| (live && (to - now).abs() > 1e-9).then_some(RowAct::Number(key, to));
        Self {
            key: key.to_owned(),
            kind: Kind::Step,
            name,
            sub: text(now),
            mark: Mark::None,
            act: None,
            on: false,
            steps: [act(down), act(up)],
        }
    }

    /// A number of the settings stepped along `ladder`'s rungs (ascending), from a value off the
    /// ladder to the nearest rung that way.
    fn ladder(
        settings: &Settings,
        key: &'static str,
        name: String,
        ladder: &[f64],
        text: fn(f64) -> String,
    ) -> Self {
        let now = settings.number(key);
        let down = ladder
            .iter()
            .rev()
            .find(|r| **r < now - 1e-9)
            .map(|r| RowAct::Number(key, *r));
        let up = ladder
            .iter()
            .find(|r| **r > now + 1e-9)
            .map(|r| RowAct::Number(key, *r));
        Self {
            key: key.to_owned(),
            kind: Kind::Step,
            name,
            sub: text(now),
            mark: Mark::None,
            act: None,
            on: false,
            steps: [down, up],
        }
    }

    /// The scale of the display the panel is on, a quarter a step within what a finger can
    /// still use: below 1 is the settings app's, behind its confirmation.
    fn scale(now: f64) -> Self {
        // From outside the range (a scale under 1 set in the settings app) a step comes into it.
        let step = |to: f64, back: bool| {
            (if back {
                to < now - 1e-9
            } else {
                to > now + 1e-9
            })
            .then_some(RowAct::Scale(to))
        };
        let (down, up) = (
            (((now * 4.0) - 1e-6).ceil() / 4.0 - 0.25).clamp(SCALE.0, SCALE.1),
            (((now * 4.0) + 1e-6).floor() / 4.0 + 0.25).clamp(SCALE.0, SCALE.1),
        );
        Self {
            key: SCALE_ROW.to_owned(),
            kind: Kind::Step,
            name: tr!("control-scale"),
            sub: percent(now),
            mark: Mark::None,
            act: None,
            on: false,
            steps: [step(down, true), step(up, false)],
        }
    }

    fn more(page: &'static str) -> Self {
        Self {
            act: Some(RowAct::Settings(page)),
            ..Self::line(Kind::More, tr!("control-more-settings"))
        }
    }
}

fn wifi_rows(p: &Providers, _: &Settings) -> Vec<Row> {
    let list = &p.wifi_list;
    let mut rows = Vec::new();
    match p.network.wifi.filter(|_| p.network.wireless) {
        Some(false) => rows.push(Row::line(Kind::Note, tr!("control-wifi-off"))),
        None => rows.push(Row::line(Kind::Note, tr!("control-unavailable"))),
        Some(true) if list.networks.is_empty() => rows.push(Row::line(
            Kind::Note,
            if list.looked {
                tr!("control-wifi-none")
            } else {
                tr!("control-looking")
            },
        )),
        Some(true) => {
            for n in &list.networks {
                let key = n.key();
                let here = list.active.as_deref() == Some(n.ssid.as_slice());
                let connected = here && list.state == 100;
                let connecting = p.busy.contains(&key) || (here && (40..100).contains(&list.state));
                let open = matches!(n.security, Security::Open | Security::Owe);
                let sub = if connected {
                    tr!("control-connected")
                } else if connecting {
                    tr!("control-connecting")
                } else if n.saved.is_some() {
                    tr!("control-saved")
                } else if open {
                    tr!("control-open")
                } else {
                    tr!("control-secured")
                };
                let act = if connected || connecting {
                    None
                } else if n.saved.is_some() {
                    Some(RowAct::Wifi(n.clone()))
                } else if !n.security.joins() {
                    Some(RowAct::Settings("wifi"))
                } else if n.security.asks() {
                    Some(RowAct::Password(key.clone()))
                } else {
                    Some(RowAct::Wifi(n.clone()))
                };
                let mark = Mark::Wifi {
                    bars: crate::status::bars(Some(n.strength)),
                    locked: !open,
                };
                rows.push(Row::item(key, n.name.clone(), sub, mark, act, connected));
            }
        }
    }
    if p.network.wifi == Some(true) && list.device.is_some() {
        rows.push(Row {
            act: Some(RowAct::Hidden),
            ..Row::line(Kind::More, tr!("control-wifi-hidden"))
        });
    }
    rows.push(Row::more("wifi"));
    rows
}

fn bluetooth_rows(p: &Providers, _: &Settings) -> Vec<Row> {
    let mut rows = Vec::new();
    match p.bluetooth.on {
        Some(false) => rows.push(Row::line(Kind::Note, tr!("control-bluetooth-off"))),
        None => rows.push(Row::line(Kind::Note, tr!("control-unavailable"))),
        Some(true) => {
            let (mut mine, others) = subline_services::bluetooth::split(&p.bluetooth.devices);
            mine.sort_by_key(|d| !d.connected);
            if !mine.is_empty() {
                rows.push(Row::line(Kind::Section, tr!("control-my-devices")));
            }
            for d in mine {
                let busy = p.busy.contains(&d.path);
                let sub = match (busy, d.connected, d.battery) {
                    (true, true, _) => tr!("control-disconnecting"),
                    (true, false, _) => tr!("control-connecting"),
                    (false, true, Some(b)) => format!("{} · {b}%", tr!("control-connected")),
                    (false, true, None) => tr!("control-connected"),
                    (false, false, _) => tr!("control-not-connected"),
                };
                let op = if d.connected {
                    BluetoothOp::Disconnect
                } else {
                    BluetoothOp::Connect
                };
                let act = (!busy).then(|| RowAct::Bluetooth {
                    path: d.path.clone(),
                    name: d.alias.clone(),
                    op,
                });
                rows.push(Row::item(
                    d.path.clone(),
                    d.alias.clone(),
                    sub,
                    Mark::Icon(icon(&d.icon)),
                    act,
                    d.connected,
                ));
            }
            rows.push(Row::line(Kind::Section, tr!("control-nearby")));
            if others.is_empty() {
                rows.push(Row::line(Kind::Note, tr!("control-looking")));
            }
            for d in others {
                let busy = p.busy.contains(&d.path);
                let sub = if busy {
                    tr!("control-connecting")
                } else {
                    tr!("control-pair")
                };
                let act = (!busy).then(|| RowAct::Bluetooth {
                    path: d.path.clone(),
                    name: d.alias.clone(),
                    op: BluetoothOp::Pair,
                });
                rows.push(Row::item(
                    d.path.clone(),
                    d.alias.clone(),
                    sub,
                    Mark::Icon(icon(&d.icon)),
                    act,
                    false,
                ));
            }
        }
    }
    rows.push(Row::more("bluetooth"));
    rows
}

/// The symbolic name the snapshot keeps, as a name that lives as long as the table.
fn icon(name: &str) -> &'static str {
    subline_services::bluetooth::icon(name.trim_end_matches("-symbolic"))
}

fn sound_rows(p: &Providers, settings: &Settings) -> Vec<Row> {
    let s = &p.sound;
    let mut rows = vec![Row::flag(
        settings,
        "keyboard.sound",
        tr!("control-key-sound"),
        String::new(),
    )];
    for (input, title, devices, default) in [
        (false, tr!("control-output"), &s.sinks, s.default_sink),
        (true, tr!("control-input"), &s.sources, s.default_source),
    ] {
        let muted = p.audio.mic_muted.filter(|_| input);
        if devices.is_empty() && muted.is_none() {
            continue;
        }
        rows.push(Row::line(Kind::Section, title));
        // The microphone comes with its devices, which are read late too: nothing above moves.
        if let Some(muted) = muted {
            let sub = if muted {
                tr!("control-muted")
            } else {
                tr!("control-on")
            };
            rows.push(Row::item(
                "microphone".to_owned(),
                tr!("control-microphone"),
                sub,
                if muted { Mark::None } else { Mark::Check },
                Some(RowAct::Tile(Tile::Microphone)),
                !muted,
            ));
        }
        for d in devices {
            let on = default == Some(d.id);
            let mark = if on { Mark::Check } else { Mark::None };
            rows.push(Row::item(
                format!("node:{}", d.name),
                d.title.clone(),
                String::new(),
                mark,
                (!on).then_some(RowAct::Node(d.id)),
                on,
            ));
        }
    }
    rows.push(Row::more("sound"));
    rows
}

fn shader_rows(_: &Providers, settings: &Settings) -> Vec<Row> {
    let current = subline_config::shaders::current_preset(settings);
    let mut rows = Vec::new();
    if settings.shader_presets.is_empty() {
        rows.push(Row::line(Kind::Note, tr!("control-shader-presets-none")));
    }
    for (name, preset) in &settings.shader_presets {
        let on = current == Some(name.as_str());
        let sub = if preset.chain.is_empty() {
            tr!("control-shader-none")
        } else {
            preset.chain.join(" → ")
        };
        let mark = if on { Mark::Check } else { Mark::None };
        rows.push(Row::item(
            format!("preset:{name}"),
            name.clone(),
            sub,
            mark,
            (!on).then(|| RowAct::Preset(name.clone())),
            on,
        ));
    }
    rows.push(Row::more("shaders"));
    rows
}

/// power-profiles-daemon's profiles as the detail lists them, the most sparing first.
const PROFILES: [&str; 3] = ["power-saver", "balanced", "performance"];

pub(super) fn profile_name(profile: &str) -> String {
    match profile {
        "power-saver" => tr!("control-power-saver"),
        "balanced" => tr!("control-profile-balanced"),
        "performance" => tr!("control-profile-performance"),
        other => other.to_owned(),
    }
}

/// Minutes of no input until the screen goes off, as the detail steps them; 0 is never.
const IDLE_OFF: [f64; 9] = [0.0, 1.0, 2.0, 3.0, 5.0, 10.0, 15.0, 30.0, 60.0];

fn power_rows(p: &Providers, settings: &Settings) -> Vec<Row> {
    let mut rows: Vec<Row> = PROFILES
        .into_iter()
        .filter(|profile| p.power.profiles.iter().any(|have| have == profile))
        .map(|profile| {
            let on = p.power.profile.as_deref() == Some(profile);
            Row::item(
                format!("profile:{profile}"),
                profile_name(profile),
                String::new(),
                if on { Mark::Check } else { Mark::None },
                (!on).then_some(RowAct::Profile(profile)),
                on,
            )
        })
        .collect();
    if let Some((on, end)) = p.power.charge_limit {
        rows.push(Row::item(
            "charge_limit".to_owned(),
            tr!("control-charge-limit"),
            format!("{end}%"),
            if on { Mark::Check } else { Mark::None },
            Some(RowAct::Tile(Tile::ChargeLimit)),
            on,
        ));
    }
    rows.push(Row::ladder(
        settings,
        "display.idle_off_min",
        tr!("control-screen-off"),
        &IDLE_OFF,
        |m| {
            if m <= 0.0 {
                tr!("control-never")
            } else {
                tr!("control-minutes", n = m.round() as i64)
            }
        },
    ));
    rows.push(Row::more("power"));
    rows
}

fn vpn_rows(p: &Providers, _: &Settings) -> Vec<Row> {
    use subline_services::nm::Link;
    if p.vpns.is_empty() {
        return vec![Row::line(Kind::Note, tr!("control-unavailable"))];
    }
    p.vpns
        .iter()
        .map(|vpn| {
            let busy = p.busy.contains(&vpn.path);
            let sub = match (&vpn.link, busy) {
                (Link::Up(_), true) => tr!("control-disconnecting"),
                (Link::Up(_), false) => tr!("control-connected"),
                (Link::Coming(_), _) | (Link::Down, true) => tr!("control-connecting"),
                (Link::Down, false) => tr!("control-not-connected"),
            };
            let act = (!busy).then(|| RowAct::Vpn {
                path: vpn.path.clone(),
                active: vpn.active().map(str::to_owned),
            });
            Row::item(
                vpn.path.clone(),
                vpn.name.clone(),
                sub,
                Mark::Icon("network-vpn-symbolic"),
                act,
                matches!(vpn.link, Link::Up(_)),
            )
        })
        .collect()
}

/// `appearance.motion`'s choices, by what the file says: the power saver may hold it reduced.
const HOTSPOT_PASSWORD_ROW: &str = "hotspot.password";
/// The QR code's side with its quiet zone, and the room above and below it.
const QR_SIDE: i32 = 232;

/// The hotspot as it is saved: its name, its password as dots until it is tapped, the QR code a
/// phone joins it from, and the way to change the two.
fn hotspot_rows(p: &Providers, _: &Settings) -> Vec<Row> {
    if p.network.hotspot.is_none() {
        return vec![Row::line(Kind::Note, tr!("control-unavailable"))];
    }
    let Some(saved) = p.hotspot_saved.clone().flatten() else {
        return vec![Row::line(Kind::Note, tr!("control-hotspot-not-made"))];
    };
    let mut rows = vec![Row::item(
        "hotspot.name".into(),
        tr!("control-hotspot-name"),
        saved.ssid,
        Mark::None,
        None,
        false,
    )];
    match saved.password {
        Some(password) => {
            rows.push(Row::item(
                HOTSPOT_PASSWORD_ROW.into(),
                tr!("control-password"),
                "•".repeat(password.text().chars().count()),
                Mark::Icon("view-reveal-symbolic"),
                Some(RowAct::HotspotPeek),
                false,
            ));
            rows.push(Row::line(Kind::Qr, tr!("control-hotspot-qr")));
        }
        None => rows.push(Row::item(
            HOTSPOT_PASSWORD_ROW.into(),
            tr!("control-password"),
            tr!("control-hotspot-password-unknown"),
            Mark::None,
            None,
            false,
        )),
    }
    rows.push(Row {
        act: Some(RowAct::HotspotChange),
        ..Row::line(Kind::More, tr!("control-hotspot-change"))
    });
    rows
}

/// The saved hotspot's password row as it shows once looked at.
fn hotspot_peeked(row: Row, providers: &Providers) -> Row {
    match providers
        .hotspot_saved
        .as_ref()
        .and_then(|saved| saved.as_ref()?.password.as_ref())
    {
        Some(password) if row.act == Some(RowAct::HotspotPeek) => Row {
            sub: password.text().to_owned(),
            mark: Mark::Icon("view-conceal-symbolic"),
            ..row
        },
        _ => row,
    }
}

/// One of `appearance.motion`'s choices, with its name and what it does.
struct MotionChoice {
    value: &'static str,
    name: fn() -> String,
    about: fn() -> String,
}

fn motion_rows(_: &Providers, settings: &Settings) -> Vec<Row> {
    let now = settings.value("appearance.motion");
    let choices = [
        MotionChoice {
            value: "full",
            name: || tr!("control-motion-full"),
            about: || tr!("control-motion-full-about"),
        },
        MotionChoice {
            value: "reduced",
            name: || tr!("control-motion-reduced"),
            about: || tr!("control-motion-reduced-about"),
        },
        MotionChoice {
            value: "off",
            name: || tr!("control-motion-off"),
            about: || tr!("control-motion-off-about"),
        },
    ];
    let mut rows: Vec<Row> = choices
        .into_iter()
        .map(|MotionChoice { value, name, about }| {
            let on = now == Some(subline_config::Value::Choice(value));
            Row::item(
                format!("motion:{value}"),
                name(),
                about(),
                if on { Mark::Check } else { Mark::None },
                (!on).then_some(RowAct::Choice("appearance.motion", value)),
                on,
            )
        })
        .collect();
    rows.push(Row::more("access"));
    rows
}

/// When the keyboard comes up by itself: `keyboard.show`'s choices.
fn keyboard_rows(_: &Providers, settings: &Settings) -> Vec<Row> {
    let now = settings.chosen::<KeyboardShow>("keyboard.show");
    let mut rows = vec![Row::line(Kind::Section, tr!("control-keyboard-when"))];
    for &show in KeyboardShow::ALL {
        let (name, about) = match show {
            KeyboardShow::Auto => (
                tr!("control-keyboard-auto"),
                tr!("control-keyboard-auto-about"),
            ),
            KeyboardShow::Typing => (
                tr!("control-keyboard-on-input"),
                tr!("control-keyboard-on-input-about"),
            ),
            KeyboardShow::Manual => (
                tr!("control-keyboard-on-request"),
                tr!("control-keyboard-on-request-about"),
            ),
        };
        let (on, value) = (now == show, show.name());
        let mark = if on { Mark::Check } else { Mark::None };
        rows.push(Row::item(
            format!("show:{value}"),
            name,
            about,
            mark,
            (!on).then_some(RowAct::Choice("keyboard.show", value)),
            on,
        ));
    }
    rows.push(Row::flag(
        settings,
        "keyboard.sound",
        tr!("control-key-sound"),
        String::new(),
    ));
    if settings.flag("haptics.enabled") {
        rows.push(Row::flag(
            settings,
            "haptics.keys",
            tr!("control-key-haptics"),
            String::new(),
        ));
    }
    rows.push(Row::flag(
        settings,
        "keyboard.preview",
        tr!("control-key-preview"),
        String::new(),
    ));
    rows.push(Row::more("osk"));
    rows
}

/// A kind of vibration's strength setting, as three steps softest first.
struct Strength {
    key: &'static str,
    title: fn() -> String,
    steps: [f64; 3],
}

/// The strengths of the vibration's two kinds.
const STRENGTHS: [Strength; 2] = [
    Strength {
        key: "haptics.strength",
        title: || tr!("control-haptics-strength"),
        steps: [0.4, 0.7, 1.0],
    },
    Strength {
        key: "haptics.key_strength",
        title: || tr!("control-haptics-key-strength"),
        steps: [0.3, 0.56, 0.8],
    },
];

fn haptics_rows(_: &Providers, settings: &Settings) -> Vec<Row> {
    let mut rows = Vec::new();
    for Strength { key, title, steps } in STRENGTHS {
        if key == "haptics.key_strength" {
            rows.push(Row::flag(
                settings,
                "haptics.keys",
                tr!("control-key-haptics"),
                String::new(),
            ));
        }
        rows.push(Row::line(Kind::Section, title()));
        let now = settings.number(key);
        let names: [fn() -> String; 3] = [
            || tr!("control-haptics-soft"),
            || tr!("control-haptics-medium"),
            || tr!("control-haptics-strong"),
        ];
        for (value, name) in steps.into_iter().zip(names) {
            let on = (now - value).abs() < 0.005;
            let mark = if on { Mark::Check } else { Mark::None };
            rows.push(Row::item(
                format!("{key}:{value}"),
                name(),
                percent(value),
                mark,
                (!on).then_some(RowAct::Number(key, value)),
                on,
            ));
        }
    }
    rows.push(Row::more("sound"));
    rows
}

/// The levels white can be shown at from here, brightest first; any other is the settings
/// app's.
const WHITE_LEVELS: [f64; 5] = [0.9, 0.8, 0.7, 0.6, 0.5];

/// A share as a whole percent.
pub(super) fn percent(share: f64) -> String {
    format!("{}%", (share * 100.0).round())
}

fn white_rows(_: &Providers, settings: &Settings) -> Vec<Row> {
    let (enabled, now) = (
        settings.flag("white_point.enabled"),
        settings.number("white_point.level"),
    );
    let mut rows = vec![Row::line(Kind::Section, tr!("control-white-level"))];
    for level in WHITE_LEVELS {
        let same = (now - level).abs() < 0.005;
        let on = enabled && same;
        let mark = if same { Mark::Check } else { Mark::None };
        rows.push(Row::item(
            format!("white:{level}"),
            percent(level),
            String::new(),
            mark,
            (!on).then_some(RowAct::White(level)),
            on,
        ));
    }
    rows.push(Row::more("displays"));
    rows
}

/// The key of the scale's row, which is the display's and no setting's: `cc_detail_body` puts
/// the display's own scale in its place.
pub(super) const SCALE_ROW: &str = "display.scale";
/// The scales the detail steps between.
const SCALE: (f64, f64) = (1.0, 3.0);

/// The display's quick settings under its slider.
fn display_rows(_: &Providers, settings: &Settings) -> Vec<Row> {
    let (night, white) = (
        settings.flag("night.enabled"),
        settings.flag("white_point.enabled"),
    );
    let schedule = if settings.chosen::<NightSchedule>("night.schedule") == NightSchedule::Times {
        format!(
            "{}–{}",
            settings.text("night.from"),
            settings.text("night.to")
        )
    } else {
        String::new()
    };
    vec![
        Row::flag(
            settings,
            "display.auto_brightness",
            tr!("control-auto-brightness"),
            tr!("control-auto-brightness-about"),
        ),
        Row::scale(settings.number(SCALE_ROW)),
        Row::step(
            settings,
            "appearance.text_scale",
            tr!("control-text-size"),
            0.1,
            percent,
            true,
        ),
        Row::flag(
            settings,
            "appearance.dark",
            tr!("control-dark-style"),
            String::new(),
        ),
        Row::flag(
            settings,
            "night.enabled",
            tr!("control-night-light"),
            schedule,
        ),
        Row::step(
            settings,
            "night.temperature",
            tr!("control-night-temperature"),
            500.0,
            |k| format!("{} K", k.round()),
            night,
        ),
        Row::flag(
            settings,
            "white_point.enabled",
            tr!("control-white-point"),
            String::new(),
        ),
        Row::step(
            settings,
            "white_point.level",
            tr!("control-white-level"),
            0.1,
            percent,
            white,
        ),
        Row::more("displays"),
    ]
}

/// Who keeps the machine awake besides the switch, under what each holds.
fn keeper_rows(keepers: &[Keeper]) -> Vec<Row> {
    if keepers.is_empty() {
        return vec![Row::line(Kind::Note, tr!("control-keep-awake-none"))];
    }
    let mut rows = Vec::new();
    for (screen, title) in [
        (true, tr!("control-keep-awake-screen")),
        (false, tr!("control-keep-awake-sleep")),
    ] {
        let held: Vec<&Keeper> = keepers.iter().filter(|k| k.screen == screen).collect();
        if held.is_empty() {
            continue;
        }
        rows.push(Row::line(Kind::Section, title));
        rows.extend(held.iter().take(KEEPERS).map(|k| {
            Row::item(
                format!("keeper:{}:{}", k.name, k.why),
                k.name.clone(),
                k.why.clone(),
                Mark::None,
                None,
                false,
            )
        }));
        if held.len() > KEEPERS {
            rows.push(Row::line(
                Kind::Section,
                tr!("control-keep-awake-more", n = held.len() - KEEPERS),
            ));
        }
    }
    rows
}

/// How many of each kind are named.
const KEEPERS: usize = 8;

/// A step row's − or + at its right end, a finger wide, with the value between the two.
fn step_button(row: Rectangle<i32, Logical>, up: bool) -> Rectangle<i32, Logical> {
    let right = row.loc.x + row.size.w;
    let x = if up {
        right - STEP_BUTTON
    } else {
        right - 2 * STEP_BUTTON - STEP_VALUE
    };
    Rectangle::new((x, row.loc.y).into(), (STEP_BUTTON, row.size.h).into())
}

const STEP_BUTTON: i32 = 44;
const STEP_VALUE: i32 = 64;
const HEAD_H: i32 = 44;
const BACK_W: i32 = 44;
const ROW_RADIUS: i32 = 14;
const MARK: i32 = 20;

impl crate::panel::Panel {
    pub(super) fn cc_detail_body(
        &self,
        cx: &Cx,
        providers: &Providers,
        detail: Detail,
        x: i32,
        top: i32,
        inner: i32,
    ) -> Body {
        let ts = cx.settings.number("appearance.text_scale");
        let row = detail.row();
        let mut body = Body::default();
        let head_h = HEAD_H.max(line_h(FONT, ts) + 16);
        body.hits.push((
            Rectangle::new((x, top).into(), (BACK_W, head_h).into()),
            Hit::Back,
        ));
        if row.switch.is_some() {
            body.hits.push((
                Rectangle::new(
                    (x + inner - super::view::SWITCH.0 - SPACE_L, top).into(),
                    (super::view::SWITCH.0 + SPACE_L, head_h).into(),
                ),
                Hit::Switch(detail),
            ));
        }
        let mut y = top + head_h + SPACE_S;
        for slider in row.sliders {
            if (slider.row().shown)(providers) {
                y += self.cc_slider_row(&mut body, *slider, None, x, y, inner, ts) + SPACE_S;
            }
        }
        let item_h = two_lines_h(ts, ROW_TALL);
        let has = self.cc.has;
        let scale = self.cc.scale_wanted.map_or(has.scale, |(scale, _)| scale);
        let keepers = match detail {
            Detail::KeepAwake => keeper_rows(&self.cc.keepers),
            _ => Vec::new(),
        };
        let rows = keepers
            .into_iter()
            .chain((row.rows)(providers, cx.settings))
            .filter(|r| has.motors || r.key != "haptics.keys")
            .map(|r| {
                if r.key == SCALE_ROW {
                    Row::scale(scale)
                } else if r.key == HOTSPOT_PASSWORD_ROW && self.cc.hotspot_peek {
                    hotspot_peeked(r, providers)
                } else {
                    r
                }
            });
        for (i, r) in rows.enumerate() {
            let h = match r.kind {
                Kind::Section => line_h(FONT_SMALL, ts) + 14,
                Kind::Item => item_h,
                Kind::Step => ROW_TALL.max(line_h(FONT, ts) + 18),
                Kind::Note => ROW_TALL.max(2 * line_h(FONT, ts) + 14),
                Kind::More => ROW_TALL.max(line_h(FONT, ts) + 18),
                Kind::Qr => QR_SIDE + 2 * SPACE_S,
            };
            let rect = Rectangle::new((x, y).into(), (inner, h).into());
            if r.act.is_some() {
                body.hits.push((rect, Hit::Row(i)));
            }
            if r.kind == Kind::Step {
                for (up, live) in [(false, r.steps[0].is_some()), (true, r.steps[1].is_some())] {
                    if live {
                        body.hits.push((step_button(rect, up), Hit::Step(i, up)));
                    }
                }
            }
            y += h + SPACE_XS;
            body.rows.push((rect, r));
        }
        body.h = y - top - SPACE_XS + SPACE_S;
        body
    }

    pub(super) fn cc_detail_draw(
        &self,
        from: &DrawFrom,
        detail: Detail,
        body: &Body,
        canvas: &mut Canvas,
        paint: &mut crate::text::Paint,
    ) {
        let DrawFrom {
            providers,
            facts,
            ts,
        } = *from;
        let row = detail.row();
        self.cc_sliders_draw(providers, body, canvas);
        let center = |r: &Rectangle<i32, Logical>, side: i32| {
            Rectangle::new(
                (
                    r.loc.x + (r.size.w - side) / 2,
                    r.loc.y + (r.size.h - side) / 2,
                )
                    .into(),
                (side, side).into(),
            )
        };
        for (rect, hit) in &body.hits {
            match hit {
                Hit::Back => {
                    canvas.marks.push(IconMark {
                        name: "go-previous-symbolic",
                        rect: center(rect, MARK),
                        alpha: 1.0,
                    });
                    canvas.text(
                        (row.title)(),
                        FONT,
                        Point::from((rect.loc.x + rect.size.w + 4, rect.loc.y + rect.size.h / 2)),
                        pal().white,
                    );
                }
                Hit::Switch(_) => {
                    let on = row
                        .switch
                        .and_then(|t| facts.tiles.get(t as usize))
                        .and_then(|t| t.0);
                    if let Some(on) = on {
                        switch(
                            canvas,
                            Point::from((rect.loc.x, rect.loc.y + rect.size.h / 2)),
                            on,
                            1.0,
                        );
                    }
                }
                _ => {}
            }
        }
        for (rect, r) in &body.rows {
            let mid = rect.loc.y + rect.size.h / 2;
            match r.kind {
                Kind::Section => canvas.text(
                    r.name.clone(),
                    FONT_SMALL,
                    Point::from((rect.loc.x + 4, mid + 2)),
                    pal().muted,
                ),
                Kind::Note => {
                    let block = crate::text::Block {
                        width: rect.size.w - 2 * SPACE_L,
                        lines: 2,
                        bold: false,
                    };
                    let lines = if paint.width(&r.name, FONT) > block.width {
                        2
                    } else {
                        1
                    };
                    canvas.blocks.push((
                        Text {
                            text: r.name.clone(),
                            size: FONT,
                            at: Point::from((
                                rect.loc.x + SPACE_L,
                                mid - lines * line_h(FONT, ts) / 2,
                            )),
                            color: pal().muted,
                            alpha: 1.0,
                        },
                        block,
                    ));
                }
                Kind::Qr => {
                    let saved = providers
                        .hotspot_saved
                        .as_ref()
                        .and_then(Option::as_ref)
                        .and_then(|saved| Some((&saved.ssid, saved.password.as_ref()?)));
                    if let Some((ssid, password)) = saved {
                        canvas.codes.push((
                            center(rect, QR_SIDE.min(rect.size.w)),
                            subline_services::wifi::qr_text(ssid, password),
                        ));
                    }
                }
                Kind::Step => {
                    let live = r.steps.iter().any(Option::is_some);
                    let (minus, plus) = (step_button(*rect, false), step_button(*rect, true));
                    let value_w = minus.loc.x + minus.size.w..plus.loc.x;
                    let value = paint.fit(&r.sub, FONT, value_w.end - value_w.start);
                    let w = paint.width(&value, FONT);
                    canvas.texts.push(Text {
                        text: value,
                        size: FONT,
                        at: Point::from((
                            value_w.start + (value_w.end - value_w.start - w) / 2,
                            mid,
                        )),
                        color: if live { pal().white } else { pal().muted },
                        alpha: 1.0,
                    });
                    for (button, icon, act) in [
                        (minus, "list-remove-symbolic", &r.steps[0]),
                        (plus, "list-add-symbolic", &r.steps[1]),
                    ] {
                        canvas.marks.push(IconMark {
                            name: icon,
                            rect: center(&button, MARK - 4),
                            alpha: if act.is_some() { 1.0 } else { 0.3 },
                        });
                    }
                    let name =
                        paint.fit(&r.name, FONT, minus.loc.x - rect.loc.x - SPACE_L - SPACE_S);
                    canvas.text(
                        name,
                        FONT,
                        Point::from((rect.loc.x + SPACE_L, mid)),
                        if live { pal().white } else { pal().muted },
                    );
                    canvas.shape(*rect, ROW_RADIUS, pal().raised);
                }
                Kind::More => {
                    canvas.text(
                        r.name.clone(),
                        FONT,
                        Point::from((rect.loc.x + SPACE_L, mid)),
                        role(Role::CcDetailOn),
                    );
                    canvas.marks.push(IconMark {
                        name: if r.act == Some(RowAct::Hidden) {
                            "list-add-symbolic"
                        } else {
                            "pan-end-symbolic"
                        },
                        rect: Rectangle::new(
                            (rect.loc.x + rect.size.w - SPACE_L - MARK, mid - MARK / 2).into(),
                            (MARK, MARK).into(),
                        ),
                        alpha: 1.0,
                    });
                }
                Kind::Item => {
                    let mut x = rect.loc.x + SPACE_L;
                    let mut right = rect.loc.x + rect.size.w - SPACE_L;
                    match r.mark {
                        Mark::Wifi { bars, locked } => {
                            let glyph = Glyph::Wifi(crate::status::Wifi::Bars(bars));
                            canvas
                                .glyphs
                                .push((glyph, Point::from((x, mid - glyph.size().h / 2))));
                            if locked {
                                let lock = Glyph::Lock;
                                canvas
                                    .glyphs
                                    .push((lock, Point::from((x + glyph.size().w - 4, mid))));
                            }
                            x += MARK + 14;
                        }
                        Mark::Icon(name) => {
                            canvas.marks.push(IconMark {
                                name,
                                rect: Rectangle::new(
                                    (x, mid - MARK / 2).into(),
                                    (MARK, MARK).into(),
                                ),
                                alpha: 1.0,
                            });
                            x += MARK + 14;
                        }
                        Mark::Check => {
                            canvas.marks.push(IconMark {
                                name: "object-select-symbolic",
                                rect: Rectangle::new(
                                    (right - MARK, mid - MARK / 2).into(),
                                    (MARK, MARK).into(),
                                ),
                                alpha: 1.0,
                            });
                            right -= MARK + SPACE_S;
                        }
                        Mark::None => {}
                    }
                    let name = paint.fit(&r.name, FONT, right - x);
                    if r.sub.is_empty() {
                        canvas.text(name, FONT, Point::from((x, mid)), pal().white);
                    } else {
                        let (a, b) = two_lines_at(rect.loc.y, rect.size.h, ts);
                        canvas.text(name, FONT, Point::from((x, a)), pal().white);
                        canvas.text(
                            paint.fit(&r.sub, FONT_SMALL, right - x),
                            FONT_SMALL,
                            Point::from((x, b)),
                            if r.on {
                                role(Role::CcDetailOn)
                            } else {
                                pal().muted
                            },
                        );
                    }
                    canvas.shape(
                        *rect,
                        ROW_RADIUS,
                        if r.on { pal().accent } else { pal().raised },
                    );
                }
            }
        }
    }

    /// A tap on a detail's own parts.
    pub(super) fn cc_detail_tap(
        &mut self,
        cx: &mut Cx,
        kit: &mut crate::panel::PageKit,
        detail: Detail,
        hit: Hit,
        rows: &[Row],
    ) {
        let (now, omega) = (std::time::Instant::now(), cx.config.spring_omega);
        match hit {
            Hit::Back => self.cc.back(None, now, omega),
            Hit::Switch(_) => {
                if let Some(tile) = detail.row().switch {
                    self.cc_tile_tap(cx, kit, tile);
                }
            }
            Hit::Row(_) | Hit::Step(..) => {
                let act = match hit {
                    Hit::Step(i, up) => rows.get(i).and_then(|r| r.steps[usize::from(up)].clone()),
                    Hit::Row(i) => rows.get(i).and_then(|r| r.act.clone()),
                    _ => None,
                };
                let Some(act) = act else { return };
                match act {
                    RowAct::Tile(tile) => self.cc_tile_tap(cx, kit, tile),
                    RowAct::Scale(scale) => self.cc.scale_wanted = Some((scale, now)),
                    RowAct::Wifi(network) => {
                        let Some(device) = kit.providers.wifi_list.device.clone() else {
                            return;
                        };
                        let key = network.key();
                        if kit.providers.send(SystemCommand::WifiConnect {
                            network,
                            device,
                            password: None,
                        }) {
                            kit.providers.busy.push(key);
                        }
                    }
                    RowAct::HotspotPeek => self.cc.hotspot_peek = !self.cc.hotspot_peek,
                    RowAct::HotspotChange => cx.fx.push(Fx::HotspotAsk(super::HotspotAsk::Change)),
                    RowAct::Password(key) => cx.fx.push(Fx::WifiAsk(Some(key))),
                    RowAct::Hidden => cx.fx.push(Fx::WifiAsk(None)),
                    RowAct::Bluetooth { path, name, op } => {
                        if kit.providers.send(SystemCommand::BluetoothDevice {
                            path: path.clone(),
                            name,
                            op,
                        }) {
                            kit.providers.busy.push(path);
                        }
                    }
                    RowAct::Node(id) => {
                        let s = &mut kit.providers.sound;
                        if s.sinks.iter().any(|d| d.id == id) {
                            s.default_sink = Some(id);
                        } else {
                            s.default_source = Some(id);
                        }
                        kit.providers.send(SystemCommand::DefaultNode(id));
                    }
                    RowAct::Preset(name) => cx.fx.push(Fx::ShaderPreset(name)),
                    RowAct::Choice(key, value) => cx.fx.push(Fx::Settings(vec![(
                        key,
                        subline_config::Value::Choice(value),
                    )])),
                    RowAct::Number(key, value) => cx.fx.push(Fx::Settings(vec![(
                        key,
                        subline_config::Value::Number(value),
                    )])),
                    RowAct::Flag(key, on) => cx
                        .fx
                        .push(Fx::Settings(vec![(key, subline_config::Value::Bool(on))])),
                    RowAct::Profile(profile) => cx.fx.push(Fx::PowerProfile(profile)),
                    RowAct::Vpn { path, active } => {
                        if kit.providers.send(SystemCommand::Vpn {
                            path: path.clone(),
                            active,
                        }) {
                            kit.providers.busy.push(path);
                        }
                    }
                    RowAct::White(level) => cx.fx.push(Fx::Settings(vec![
                        ("white_point.level", subline_config::Value::Number(level)),
                        ("white_point.enabled", subline_config::Value::Bool(true)),
                    ])),
                    RowAct::Settings(page) => {
                        self.cc_close(cx);
                        cx.fx.push(Fx::OpenSettings(Some(page)));
                    }
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn to(act: &Option<RowAct>) -> Option<f64> {
        match act {
            Some(RowAct::Number(_, v) | RowAct::Scale(v)) => Some(*v),
            _ => None,
        }
    }

    #[test]
    fn a_step_row_steps_from_any_value_and_stops_at_the_ends() {
        let at = |text: &str| {
            let settings = Settings::parse(&format!("version = 1\n[appearance]\n{text}\n")).0;
            let row = Row::step(
                &settings,
                "appearance.text_scale",
                String::new(),
                0.1,
                percent,
                true,
            );
            (to(&row.steps[0]), to(&row.steps[1]))
        };
        assert_eq!(at(""), (Some(0.9), Some(1.1)));
        assert_eq!(
            at("text_scale = 1.15"),
            (Some(1.1), Some(1.2)),
            "off the steps: the nearest that way"
        );
        assert_eq!(at("text_scale = 0.8"), (None, Some(0.9)));
        assert_eq!(at("text_scale = 1.6"), (Some(1.5), None));
        let settings = Settings::parse("version = 1\n").0;
        let held = Row::step(
            &settings,
            "night.temperature",
            String::new(),
            500.0,
            |k| k.to_string(),
            false,
        );
        assert_eq!(
            held.steps,
            [None, None],
            "held off while what it belongs to is off"
        );
        let ladder = |minutes: f64| {
            let settings = Settings::parse(&format!(
                "version = 1\n[display]\nidle_off_min = {minutes}\n"
            ))
            .0;
            let row = Row::ladder(
                &settings,
                "display.idle_off_min",
                String::new(),
                &IDLE_OFF,
                |m| m.to_string(),
            );
            (to(&row.steps[0]), to(&row.steps[1]))
        };
        assert_eq!(
            [ladder(0.0), ladder(4.0), ladder(5.0), ladder(60.0)],
            [
                (None, Some(1.0)),
                (Some(3.0), Some(5.0)),
                (Some(3.0), Some(10.0)),
                (Some(30.0), None)
            ]
        );
    }

    #[test]
    fn the_scale_steps_by_quarters_and_comes_into_its_range() {
        let at = |scale: f64| {
            let row = Row::scale(scale);
            (to(&row.steps[0]), to(&row.steps[1]))
        };
        assert_eq!(
            [at(1.0), at(1.2), at(1.25), at(3.0)],
            [
                (None, Some(1.25)),
                (Some(1.0), Some(1.25)),
                (Some(1.0), Some(1.5)),
                (Some(2.75), None)
            ]
        );
        assert_eq!(
            [at(0.5), at(4.0)],
            [(None, Some(1.0)), (Some(3.0), None)],
            "from outside, one step in"
        );
    }
}
