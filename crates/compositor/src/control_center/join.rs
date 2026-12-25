//! Joining a Wi-Fi network that asks for something: a card over the panel, in the room above
//! the on-screen keyboard, with the shell's own field for its password (and, for a network
//! that does not tell its name, the name and the security picked). Joining hands it all to
//! NetworkManager once, in the new connection. The hotspot asks on the same card: before it
//! takes Wi-Fi down, and for its name and password when it is first made or they are changed.

use std::time::Instant;

use smithay::{
    backend::renderer::element::solid::SolidColorBuffer,
    input::keyboard::Keysym,
    output::Output,
    utils::{Logical, Point, Rectangle},
};
use subline_gesture::TouchEvent;
use subline_i18n::tr;
use subline_services::wifi::{Network, Passphrase, Security, hotspot_fits, password_fits};

use super::view::{Canvas, IconMark, Shape, line_h};
use crate::theme::SPACE_L;
use crate::{
    field::{Field, Purpose},
    look::pal,
    motion::{Reveal, SETTLED},
    panel::PanelKind,
    providers::{Radio, SystemCommand},
    render::ShellElement,
    state::Subline,
    surfaces::{Draw, Here},
    theme::{FONT, FONT_SMALL, RADIUS_LARGE, SPACE_M, SPACE_S, SPACE_XS},
};

const MAX_W: i32 = 420;
const HEAD_H: i32 = 44;
const FIELD_H: i32 = 48;
const CHIP_H: i32 = 40;
const PEEK_W: i32 = 48;
const MARK: i32 = 20;
const BACKDROP: f32 = 0.45;
/// How far below its place the card starts, coming in.
const RISE: f64 = 24.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Part {
    Cancel,
    Join,
    Name,
    Password,
    /// Shows the password as typed, or as dots again.
    Peek,
    Kind(Security),
}

impl Part {
    fn id(self) -> String {
        match self {
            Part::Kind(s) => format!(
                "kind:{}",
                if s == Security::Open {
                    "none"
                } else {
                    s.label()
                }
            )
            .to_lowercase(),
            other => format!("{other:?}").to_lowercase(),
        }
    }
}

/// What the hotspot's card asks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HotspotAsk {
    /// Whether to turn it on, as that takes Wi-Fi down.
    Confirm,
    /// Its name and password, turned on for the first time; `drops`: that takes Wi-Fi down.
    Make { drops: bool },
    /// Its name and password, changed from its detail.
    Change,
}

impl HotspotAsk {
    fn id(self) -> &'static str {
        match self {
            HotspotAsk::Confirm => "confirm",
            HotspotAsk::Make { .. } => "make",
            HotspotAsk::Change => "change",
        }
    }

    fn named(self) -> bool {
        match self {
            HotspotAsk::Confirm => false,
            HotspotAsk::Make { .. } | HotspotAsk::Change => true,
        }
    }

    fn drops(self) -> bool {
        match self {
            HotspotAsk::Confirm | HotspotAsk::Make { drops: true } => true,
            HotspotAsk::Make { drops: false } | HotspotAsk::Change => false,
        }
    }
}

enum What {
    /// A network joined: one in sight, or (none) one that does not tell its name, named here.
    Wifi(Option<Network>),
    Hotspot(HotspotAsk),
}

/// What the card would do now.
enum Answer {
    /// The network as it would be joined, and its password if it takes one.
    Join(Network, Option<String>),
    /// The hotspot, as named and secured where the card asks that.
    Hotspot(HotspotAsk, String, Passphrase),
}

struct Open {
    output: Output,
    what: What,
    security: Security,
    /// What the fields held when it came up: nothing typed since is lost with it.
    first: (String, String),
    /// What is typed in the field not typed into now; the other's is the shell field's.
    name: String,
    password: String,
    focus: Part,
    peek: bool,
    reveal: Reveal,
    stage: Stage,
    /// It starts on Latin keys, as most names and every password are; whether they were Hangul
    /// before.
    language: Option<crate::languages::Kept>,
}

enum Stage {
    /// Up, and the finger on it if one is.
    Up(Option<Press>),
    /// Joined or cancelled: on its way out.
    Going,
}

#[derive(Clone, Copy)]
struct Press {
    slot: u32,
    /// What it landed on, while it has not slid off it.
    part: Option<Part>,
    /// It landed on the card rather than beside it.
    inside: bool,
}

#[derive(Default)]
pub struct Join {
    open: Option<Open>,
    backdrop: Option<SolidColorBuffer>,
}

/// What the card is made of.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Form {
    /// A line of words under the head.
    sub: bool,
    /// The name's field.
    named: bool,
    /// The kinds of security to pick from.
    kinds: bool,
    /// The password's field.
    asks: bool,
    focus: Part,
}

#[derive(Debug, Clone, PartialEq)]
struct Card {
    rect: Rectangle<i32, Logical>,
    /// Between the two buttons.
    title: Rectangle<i32, Logical>,
    /// The line under the head: what secures a network that tells its name.
    sub: Option<Point<i32, Logical>>,
    hits: Vec<(Rectangle<i32, Logical>, Part)>,
}

impl Card {
    #[cfg(test)]
    fn at(&self, part: Part) -> Option<Rectangle<i32, Logical>> {
        self.hits.iter().find(|(_, p)| *p == part).map(|(r, _)| *r)
    }

    fn hit(&self, pos: Point<f64, Logical>) -> Option<Part> {
        self.hits
            .iter()
            .find(|(r, _)| r.to_f64().contains(pos))
            .map(|(_, p)| *p)
    }
}

/// The card on `view` between `top` and `bottom` (the top bar and the keyboard): in the middle of
/// that room, or, too tall for it, where the field typed into is in it. `buttons` are as wide as
/// their words want.
fn card(
    view: Rectangle<i32, Logical>,
    top: i32,
    bottom: i32,
    form: Form,
    buttons: (i32, i32),
    ts: f64,
) -> Card {
    let w = (view.size.w - 2 * SPACE_L).min(MAX_W);
    let inner = w - 2 * SPACE_L;
    let head_h = HEAD_H.max(line_h(FONT, ts) + 18);
    let field_h = FIELD_H.max(line_h(FONT, ts) + 22);
    let mut hits = Vec::new();
    let mut y = SPACE_L;
    hits.push((
        Rectangle::new((SPACE_L, y).into(), (buttons.0, head_h).into()),
        Part::Cancel,
    ));
    hits.push((
        Rectangle::new(
            (w - SPACE_L - buttons.1, y).into(),
            (buttons.1, head_h).into(),
        ),
        Part::Join,
    ));
    let title = Rectangle::new(
        (SPACE_L + buttons.0 + SPACE_S, y).into(),
        ((inner - buttons.0 - buttons.1 - 2 * SPACE_S).max(0), head_h).into(),
    );
    y += head_h + SPACE_S;
    let mut sub = None;
    if form.sub {
        let h = line_h(FONT_SMALL, ts);
        sub = Some(Point::from((SPACE_L + 4, y + h / 2)));
        y += h + SPACE_S;
    }
    if form.named {
        hits.push((
            Rectangle::new((SPACE_L, y).into(), (inner, field_h).into()),
            Part::Name,
        ));
        y += field_h + SPACE_S;
    }
    if form.kinds {
        let chip_h = CHIP_H.max(line_h(FONT_SMALL, ts) + 18);
        let n = Security::PICKED.len() as i32;
        let chip_w = (inner - (n - 1) * SPACE_XS) / n;
        for (i, kind) in Security::PICKED.into_iter().enumerate() {
            hits.push((
                Rectangle::new(
                    (SPACE_L + i as i32 * (chip_w + SPACE_XS), y).into(),
                    (chip_w, chip_h).into(),
                ),
                Part::Kind(kind),
            ));
        }
        y += chip_h + SPACE_S;
    }
    if form.asks {
        hits.push((
            Rectangle::new((SPACE_L, y).into(), (inner - PEEK_W, field_h).into()),
            Part::Password,
        ));
        hits.push((
            Rectangle::new(
                (SPACE_L + inner - PEEK_W, y).into(),
                (PEEK_W, field_h).into(),
            ),
            Part::Peek,
        ));
        y += field_h + SPACE_S;
    }
    let h = y - SPACE_S + SPACE_L;
    let room = bottom - top - 2 * SPACE_L;
    let rest = if h <= room {
        top + SPACE_L + (room - h) / 2
    } else {
        let typed = hits
            .iter()
            .find(|(_, p)| *p == form.focus)
            .map_or(h / 2, |(r, _)| r.loc.y + r.size.h / 2);
        ((top + bottom) / 2 - typed).clamp(bottom - SPACE_L - h, top + SPACE_L)
    };
    let origin = Point::<i32, Logical>::from((view.loc.x + (view.size.w - w) / 2, rest));
    let moved = |r: Rectangle<i32, Logical>| Rectangle::new(origin + r.loc, r.size);
    Card {
        rect: Rectangle::new(origin, (w, h).into()),
        title: moved(title),
        sub: sub.map(|p| origin + p),
        hits: hits.into_iter().map(|(r, p)| (moved(r), p)).collect(),
    }
}

impl Open {
    fn up(&self) -> bool {
        matches!(self.stage, Stage::Up(_))
    }

    fn press(&self) -> Option<Press> {
        match self.stage {
            Stage::Up(press) => press,
            Stage::Going => None,
        }
    }

    /// The network in sight it joins.
    fn network(&self) -> Option<&Network> {
        match &self.what {
            What::Wifi(network) => network.as_ref(),
            What::Hotspot(_) => None,
        }
    }

    /// It joins a network that does not tell its name.
    fn hidden(&self) -> bool {
        matches!(self.what, What::Wifi(None))
    }

    fn hotspot(&self) -> Option<HotspotAsk> {
        match self.what {
            What::Wifi(_) => None,
            What::Hotspot(ask) => Some(ask),
        }
    }

    /// Both a name and a password are typed here.
    fn two_fields(&self) -> bool {
        match self.what {
            What::Wifi(_) => self.hidden() && self.security.asks(),
            What::Hotspot(ask) => ask.named(),
        }
    }

    fn form(&self) -> Form {
        match self.what {
            What::Wifi(_) => Form {
                sub: !self.hidden(),
                named: self.hidden(),
                kinds: self.hidden(),
                asks: self.security.asks(),
                focus: self.focus,
            },
            What::Hotspot(ask) => Form {
                sub: ask.drops(),
                named: ask.named(),
                kinds: false,
                asks: ask.named(),
                focus: self.focus,
            },
        }
    }

    /// The word on the button that answers.
    fn answer_word(&self) -> String {
        match self.what {
            What::Wifi(_) => tr!("control-join"),
            What::Hotspot(HotspotAsk::Confirm | HotspotAsk::Make { .. }) => {
                tr!("control-turn-on")
            }
            What::Hotspot(HotspotAsk::Change) => tr!("control-save"),
        }
    }
}

impl Join {
    /// Up and not yet answered.
    pub fn is_open(&self) -> bool {
        self.open.as_ref().is_some_and(Open::up)
    }

    pub fn up_on(&self, output: &Output) -> bool {
        self.open
            .as_ref()
            .is_some_and(|o| o.up() && &o.output == output)
    }

    pub fn animating(&self) -> bool {
        self.open.as_ref().is_some_and(|o| o.reveal.is_moving())
    }

    fn tick(&mut self, now: Instant) {
        if let Some(open) = &mut self.open
            && open.reveal.settled(now, SETTLED)
            && !open.up()
        {
            self.open = None;
        }
    }
}

impl Subline {
    /// What is typed so far: the name and the password.
    fn join_typed(&self) -> Option<(String, String)> {
        let open = self.join.open.as_ref()?;
        let typed = self
            .field
            .as_ref()
            .filter(|f| matches!(f.purpose, Purpose::WifiName | Purpose::WifiPassword))
            .map(Field::shown);
        Some(match (open.focus, typed) {
            (Part::Name, Some(name)) => (name, open.password.clone()),
            (Part::Password, Some(password)) => (open.name.clone(), password),
            _ => (open.name.clone(), open.password.clone()),
        })
    }

    /// What the card would do now; none while something is still missing.
    fn join_answer(&self) -> Option<Answer> {
        let open = self.join.open.as_ref()?;
        let (name, password) = self.join_typed()?;
        let network = match &open.what {
            What::Hotspot(ask) => {
                return (!ask.named() || hotspot_fits(&name, &password)).then(|| {
                    Answer::Hotspot(*ask, name.trim().to_owned(), Passphrase::new(password))
                });
            }
            What::Wifi(Some(network)) => network.clone(),
            What::Wifi(None) => {
                let name = name.trim();
                if name.is_empty() || name.len() > 32 {
                    return None;
                }
                // One in sight by that name is that one, with its saved connection.
                let seen = self
                    .providers
                    .wifi_list
                    .networks
                    .iter()
                    .find(|n| n.ssid == name.as_bytes() && n.saved.is_some());
                seen.cloned()
                    .unwrap_or_else(|| Network::hidden(name, open.security))
            }
        };
        if network.saved.is_some() || !network.security.asks() {
            return Some(Answer::Join(network, None));
        }
        password_fits(network.security, &password).then_some(Answer::Join(network, Some(password)))
    }

    /// The card comes up on the display at hand for the network in sight called `key`, or for
    /// one that does not tell its name.
    pub fn join_open(&mut self, key: Option<String>) {
        if self.lock.locked() {
            return;
        }
        let Some(output) = self.current_output().cloned() else {
            return;
        };
        let network = match key {
            Some(key) => match self
                .providers
                .wifi_list
                .networks
                .iter()
                .find(|n| n.key() == key)
            {
                Some(network) => Some(network.clone()),
                None => return,
            },
            None => None,
        };
        let security = network.as_ref().map_or(Security::Psk, |n| n.security);
        let focus = if network.is_some() {
            Part::Password
        } else {
            Part::Name
        };
        self.join_up(Open {
            output,
            what: What::Wifi(network),
            security,
            first: Default::default(),
            name: String::new(),
            password: String::new(),
            focus,
            peek: false,
            reveal: Reveal::at(0.0),
            stage: Stage::Up(None),
            language: None,
        });
        self.join_focus(focus);
    }

    /// The hotspot's card comes up on the display at hand. Where it asks a name and password it
    /// holds the ones saved, or for a first time the ones offered, to be read before they are
    /// typed over: no field is typed into until one is tapped.
    pub fn hotspot_ask(&mut self, ask: HotspotAsk) {
        if self.lock.locked() {
            return;
        }
        let Some(output) = self.current_output().cloned() else {
            return;
        };
        let saved = self.providers.hotspot_saved.clone().flatten();
        let first = match (ask, saved) {
            (HotspotAsk::Confirm, _) => Default::default(),
            (HotspotAsk::Make { .. }, _) | (HotspotAsk::Change, None) => {
                match subline_services::wifi::hotspot_defaults() {
                    Ok((ssid, password)) => (ssid, password.text().to_owned()),
                    Err(err) => {
                        tracing::warn!(%err, "no password to offer for the hotspot");
                        Default::default()
                    }
                }
            }
            (HotspotAsk::Change, Some(saved)) => (
                saved.ssid,
                saved
                    .password
                    .map(|p| p.text().to_owned())
                    .unwrap_or_default(),
            ),
        };
        self.join_up(Open {
            output,
            what: What::Hotspot(ask),
            security: Security::Psk,
            name: first.0.clone(),
            password: first.1.clone(),
            first,
            focus: Part::Join,
            peek: true,
            reveal: Reveal::at(0.0),
            stage: Stage::Up(None),
            language: None,
        });
    }

    fn join_up(&mut self, mut open: Open) {
        open.reveal
            .aim(true, Instant::now(), self.recognizer.config.spring_omega);
        open.language = Some(self.languages_plain());
        self.join.open = Some(open);
        self.request_redraw();
    }

    /// The shell's field becomes `part`'s, with what was typed there before.
    fn join_focus(&mut self, part: Part) {
        self.compose_flush();
        let typed = self.join_typed();
        let Some(open) = self.join.open.as_mut() else {
            return;
        };
        if let Some((name, password)) = typed {
            (open.name, open.password) = (name, password);
        }
        open.focus = part;
        let (purpose, text) = match part {
            Part::Password => (Purpose::WifiPassword, open.password.clone()),
            _ => (Purpose::WifiName, open.name.clone()),
        };
        self.field_to(Some(Field::holding(purpose, text)));
        self.osk_wake();
        self.request_redraw();
    }

    /// The card goes, and the field with it.
    pub fn join_close(&mut self) {
        let omega = self.recognizer.config.spring_omega;
        let Some(open) = self.join.open.as_mut().filter(|o| o.up()) else {
            return;
        };
        open.stage = Stage::Going;
        open.reveal.aim(false, Instant::now(), omega);
        let language = open.language.take();
        if self
            .field
            .as_ref()
            .is_some_and(|f| matches!(f.purpose, Purpose::WifiName | Purpose::WifiPassword))
        {
            self.field_to(None);
        }
        if let Some(language) = language {
            self.languages_back(&language);
        }
        self.osk_wake();
        self.request_redraw();
    }

    /// Enter in a field, or the button: joined, once nothing is missing. Enter in the name goes
    /// on to the password while that is.
    pub fn join_submit(&mut self) {
        let Some(open) = self.join.open.as_ref().filter(|o| o.up()) else {
            return;
        };
        match self.join_answer() {
            None => {
                if open.focus == Part::Name && open.two_fields() {
                    self.join_focus(Part::Password);
                }
                return;
            }
            Some(Answer::Join(network, password)) => {
                let Some(device) = self.providers.wifi_list.device.clone() else {
                    return;
                };
                let key = network.key();
                if self.providers.send(SystemCommand::WifiConnect {
                    network,
                    device,
                    password,
                }) {
                    self.providers.busy.push(key);
                }
            }
            Some(Answer::Hotspot(ask, ssid, password)) => {
                match ask {
                    HotspotAsk::Confirm => self.providers.turn(Radio::Hotspot, true),
                    HotspotAsk::Make { .. } => self.providers.hotspot_make(ssid, password),
                    HotspotAsk::Change => self.providers.hotspot_change(ssid, password),
                };
            }
        }
        self.join_close();
    }

    /// A key while the card is up; whether it is the card's.
    pub fn join_key(&mut self, sym: Keysym) -> bool {
        let Some(open) = self.join.open.as_ref().filter(|o| o.up()) else {
            return false;
        };
        match sym {
            Keysym::Escape => self.join_close(),
            Keysym::Tab | Keysym::ISO_Left_Tab if open.two_fields() => {
                self.join_focus(if open.focus == Part::Name {
                    Part::Password
                } else {
                    Part::Name
                })
            }
            Keysym::Tab | Keysym::ISO_Left_Tab => {}
            // With no field typed into, Enter is the card's own.
            Keysym::Return | Keysym::KP_Enter
                if !matches!(open.focus, Part::Name | Part::Password) =>
            {
                self.join_submit()
            }
            _ => return false,
        }
        true
    }

    fn join_tap(&mut self, part: Part) {
        self.cue(crate::feedback::Cue::Tap);
        match part {
            Part::Cancel => self.join_close(),
            Part::Join => self.join_submit(),
            Part::Name | Part::Password => {
                self.join_focus(part);
                self.osk_show();
            }
            Part::Peek => {
                if let Some(open) = &mut self.join.open {
                    open.peek = !open.peek;
                }
            }
            Part::Kind(kind) => {
                let Some(open) = self.join.open.as_mut().filter(|o| o.hidden()) else {
                    return;
                };
                open.security = kind;
                if !kind.asks() && open.focus == Part::Password {
                    self.join_focus(Part::Name);
                }
            }
        }
        self.request_redraw();
    }

    /// The room the card is in on `here`, and the card.
    /// Where the caret of the network's name is on the card.
    pub fn join_caret(&mut self, here: &Here) -> Option<Rectangle<i32, Logical>> {
        let card = self.join_card(here)?;
        let (name, _) = self.join_typed()?;
        let (rect, _) = card.hits.iter().find(|(_, part)| *part == Part::Name)?;
        let room = rect.size.w - 2 * SPACE_M;
        let x = rect.loc.x + SPACE_M + self.paint.width(&name, FONT).min(room);
        Some(Rectangle::new(
            (x, rect.loc.y).into(),
            (0, rect.size.h).into(),
        ))
    }

    fn join_card(&mut self, here: &Here) -> Option<Card> {
        let open = self
            .join
            .open
            .as_ref()
            .filter(|o| o.output == here.output)?;
        let form = open.form();
        let bottom = match self.osk_rect() {
            Some((_, rect)) if here.osk => {
                rect.loc.y.min(here.viewport.loc.y + here.viewport.size.h)
            }
            _ => here.viewport.loc.y + here.viewport.size.h - here.insets.bottom,
        };
        let top = here.viewport.loc.y + here.insets.top;
        let ts = self.settings.number("appearance.text_scale");
        let buttons = (
            self.paint.width(&tr!("control-cancel"), FONT) + 28,
            self.paint.width(&open.answer_word(), FONT) + 28,
        );
        Some(card(here.viewport, top, bottom, form, buttons, ts))
    }

    pub fn join_claims(&mut self, here: &Here, event: TouchEvent) -> bool {
        let Some(open) = self.join.open.as_ref().filter(|o| o.up()) else {
            return false;
        };
        match event {
            // The keyboard under it keeps its own fingers.
            TouchEvent::Down { x, y, .. } => {
                open.press().is_none()
                    && open.output == here.output
                    && !self.osk_under(here.at(x, y))
            }
            TouchEvent::Motion { slot, .. } | TouchEvent::Up { slot } => {
                open.press().is_some_and(|p| p.slot == slot)
            }
            TouchEvent::Cancel => open.press().is_some(),
            TouchEvent::Frame => false,
        }
    }

    pub fn join_touch(&mut self, here: &Here, event: TouchEvent) {
        match event {
            TouchEvent::Down { slot, x, y } => {
                let pos = here.at(x, y);
                let Some(card) = self.join_card(here) else {
                    return;
                };
                let inside = card.rect.to_f64().contains(pos);
                if let Some(open) = &mut self.join.open
                    && let Stage::Up(press) = &mut open.stage
                {
                    *press = Some(Press {
                        slot,
                        part: card.hit(pos),
                        inside,
                    });
                }
            }
            TouchEvent::Motion { x, y, .. } => {
                let pos = here.at(x, y);
                let Some(card) = self.join_card(here) else {
                    return;
                };
                // Slid off what it landed on, it taps nothing.
                if let Some(open) = &mut self.join.open
                    && let Stage::Up(Some(press)) = &mut open.stage
                    && press.part.is_some_and(|p| card.hit(pos) != Some(p))
                {
                    press.part = None;
                }
            }
            TouchEvent::Up { .. } => {
                let Some(Press { part, inside, .. }) =
                    self.join.open.as_mut().and_then(|o| match &mut o.stage {
                        Stage::Up(press) => press.take(),
                        Stage::Going => None,
                    })
                else {
                    return;
                };
                match part {
                    Some(part) => self.join_tap(part),
                    // Beside the card: away, unless something typed would be lost.
                    None if !inside
                        && self.join_typed().is_some_and(|typed| {
                            self.join.open.as_ref().is_some_and(|o| o.first == typed)
                        }) =>
                    {
                        self.join_close()
                    }
                    None => {}
                }
            }
            TouchEvent::Cancel => {
                if let Some(open) = &mut self.join.open
                    && let Stage::Up(press) = &mut open.stage
                {
                    *press = None;
                }
            }
            TouchEvent::Frame => {}
        }
    }

    /// Once a frame: the card goes with the lock, its display, Wi-Fi, or the panel it is over.
    pub fn join_tick(&mut self, now: Instant) {
        let gone = self.join.open.as_ref().filter(|o| o.up()).is_some_and(|o| {
            let panel = self.displays.index(&o.output).is_some_and(|i| {
                self.displays.list[i]
                    .desk
                    .shell
                    .panel
                    .shown(PanelKind::ControlCenter)
            });
            let there = match &o.what {
                What::Wifi(network) => {
                    self.providers.network.wifi == Some(true)
                        && network.as_ref().is_none_or(|n| {
                            self.providers
                                .wifi_list
                                .networks
                                .iter()
                                .any(|m| m.ssid == n.ssid)
                        })
                }
                What::Hotspot(_) => self.providers.network.hotspot.is_some(),
            };
            self.lock.locked() || !panel || !there
        });
        if gone {
            self.join_close();
        }
        if self
            .join
            .open
            .as_ref()
            .is_some_and(|o| self.displays.index(&o.output).is_none())
        {
            self.join_close();
            self.join.open = None;
        }
        self.join.tick(now);
    }

    pub fn join_elements<R>(
        &mut self,
        here: &Here,
        renderer: &mut R,
        scale: f64,
    ) -> Vec<ShellElement<R>>
    where
        R: crate::bake::Bake,
    {
        let Some(card) = self.join_card(here) else {
            return Vec::new();
        };
        let Some((name, password)) = self.join_typed() else {
            return Vec::new();
        };
        let ready = self.join_answer().is_some();
        let Some(open) = self.join.open.as_ref() else {
            return Vec::new();
        };
        let shown = open.reveal.value(here.frame).clamp(0.0, 1.0);
        let p = pal();
        let mut canvas = Canvas::default();
        let title = match &open.what {
            What::Wifi(Some(network)) => network.name.clone(),
            What::Wifi(None) => tr!("control-wifi-hidden-title"),
            What::Hotspot(_) => tr!("control-hotspot"),
        };
        let title = self.paint.fit(&title, FONT, card.title.size.w);
        let title_w = self.paint.width(&title, FONT);
        canvas.text(
            title,
            FONT,
            Point::from((
                card.title.loc.x + (card.title.size.w - title_w) / 2,
                card.title.loc.y + card.title.size.h / 2,
            )),
            p.white,
        );
        if let Some(at) = card.sub {
            let words = match open.network() {
                Some(network) => tr!("control-wifi-secured-by", kind = network.security.label()),
                None => tr!("control-hotspot-drops-wifi"),
            };
            let room = card.rect.loc.x + card.rect.size.w - SPACE_L - at.x;
            canvas.text(
                self.paint.fit(&words, FONT_SMALL, room),
                FONT_SMALL,
                at,
                p.muted,
            );
        }
        for (rect, part) in &card.hits {
            let mid = rect.loc.y + rect.size.h / 2;
            let pressed = open.press().is_some_and(|p| p.part == Some(*part));
            let centered = |canvas: &mut Canvas,
                            paint: &mut crate::text::Paint,
                            text: String,
                            size: f32,
                            color: [u8; 4]| {
                let w = paint.width(&text, size);
                canvas.text(
                    text,
                    size,
                    Point::from((rect.loc.x + (rect.size.w - w) / 2, mid)),
                    color,
                );
            };
            match *part {
                Part::Cancel => {
                    centered(
                        &mut canvas,
                        &mut self.paint,
                        tr!("control-cancel"),
                        FONT,
                        p.white,
                    );
                    canvas.shape(
                        *rect,
                        rect.size.h / 2,
                        if pressed { p.track } else { p.raised },
                    );
                }
                Part::Join => {
                    centered(
                        &mut canvas,
                        &mut self.paint,
                        open.answer_word(),
                        FONT,
                        if ready { p.white } else { p.muted },
                    );
                    canvas.shape(
                        *rect,
                        rect.size.h / 2,
                        if ready { p.accent } else { p.raised },
                    );
                }
                Part::Name | Part::Password => {
                    let secret = *part == Part::Password;
                    let typed = if secret { &password } else { &name };
                    let shown_text = if secret && !open.peek {
                        "•".repeat(typed.chars().count())
                    } else {
                        typed.clone()
                    };
                    let room = rect.size.w - 2 * SPACE_M;
                    let x = rect.loc.x + SPACE_M;
                    let focused = open.focus == *part && open.up();
                    if shown_text.is_empty() {
                        canvas.text(
                            if secret {
                                tr!("control-password")
                            } else {
                                tr!("control-wifi-name")
                            },
                            FONT,
                            Point::from((x, mid)),
                            p.muted,
                        );
                        if focused {
                            canvas.shape(
                                Rectangle::new(
                                    (x - 2, mid - line_h(FONT, 1.0) / 2).into(),
                                    (2, line_h(FONT, 1.0)).into(),
                                ),
                                1,
                                p.white,
                            );
                        }
                    } else {
                        // Too long for the field, its end is what shows.
                        let mut text = shown_text;
                        while self.paint.width(&text, FONT) > room && text.chars().count() > 1 {
                            text = text.chars().skip(1).collect();
                        }
                        let w = self.paint.width(&text, FONT);
                        canvas.text(text, FONT, Point::from((x, mid)), p.white);
                        if focused {
                            canvas.shape(
                                Rectangle::new(
                                    (x + w + 1, mid - line_h(FONT, 1.0) / 2).into(),
                                    (2, line_h(FONT, 1.0)).into(),
                                ),
                                1,
                                p.white,
                            );
                        }
                    }
                    // The password's field runs on under its eye.
                    let whole = if secret {
                        Rectangle::new(rect.loc, (rect.size.w + PEEK_W, rect.size.h).into())
                    } else {
                        *rect
                    };
                    if focused {
                        canvas.rings.push(Shape {
                            rect: whole,
                            radius: 12,
                            color: p.accent,
                            alpha: 1.0,
                        });
                    }
                    canvas.shape(whole, 12, p.field_bg);
                }
                Part::Peek => {
                    let icon = if open.peek {
                        "view-conceal-symbolic"
                    } else {
                        "view-reveal-symbolic"
                    };
                    canvas.marks.push(IconMark {
                        name: icon,
                        rect: Rectangle::new(
                            (rect.loc.x + (rect.size.w - MARK) / 2, mid - MARK / 2).into(),
                            (MARK, MARK).into(),
                        ),
                        alpha: 1.0,
                    });
                }
                Part::Kind(kind) => {
                    let on = open.security == kind;
                    let text = if kind == Security::Open {
                        tr!("control-wifi-security-none")
                    } else {
                        kind.label().to_owned()
                    };
                    centered(
                        &mut canvas,
                        &mut self.paint,
                        text,
                        FONT_SMALL,
                        if on { p.white } else { p.muted },
                    );
                    canvas.shape(*rect, rect.size.h / 2, if on { p.accent } else { p.raised });
                }
            }
        }
        canvas.card(card.rect, RADIUS_LARGE, p.panel_bg, 1.0);
        // It fades in rising to its place.
        let alpha = shown as f32;
        let rise = Point::<i32, Logical>::from((0, ((1.0 - shown) * RISE).round() as i32));
        for t in &mut canvas.texts {
            t.at += rise;
            t.alpha *= alpha;
        }
        for (rect, alpha_of) in canvas
            .shapes
            .iter_mut()
            .chain(&mut canvas.rings)
            .map(|s| (&mut s.rect, &mut s.alpha))
            .chain(canvas.marks.iter_mut().map(|m| (&mut m.rect, &mut m.alpha)))
        {
            rect.loc += rise;
            *alpha_of *= alpha;
        }
        let mut elements = canvas.elements(&mut Draw {
            renderer,
            paint: &mut self.paint,
            icons: &mut self.icons,
            scale,
        });
        // What is behind dims down to the keyboard, which stays as it is.
        let bottom = match self.osk_rect() {
            Some((_, rect)) if here.osk => rect.loc.y,
            _ => here.viewport.loc.y + here.viewport.size.h,
        };
        let backdrop = self
            .join
            .backdrop
            .get_or_insert_with(|| SolidColorBuffer::new((1, 1), [0.0; 4]));
        let above = Rectangle::new(
            here.viewport.loc,
            (here.viewport.size.w, (bottom - here.viewport.loc.y).max(0)).into(),
        );
        elements.push(ShellElement::Solid(crate::draw::solid(
            backdrop,
            above,
            [0.0, 0.0, 0.0, BACKDROP * alpha],
            scale,
            1.0,
        )));
        elements
    }

    pub fn join_state(&mut self) -> Option<subline_ipc::JoinState> {
        let open = self.join.open.as_ref().filter(|o| o.up())?;
        let here = self
            .displays
            .index(&open.output)
            .and_then(|i| self.here(i))?;
        let card = self.join_card(&here)?;
        let (name, password) = self.join_typed()?;
        let ready = self.join_answer().is_some();
        let open = self.join.open.as_ref()?;
        let corner = here.viewport.loc;
        let at = |r: Rectangle<i32, Logical>| {
            [r.loc.x - corner.x, r.loc.y - corner.y, r.size.w, r.size.h]
        };
        Some(subline_ipc::JoinState {
            output: open.output.name(),
            network: open.network().map(|n| n.name.clone()),
            hotspot: open.hotspot().map(|ask| ask.id().to_owned()),
            security: if open.security == Security::Open {
                "none".into()
            } else {
                open.security.label().to_lowercase()
            },
            name,
            password: if open.peek {
                password
            } else {
                "•".repeat(password.chars().count())
            },
            focus: open.focus.id(),
            ready,
            rect: at(card.rect),
            hits: card
                .hits
                .iter()
                .map(|(r, part)| subline_ipc::ControlHit {
                    name: part.id(),
                    rect: at(*r),
                })
                .collect(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view(w: i32, h: i32) -> Rectangle<i32, Logical> {
        Rectangle::new((0, 0).into(), (w, h).into())
    }

    #[test]
    fn the_card_stands_between_the_top_bar_and_the_keyboard() {
        let form = Form {
            sub: true,
            named: false,
            kinds: false,
            asks: true,
            focus: Part::Password,
        };
        let card = card(view(952, 1520), 32, 1000, form, (70, 70), 1.0);
        assert!(
            card.rect.loc.y >= 32 + SPACE_L && card.rect.loc.y + card.rect.size.h <= 1000 - SPACE_L,
            "{:?}",
            card.rect
        );
        assert_eq!(
            card.rect.loc.x + card.rect.size.w / 2,
            476,
            "in the middle across"
        );
        assert!(card.hits.iter().all(|(r, _)| card.rect.contains_rect(*r)));
        assert!(
            card.at(Part::Name).is_none() && card.at(Part::Kind(Security::Sae)).is_none(),
            "a network in sight is neither named nor told its security"
        );
        let (field, eye) = (
            card.at(Part::Password).unwrap(),
            card.at(Part::Peek).unwrap(),
        );
        assert_eq!(
            (field.loc.x + field.size.w, field.loc.y),
            (eye.loc.x, eye.loc.y),
            "the eye at the field's end"
        );
    }

    #[test]
    fn one_that_does_not_tell_its_name_is_named_and_its_security_picked() {
        let form = Form {
            sub: false,
            named: true,
            kinds: true,
            asks: true,
            focus: Part::Name,
        };
        let asked = card(view(952, 1520), 32, 1000, form, (70, 70), 1.0);
        let kinds: Vec<Security> = asked
            .hits
            .iter()
            .filter_map(|(_, p)| {
                if let Part::Kind(k) = p {
                    Some(*k)
                } else {
                    None
                }
            })
            .collect();
        assert_eq!(kinds, Security::PICKED);
        assert!(asked.at(Part::Name).unwrap().loc.y < asked.at(Part::Password).unwrap().loc.y);
        let open = card(
            view(952, 1520),
            32,
            1000,
            Form {
                asks: false,
                ..form
            },
            (70, 70),
            1.0,
        );
        assert!(
            open.at(Part::Password).is_none(),
            "an open one asks no password"
        );
        assert!(open.rect.size.h < asked.rect.size.h);
    }

    #[test]
    fn too_tall_for_the_room_the_field_typed_into_stays_in_it() {
        for ts in [1.0, 1.6] {
            for focus in [Part::Name, Part::Password] {
                let form = Form {
                    sub: false,
                    named: true,
                    kinds: true,
                    asks: true,
                    focus,
                };
                let (top, bottom) = (28, 250);
                let card = card(view(800, 480), top, bottom, form, (70, 70), ts);
                assert!(
                    card.rect.size.h > bottom - top,
                    "the case meant: {:?}",
                    card.rect
                );
                let field = card.at(focus).unwrap();
                assert!(
                    field.loc.y >= top && field.loc.y + field.size.h <= bottom,
                    "{focus:?} at {ts}: {field:?}"
                );
            }
        }
    }

    #[test]
    fn the_hotspots_card_is_its_warning_alone_or_with_its_name_and_password() {
        let asked = Form {
            sub: true,
            named: false,
            kinds: false,
            asks: false,
            focus: Part::Join,
        };
        let confirm = card(view(952, 1520), 32, 1000, asked, (70, 70), 1.0);
        assert!(confirm.sub.is_some());
        assert_eq!(
            confirm.hits.iter().map(|(_, p)| *p).collect::<Vec<_>>(),
            [Part::Cancel, Part::Join]
        );
        let make = card(
            view(952, 1520),
            32,
            1000,
            Form {
                named: true,
                asks: true,
                ..asked
            },
            (70, 70),
            1.0,
        );
        let (sub, name, password) = (
            make.sub.unwrap(),
            make.at(Part::Name).unwrap(),
            make.at(Part::Password).unwrap(),
        );
        assert!(sub.y < name.loc.y && name.loc.y < password.loc.y);
        assert!(make.hits.iter().all(|(_, p)| !matches!(p, Part::Kind(_))));
    }

    #[test]
    fn a_narrow_display_keeps_the_card_inside() {
        let form = Form {
            sub: false,
            named: true,
            kinds: true,
            asks: true,
            focus: Part::Name,
        };
        let card = card(view(360, 720), 28, 400, form, (70, 70), 1.0);
        assert!(card.rect.loc.x >= SPACE_L && card.rect.loc.x + card.rect.size.w <= 360 - SPACE_L);
        assert!(
            card.hits
                .iter()
                .all(|(r, _)| card.rect.contains_rect(*r) && r.size.w > 0)
        );
        assert!(card.title.size.w > 0);
    }
}
