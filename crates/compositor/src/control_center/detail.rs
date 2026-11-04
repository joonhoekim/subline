//! A tile's detail, opened by its long press inside the panel: the Wi-Fi networks, the Bluetooth
//! devices, the sound devices, the screen shader's presets, when the keyboard comes up. Each is a table row: its title, its switch, and the rows made
//! from the providers' snapshot.

use smithay::utils::{Logical, Point, Rectangle};
use subline_config::Settings;
use subline_i18n::tr;
use subline_services::wifi::Security;

use super::model::Hit;
use super::tiles::Tile;
use super::view::{Body, Canvas, GAP, PAD, line_h, switch, two_lines_at, two_lines_h};
use super::CcFacts;
use crate::{
    motion::Reveal,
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
}

pub(super) struct DetailRow {
    pub detail: Detail,
    pub id: &'static str,
    pub title: fn() -> String,
    /// The tile whose state its switch shows and whose tap it is.
    pub switch: Option<Tile>,
    pub rows: fn(&Providers, &Settings) -> Vec<Row>,
}

pub(super) static DETAILS: [DetailRow; 5] = [
    DetailRow { detail: Detail::Wifi, id: "wifi", title: || tr!("control-wifi"), switch: Some(Tile::Wifi), rows: wifi_rows },
    DetailRow { detail: Detail::Bluetooth, id: "bluetooth", title: || tr!("control-bluetooth"), switch: Some(Tile::Bluetooth), rows: bluetooth_rows },
    DetailRow { detail: Detail::Sound, id: "sound", title: || tr!("control-sound"), switch: None, rows: sound_rows },
    DetailRow { detail: Detail::Shaders, id: "shaders", title: || tr!("control-screen-shader"), switch: Some(Tile::ScreenShader), rows: shader_rows },
    DetailRow { detail: Detail::Keyboard, id: "keyboard", title: || tr!("control-keyboard"), switch: Some(Tile::Keyboard), rows: keyboard_rows },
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
    /// A new secured network: its password row, by key.
    Password(String),
    Bluetooth { path: String, name: String, op: BluetoothOp },
    Node(u32),
    /// A shader preset, by name.
    Preset(String),
    /// A choice of the settings: its knob and value.
    Choice(&'static str, &'static str),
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
    match p.network.wifi {
        Some(false) => rows.push(Row::line(Kind::Note, tr!("control-wifi-off"))),
        None => rows.push(Row::line(Kind::Note, tr!("control-unavailable"))),
        Some(true) if list.networks.is_empty() => rows.push(Row::line(Kind::Note, tr!("control-looking"))),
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
                    (true, _, _) => tr!("control-connecting"),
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

const HEAD_H: i32 = 44;
const BACK_W: i32 = 44;
const ROW_H: i32 = 52;
const ROW_GAP: i32 = 4;
const ROW_RADIUS: i32 = 14;
const MARK: i32 = 20;
const PASS_H: i32 = 56;
const JOIN_W: i32 = 72;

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
        let password = self.cc.password.as_ref().map(|(key, reveal)| (key.as_str(), reveal.value(cx.frame).max(0.0)));
        for (i, r) in (row.rows)(providers, cx.settings).into_iter().enumerate() {
            let h = match r.kind {
                Kind::Section => line_h(FONT_SMALL, ts) + 14,
                Kind::Item => item_h,
                Kind::Note | Kind::More => ROW_H.max(line_h(FONT, ts) + 18),
            };
            let rect = Rectangle::new((x, y).into(), (inner, h).into());
            if r.act.is_some() {
                body.hits.push((rect, Hit::Row(i)));
            }
            y += h + ROW_GAP;
            if let Some((_, open)) = password.filter(|(key, _)| *key == r.key) {
                let card = Rectangle::new((x, y).into(), (inner, (open * PASS_H as f64).round() as i32).into());
                if card.size.h > 0 {
                    let field = Rectangle::new((x + 8, y + 8).into(), (inner - JOIN_W - 24, PASS_H - 16).into());
                    let join = Rectangle::new((x + inner - JOIN_W - 8, y + 8).into(), (JOIN_W, PASS_H - 16).into());
                    body.hits.push((field, Hit::Field));
                    body.hits.push((join, Hit::Join));
                    body.password = Some((card, open));
                }
                y += (open * (PASS_H + ROW_GAP) as f64).round() as i32;
            }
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
                Kind::Note => canvas.text(r.name.clone(), FONT, Point::from((rect.loc.x + PAD, mid)), pal().muted),
                Kind::More => {
                    canvas.text(r.name.clone(), FONT, Point::from((rect.loc.x + PAD, mid)), role(Role::CcDetailOn));
                    canvas.marks.push(("pan-end-symbolic", Rectangle::new((rect.loc.x + rect.size.w - PAD - MARK, mid - MARK / 2).into(), (MARK, MARK).into()), 1.0));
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
        if let Some((card, open)) = body.password {
            let alpha = ((open - 0.4) / 0.6).clamp(0.0, 1.0) as f32;
            let typed = facts.password.clone().unwrap_or_default();
            for (rect, hit) in body.hits.iter().filter(|(_, h)| matches!(h, Hit::Field | Hit::Join)) {
                let mid = rect.loc.y + rect.size.h / 2;
                if *hit == Hit::Field {
                    let (text, color) = if typed.is_empty() { (tr!("control-password"), pal().muted) } else { (typed.clone(), pal().white) };
                    canvas.texts.push((text, FONT, Point::from((rect.loc.x + 12, mid)), color, alpha));
                    canvas.shapes.push((*rect, 10, pal().field_bg, alpha));
                } else {
                    let ready = facts.password_fits;
                    let w = paint.width(&tr!("control-join"), FONT);
                    canvas.texts.push((tr!("control-join"), FONT, Point::from((rect.loc.x + (rect.size.w - w) / 2, mid)), if ready { pal().white } else { pal().muted }, alpha));
                    canvas.shapes.push((*rect, rect.size.h / 2, if ready { pal().accent } else { pal().raised }, alpha));
                }
            }
            canvas.shapes.push((card, ROW_RADIUS, role(Role::CcCard), 1.0));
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
            Hit::Field => cx.fx.push(Fx::OskShow),
            Hit::Join => cx.fx.push(Fx::WifiJoin),
            Hit::Row(i) => {
                let Some(act) = rows.get(i).and_then(|r| r.act.clone()) else { return };
                match act {
                    Act::Wifi(network) => {
                        let Some(device) = kit.providers.wifi_list.device.clone() else { return };
                        let key = network.key();
                        if kit.providers.send(SystemCommand::WifiConnect { network, device, password: None }) {
                            kit.providers.busy.push(key);
                        }
                        self.cc_password_close(now, omega);
                    }
                    Act::Password(key) => {
                        let open = self.cc.password.as_ref().is_none_or(|(k, r)| *k != key || r.target() < 0.5);
                        if open {
                            match &mut self.cc.password {
                                Some((k, reveal)) if *k == key => reveal.aim(true, now, omega),
                                _ => {
                                    let mut reveal = Reveal::at(0.0);
                                    reveal.aim(true, now, omega);
                                    self.cc.password = Some((key, reveal));
                                }
                            }
                        } else {
                            self.cc_password_close(now, omega);
                        }
                    }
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
                    Act::Settings(page) => {
                        self.cc_close(cx);
                        cx.fx.push(Fx::OpenSettings(Some(page)));
                    }
                }
            }
            _ => {}
        }
    }

    pub(super) fn cc_password_close(&mut self, now: std::time::Instant, omega: f64) {
        if let Some((_, reveal)) = &mut self.cc.password {
            reveal.aim(false, now, omega);
        }
    }
}
