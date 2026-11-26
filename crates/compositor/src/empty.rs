//! What an empty cell (or home with no windows at all) shows: home, nothing but the background
//! and the dock, or the cell's cover. Over nothing or the cover home comes up from below,
//! following the finger, and goes back down the same way.

use std::time::Instant;

use smithay::utils::{Logical, Point, Rectangle, Size};
use subline_i18n::tr;
use subline_ipc::View;

use crate::look::{Role, role};
use crate::{
    bake::{Bake, Textures, bake_into},
    displays::Desk,
    home::HomeSlot,
    motion::Reveal,
    render::ShellElement,
    state::Subline,
    surfaces::{Cx, Draw, Here},
    tile::Layout,
};
use crate::{
    look::pal,
    theme::{FONT, FONT_CLOCK, FONT_DATE},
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

#[derive(Default)]
pub struct Empty {
    /// 0 shows the content, 1 home pulled all the way up over it.
    pub raise: Reveal,
    /// The cell the raise belongs to; another one starts from its content.
    at: usize,
    covers: Vec<(usize, Textures<CoverKey>)>,
    /// How many times a cover has been drawn into its texture.
    pub bakes: u64,
}

impl crate::bake::Picture for CoverKey {
    const KIND: &'static str = "cover";
}

#[derive(PartialEq)]
struct CoverKey {
    view: Size<i32, Logical>,
    top: i32,
    scale: u64,
    /// `appearance.text_scale`.
    text: u64,
    clock: String,
    date: String,
    name: String,
    /// Rows, columns, row and column of the cell.
    place: (usize, usize, usize, usize),
    /// On a touch display, where home is pulled up; elsewhere it is clicked.
    touch: bool,
    /// The bottom edge's band, which the dock and the hint stand above.
    band: i32,
}

/// What an empty place shows, by the settings: with `empty.follow_physical`, home without a
/// keyboard and nothing with one.
pub fn content(settings: &subline_config::Settings, keyboard_attached: bool) -> Content {
    if settings.flag("empty.follow_physical") {
        return if keyboard_attached {
            Content::None
        } else {
            Content::Home
        };
    }
    match settings.choice("empty.content") {
        "none" => Content::None,
        "cover" => Content::Cover,
        _ => Content::Home,
    }
}

/// Nothing is open where home is now: the current cell.
pub fn at_rest(layout: &Layout) -> bool {
    layout.active_is_empty()
}

/// Home stands on the current place in for an empty cell's content, which is not home.
pub fn applies(view: View, layout: &Layout, content: Content) -> bool {
    view == View::Home && at_rest(layout) && content != Content::Home
}

/// Cell `index` of grid `grid` by its name, or its number.
pub fn cell_name(settings: &subline_config::Settings, grid: usize, index: usize) -> String {
    settings
        .cell_names(grid)
        .get(index)
        .filter(|n| !n.is_empty())
        .cloned()
        .unwrap_or_else(|| tr!("empty-cell", n = index + 1))
}

/// Where a tap on the cover brings home up.
pub fn hint(view: Rectangle<i32, Logical>, band: i32) -> Rectangle<i32, Logical> {
    let bottom = view.loc.y + view.size.h - crate::dock::height(band) - 8;
    Rectangle::new(
        (view.loc.x, bottom - HINT_H).into(),
        (view.size.w, HINT_H).into(),
    )
}

impl Empty {
    /// The content is up, home put away (or on its way).
    pub fn shown(&self, applies: bool) -> bool {
        applies && self.raise.target() == 0.0
    }

    /// How much of home a slot shows: all of it, unless the cell's content stands in for it.
    pub fn share(&self, slot: &HomeSlot, content: Content, now: Instant) -> f64 {
        match (slot.rest && content != Content::Home, slot.active) {
            (false, _) => 1.0,
            (true, true) => self.raise.value(now).clamp(0.0, 1.0),
            (true, false) => 0.0,
        }
    }

    /// What the IPC state reports the current place shows, when it is an empty one.
    pub fn state(&self, view: View, layout: &Layout, content: Content) -> Option<&'static str> {
        (view == View::Home && at_rest(layout)).then(|| match content {
            _ if self.raise.is_open() => "home",
            content => content.name(),
        })
    }

    /// Home up over the content (`true`) or put away, from wherever it is now, for cell
    /// `active`.
    pub fn raise_to(&mut self, up: bool, velocity: f64, active: usize, now: Instant, omega: f64) {
        self.at = active;
        self.raise.go(up, velocity, now, omega);
    }

    /// Another place, a window opened, or the overview: the next empty place starts from its content.
    pub fn settle(&mut self, active: usize, at_rest: bool, overview: bool) {
        if self.at != active || !at_rest || overview {
            self.at = active;
            self.raise = Reveal::at(0.0);
        }
    }

    pub fn tick(&mut self, now: Instant) {
        self.raise.settled(now, crate::motion::SETTLED);
    }

    pub fn animating(&self) -> bool {
        self.raise.is_moving()
    }

    /// A finger on the content, or pulling home back down from the top of its grid, moves home
    /// with it; returns where the raise starts. `down`: the finger's first move is downward.
    pub fn drag_begin(
        &mut self,
        applies: bool,
        home_at_top: bool,
        down: bool,
        now: Instant,
    ) -> Option<f64> {
        if !applies {
            return None;
        }
        let up = self.raise.is_open();
        if up && !(down && home_at_top) {
            return None;
        }
        let base = self.raise.value(now);
        self.raise.hold(base);
        Some(base)
    }

    /// `dy`: how far the finger has gone down since it started, in logical px, on a view `height` high.
    pub fn drag(&mut self, base: f64, dy: f64, height: i32) {
        self.raise
            .pull_within(base - dy / height as f64, crate::theme::GIVE);
    }

    /// A finger let go at `velocity` (down positive, logical px/s) on cell `active`: home goes
    /// up or not, as returned.
    /// `px_per_mm`: the view's logical px in a millimetre.
    pub fn release(
        &mut self,
        velocity: f64,
        height: i32,
        px_per_mm: f64,
        config: &subline_gesture::Config,
        active: usize,
        now: Instant,
    ) -> bool {
        self.at = active;
        let (decel, fraction, omega) = (
            config.projection_decel_s,
            config.commit_of(height as f64 / px_per_mm),
            config.spring_omega,
        );
        self.raise
            .release(-velocity / height as f64, now, decel, fraction, omega)
    }

    fn cover_key(cx: &Cx, index: usize, scale: f64) -> CoverKey {
        let (rows, columns) = cx.layout.grid();
        let place = (rows, columns, index / columns, index % columns);
        CoverKey {
            view: cx.viewport.size,
            top: cx.insets.top,
            scale: scale.to_bits(),
            text: cx.settings.number("appearance.text_scale").to_bits(),
            clock: crate::time::clock(),
            date: crate::time::date(),
            name: cell_name(cx.settings, cx.grid, index),
            place,
            touch: cx.touch,
            band: cx.band,
        }
    }

    /// Each empty cell's cover drawn once into a texture and moved with its cell; pushed up as
    /// home comes up. `slots`: where home is drawn this frame; `seen` places a cell's rectangle
    /// where the camera shows it.
    pub fn render<R>(
        &mut self,
        cx: &Cx,
        draw: &mut Draw<R>,
        content: Content,
        slots: Vec<HomeSlot>,
        seen: impl Fn(Rectangle<f64, Logical>) -> Rectangle<f64, Logical>,
    ) -> Vec<ShellElement<R>>
    where
        R: Bake,
    {
        if content != Content::Cover {
            self.covers.clear();
            return Vec::new();
        }
        let Draw {
            renderer,
            paint,
            scale,
            ..
        } = draw;
        let (renderer, scale) = (&mut **renderer, *scale);
        let view = cx.viewport;
        let raise = self.raise.value(cx.frame);
        let slots: Vec<(HomeSlot, f64)> = slots
            .into_iter()
            .filter(|s| s.rest)
            .map(|s| (s, if s.active { raise } else { 0.0 }))
            .filter(|(_, r)| *r < 0.999)
            .collect();
        let context = renderer.context_id();
        let size = view.size.to_f64().to_physical(scale).to_i32_round();
        let mut elements = Vec::new();
        for (n, (slot, raise)) in slots.into_iter().enumerate() {
            let key = Self::cover_key(cx, slot.index, scale);
            let found = self.covers.iter().position(|(i, _)| *i == slot.index);
            let mut entry = match found {
                Some(at) => self.covers.remove(at),
                None => (slot.index, Textures::default()),
            };
            if !R::kept(&mut entry.1)
                .as_ref()
                .is_some_and(|b| b.shows(&key, &context))
            {
                let content = cover_content(paint, renderer, scale, &key);
                if bake_into(renderer, R::kept(&mut entry.1), key, size, scale, &content) {
                    self.bakes += 1;
                }
            }
            if let Some(baked) = R::kept(&mut entry.1).as_mut() {
                let lift = (raise * view.size.h as f64).round() as i32;
                let place = seen(
                    Rectangle::new(view.loc + Point::from((slot.dx, slot.dy - lift)), view.size)
                        .to_f64(),
                )
                .to_i32_round();
                elements.push(baked.element(n, place.loc, place.size, scale, slot.alpha));
            }
            self.covers.insert(0, entry);
            self.covers.truncate(KEPT);
        }
        elements
    }
}

/// The cover in the texture's own coordinates: the clock where home has it, the cell's name,
/// where the cell is in the grid, and a hint to pull home up.
fn cover_content<R>(
    paint: &mut crate::text::Paint,
    renderer: &mut R,
    scale: f64,
    key: &CoverKey,
) -> Vec<ShellElement<R>>
where
    R: Bake,
{
    let (w, h) = (key.view.w, key.view.h);
    let center_x = w / 2;
    let mut texts: Vec<(String, f32, [u8; 4], i32)> = vec![
        (key.clock.clone(), FONT_CLOCK, pal().white, key.top + PAD),
        (
            key.date.clone(),
            FONT_DATE,
            pal().dim,
            key.top + PAD + crate::home::widget(f64::from_bits(key.text)).date,
        ),
    ];
    let name_top = h * 2 / 5 - NAME_FONT as i32;
    let name = paint.fit(&key.name, NAME_FONT, w - 2 * PAD);
    texts.push((name, NAME_FONT, pal().white, name_top));
    let hint_bottom = h - crate::dock::height(key.band) - 8;
    let hint = if key.touch {
        tr!("empty-swipe-for-home")
    } else {
        tr!("empty-click-for-home")
    };
    texts.push((
        hint,
        FONT,
        pal().dim,
        hint_bottom - HINT_H / 2 - FONT as i32 / 2,
    ));
    let mut elements = Vec::new();
    for (text, font, color, top) in texts {
        let label = paint.label(&text, font, color, scale);
        let loc = Point::from((center_x - label.size.w / 2, top));
        elements.extend(label.shell(renderer, loc, scale, 1.0));
    }
    if key.touch {
        let bar = Size::from((36, 5));
        let bar_loc = Point::from((
            center_x - bar.w / 2,
            hint_bottom - HINT_H / 2 - FONT as i32 / 2 - 14,
        ));
        elements.extend(
            paint
                .rounded(bar, 2, pal().dim, scale)
                .shell(renderer, bar_loc, scale, 1.0),
        );
    }
    let (rows, columns, row, column) = key.place;
    let step = MAP_CELL + MAP_GAP;
    let left = center_x - (columns as i32 * step - MAP_GAP) / 2;
    let top = name_top
        + (NAME_FONT as f64 * f64::from_bits(key.text).max(1.0) * 1.25).round() as i32
        + 28;
    for r in 0..rows {
        for c in 0..columns {
            let color = if (r, c) == (row, column) {
                pal().white
            } else {
                role(Role::HomeMapOther)
            };
            let loc = Point::from((left + c as i32 * step, top + r as i32 * step));
            let cell = paint.rounded((MAP_CELL, MAP_CELL).into(), 4, color, scale);
            elements.extend(cell.shell(renderer, loc, scale, 1.0));
        }
    }
    elements
}

/// The display at hand's empty place, for the shell's own decisions.
impl Subline {
    pub fn empty_content(&self) -> Content {
        content(&self.settings, self.keyboard_attached)
    }

    pub fn empty_applies(&self) -> bool {
        applies(self.desk().shell.view, self.layout(), self.empty_content())
    }

    pub fn empty_shown(&self) -> bool {
        self.desk().empty.shown(self.empty_applies())
    }

    pub fn empty_state(&self) -> Option<&'static str> {
        self.desk()
            .empty
            .state(self.desk().shell.view, self.layout(), self.empty_content())
    }

    /// Over an empty cell's content every tap is the cell's: the cover's hint raises home.
    pub fn empty_tap(&mut self, pos: Point<f64, Logical>) -> bool {
        if !self.empty_shown() {
            return false;
        }
        if self.empty_content() == Content::Cover
            && self
                .viewport()
                .is_some_and(|v| hint(v, self.band()).to_f64().contains(pos))
        {
            self.empty_raise(true, 0.0);
        }
        true
    }

    pub fn empty_raise(&mut self, up: bool, velocity: f64) {
        let (now, omega, active) = (
            Instant::now(),
            self.recognizer.config.spring_omega,
            self.layout().current_cell(),
        );
        self.desk_mut()
            .empty
            .raise_to(up, velocity, active, now, omega);
        self.empty_raised(up);
    }

    fn empty_raised(&mut self, up: bool) {
        if !up {
            self.home_search_end();
        }
        self.request_redraw();
    }

    pub fn empty_settle(&mut self) {
        let (active, rest, overview) = (
            self.layout().current_cell(),
            at_rest(self.layout()),
            self.desk().shell.view == View::Overview,
        );
        self.desk_mut().empty.settle(active, rest, overview);
    }

    pub fn empty_drag_begin(&mut self, down: bool) -> Option<f64> {
        let (applies, top) = (self.empty_applies(), self.home_at_top());
        self.desk_mut()
            .empty
            .drag_begin(applies, top, down, Instant::now())
    }

    pub fn empty_drag(&mut self, base: f64, dy: f64) {
        let Some(view) = self.viewport() else { return };
        self.desk_mut().empty.drag(base, dy, view.size.h);
        self.request_redraw();
    }

    /// `velocity`: the finger's, down positive, logical px/s.
    pub fn empty_drag_end(&mut self, velocity: f64) {
        let Some(view) = self.viewport() else { return };
        let (config, active) = (self.recognizer.config.clone(), self.layout().current_cell());
        let px_per_mm = self.mm(1.0);
        let up = self.desk_mut().empty.release(
            velocity,
            view.size.h,
            px_per_mm,
            &config,
            active,
            Instant::now(),
        );
        self.empty_raised(up);
    }

    /// The bottom edge pulled `progress` of the screen's height up over the content.
    pub fn empty_edge_drag(&mut self, progress: f64) {
        if self.empty_shown() {
            self.desk_mut().empty.raise.hold(progress.clamp(0.0, 1.0));
        }
    }

    /// The covers of display `here`'s empty cells.
    pub fn cover_elements<R>(
        &mut self,
        here: &Here,
        renderer: &mut R,
        scale: f64,
    ) -> Vec<ShellElement<R>>
    where
        R: Bake,
    {
        let content = self.empty_content();
        self.parts(here, |p| {
            let Desk {
                empty,
                shell,
                camera,
                motion,
                cells,
                comings,
                grid_cells,
                overview,
                ..
            } = &mut *p.desk;
            let slots = crate::home::slots(&p.cx, camera, motion, p.cx.frame);
            let scene = crate::overview::Scene::new(
                &p.cx,
                p.cx.stamp,
                p.cx.layout,
                p.cx.settings,
                p.drag,
                shell,
                camera,
                motion,
                cells,
                comings,
                grid_cells,
                overview,
                p.space,
                p.dialogs,
            );
            // Home's own camera is not the cell view's: there the covers take only the move's dip,
            // which goes on a little after the cells rest and home takes over.
            let (cell_view, dip) = (scene.view == View::Cell, camera.dip(scene.frame));
            let center = crate::overview::middle(scene.viewport.to_f64());
            let seen = |cell: Rectangle<f64, Logical>| {
                if cell_view {
                    scene.zoomed(cell, crate::overview::middle(cell), scene.frame)
                } else {
                    Rectangle::new(
                        center + (cell.loc - center).upscale(dip),
                        cell.size.upscale(dip),
                    )
                }
            };
            empty.render(
                &p.cx,
                &mut crate::surfaces::draw!(p, renderer, scale),
                content,
                slots,
                seen,
            )
        })
    }
}
