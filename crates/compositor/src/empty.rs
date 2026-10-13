//! What an empty cell (or home with no windows at all) shows: home, nothing but the background
//! and the dock, or the cell's cover. Over nothing or the cover home comes up from below,
//! following the finger, and goes back down the same way.

use std::time::Instant;

use smithay::utils::{Logical, Point, Rectangle, Size};
use subline_gesture::{projected, rubber_band};
use subline_ipc::View;

use crate::theme::{DIM, FONT, FONT_CLOCK, FONT_DATE, WHITE};
use crate::{
    bake::{Bake, Textures, bake_into},
    home::HomeSlot,
    motion::Slide,
    render::ShellElement,
    ribbon::Mode,
    state::Subline,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Content {
    Home,
    None,
    Cover,
}

impl Content {
    pub fn name(self) -> &'static str {
        match self {
            Self::Home => "home",
            Self::None => "none",
            Self::Cover => "cover",
        }
    }
}

/// Covers kept drawn, the current cell's and the ones a swipe brings in and out.
const KEPT: usize = 6;
const NAME_FONT: f32 = 40.0;
const PAD: i32 = 16;
const MAP_CELL: i32 = 16;
const MAP_GAP: i32 = 5;
const HINT_H: i32 = 72;
const MAP_OTHER: [u8; 4] = [90, 94, 104, 255];

#[derive(Default)]
pub struct Empty {
    /// 0 shows the content, 1 home pulled all the way up over it.
    pub raise: Slide,
    /// The workspace the raise belongs to; another one starts from its content.
    at: usize,
    covers: Vec<(usize, Textures<CoverKey>)>,
    /// How many times a cover has been drawn into its texture.
    pub bakes: u64,
}

#[derive(PartialEq)]
struct CoverKey {
    view: Size<i32, Logical>,
    top: i32,
    scale: u64,
    clock: String,
    date: String,
    name: String,
    /// Rows, columns, row and column of the cell; a single column for fixed workspaces.
    place: Option<(usize, usize, usize, usize)>,
    /// On a touch display, where home is pulled up; elsewhere it is clicked.
    touch: bool,
}

impl Subline {
    pub fn empty_content(&self) -> Content {
        if self.settings.flag("empty.follow_physical") {
            return if self.keyboard_attached { Content::None } else { Content::Home };
        }
        match self.settings.choice("empty.content") {
            "none" => Content::None,
            "cover" => Content::Cover,
            _ => Content::Home,
        }
    }

    /// Nothing is open where home is now: in kept modes the current cell, otherwise anywhere.
    fn at_rest(&self) -> bool {
        if self.layout().kept() { self.layout().active_is_empty() } else { !self.has_windows() }
    }

    /// Home stands on the current place in for an empty cell's content, which is not home.
    pub fn empty_applies(&self) -> bool {
        self.desk.shell.view == View::Home && self.at_rest() && self.empty_content() != Content::Home
    }

    /// The content is up, home put away (or on its way).
    pub fn empty_shown(&self) -> bool {
        self.empty_applies() && self.desk.empty.raise.target == 0.0
    }

    /// How much of home a slot shows: all of it, unless the cell's content stands in for it.
    pub fn home_share(&self, slot: &HomeSlot, now: Instant) -> f64 {
        match (slot.rest && self.empty_content() != Content::Home, slot.active) {
            (false, _) => 1.0,
            (true, true) => self.desk.empty.raise.value(now).clamp(0.0, 1.0),
            (true, false) => 0.0,
        }
    }

    /// What the IPC state reports the current place shows, when it is an empty one.
    pub fn empty_state(&self) -> Option<&'static str> {
        (self.desk.shell.view == View::Home && self.at_rest()).then(|| match self.empty_content() {
            _ if self.desk.empty.raise.target == 1.0 => "home",
            content => content.name(),
        })
    }

    /// Home up over the content (`true`) or put away, from wherever it is now.
    /// Over an empty cell's content every tap is the cell's: the cover's hint raises home.
    pub fn empty_tap(&mut self, pos: Point<f64, Logical>) -> bool {
        if !self.empty_shown() {
            return false;
        }
        if self.empty_content() == Content::Cover && self.cover_hint().is_some_and(|r| r.to_f64().contains(pos)) {
            self.empty_raise(true, 0.0);
        }
        true
    }

    pub fn empty_raise(&mut self, up: bool, velocity: f64) {
        let (now, omega) = (Instant::now(), self.recognizer.config.spring_omega);
        self.desk.empty.at = self.layout().active_workspace();
        self.desk.empty.raise.go(if up { 1.0 } else { 0.0 }, velocity, now, omega);
        if !up {
            self.home_search_end();
        }
        self.request_redraw();
    }

    /// Another place, a window opened, or the overview: the next empty place starts from its content.
    pub fn empty_settle(&mut self) {
        let active = self.layout().active_workspace();
        if self.desk.empty.at != active || !self.at_rest() || self.desk.shell.view == View::Overview {
            self.desk.empty.at = active;
            self.desk.empty.raise = Slide::at(0.0);
        }
    }

    pub fn empty_tick(&mut self, now: Instant) {
        self.desk.empty.raise.settled(now, crate::motion::SETTLED);
    }

    pub fn empty_animating(&self) -> bool {
        self.desk.empty.raise.motion.is_moving()
    }

    /// A finger on the content, or pulling home back down from the top of its grid, moves home
    /// with it; returns where the raise starts. `down`: the finger's first move is downward.
    pub fn empty_drag_begin(&mut self, down: bool) -> Option<f64> {
        if !self.empty_applies() {
            return None;
        }
        let up = self.desk.empty.raise.target == 1.0;
        if up && !(down && self.home_at_top()) {
            return None;
        }
        let base = self.desk.empty.raise.value(Instant::now());
        self.desk.empty.raise.hold(base);
        Some(base)
    }

    /// `dy`: how far the finger has gone down since it started, in logical px.
    pub fn empty_drag(&mut self, base: f64, dy: f64) {
        let Some(view) = self.viewport() else { return };
        let raw = base - dy / view.size.h as f64;
        let shown = if raw > 1.0 {
            1.0 + rubber_band(raw - 1.0, crate::theme::GIVE)
        } else if raw < 0.0 {
            -rubber_band(-raw, crate::theme::GIVE)
        } else {
            raw
        };
        self.desk.empty.raise.hold(shown);
        self.request_redraw();
    }

    /// `velocity`: the finger's, down positive, logical px/s.
    pub fn empty_drag_end(&mut self, velocity: f64) {
        let Some(view) = self.viewport() else { return };
        let config = &self.recognizer.config;
        let (decel, fraction) = (config.projection_decel_s, config.commit_fraction);
        let v = -velocity / view.size.h as f64;
        let now = Instant::now();
        let to = projected(self.desk.empty.raise.value(now), v, decel);
        let up = if self.desk.empty.raise.target == 0.0 { to > fraction } else { to > 1.0 - fraction };
        let inside = (0.0..=1.0).contains(&self.desk.empty.raise.value(now));
        self.empty_raise(up, if inside { v } else { 0.0 });
    }

    /// The bottom edge pulled `progress` of the screen's height up over the content.
    pub fn empty_edge_drag(&mut self, progress: f64) {
        if self.empty_shown() {
            self.desk.empty.raise.hold(progress.clamp(0.0, 1.0));
        }
    }

    /// Where a tap on the cover brings home up.
    pub fn cover_hint(&self) -> Option<Rectangle<i32, Logical>> {
        let view = self.viewport()?;
        let bottom = view.loc.y + view.size.h - crate::dock::DOCK_H - 8;
        Some(Rectangle::new((view.loc.x, bottom - HINT_H).into(), (view.size.w, HINT_H).into()))
    }

    /// Cell (or workspace) `index` of the grid at hand by its name, or its number.
    pub fn cell_name(&self, index: usize) -> String {
        self.settings.cell_names(self.grid_at_hand()).get(index).filter(|n| !n.is_empty()).cloned().unwrap_or_else(|| format!("워크스페이스 {}", index + 1))
    }

    fn cover_key(&self, index: usize, scale: f64) -> Option<CoverKey> {
        let view = self.viewport()?;
        let place = match self.layout().mode() {
            Mode::Grid { rows, columns } => Some((rows, columns, index / columns, index % columns)),
            Mode::Fixed(count) => Some((count, 1, index, 0)),
            Mode::Dynamic => None,
        };
        Some(CoverKey {
            view: view.size,
            top: self.insets().top,
            scale: scale.to_bits(),
            clock: crate::time::clock(),
            date: crate::time::date(),
            name: self.cell_name(index),
            place,
            touch: self.on_touch_display(),
        })
    }

    /// Each empty cell's cover drawn once into a texture and moved with its cell; pushed up as
    /// home comes up.
    pub fn cover_elements<R>(&mut self, renderer: &mut R, scale: f64) -> Vec<ShellElement<R>>
    where
        R: Bake,
        R::TextureId: Clone + Send + 'static,
    {
        if self.empty_content() != Content::Cover {
            self.desk.empty.covers.clear();
            return Vec::new();
        }
        let Some(view) = self.viewport() else { return Vec::new() };
        let now = self.frame;
        let raise = self.desk.empty.raise.value(now);
        let slots: Vec<(HomeSlot, f64)> = self
            .home_slots(now)
            .into_iter()
            .filter(|s| s.rest)
            .map(|s| (s, if s.active { raise } else { 0.0 }))
            .filter(|(_, r)| *r < 0.999)
            .collect();
        let context = renderer.context_id();
        let size = view.size.to_f64().to_physical(scale).to_i32_round();
        let mut elements = Vec::new();
        for (n, (slot, raise)) in slots.into_iter().enumerate() {
            let Some(key) = self.cover_key(slot.index, scale) else { continue };
            let found = self.desk.empty.covers.iter().position(|(i, _)| *i == slot.index);
            let mut entry = match found {
                Some(at) => self.desk.empty.covers.remove(at),
                None => (slot.index, Textures::default()),
            };
            if !R::kept(&mut entry.1).as_ref().is_some_and(|b| b.shows(&key, &context)) {
                let content = self.cover_content(renderer, scale, &key);
                if bake_into(renderer, R::kept(&mut entry.1), key, size, scale, &content) {
                    self.desk.empty.bakes += 1;
                }
            }
            if let Some(baked) = R::kept(&mut entry.1).as_mut() {
                let lift = (raise * view.size.h as f64).round() as i32;
                elements.push(baked.element(n, view.loc + Point::from((slot.dx, slot.dy - lift)), view.size, scale, slot.alpha));
            }
            self.desk.empty.covers.insert(0, entry);
            self.desk.empty.covers.truncate(KEPT);
        }
        elements
    }

    /// The cover in the texture's own coordinates: the clock where home has it, the cell's name,
    /// where the cell is in the grid, and a hint to pull home up.
    fn cover_content<R>(&mut self, renderer: &mut R, scale: f64, key: &CoverKey) -> Vec<ShellElement<R>>
    where
        R: Bake,
        R::TextureId: Clone + Send + 'static,
    {
        let (w, h) = (key.view.w, key.view.h);
        let center_x = w / 2;
        let mut texts: Vec<(String, f32, [u8; 4], i32)> = vec![
            (key.clock.clone(), FONT_CLOCK, WHITE, key.top + PAD),
            (key.date.clone(), FONT_DATE, DIM, key.top + PAD + 70),
        ];
        let name_top = h * 2 / 5 - NAME_FONT as i32;
        let name = self.paint.fit(&key.name, NAME_FONT, w - 2 * PAD);
        texts.push((name, NAME_FONT, WHITE, name_top));
        let hint_bottom = h - crate::dock::DOCK_H - 8;
        let hint = if key.touch { "위로 밀어 홈 열기" } else { "눌러서 홈 열기" };
        texts.push((hint.to_owned(), FONT, DIM, hint_bottom - HINT_H / 2 - FONT as i32 / 2));
        let mut elements = Vec::new();
        for (text, font, color, top) in texts {
            let label = self.paint.label(&text, font, color, scale);
            let loc = Point::from((center_x - label.size.w / 2, top));
            elements.extend(label.element(renderer, loc, scale, 1.0).map(ShellElement::Memory));
        }
        if key.touch {
            let bar = Size::from((36, 5));
            let bar_loc = Point::from((center_x - bar.w / 2, hint_bottom - HINT_H / 2 - FONT as i32 / 2 - 14));
            elements.extend(self.paint.rounded(bar, 2, DIM, scale).element(renderer, bar_loc, scale, 1.0).map(ShellElement::Memory));
        }
        if let Some((rows, columns, row, column)) = key.place {
            let step = MAP_CELL + MAP_GAP;
            let left = center_x - (columns as i32 * step - MAP_GAP) / 2;
            let top = name_top + NAME_FONT as i32 * 5 / 4 + 28;
            for r in 0..rows {
                for c in 0..columns {
                    let color = if (r, c) == (row, column) { WHITE } else { MAP_OTHER };
                    let loc = Point::from((left + c as i32 * step, top + r as i32 * step));
                    let cell = self.paint.rounded((MAP_CELL, MAP_CELL).into(), 4, color, scale);
                    elements.extend(cell.element(renderer, loc, scale, 1.0).map(ShellElement::Memory));
                }
            }
        }
        elements
    }
}
