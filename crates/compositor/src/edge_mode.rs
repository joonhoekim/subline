//! Edge mode: the edge zones by keys. The first way picks an edge, the second a third of it,
//! both seen from the middle of the screen: up then up-left is the top edge's left third. The
//! zones show where they lie with what they do, over the dimmed screen.

use std::hash::{Hash, Hasher};
use std::time::Instant;

use smithay::{
    input::keyboard::Keysym,
    output::Output,
    utils::{Logical, Point, Rectangle, Size},
};
use subline_config::{
    EdgeKnobs, Label as _,
    bind::{Bound, Opens},
};
use subline_gesture::{Edge, EdgeZone, TouchEvent, Zone};
use subline_i18n::tr;
use subline_ipc::{Action, EdgeModeState, EdgeModeZone};

use crate::{
    look::pal,
    motion::{Reveal, SETTLED},
    render::ShellElement,
    state::Subline,
    surfaces::{Cx, Draw, Here},
    text::Label,
    theme::{FONT_BODY, FONT_LABEL, FONT_SMALL, RADIUS_LARGE, SPACE_L, SPACE_M, SPACE_S},
    touch::{Claim, TouchTrack},
};

const PLATE: (i32, i32) = (260, 58);
const COMPASS: i32 = 184;
/// How far from the compass's middle its letters are.
const LETTER: f64 = 78.0;
/// How dark the screen goes under the zones.
const SHADE: f32 = 0.45;
/// What is not to be picked now, and a zone that does nothing.
const ASIDE: f32 = 0.35;
/// A way key this soon after a zone was picked is the rest of the chord that picked it [us].
const TAIL: u64 = 150_000;

/// The way a key points, as the edge it points to.
fn way(sym: Keysym) -> Option<Edge> {
    match sym {
        Keysym::i | Keysym::I | Keysym::Up | Keysym::KP_Up => Some(Edge::Top),
        Keysym::k | Keysym::K | Keysym::Down | Keysym::KP_Down => Some(Edge::Bottom),
        Keysym::j | Keysym::J | Keysym::Left | Keysym::KP_Left => Some(Edge::Left),
        Keysym::l | Keysym::L | Keysym::Right | Keysym::KP_Right => Some(Edge::Right),
        _ => None,
    }
}

fn letter(way: Edge) -> &'static str {
    match way {
        Edge::Top => "I",
        Edge::Bottom => "K",
        Edge::Left => "J",
        Edge::Right => "L",
    }
}

/// The key that picks third `zone` once its edge is.
fn way_of_third(zone: EdgeZone) -> Edge {
    match (zone.edge.is_horizontal(), zone.zone) {
        (_, Zone::Center) => zone.edge,
        (true, Zone::First) => Edge::Left,
        (true, Zone::Last) => Edge::Right,
        (false, Zone::First) => Edge::Top,
        (false, Zone::Last) => Edge::Bottom,
    }
}

/// The edge picked so far, and what is held towards its middle third.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
struct Choice {
    edge: Option<Edge>,
    /// The key pointing at the edge pressed again: let go of alone it picks the middle third,
    /// with a key to its side it is half of a chord.
    middle: Option<u32>,
}

impl Choice {
    fn pressed(&mut self, code: u32, way: Edge) -> Option<EdgeZone> {
        let edge = match self.edge {
            Some(edge) if edge == way => {
                self.middle = Some(code);
                return None;
            }
            Some(edge) if edge.is_horizontal() != way.is_horizontal() => edge,
            // The first edge, or the opposite one after all.
            None | Some(_) => {
                *self = Self {
                    edge: Some(way),
                    middle: None,
                };
                return None;
            }
        };
        let zone = if way.is_first() {
            Zone::First
        } else {
            Zone::Last
        };
        self.middle = None;
        Some(EdgeZone { edge, zone })
    }

    fn released(&mut self, code: u32) -> Option<EdgeZone> {
        self.middle.take_if(|held| *held == code)?;
        Some(EdgeZone {
            edge: self.edge?,
            zone: Zone::Center,
        })
    }
}

struct Open {
    output: Output,
    choice: Choice,
    /// What each zone does, in words; none for one that does nothing.
    does: Vec<(EdgeZone, Option<String>)>,
    /// Where each edge's thirds meet.
    splits: subline_gesture::Splits,
    text: f64,
    reveal: Reveal,
    /// A finger or the button down, and the zone it is on.
    hold: Option<Claim<Option<EdgeZone>>>,
}

impl Open {
    fn does(&self, zone: EdgeZone) -> Option<&str> {
        self.does
            .iter()
            .find(|(z, _)| *z == zone)
            .and_then(|(_, does)| does.as_deref())
    }

    fn plate(&self, area: Rectangle<i32, Logical>, zone: EdgeZone) -> Rectangle<i32, Logical> {
        plate(area, self.splits.span(zone), zone, self.text)
    }

    fn zone_at(&self, here: &Here, pos: Point<f64, Logical>) -> Option<EdgeZone> {
        EdgeZone::ALL.into_iter().find(|&zone| {
            self.does(zone).is_some() && self.plate(here.work_area(), zone).to_f64().contains(pos)
        })
    }
}

/// Where zone `zone` is told of: along its third of the edge of `area`, the sides' between the
/// top's and the bottom's.
fn plate(
    area: Rectangle<i32, Logical>,
    (from, to): (f64, f64),
    zone: EdgeZone,
    text: f64,
) -> Rectangle<i32, Logical> {
    let h = (PLATE.1 as f64 * text.max(1.0)).round() as i32;
    let across = |start: i32, len: i32| {
        (
            start + (len as f64 * from).round() as i32,
            (len as f64 * (to - from)).round() as i32,
        )
    };
    if zone.edge.is_horizontal() {
        let (x, cell) = across(area.loc.x, area.size.w);
        let w = PLATE.0.min(cell - SPACE_S).max(1);
        let y = if zone.edge.is_first() {
            area.loc.y + SPACE_M
        } else {
            area.loc.y + area.size.h - SPACE_M - h
        };
        return Rectangle::new((x + (cell - w) / 2, y).into(), (w, h).into());
    }
    let aside = SPACE_M + h + SPACE_S;
    let (y, cell) = across(area.loc.y + aside, (area.size.h - 2 * aside).max(3));
    let w = PLATE.0.min(area.size.w * 3 / 10).max(1);
    let h = h.min(cell - 2).max(1);
    let x = if zone.edge.is_first() {
        area.loc.x + SPACE_M
    } else {
        area.loc.x + area.size.w - SPACE_M - w
    };
    Rectangle::new((x, y + (cell - h) / 2).into(), (w, h).into())
}

/// What a key does to the mode.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum EdgeModeKey {
    /// Not the mode's: on to who has it otherwise.
    Pass,
    /// A modifier, which the keyboard's state needs.
    Forward,
    Taken,
    Zone(EdgeZone),
}

#[derive(Default)]
pub struct EdgeMode {
    open: Option<Open>,
    /// Closed and fading; keys have already gone on.
    leaving: Option<Open>,
    /// When a key picked a zone, one that does nothing too.
    picked: Option<u64>,
    shade: crate::draw::Solids,
}

impl EdgeMode {
    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    pub fn over(&self, output: &Output) -> bool {
        self.open.as_ref().is_some_and(|o| &o.output == output)
    }

    pub fn animating(&self) -> bool {
        self.leaving.is_some() || self.open.as_ref().is_some_and(|o| o.reveal.is_moving())
    }

    pub fn claims(&self, output: &Output, event: TouchEvent) -> bool {
        let Some(open) = &self.open else { return false };
        match event {
            TouchEvent::Down { .. } => &open.output == output,
            TouchEvent::Motion { slot, .. } | TouchEvent::Up { slot } => {
                open.hold.as_ref().is_some_and(|h| h.track.slot == slot)
            }
            TouchEvent::Cancel => open.hold.is_some(),
            TouchEvent::Frame => false,
        }
    }

    pub fn render<R>(&mut self, cx: &Cx, draw: &mut Draw<R>) -> Vec<ShellElement<R>>
    where
        R: crate::bake::Bake,
    {
        let Self {
            open,
            leaving,
            shade,
            ..
        } = self;
        let Some(open) = open
            .as_ref()
            .or(leaving.as_ref())
            .filter(|o| o.output == cx.output)
        else {
            return Vec::new();
        };
        let alpha = open.reveal.value(cx.frame).clamp(0.0, 1.0) as f32;
        if alpha <= 0.0 {
            return Vec::new();
        }
        let mut elements = Vec::new();
        for zone in EdgeZone::ALL {
            elements.extend(zone_elements(cx, draw, open, zone, alpha));
        }
        elements.extend(compass_elements(cx, draw, open.choice.edge, alpha));
        let [r, g, b, _] = pal().scrim;
        let color = [r, g, b].map(|c| c as f32 / 255.0);
        elements.push(ShellElement::Solid(shade.nth(
            0,
            cx.viewport,
            [color[0], color[1], color[2], 1.0],
            draw.scale,
            SHADE * alpha,
        )));
        elements
    }
}

fn zone_elements<R>(
    cx: &Cx,
    draw: &mut Draw<R>,
    open: &Open,
    zone: EdgeZone,
    alpha: f32,
) -> Vec<ShellElement<R>>
where
    R: crate::bake::Bake,
{
    let Draw {
        renderer,
        paint,
        scale,
        ..
    } = draw;
    let (renderer, scale) = (&mut **renderer, *scale);
    let p = pal();
    let rect = open.plate(cx.work_area(), zone);
    let does = open.does(zone);
    let now = open.choice.edge.is_none_or(|edge| edge == zone.edge);
    let alpha = if now && does.is_some() {
        alpha
    } else {
        alpha * ASIDE
    };
    let held = open.hold.as_ref().is_some_and(|h| h.on == Some(zone));
    let third = letter(way_of_third(zone));
    let keys = match open.choice.edge {
        Some(edge) if edge == zone.edge => third.to_owned(),
        _ => format!("{} → {third}", letter(zone.edge)),
    };
    let nothing = tr!("edge-mode-nothing");
    let does = paint.fit(
        does.unwrap_or(&nothing),
        FONT_LABEL,
        rect.size.w - 2 * SPACE_M,
    );
    let mut elements = Vec::new();
    let middle = rect.loc.y + rect.size.h / 2;
    let label = paint.label(&does, FONT_LABEL, p.white, scale);
    let x = |w: i32| rect.loc.x + (rect.size.w - w) / 2;
    let at = Point::from((x(label.size.w), middle - label.size.h));
    elements.extend(label.shell(renderer, at, scale, alpha));
    let label = paint.label(&keys, FONT_SMALL, p.dim, scale);
    let at = Point::from((x(label.size.w), middle + 1));
    elements.extend(label.shell(renderer, at, scale, alpha));
    elements.extend(crate::parts::card(
        paint,
        renderer,
        rect,
        crate::parts::radius(14),
        solid(if held { p.raised } else { p.osd_bg }),
        scale,
        alpha,
    ));
    elements
}

/// What lies under a card is not to be read through it.
fn solid([r, g, b, _]: [u8; 4]) -> [u8; 4] {
    [r, g, b, 255]
}

/// The eight ways from the middle, those that pick something now lit, and what to press.
fn compass_elements<R>(
    cx: &Cx,
    draw: &mut Draw<R>,
    edge: Option<Edge>,
    alpha: f32,
) -> Vec<ShellElement<R>>
where
    R: crate::bake::Bake,
{
    let Draw {
        renderer,
        paint,
        scale,
        ..
    } = draw;
    let (renderer, scale) = (&mut **renderer, *scale);
    let p = pal();
    let area = cx.work_area();
    let room = area.size.w * 38 / 100;
    let title = match edge {
        None => tr!("edge-mode-edge"),
        Some(_) => tr!("edge-mode-third"),
    };
    let hint = tr!("edge-mode-hint");
    let title = paint.fit(&title, FONT_BODY, room - 2 * SPACE_M);
    let hint = paint.fit(&hint, FONT_SMALL, room - 2 * SPACE_M);
    let words = [(title, FONT_BODY, p.white), (hint, FONT_SMALL, p.dim)];
    let sizes = [0, 1].map(|i| paint.label(&words[i].0, words[i].1, words[i].2, scale).size);
    let w = COMPASS.max(sizes[0].w).max(sizes[1].w) + 2 * SPACE_L;
    let h = COMPASS + SPACE_S + sizes[0].h + sizes[1].h + SPACE_S + 2 * SPACE_L;
    let card = Rectangle::<i32, Logical>::new(
        (
            area.loc.x + (area.size.w - w) / 2,
            area.loc.y + (area.size.h - h) / 2,
        )
            .into(),
        (w, h).into(),
    );
    let middle =
        Point::<i32, Logical>::from((card.loc.x + w / 2, card.loc.y + SPACE_L + COMPASS / 2));
    let mut elements = Vec::new();
    let mut y = card.loc.y + SPACE_L + COMPASS + SPACE_S;
    for ((text, font, color), size) in words.iter().zip(sizes) {
        let at = Point::from((card.loc.x + (w - size.w) / 2, y));
        elements.extend(
            paint
                .label(text, *font, *color, scale)
                .shell(renderer, at, scale, alpha),
        );
        y += size.h + SPACE_S;
    }
    for way in Edge::ALL {
        let opposite = edge.is_some_and(|e| e != way && e.is_horizontal() == way.is_horizontal());
        let label = paint.label(
            letter(way),
            FONT_BODY,
            if opposite { p.faint } else { p.white },
            scale,
        );
        let (dx, dy) = match way {
            Edge::Top => (0.0, -LETTER),
            Edge::Bottom => (0.0, LETTER),
            Edge::Left => (-LETTER, 0.0),
            Edge::Right => (LETTER, 0.0),
        };
        let at = middle + Point::from((dx as i32 - label.size.w / 2, dy as i32 - label.size.h / 2));
        elements.extend(label.shell(renderer, at, scale, alpha));
    }
    let mut key = std::collections::hash_map::DefaultHasher::new();
    ("edge-mode", edge, crate::look::generation()).hash(&mut key);
    let size: Size<i32, Logical> = (COMPASS, COMPASS).into();
    let arrows = paint.figure(key.finish(), scale, || {
        Label::from_svg(&compass(edge), size, scale)
    });
    let at = middle - Point::from((COMPASS / 2, COMPASS / 2));
    elements.extend(arrows.shell(renderer, at, scale, alpha));
    elements.extend(crate::parts::card(
        paint,
        renderer,
        card,
        crate::parts::radius(RADIUS_LARGE),
        solid(p.osd_bg),
        scale,
        alpha,
    ));
    elements
}

/// Eight arrows out of the middle, clockwise from up.
fn compass(edge: Option<Edge>) -> String {
    let towards = |edge: Edge| match edge {
        Edge::Top => 0,
        Edge::Right => 2,
        Edge::Bottom => 4,
        Edge::Left => 6,
    };
    let p = pal();
    let hex = |c: [u8; 4]| format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2]);
    let (lit, unlit) = (if edge.is_some() { p.accent } else { p.white }, p.faint);
    let arrows: String = (0..8)
        .map(|i| {
            let on = match edge {
                None => i % 2 == 0,
                Some(edge) => [7, 0, 1].contains(&((i + 8 - towards(edge)) % 8)),
            };
            format!(
                "<path transform='rotate({} 92 92)' stroke='{}' d='M92 72V38M84 46l8-8 8 8'/>",
                i * 45,
                hex(if on { lit } else { unlit })
            )
        })
        .collect();
    format!(
        "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 {COMPASS} {COMPASS}'><g fill='none' stroke-width='3' stroke-linecap='round' stroke-linejoin='round'>{arrows}</g><circle cx='92' cy='92' r='4' fill='{}'/></svg>",
        hex(p.white)
    )
}

impl Subline {
    /// The action: up on the display at hand, or away again.
    pub fn edge_mode_toggle(&mut self) {
        if self.edge_mode.is_open() {
            self.edge_mode_cancel();
            return;
        }
        if self.modal().is_some()
            || self.chooser.is_open()
            || self.capture_mode.is_open()
            || self.picker.is_open()
        {
            self.cue(crate::feedback::Cue::Refused);
            return;
        }
        let Some(output) = self.current_output().cloned() else {
            return;
        };
        self.switcher_cancel();
        let does = EdgeZone::ALL
            .into_iter()
            .map(|zone| {
                let bound = self.edge_zone_bound(zone);
                let does = bound.map(|bound| match bound {
                    Bound::Drawer(_) => self.drawer_words(zone),
                    bound => self.bound_words(&bound),
                });
                (zone, does)
            })
            .collect();
        let mut reveal = Reveal::at(0.0);
        reveal.aim(true, Instant::now(), self.recognizer.config.spring_omega);
        self.edge_mode.leaving = None;
        self.edge_mode.picked = None;
        self.edge_mode.open = Some(Open {
            output,
            choice: Choice::default(),
            does,
            splits: self.recognizer.config.zones,
            text: self.settings.number("appearance.text_scale"),
            reveal,
            hold: None,
        });
        self.request_redraw();
    }

    pub fn edge_mode_cancel(&mut self) {
        if let Some(mut open) = self.edge_mode.open.take() {
            open.reveal
                .aim(false, Instant::now(), self.recognizer.config.spring_omega);
            self.edge_mode.leaving = Some(open);
            self.request_redraw();
        }
    }

    /// What zone `zone` is bound to, from its settings; none when nothing.
    fn edge_zone_bound(&self, zone: EdgeZone) -> Option<Bound> {
        let knob = EdgeKnobs::of(zone.edge).zones[zone.zone as usize];
        Bound::parse(self.settings.text(knob)).filter(|b| *b != Bound::Unbind)
    }

    /// Does at once what a pull of zone `zone` does.
    pub fn edge_zone_perform(&mut self, zone: EdgeZone) {
        let Some(bound) = self.edge_zone_bound(zone) else {
            return;
        };
        tracing::debug!(zone = zone.name(), %bound, "edge mode");
        self.perform_bound(match bound {
            Bound::Drawer(_) => Bound::DrawerAt(zone),
            bound => bound,
        });
    }

    fn bound_words(&mut self, bound: &Bound) -> String {
        match bound {
            Bound::Action(action) => action.label(),
            Bound::Spawn(command) => self.command_words(command),
            Bound::Cell(at) => tr!("edge-mode-cell", at = at.to_string()),
            Bound::Grid(n) => tr!("edge-mode-grid", n = *n),
            Bound::SendToGrid(n) => tr!("edge-mode-send-to-grid", n = *n),
            Bound::Open(opens) => self.opens_words(opens),
            Bound::Drawer(Opens::Nothing) => tr!("edge-mode-drawer"),
            Bound::Drawer(opens) => tr!("edge-mode-in-drawer", what = self.opens_words(opens)),
            Bound::DrawerAt(zone) => self.drawer_words(*zone),
            Bound::Unbind => tr!("edge-mode-nothing"),
        }
    }

    /// Zone `zone`'s drawer: by the app in it, else by what it opens.
    fn drawer_words(&mut self, zone: EdgeZone) -> String {
        if let Some(app) = self.drawer_app_at(zone) {
            let what = self.home.name_of_app(&app).unwrap_or(app);
            return tr!("edge-mode-in-drawer", what = what);
        }
        match self.edge_zone_bound(zone) {
            Some(bound @ Bound::Drawer(_)) => self.bound_words(&bound),
            _ => tr!("edge-mode-drawer"),
        }
    }

    fn opens_words(&mut self, opens: &Opens) -> String {
        match opens {
            Opens::Nothing => String::new(),
            Opens::Terminal(command) if command.is_empty() => tr!("edge-mode-terminal"),
            Opens::Terminal(command) => command.clone(),
            Opens::Files => tr!("edge-mode-files"),
            Opens::Browser => tr!("edge-mode-browser"),
            Opens::Spawn(command) => self.command_words(command),
        }
    }

    /// The app a command starts, by its name; else the command.
    fn command_words(&mut self, command: &str) -> String {
        self.home
            .name_of_command(command)
            .unwrap_or_else(|| command.to_owned())
    }

    /// A key pressed, by its unshifted symbol, and the shortcut on it.
    pub fn edge_mode_key(&mut self, code: u32, sym: Keysym, bound: Option<&Bound>) -> EdgeModeKey {
        let now = self.input_now();
        let way = way(sym);
        let picked = self.edge_mode.picked;
        if way.is_some() && picked.is_some_and(|at| now.saturating_sub(at) < TAIL) {
            return EdgeModeKey::Taken;
        }
        let Some(open) = &mut self.edge_mode.open else {
            return EdgeModeKey::Pass;
        };
        if let Some(way) = way {
            let zone = open.choice.pressed(code, way);
            self.request_redraw();
            return zone.map_or(EdgeModeKey::Taken, |zone| self.edge_mode_pick(zone));
        }
        match crate::switcher::key_while_open(sym) {
            crate::switcher::SwitcherKey::Pass => EdgeModeKey::Forward,
            crate::switcher::SwitcherKey::Cancel => {
                self.edge_mode_cancel();
                EdgeModeKey::Taken
            }
            _ if sym == Keysym::BackSpace => {
                open.choice = Choice::default();
                self.request_redraw();
                EdgeModeKey::Taken
            }
            _ => match bound {
                None => EdgeModeKey::Taken,
                // Its own puts it away by itself.
                Some(Bound::Action(Action::EdgeMode)) => EdgeModeKey::Pass,
                Some(_) => {
                    self.edge_mode_cancel();
                    EdgeModeKey::Pass
                }
            },
        }
    }

    /// A key let go of: the zone it picks by that.
    pub fn edge_mode_released(&mut self, code: u32) -> Option<EdgeZone> {
        let zone = self.edge_mode.open.as_mut()?.choice.released(code)?;
        match self.edge_mode_pick(zone) {
            EdgeModeKey::Zone(zone) => Some(zone),
            _ => None,
        }
    }

    /// Zone `zone` picked: the mode closes on it, or stays when it does nothing.
    fn edge_mode_pick(&mut self, zone: EdgeZone) -> EdgeModeKey {
        let does = self
            .edge_mode
            .open
            .as_ref()
            .is_some_and(|o| o.does(zone).is_some());
        self.edge_mode.picked = Some(self.input_now());
        if !does {
            self.cue(crate::feedback::Cue::Refused);
            return EdgeModeKey::Taken;
        }
        self.edge_mode_cancel();
        EdgeModeKey::Zone(zone)
    }

    /// A finger or the mouse: let go of on the zone it landed on it does what that does, and
    /// away from them all the mode closes.
    pub fn edge_mode_touch(&mut self, here: &Here, event: TouchEvent) {
        let window = self.recognizer.config.velocity_window_us;
        let Some(open) = &mut self.edge_mode.open else {
            return;
        };
        match event {
            TouchEvent::Down { slot, x, y } if open.hold.is_none() => {
                let at = here.at(x, y);
                open.hold = Some(Claim {
                    track: TouchTrack::new(slot, at, window),
                    on: open.zone_at(here, at),
                });
            }
            TouchEvent::Motion { x, y, .. } => {
                if let Some(hold) = &mut open.hold {
                    hold.track.last = here.at(x, y);
                }
            }
            TouchEvent::Up { .. } => {
                let Some(Claim { track, on }) = open.hold.take() else {
                    return;
                };
                match (on, open.zone_at(here, track.last)) {
                    (Some(zone), Some(now)) if zone == now => {
                        self.cue(crate::feedback::Cue::Tap);
                        self.edge_mode_cancel();
                        self.edge_zone_perform(zone);
                    }
                    (None, _) => self.edge_mode_cancel(),
                    (Some(_), _) => {}
                }
            }
            TouchEvent::Cancel => open.hold = None,
            TouchEvent::Down { .. } | TouchEvent::Frame => return,
        }
        self.request_redraw();
    }

    /// The mode goes when its display is no longer the one at hand or something else takes the
    /// screen.
    pub fn edge_mode_tick(&mut self, now: Instant) {
        let gone = self.edge_mode.open.as_ref().is_some_and(|o| {
            self.current_output() != Some(&o.output)
                || self.modal().is_some()
                || self.chooser.is_open()
                || self.capture_mode.is_open()
                || self.picker.is_open()
        });
        if gone {
            self.edge_mode_cancel();
        }
        if let Some(open) = &mut self.edge_mode.open {
            open.reveal.settled(now, SETTLED);
        }
        if self
            .edge_mode
            .leaving
            .as_mut()
            .is_some_and(|l| l.reveal.settled(now, SETTLED))
        {
            self.edge_mode.leaving = None;
        }
    }

    pub fn edge_mode_state(&self) -> Option<EdgeModeState> {
        let open = self.edge_mode.open.as_ref()?;
        let here = self
            .displays
            .index(&open.output)
            .and_then(|i| self.here(i))?;
        Some(EdgeModeState {
            output: open.output.name(),
            edge: open.choice.edge.map(|edge| {
                let zone = Zone::Center;
                let name = EdgeZone { edge, zone }.name();
                name.split_once('.')
                    .map_or(name, |(edge, _)| edge)
                    .to_owned()
            }),
            zones: open
                .does
                .iter()
                .map(|(zone, does)| {
                    let r = open.plate(here.work_area(), *zone);
                    let at = r.loc - here.viewport.loc;
                    EdgeModeZone {
                        zone: zone.name().to_owned(),
                        does: does.clone(),
                        rect: [at.x, at.y, r.size.w, r.size.h],
                    }
                })
                .collect(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Keys down (true) or up, by the letter, from nothing picked to the zone picked.
    fn after(keys: &[(char, bool)]) -> Option<EdgeZone> {
        let mut choice = Choice::default();
        for &(key, down) in keys {
            let code = key as u32;
            let zone = if down {
                choice.pressed(code, way(Keysym::from_char(key)).unwrap())
            } else {
                choice.released(code)
            };
            if zone.is_some() {
                return zone;
            }
        }
        None
    }

    fn tapped(keys: &str) -> Option<EdgeZone> {
        after(
            &keys
                .chars()
                .flat_map(|k| [(k, true), (k, false)])
                .collect::<Vec<_>>(),
        )
    }

    #[test]
    fn an_edge_then_the_way_from_the_middle() {
        assert_eq!(tapped("i"), None);
        assert_eq!(tapped("ij"), Some(EdgeZone::TOP_LEFT));
        assert_eq!(tapped("ii"), Some(EdgeZone::TOP_CENTER));
        assert_eq!(tapped("il"), Some(EdgeZone::TOP_RIGHT));
        assert_eq!(tapped("kj"), Some(EdgeZone::BOTTOM_LEFT));
        assert_eq!(tapped("kk"), Some(EdgeZone::BOTTOM_CENTER));
        assert_eq!(tapped("ji"), Some(EdgeZone::LEFT_TOP));
        assert_eq!(tapped("jj"), Some(EdgeZone::LEFT_CENTER));
        assert_eq!(tapped("jk"), Some(EdgeZone::LEFT_BOTTOM));
        assert_eq!(tapped("ll"), Some(EdgeZone::RIGHT_CENTER));
        assert_eq!(tapped("lk"), Some(EdgeZone::RIGHT_BOTTOM));
    }

    #[test]
    fn a_corner_by_a_chord_whichever_key_lands_first() {
        let (down, up) = (true, false);
        for chord in [['i', 'j'], ['j', 'i']] {
            assert_eq!(
                after(&[('i', down), ('i', up), (chord[0], down), (chord[1], down)]),
                Some(EdgeZone::TOP_LEFT),
                "{chord:?}"
            );
        }
        assert_eq!(
            after(&[('j', down), ('j', up), ('j', down), ('k', down)]),
            Some(EdgeZone::LEFT_BOTTOM)
        );
        // The first key never let go of.
        assert_eq!(after(&[('i', down), ('j', down)]), Some(EdgeZone::TOP_LEFT));
        assert_eq!(after(&[('i', down), ('i', up)]), None);
    }

    #[test]
    fn the_opposite_way_changes_the_edge() {
        assert_eq!(tapped("ik"), None);
        assert_eq!(tapped("ikj"), Some(EdgeZone::BOTTOM_LEFT));
        let (down, up) = (true, false);
        assert_eq!(
            after(&[('i', down), ('i', up), ('i', down), ('k', down), ('i', up)]),
            None,
            "what was held towards the edge left picks nothing"
        );
    }

    #[test]
    fn arrows_and_letters_are_the_same_ways() {
        for (letter, arrow) in [
            (Keysym::i, Keysym::Up),
            (Keysym::k, Keysym::Down),
            (Keysym::j, Keysym::Left),
            (Keysym::l, Keysym::Right),
        ] {
            assert_eq!(way(letter), way(arrow));
        }
        assert_eq!(way(Keysym::a), None);
    }

    #[test]
    fn a_third_is_picked_by_the_key_shown_on_it() {
        for zone in EdgeZone::ALL {
            let keys = format!("{}{}", letter(zone.edge), letter(way_of_third(zone)));
            assert_eq!(tapped(&keys.to_lowercase()), Some(zone));
        }
    }

    #[test]
    fn the_zones_lie_apart_along_their_edges() {
        let splits = subline_gesture::Splits::DEFAULT;
        for (w, h, text) in [
            (1920, 1040, 1.0),
            (3440, 1400, 1.6),
            (1280, 740, 1.25),
            (600, 960, 1.0),
        ] {
            let area = Rectangle::<i32, Logical>::new((0, 32).into(), (w, h).into());
            let plates = EdgeZone::ALL.map(|z| (z, plate(area, splits.span(z), z, text)));
            for (i, (a, r)) in plates.iter().enumerate() {
                assert!(area.contains_rect(*r), "{w}x{h} {}: {r:?}", a.name());
                for (b, s) in &plates[i + 1..] {
                    assert!(!r.overlaps(*s), "{w}x{h}: {} on {}", a.name(), b.name());
                }
            }
        }
    }
}
