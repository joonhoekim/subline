//! The overview's menu, opened by holding a grid's button or a tile, or a right click on one.
//! A grid's: the numbers 1 to 9 to give the grid another, the grid's arrangement saved as a
//! preset, or a preset brought back into it ([presets](crate::preset)). A tile's: the numbers to
//! send it to that grid, and closing it.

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
    tile::Tile,
};

/// The presets offered, the latest first.
const RECENT: usize = 5;

/// What the menu is for.
#[derive(Debug, Clone, PartialEq)]
pub enum MenuOf {
    Grid(usize),
    /// A tile of the grid at hand.
    Tile(Tile),
}

#[derive(Debug, Clone, PartialEq)]
pub enum MenuChoice {
    /// A grid takes this number (from 0), trading with a grid that had it; a tile goes to the
    /// grid of this number, made if there is none.
    Number(usize),
    Save,
    Load(String),
    Close,
}

/// A display's overview menu: what it is for and where it was opened (a grid's button, or the
/// point on a tile), and the menu as it fades.
#[derive(Default)]
pub struct OverviewMenu {
    pub open: Option<(MenuOf, Rectangle<i32, Logical>)>,
    pub fade: crate::draw::MenuFade<MenuOf>,
}

impl std::fmt::Debug for OverviewMenu {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OverviewMenu")
            .field("open", &self.open)
            .finish()
    }
}

impl Subline {
    /// The menu for `of` by `at`, on the display at hand.
    pub fn overview_menu_open(&mut self, of: MenuOf, at: Rectangle<i32, Logical>) {
        self.desk_mut().scene.overview.menu.open = Some((of, at));
        self.cue(Cue::Tick);
        self.request_redraw();
    }

    /// Whether there was a menu to close.
    pub fn overview_menu_close(&mut self) -> bool {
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

    /// The menu open on the display at hand, while what it is for is there.
    fn overview_menu_live(&self) -> Option<(MenuOf, Rectangle<i32, Logical>)> {
        let (of, at) = self.desk().scene.overview.menu.open.clone()?;
        match &of {
            MenuOf::Grid(_) => {}
            MenuOf::Tile(tile) => {
                self.layout().locate_tile(tile)?;
            }
        }
        Some((of, at))
    }

    /// Its title, then the numbers, the grid's own lit and the others' raised; then a grid's
    /// presets, or closing a tile.
    fn overview_menu_choices(&self, of: &MenuOf) -> (String, Choices<MenuChoice>) {
        let grid = match of {
            MenuOf::Grid(grid) => *grid,
            MenuOf::Tile(_) => self.grid_at_hand(),
        };
        let keys = (0..MAX_GRIDS)
            .map(|g| {
                let look = match g {
                    g if g == grid => KeyLook::Lit,
                    g if self.grid_exists(g) => KeyLook::Taken,
                    _ => KeyLook::Free,
                };
                (MenuChoice::Number(g), (g + 1).to_string(), look)
            })
            .collect();
        match of {
            MenuOf::Grid(_) => {
                let mut rows = vec![(MenuChoice::Save, tr!("preset-save"))];
                rows.extend(
                    crate::preset::list()
                        .into_iter()
                        .take(RECENT)
                        .map(|name| (MenuChoice::Load(name.clone()), name)),
                );
                (tr!("preset-grid", grid = grid + 1), Choices { keys, rows })
            }
            MenuOf::Tile(_) => (
                tr!("tile-menu-send"),
                Choices {
                    keys,
                    rows: vec![(MenuChoice::Close, tr!("tile-menu-close"))],
                },
            ),
        }
    }

    /// The menu open on the display at hand, within `view`: under what it was opened by, or
    /// over it when it would run into the dock.
    fn overview_menu_on(&self, view: Rectangle<i32, Logical>) -> Option<PlacedMenu<MenuChoice>> {
        let (of, at) = self.overview_menu_live()?;
        let w = crate::draw::MENU_W;
        let x = (at.loc.x + (at.size.w - w) / 2).clamp(
            view.loc.x + 16,
            (view.loc.x + view.size.w - 16 - w).max(view.loc.x),
        );
        let area = crate::geom::inside(self.insets(), view);
        let end = area.loc.y + area.size.h - crate::dock::height(self.band());
        let (title, choices) = self.overview_menu_choices(&of);
        Some(PlacedMenu::under_or_over(
            x,
            at.loc.y + at.size.h,
            at.loc.y,
            end,
            at.loc.x + at.size.w / 2,
            title,
            choices,
        ))
    }

    /// `Some` while a menu is open: the choice under `pos`, none outside its rows (outside its
    /// panel too, which closes it).
    pub fn overview_menu_hit(&self, pos: Point<f64, Logical>) -> Option<Option<MenuChoice>> {
        let menu = self.overview_menu_on(self.viewport()?)?;
        let inside = menu.contains(pos);
        Some(menu.choice_at(pos).filter(|_| inside))
    }

    pub fn overview_menu_choose(&mut self, choice: MenuChoice) {
        let Some((of, _)) = self.overview_menu_live() else {
            return;
        };
        self.overview_menu_close();
        tracing::info!(?of, ?choice, "overview menu");
        let grid = match of {
            MenuOf::Grid(grid) => grid,
            MenuOf::Tile(tile) => return self.tile_menu_choose(&tile, choice),
        };
        match choice {
            MenuChoice::Number(to) => {
                if let Err(err) = self.renumber_grid(grid, to) {
                    tracing::warn!(err, "grid menu");
                }
            }
            MenuChoice::Save => {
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
            MenuChoice::Load(name) => {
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
            MenuChoice::Close => {}
        }
    }

    fn tile_menu_choose(&mut self, tile: &Tile, choice: MenuChoice) {
        match choice {
            MenuChoice::Number(grid) => self.move_tile_to_grid(tile, grid),
            MenuChoice::Close => self.close_tile(tile),
            MenuChoice::Save | MenuChoice::Load(_) => {}
        }
    }

    /// A key while a menu is open on the display at hand: a number from 1 to 9 (on the top row
    /// or the keypad) picks it, Esc closes the menu.
    pub fn overview_menu_key(&mut self, mods: &ModifiersState, sym: Keysym) -> bool {
        if self.overview_menu_live().is_none() || mods.ctrl || mods.alt || mods.logo || mods.shift {
            return false;
        }
        if sym == Keysym::Escape {
            return self.overview_menu_close();
        }
        let raw = sym.raw();
        let number = [Keysym::_1.raw(), Keysym::KP_1.raw()]
            .into_iter()
            .find(|&one| (one..one + MAX_GRIDS as u32).contains(&raw))
            .map(|one| (raw - one) as usize);
        match number {
            Some(to) => {
                self.overview_menu_choose(MenuChoice::Number(to));
                true
            }
            None => false,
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
        if let Some(menu) = self.overview_menu_on(view) {
            hits.extend(menu.rows.into_iter().map(|r| {
                let kind = if r.key.is_some() { "number" } else { "menu" };
                hit(format!("{kind}:{}", r.text), r.rect)
            }));
        }
        hits
    }

    /// The menu to draw on display `i` this frame within `view`, and how far it has come in.
    pub fn overview_menu_shown(
        &mut self,
        i: usize,
        view: Rectangle<i32, Logical>,
        pressed: Option<MenuChoice>,
        now: std::time::Instant,
    ) -> Option<(DrawnMenu, f64)> {
        let omega = self.recognizer.config.spring_omega;
        let open = (i == self.current_index()?)
            .then(|| {
                let (of, _) = self.overview_menu_live()?;
                let menu = self.overview_menu_on(view)?;
                let pressed = pressed.and_then(|p| menu.index_of(&p));
                Some((of, menu.drawn(pressed)))
            })
            .flatten();
        let fade = &mut self.displays.list[i].desk.scene.overview.menu.fade;
        if open.is_none() && fade.key().is_none() {
            return None;
        }
        fade.follow(open, now, omega).map(|(m, t)| (m.clone(), t))
    }
}
