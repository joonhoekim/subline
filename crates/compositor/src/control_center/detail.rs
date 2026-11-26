//! A detail inside the panel, opened by a tile's long press or a slider's ›: the Wi-Fi networks,
//! the Bluetooth devices, the sound devices, the screen shader's presets, when the keyboard
//! comes up, what else makes the screen brighter or dimmer. Each is a table row: its title, its
//! switch, and the rows made from the providers' snapshot.

use smithay::utils::{Logical, Point, Rectangle};
use subline_config::Settings;
use subline_i18n::tr;
use subline_services::wifi::Security;

use super::model::Hit;
use super::tiles::Tile;
use super::view::{Body, Canvas, GAP, PAD, line_h, switch, two_lines_at, two_lines_h};
use super::CcFacts;
use crate::{
    providers::{BluetoothOp, Providers, SystemCommand},
    status::Glyph,
    surfaces::{Cx, Fx},
    theme::{FONT, FONT_SMALL}, look::pal,
};
use crate::look::{Role, role};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Detail {
    Wifi,
    Bluetooth,
    Sound,
    Shaders,
    Keyboard,
    Haptics,
    WhitePoint,
    Brightness,
    PowerMode,
    Vpn,
    Motion,
}

pub(super) struct DetailRow {
    pub detail: Detail,
    pub id: &'static str,
    pub title: fn() -> String,
    /// The tile whose state its switch shows and whose tap it is.
    pub switch: Option<Tile>,
    pub rows: fn(&Providers, &Settings) -> Vec<Row>,
}

pub(super) static DETAILS: [DetailRow; 11] = [
    DetailRow { detail: Detail::Wifi, id: "wifi", title: || tr!("control-wifi"), switch: Some(Tile::Wifi), rows: wifi_rows },
    DetailRow { detail: Detail::Bluetooth, id: "bluetooth", title: || tr!("control-bluetooth"), switch: Some(Tile::Bluetooth), rows: bluetooth_rows },
    DetailRow { detail: Detail::Sound, id: "sound", title: || tr!("control-sound"), switch: None, rows: sound_rows },
    DetailRow { detail: Detail::Shaders, id: "shaders", title: || tr!("control-screen-shader"), switch: Some(Tile::ScreenShader), rows: shader_rows },
    DetailRow { detail: Detail::Keyboard, id: "keyboard", title: || tr!("control-keyboard"), switch: Some(Tile::Keyboard), rows: keyboard_rows },
    DetailRow { detail: Detail::Haptics, id: "haptics", title: || tr!("control-haptics"), switch: Some(Tile::Haptics), rows: haptics_rows },
    DetailRow { detail: Detail::WhitePoint, id: "white_point", title: || tr!("control-white-point"), switch: Some(Tile::WhitePoint), rows: white_rows },
    DetailRow { detail: Detail::Brightness, id: "brightness", title: || tr!("control-brightness"), switch: None, rows: brightness_rows },
    DetailRow { detail: Detail::PowerMode, id: "power_mode", title: || tr!("control-power-mode"), switch: None, rows: profile_rows },
    DetailRow { detail: Detail::Vpn, id: "vpn", title: || tr!("control-vpn"), switch: Some(Tile::Vpn), rows: vpn_rows },
    DetailRow { detail: Detail::Motion, id: "motion", title: || tr!("control-motion"), switch: None, rows: motion_rows },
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
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Mark {
    None,
    Wifi { bars: u8, locked: bool },
    Icon(&'static str),
    /// The default device.
    Check,
}

#[derive(Debug, Clone, PartialEq)]
pub(super) enum Act {
    Wifi(subline_services::wifi::Network),
    /// A new secured network, by key: the card that asks its password.
    Password(String),
    /// A network that does not tell its name: the card that asks it all.
    Hidden,
    Bluetooth { path: String, name: String, op: BluetoothOp },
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
    Vpn { path: String, active: Option<String> },
    /// The white point reduced to this level, turned on if it was off.
    White(f64),
    Settings(&'static str),
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct Row {
    pub key: String,
    pub kind: Kind,
    pub name: String,
    pub sub: String,
    pub mark: Mark,
    pub act: Option<Act>,
    /// Connected, or the default.
    pub on: bool,
}

impl Row {
    fn item(key: String, name: String, sub: String, mark: Mark, act: Option<Act>, on: bool) -> Self {
        Self { key, kind: Kind::Item, name, sub, mark, act, on }
    }

    fn line(kind: Kind, name: String) -> Self {
        Self { key: format!("{kind:?}:{name}"), kind, name, sub: String::new(), mark: Mark::None, act: None, on: false }
    }

    fn more(page: &'static str) -> Self {
        Self { act: Some(Act::Settings(page)), ..Self::line(Kind::More, tr!("control-more-settings")) }
    }
}

fn wifi_rows(p: &Providers, _: &Settings) -> Vec<Row> {
    let list = &p.wifi_list;
    let mut rows = Vec::new();
    match p.network.wifi.filter(|_| p.network.wireless) {
        Some(false) => rows.push(Row::line(Kind::Note, tr!("control-wifi-off"))),
        None => rows.push(Row::line(Kind::Note, tr!("control-unavailable"))),
        Some(true) if list.networks.is_empty() => rows.push(Row::line(Kind::Note, if list.looked { tr!("control-wifi-none") } else { tr!("control-looking") })),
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
                    Some(Act::Wifi(n.clone()))
                } else if !n.security.joins() {
                    Some(Act::Settings("wifi"))
                } else if n.security.asks() {
                    Some(Act::Password(key.clone()))
                } else {
                    Some(Act::Wifi(n.clone()))
                };
                let mark = Mark::Wifi { bars: crate::status::bars(Some(n.strength)), locked: !open };
                rows.push(Row::item(key, n.name.clone(), sub, mark, act, connected));
            }
        }
    }
    if p.network.wifi == Some(true) && list.device.is_some() {
        rows.push(Row { act: Some(Act::Hidden), ..Row::line(Kind::More, tr!("control-wifi-hidden")) });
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
                let op = if d.connected { BluetoothOp::Disconnect } else { BluetoothOp::Connect };
                let act = (!busy).then(|| Act::Bluetooth { path: d.path.clone(), name: d.alias.clone(), op });
                rows.push(Row::item(d.path.clone(), d.alias.clone(), sub, Mark::Icon(icon(&d.icon)), act, d.connected));
            }
            rows.push(Row::line(Kind::Section, tr!("control-nearby")));
            if others.is_empty() {
                rows.push(Row::line(Kind::Note, tr!("control-looking")));
            }
            for d in others {
                let busy = p.busy.contains(&d.path);
                let sub = if busy { tr!("control-connecting") } else { tr!("control-pair") };
                let act = (!busy).then(|| Act::Bluetooth { path: d.path.clone(), name: d.alias.clone(), op: BluetoothOp::Pair });
                rows.push(Row::item(d.path.clone(), d.alias.clone(), sub, Mark::Icon(icon(&d.icon)), act, false));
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

fn sound_rows(p: &Providers, _: &Settings) -> Vec<Row> {
    let s = &p.sound;
    let mut rows = Vec::new();
    if s.sinks.is_empty() && s.sources.is_empty() {
        rows.push(Row::line(Kind::Note, tr!("control-unavailable")));
    }
    for (title, devices, default) in [(tr!("control-output"), &s.sinks, s.default_sink), (tr!("control-input"), &s.sources, s.default_source)] {
        if devices.is_empty() {
            continue;
        }
        rows.push(Row::line(Kind::Section, title));
        for d in devices {
            let on = default == Some(d.id);
            let mark = if on { Mark::Check } else { Mark::None };
            rows.push(Row::item(format!("node:{}", d.name), d.title.clone(), String::new(), mark, (!on).then_some(Act::Node(d.id)), on));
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
        let sub = if preset.chain.is_empty() { tr!("control-shader-none") } else { preset.chain.join(" → ") };
        let mark = if on { Mark::Check } else { Mark::None };
        rows.push(Row::item(format!("preset:{name}"), name.clone(), sub, mark, (!on).then(|| Act::Preset(name.clone())), on));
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

fn profile_rows(p: &Providers, _: &Settings) -> Vec<Row> {
    let mut rows: Vec<Row> = PROFILES
        .into_iter()
        .filter(|profile| p.power.profiles.iter().any(|have| have == profile))
        .map(|profile| {
            let on = p.power.profile.as_deref() == Some(profile);
            Row::item(format!("profile:{profile}"), profile_name(profile), String::new(), if on { Mark::Check } else { Mark::None }, (!on).then_some(Act::Profile(profile)), on)
        })
        .collect();
    if rows.is_empty() {
        rows.push(Row::line(Kind::Note, tr!("control-unavailable")));
    }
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
            let act = (!busy).then(|| Act::Vpn { path: vpn.path.clone(), active: vpn.active().map(str::to_owned) });
            Row::item(vpn.path.clone(), vpn.name.clone(), sub, Mark::Icon("network-vpn-symbolic"), act, matches!(vpn.link, Link::Up(_)))
        })
        .collect()
}

/// `appearance.motion`'s choices, by what the file says: the power saver may hold it reduced.
fn motion_rows(_: &Providers, settings: &Settings) -> Vec<Row> {
    let now = settings.value("appearance.motion");
    let choices: [(&'static str, fn() -> String, fn() -> String); 3] = [
        ("full", || tr!("control-motion-full"), || tr!("control-motion-full-about")),
        ("reduced", || tr!("control-motion-reduced"), || tr!("control-motion-reduced-about")),
        ("off", || tr!("control-motion-off"), || tr!("control-motion-off-about")),
    ];
    let mut rows: Vec<Row> = choices
        .into_iter()
        .map(|(value, name, about)| {
            let on = now == Some(subline_config::Value::Choice(value));
            Row::item(format!("motion:{value}"), name(), about(), if on { Mark::Check } else { Mark::None }, (!on).then_some(Act::Choice("appearance.motion", value)), on)
        })
        .collect();
    rows.push(Row::more("access"));
    rows
}

/// When the keyboard comes up by itself: `keyboard.show`'s choices.
fn keyboard_rows(_: &Providers, settings: &Settings) -> Vec<Row> {
    let now = settings.choice("keyboard.show");
    let mut rows = vec![Row::line(Kind::Section, tr!("control-keyboard-when"))];
    let choices: [(&'static str, fn() -> String, fn() -> String); 3] = [
        ("auto", || tr!("control-keyboard-auto"), || tr!("control-keyboard-auto-about")),
        ("typing", || tr!("control-keyboard-on-input"), || tr!("control-keyboard-on-input-about")),
        ("manual", || tr!("control-keyboard-on-request"), || tr!("control-keyboard-on-request-about")),
    ];
    for (value, name, about) in choices {
        let on = now == value;
        let mark = if on { Mark::Check } else { Mark::None };
        rows.push(Row::item(format!("show:{value}"), name(), about(), mark, (!on).then_some(Act::Choice("keyboard.show", value)), on));
    }
    rows.push(Row::more("osk"));
    rows
}

/// The strengths of the vibration's two kinds as three steps each, softest first.
const STRENGTHS: [(&str, fn() -> String, [f64; 3]); 2] = [("haptics.strength", || tr!("control-haptics-strength"), [0.4, 0.7, 1.0]), ("haptics.key_strength", || tr!("control-haptics-key-strength"), [0.3, 0.56, 0.8])];

fn haptics_rows(_: &Providers, settings: &Settings) -> Vec<Row> {
    let mut rows = Vec::new();
    for (key, title, steps) in STRENGTHS {
        rows.push(Row::line(Kind::Section, title()));
        let now = settings.number(key);
        let names: [fn() -> String; 3] = [|| tr!("control-haptics-soft"), || tr!("control-haptics-medium"), || tr!("control-haptics-strong")];
        for (value, name) in steps.into_iter().zip(names) {
            let on = (now - value).abs() < 0.005;
            let mark = if on { Mark::Check } else { Mark::None };
            rows.push(Row::item(format!("{key}:{value}"), name(), percent(value), mark, (!on).then_some(Act::Number(key, value)), on));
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
    let (enabled, now) = (settings.flag("white_point.enabled"), settings.number("white_point.level"));
    let mut rows = vec![Row::line(Kind::Section, tr!("control-white-level"))];
    for level in WHITE_LEVELS {
        let same = (now - level).abs() < 0.005;
        let on = enabled && same;
        let mark = if same { Mark::Check } else { Mark::None };
        rows.push(Row::item(format!("white:{level}"), percent(level), String::new(), mark, (!on).then_some(Act::White(level)), on));
    }
    rows.push(Row::more("displays"));
    rows
}

/// What changes how bright the screen looks besides the slider: each a switch of the settings,
/// tapped on and off.
fn brightness_rows(_: &Providers, settings: &Settings) -> Vec<Row> {
    let switches: [(&'static str, fn() -> String, fn(&Settings) -> String); 3] = [
        ("display.auto_brightness", || tr!("control-auto-brightness"), |_| tr!("control-auto-brightness-about")),
        ("night.enabled", || tr!("control-night-light"), |s| format!("{} K", s.number("night.temperature").round())),
        ("white_point.enabled", || tr!("control-white-point"), |s| percent(s.number("white_point.level"))),
    ];
    let mut rows: Vec<Row> = switches
        .into_iter()
        .map(|(key, name, sub)| {
            let on = settings.flag(key);
            Row::item(key.to_owned(), name(), sub(settings), if on { Mark::Check } else { Mark::None }, Some(Act::Flag(key, !on)), on)
        })
        .collect();
    rows.push(Row::more("displays"));
    rows
}

const HEAD_H: i32 = 44;
const BACK_W: i32 = 44;
const ROW_H: i32 = 52;
const ROW_GAP: i32 = 4;
const ROW_RADIUS: i32 = 14;
const MARK: i32 = 20;

impl crate::panel::Panel {
    pub(super) fn cc_detail_body(&self, cx: &Cx, providers: &Providers, detail: Detail, x: i32, top: i32, inner: i32, ts: f64) -> Body {
        let row = detail.row();
        let mut body = Body::default();
        let head_h = HEAD_H.max(line_h(FONT, ts) + 16);
        body.hits.push((Rectangle::new((x, top).into(), (BACK_W, head_h).into()), Hit::Back));
        if row.switch.is_some() {
            body.hits.push((Rectangle::new((x + inner - super::view::SWITCH.0 - PAD, top).into(), (super::view::SWITCH.0 + PAD, head_h).into()), Hit::Switch(detail)));
        }
        let mut y = top + head_h + GAP;
        let item_h = two_lines_h(ts, ROW_H);
        for (i, r) in (row.rows)(providers, cx.settings).into_iter().enumerate() {
            let h = match r.kind {
                Kind::Section => line_h(FONT_SMALL, ts) + 14,
                Kind::Item => item_h,
                Kind::Note => ROW_H.max(2 * line_h(FONT, ts) + 14),
                Kind::More => ROW_H.max(line_h(FONT, ts) + 18),
            };
            let rect = Rectangle::new((x, y).into(), (inner, h).into());
            if r.act.is_some() {
                body.hits.push((rect, Hit::Row(i)));
            }
            y += h + ROW_GAP;
            body.rows.push((rect, r));
        }
        body.h = y - top - ROW_GAP + GAP;
        body
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn cc_detail_draw(&self, _cx: &Cx, _providers: &Providers, facts: &CcFacts, detail: Detail, body: &Body, canvas: &mut Canvas, paint: &mut crate::text::Paint, ts: f64) {
        let row = detail.row();
        let center = |r: &Rectangle<i32, Logical>, side: i32| Rectangle::new((r.loc.x + (r.size.w - side) / 2, r.loc.y + (r.size.h - side) / 2).into(), (side, side).into());
        for (rect, hit) in &body.hits {
            match hit {
                Hit::Back => {
                    canvas.marks.push(("go-previous-symbolic", center(rect, MARK), 1.0));
                    canvas.text((row.title)(), FONT, Point::from((rect.loc.x + rect.size.w + 4, rect.loc.y + rect.size.h / 2)), pal().white);
                }
                Hit::Switch(_) => {
                    let on = row.switch.and_then(|t| facts.tiles.get(t as usize)).and_then(|t| t.0);
                    if let Some(on) = on {
                        switch(canvas, Point::from((rect.loc.x, rect.loc.y + rect.size.h / 2)), on, 1.0);
                    }
                }
                _ => {}
            }
        }
        for (rect, r) in &body.rows {
            let mid = rect.loc.y + rect.size.h / 2;
            match r.kind {
                Kind::Section => canvas.text(r.name.clone(), FONT_SMALL, Point::from((rect.loc.x + 4, mid + 2)), pal().muted),
                Kind::Note => {
                    let block = crate::text::Block { width: rect.size.w - 2 * PAD, lines: 2, bold: false };
                    let lines = if paint.width(&r.name, FONT) > block.width { 2 } else { 1 };
                    canvas.blocks.push((r.name.clone(), FONT, Point::from((rect.loc.x + PAD, mid - lines * line_h(FONT, ts) / 2)), pal().muted, block));
                }
                Kind::More => {
                    canvas.text(r.name.clone(), FONT, Point::from((rect.loc.x + PAD, mid)), role(Role::CcDetailOn));
                    canvas.marks.push((if r.act == Some(Act::Hidden) { "list-add-symbolic" } else { "pan-end-symbolic" }, Rectangle::new((rect.loc.x + rect.size.w - PAD - MARK, mid - MARK / 2).into(), (MARK, MARK).into()), 1.0));
                }
                Kind::Item => {
                    let mut x = rect.loc.x + PAD;
                    let mut right = rect.loc.x + rect.size.w - PAD;
                    match r.mark {
                        Mark::Wifi { bars, locked } => {
                            let glyph = Glyph::Wifi(crate::status::Wifi::Bars(bars));
                            canvas.glyphs.push((glyph, Point::from((x, mid - glyph.size().h / 2))));
                            if locked {
                                let lock = Glyph::Lock;
                                canvas.glyphs.push((lock, Point::from((x + glyph.size().w - 4, mid))));
                            }
                            x += MARK + 14;
                        }
                        Mark::Icon(name) => {
                            canvas.marks.push((name, Rectangle::new((x, mid - MARK / 2).into(), (MARK, MARK).into()), 1.0));
                            x += MARK + 14;
                        }
                        Mark::Check => {
                            canvas.marks.push(("object-select-symbolic", Rectangle::new((right - MARK, mid - MARK / 2).into(), (MARK, MARK).into()), 1.0));
                            right -= MARK + 8;
                        }
                        Mark::None => {}
                    }
                    let name = paint.fit(&r.name, FONT, right - x);
                    if r.sub.is_empty() {
                        canvas.text(name, FONT, Point::from((x, mid)), pal().white);
                    } else {
                        let (a, b) = two_lines_at(rect.loc.y, rect.size.h, ts);
                        canvas.text(name, FONT, Point::from((x, a)), pal().white);
                        canvas.text(r.sub.clone(), FONT_SMALL, Point::from((x, b)), if r.on { role(Role::CcDetailOn) } else { pal().muted });
                    }
                    canvas.shape(*rect, ROW_RADIUS, if r.on { pal().accent } else { pal().raised });
                }
            }
        }
    }

    /// A tap on a detail's own parts.
    pub(super) fn cc_detail_tap(&mut self, cx: &mut Cx, kit: &mut crate::panel::PageKit, detail: Detail, hit: Hit, rows: &[Row]) {
        let (now, omega) = (std::time::Instant::now(), cx.config.spring_omega);
        match hit {
            Hit::Back => self.cc.back(None, now, omega),
            Hit::Switch(_) => {
                if let Some(tile) = detail.row().switch {
                    self.cc_tile_tap(cx, kit, tile);
                }
            }
            Hit::Row(i) => {
                let Some(act) = rows.get(i).and_then(|r| r.act.clone()) else { return };
                match act {
                    Act::Wifi(network) => {
                        let Some(device) = kit.providers.wifi_list.device.clone() else { return };
                        let key = network.key();
                        if kit.providers.send(SystemCommand::WifiConnect { network, device, password: None }) {
                            kit.providers.busy.push(key);
                        }
                    }
                    Act::Password(key) => cx.fx.push(Fx::WifiAsk(Some(key))),
                    Act::Hidden => cx.fx.push(Fx::WifiAsk(None)),
                    Act::Bluetooth { path, name, op } => {
                        if kit.providers.send(SystemCommand::BluetoothDevice { path: path.clone(), name, op }) {
                            kit.providers.busy.push(path);
                        }
                    }
                    Act::Node(id) => {
                        let s = &mut kit.providers.sound;
                        if s.sinks.iter().any(|d| d.id == id) {
                            s.default_sink = Some(id);
                        } else {
                            s.default_source = Some(id);
                        }
                        kit.providers.send(SystemCommand::DefaultNode(id));
                    }
                    Act::Preset(name) => cx.fx.push(Fx::ShaderPreset(name)),
                    Act::Choice(key, value) => cx.fx.push(Fx::Settings(vec![(key, subline_config::Value::Choice(value))])),
                    Act::Number(key, value) => cx.fx.push(Fx::Settings(vec![(key, subline_config::Value::Number(value))])),
                    Act::Flag(key, on) => cx.fx.push(Fx::Settings(vec![(key, subline_config::Value::Bool(on))])),
                    Act::Profile(profile) => cx.fx.push(Fx::PowerProfile(profile)),
                    Act::Vpn { path, active } => {
                        if kit.providers.send(SystemCommand::Vpn { path: path.clone(), active }) {
                            kit.providers.busy.push(path);
                        }
                    }
                    Act::White(level) => cx.fx.push(Fx::Settings(vec![("white_point.level", subline_config::Value::Number(level)), ("white_point.enabled", subline_config::Value::Bool(true))])),
                    Act::Settings(page) => {
                        self.cc_close(cx);
                        cx.fx.push(Fx::OpenSettings(Some(page)));
                    }
                }
            }
            _ => {}
        }
    }
}
