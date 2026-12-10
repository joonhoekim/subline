//! A grid's menu in the overview, opened by holding its button or a right click on it: the
//! numbers 1 to 9 to give the grid another, the grid's arrangement saved as a preset, or a
//! preset brought back into it ([presets](crate::preset)).

use smithay::{
    input::keyboard::{Keysym, ModifiersState},
    utils::{Logical, Point, Rectangle},
};
use subline_i18n::tr;

use crate::{
    draw::{Choices, DrawnMenu, KeyLook, PlacedMenu},
    feedback::Cue,
    grids::MAX_GRIDS,
    state::Subline,
};

/// The presets offered, the latest first.
const RECENT: usize = 5;

#[derive(Debug, Clone, PartialEq)]
pub enum GridChoice {
    /// The grid takes this number (from 0), trading with a grid that had it.
    Number(usize),
    Save,
    Load(String),
}

/// A display's grid menu: the grid it is for and its button then, and the menu as it fades.
#[derive(Default)]
pub struct GridMenu {
    pub open: Option<(usize, Rectangle<i32, Logical>)>,
    pub fade: crate::draw::MenuFade<usize>,
}

impl std::fmt::Debug for GridMenu {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GridMenu")
            .field("open", &self.open)
            .finish()
    }
}

impl Subline {
    /// Grid `grid`'s menu by its button `chip`, on the display at hand.
    pub fn grid_menu_open(&mut self, grid: usize, chip: Rectangle<i32, Logical>) {
        self.desk_mut().scene.overview.menu.open = Some((grid, chip));
        self.cue(Cue::Tick);
        self.request_redraw();
    }

    /// Whether there was a menu to close.
    pub fn grid_menu_close(&mut self) -> bool {
        let omega = self.recognizer.config.spring_omega;
        let mut closed = false;
        for d in &mut self.displays.list {
            if d.desk.scene.overview.menu.open.take().is_some() {
                d.desk
                    .scene
                    .overview
                    .menu
                    .fade
                    .close(std::time::Instant::now(), omega);
                closed = true;
            }
        }
        if closed {
            self.request_redraw();
        }
        closed
    }

    /// The numbers, grid `grid`'s lit and the others' raised, then the presets.
    fn grid_menu_choices(&self, grid: usize) -> Choices<GridChoice> {
        let keys = (0..MAX_GRIDS)
            .map(|g| {
                let look = match g {
                    g if g == grid => KeyLook::Lit,
                    g if self.grid_exists(g) => KeyLook::Taken,
                    _ => KeyLook::Free,
                };
                (GridChoice::Number(g), (g + 1).to_string(), look)
            })
            .collect();
        let mut rows = vec![(GridChoice::Save, tr!("preset-save"))];
        rows.extend(
            crate::preset::list()
                .into_iter()
                .take(RECENT)
                .map(|name| (GridChoice::Load(name.clone()), name)),
        );
        Choices { keys, rows }
    }

    /// The menu open on the display at hand, within `view`: under the grid's button, or over it
    /// when it would run off the bottom.
    fn grid_menu_on(&self, view: Rectangle<i32, Logical>) -> Option<PlacedMenu<GridChoice>> {
        let (grid, chip) = self.desk().scene.overview.menu.open?;
        let w = crate::draw::MENU_W;
        let x = (chip.loc.x + (chip.size.w - w) / 2).clamp(
            view.loc.x + 16,
            (view.loc.x + view.size.w - 16 - w).max(view.loc.x),
        );
        Some(PlacedMenu::under_or_over(
            x,
            chip.loc.y + chip.size.h,
            chip.loc.y,
            view.loc.y + view.size.h,
            chip.loc.x + chip.size.w / 2,
            tr!("preset-grid", grid = grid + 1),
            self.grid_menu_choices(grid),
        ))
    }

    /// `Some` while a menu is open: the choice under `pos`, none outside its rows (outside its
    /// panel too, which closes it).
    pub fn grid_menu_hit(&self, pos: Point<f64, Logical>) -> Option<Option<GridChoice>> {
        let menu = self.grid_menu_on(self.viewport()?)?;
        let inside = menu.contains(pos);
        Some(menu.choice_at(pos).filter(|_| inside))
    }

    pub fn grid_menu_choose(&mut self, choice: GridChoice) {
        let Some((grid, _)) = self.desk().scene.overview.menu.open else {
            return;
        };
        self.grid_menu_close();
        tracing::info!(grid, ?choice, "grid menu");
        match choice {
            GridChoice::Number(to) => {
                if let Err(err) = self.renumber_grid(grid, to) {
                    tracing::warn!(err, "grid menu");
                }
            }
            GridChoice::Save => {
                let told = |s: &mut Self, result: Result<String, String>| match result {
                    Ok(name) => s.notes_post(
                        &tr!("preset-title"),
                        &tr!("preset-saved", name = name.as_str()),
                        "",
                        None,
                    ),
                    Err(err) => {
                        s.notes_warn(&tr!("preset-title"), &tr!("preset-save-failed"), &err)
                    }
                };
                if let Err(err) = self.preset_save(None, Some(grid + 1), Box::new(told)) {
                    told(self, Err(err));
                }
            }
            GridChoice::Load(name) => {
                let empty = self.grids.get(grid).windows().next().is_none();
                let into = empty.then_some(grid + 1);
                if let Err(err) = self.preset_request(subline_ipc::PresetCommand::Load {
                    name: name.clone(),
                    grid: into,
                }) {
                    self.notes_warn(
                        &tr!("preset-title"),
                        &tr!("preset-load-failed", name = name.as_str()),
                        &err,
                    );
                }
            }
        }
    }

    /// A key while a grid's menu is open on the display at hand: a number from 1 to 9 (on the
    /// top row or the keypad) picks it, Esc closes the menu.
    pub fn grid_menu_key(&mut self, mods: &ModifiersState, sym: Keysym) -> bool {
        if self.desk().scene.overview.menu.open.is_none()
            || mods.ctrl
            || mods.alt
            || mods.logo
            || mods.shift
        {
            return false;
        }
        if sym == Keysym::Escape {
            return self.grid_menu_close();
        }
        let raw = sym.raw();
        let number = [Keysym::_1.raw(), Keysym::KP_1.raw()]
            .into_iter()
            .find(|&one| (one..one + MAX_GRIDS as u32).contains(&raw))
            .map(|one| (raw - one) as usize);
        match number {
            Some(to) => {
                self.grid_menu_choose(GridChoice::Number(to));
                true
            }
            None => false,
        }
    }

    /// A right click in the overview: a grid's menu by its button, or away from it the menu
    /// closes.
    pub fn overview_secondary(&mut self, pos: Point<f64, Logical>) -> bool {
        if self.modal().is_some() || self.desk().shell.view != subline_ipc::View::Overview {
            return false;
        }
        match self
            .grid_chips()
            .into_iter()
            .find(|c| !c.new && c.rect.to_f64().contains(pos))
        {
            Some(chip) => {
                self.grid_menu_open(chip.grid, chip.rect);
                true
            }
            None => self.grid_menu_close(),
        }
    }

    /// The grids' buttons ("grid:<n>"), the open menu's numbers ("number:<n>") and rows
    /// ("menu:<words>") in sight on the display at hand, from its corner.
    pub fn overview_hits(&self) -> Vec<subline_ipc::ControlHit> {
        let Some(view) = self
            .viewport()
            .filter(|_| self.desk().shell.view == subline_ipc::View::Overview)
        else {
            return Vec::new();
        };
        let hit = |name: String, r: Rectangle<i32, Logical>| subline_ipc::ControlHit {
            name,
            rect: [
                r.loc.x - view.loc.x,
                r.loc.y - view.loc.y,
                r.size.w,
                r.size.h,
            ],
        };
        let mut hits: Vec<_> = self
            .grid_chips()
            .into_iter()
            .filter(|c| !c.new)
            .map(|c| hit(format!("grid:{}", c.grid + 1), c.rect))
            .collect();
        if let Some(menu) = self.grid_menu_on(view) {
            hits.extend(menu.rows.into_iter().map(|r| {
                let kind = if r.key.is_some() { "number" } else { "menu" };
                hit(format!("{kind}:{}", r.text), r.rect)
            }));
        }
        hits
    }

    /// The menu to draw on display `i` this frame within `view`, and how far it has come in.
    pub fn grid_menu_shown(
        &mut self,
        i: usize,
        view: Rectangle<i32, Logical>,
        pressed: Option<GridChoice>,
        now: std::time::Instant,
    ) -> Option<(DrawnMenu, f64)> {
        let omega = self.recognizer.config.spring_omega;
        let open = (i == self.current_index()?)
            .then(|| {
                let (grid, _) = self.displays.list[i].desk.scene.overview.menu.open?;
                let menu = self.grid_menu_on(view)?;
                let pressed = pressed.and_then(|p| menu.index_of(&p));
                Some((grid, menu.drawn(pressed)))
            })
            .flatten();
        let fade = &mut self.displays.list[i].desk.scene.overview.menu.fade;
        if open.is_none() && fade.key().is_none() {
            return None;
        }
        fade.follow(open, now, omega).map(|(m, t)| (m.clone(), t))
    }
}
