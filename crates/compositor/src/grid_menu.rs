//! A grid's menu in the overview, opened by holding its button or a right click on it: the
//! grid's arrangement saved as a preset, or a preset brought back into it ([presets](crate::preset)).

use smithay::utils::{Logical, Point, Rectangle};
use subline_i18n::tr;

use crate::{draw::Menu, feedback::Cue, state::Subline};

/// The presets offered, the latest first.
const RECENT: usize = 5;

#[derive(Debug, Clone, PartialEq)]
pub enum GridChoice {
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

type Placed = (
    Rectangle<i32, Logical>,
    String,
    Vec<(Rectangle<i32, Logical>, GridChoice, String)>,
);

impl Subline {
    /// Grid `grid`'s menu by its button `chip`, on the display at hand.
    pub fn grid_menu_open(&mut self, grid: usize, chip: Rectangle<i32, Logical>) {
        self.desk_mut().overview.menu.open = Some((grid, chip));
        self.cue(Cue::Tick);
        self.request_redraw();
    }

    /// Whether there was a menu to close.
    pub fn grid_menu_close(&mut self) -> bool {
        let omega = self.recognizer.config.spring_omega;
        let mut closed = false;
        for d in &mut self.displays.list {
            if d.desk.overview.menu.open.take().is_some() {
                d.desk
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

    fn grid_menu_choices() -> Vec<(GridChoice, String)> {
        let mut choices = vec![(GridChoice::Save, tr!("preset-save"))];
        choices.extend(
            crate::preset::list()
                .into_iter()
                .take(RECENT)
                .map(|name| (GridChoice::Load(name.clone()), name)),
        );
        choices
    }

    /// The menu open on the display at hand, within `view`: under the grid's button, or over it
    /// when it would run off the bottom.
    fn grid_menu_on(&self, view: Rectangle<i32, Logical>) -> Option<Placed> {
        let (grid, chip) = self.desk().overview.menu.open?;
        let choices = Self::grid_menu_choices();
        let w = crate::draw::MENU_W;
        let x = (chip.loc.x + (chip.size.w - w) / 2).clamp(
            view.loc.x + 16,
            (view.loc.x + view.size.w - 16 - w).max(view.loc.x),
        );
        let (mut panel, mut rows) =
            crate::draw::menu_place(x, chip.loc.y + chip.size.h, choices.len(), false);
        if panel.loc.y + panel.size.h > view.loc.y + view.size.h {
            (panel, rows) = crate::draw::menu_place(x, chip.loc.y, choices.len(), true);
        }
        let title = tr!("preset-grid", grid = grid + 1);
        Some((
            panel,
            title,
            rows.into_iter()
                .zip(choices)
                .map(|(r, (c, t))| (r, c, t))
                .collect(),
        ))
    }

    /// `Some` while a menu is open: the choice under `pos`, none outside its rows (outside its
    /// panel too, which closes it).
    pub fn grid_menu_hit(&self, pos: Point<f64, Logical>) -> Option<Option<GridChoice>> {
        let (panel, _, rows) = self.grid_menu_on(self.viewport()?)?;
        let row = rows
            .into_iter()
            .find(|(r, ..)| r.to_f64().contains(pos))
            .map(|(_, c, _)| c);
        Some(row.filter(|_| panel.to_f64().contains(pos)))
    }

    pub fn grid_menu_choose(&mut self, choice: GridChoice) {
        let Some((grid, _)) = self.desk().overview.menu.open else {
            return;
        };
        self.grid_menu_close();
        tracing::info!(grid, ?choice, "grid menu");
        match choice {
            GridChoice::Save => match self.preset_request(subline_ipc::PresetCommand::Save {
                name: None,
                grid: Some(grid + 1),
            }) {
                Ok(names) => {
                    let name = names.into_iter().next().unwrap_or_default();
                    self.notes_post(
                        &tr!("preset-title"),
                        &tr!("preset-saved", name = name.as_str()),
                        "",
                        None,
                    );
                }
                Err(err) => self.notes_warn(&tr!("preset-title"), &tr!("preset-save-failed"), &err),
            },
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

    /// The grids' buttons ("grid:<n>") and the open menu's rows ("menu:<words>") in sight on
    /// the display at hand, from its corner.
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
        if let Some((_, _, rows)) = self.grid_menu_on(view) {
            hits.extend(
                rows.into_iter()
                    .map(|(r, _, t)| hit(format!("menu:{t}"), r)),
            );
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
    ) -> Option<(Menu, f64)> {
        let omega = self.recognizer.config.spring_omega;
        let open = (i == self.current_index()?)
            .then(|| self.grid_menu_on(view))
            .flatten()
            .map(|(panel, title, rows)| {
                let (grid, chip) = self.displays.list[i].desk.overview.menu.open.expect("open");
                let pressed = pressed.and_then(|p| rows.iter().position(|(_, c, _)| *c == p));
                let below = panel.loc.y >= chip.loc.y + chip.size.h;
                let from = Point::from((
                    chip.loc.x + chip.size.w / 2,
                    if below {
                        panel.loc.y
                    } else {
                        panel.loc.y + panel.size.h
                    },
                ));
                let rows = rows.into_iter().map(|(r, _, t)| (r, t)).collect();
                (
                    grid,
                    Menu {
                        panel,
                        title,
                        rows,
                        marks: Vec::new(),
                        pressed,
                        from,
                    },
                )
            });
        let fade = &mut self.displays.list[i].desk.overview.menu.fade;
        if open.is_none() && fade.key().is_none() {
            return None;
        }
        fade.follow(open, now, omega).map(|(m, t)| (m.clone(), t))
    }
}
