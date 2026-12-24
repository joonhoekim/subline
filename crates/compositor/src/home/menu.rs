use smithay::utils::{Logical, Point, Rectangle};
use subline_i18n::tr;

use super::layout::frame;
use super::{HomeMenu, ICON, SLOT};
use crate::theme::SPACE_L;
use crate::{draw::PlacedMenu, state::Subline};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum HomeChoice {
    /// One of the app's desktop actions.
    Action(usize),
    Pin,
    Unpin,
    Hide,
}

impl Subline {
    /// Opens app `app`'s menu by its icon.
    pub fn home_menu_open(&mut self, app: usize, icon: Rectangle<i32, Logical>) {
        let Some(output) = self.current_output().cloned() else {
            return;
        };
        let query = self.home_query();
        self.home.menu = Some(HomeMenu {
            app,
            output,
            query,
            icon,
        });
        self.cue(crate::feedback::Cue::Tick);
        self.request_redraw();
    }

    /// App `app` is lifted off home: its menu closes. Where its icon was.
    pub fn home_lifted(&mut self, app: usize) -> Option<Rectangle<i32, Logical>> {
        let icon = self
            .home
            .menu
            .as_ref()
            .filter(|m| m.app == app)
            .map(|m| m.icon);
        self.home_menu_close();
        icon
    }

    /// Whether there was a menu to close.
    pub fn home_menu_close(&mut self) -> bool {
        let open = self.home.menu.take().is_some();
        if open {
            self.request_redraw();
        }
        open
    }

    pub fn home_menu_is_open(&self) -> bool {
        self.home.menu.is_some()
    }

    /// The open menu's title and choices: the app's actions, pinning, hiding.
    fn home_menu_choices(&mut self) -> Option<(String, Vec<(HomeChoice, String)>)> {
        let query = self.home_query();
        let index = self.home.menu.as_ref().filter(|m| m.query == query)?.app;
        let pinned = self.settings.dock_pinned.clone();
        let is_pinned = pinned.iter().any(|p| self.home.find(p) == Some(index));
        let app = self.home.app(index)?;
        let mut choices: Vec<_> = app
            .actions
            .iter()
            .enumerate()
            .map(|(i, (name, _))| (HomeChoice::Action(i), name.clone()))
            .collect();
        choices.push(if is_pinned {
            (HomeChoice::Unpin, tr!("home-unpin"))
        } else {
            (HomeChoice::Pin, tr!("dock-pin"))
        });
        choices.push((HomeChoice::Hide, tr!("home-hide")));
        Some((app.name.clone(), choices))
    }

    /// The open menu on a display showing `view`: under the app's slot, or over it when the
    /// grid ends too soon under it.
    pub(super) fn home_menu_on(
        &mut self,
        view: Rectangle<i32, Logical>,
        band: i32,
    ) -> Option<PlacedMenu<HomeChoice>> {
        let (title, choices) = self.home_menu_choices()?;
        let icon = self.home.menu.as_ref()?.icon;
        let slot = Rectangle::<i32, Logical>::new(
            icon.loc - Point::from(((SLOT.0 - ICON) / 2, 8)),
            SLOT.into(),
        );
        let x = (slot.loc.x + (slot.size.w - crate::draw::MENU_W) / 2).clamp(
            view.loc.x + SPACE_L,
            view.loc.x + view.size.w - SPACE_L - crate::draw::MENU_W,
        );
        let facts = self.home_facts();
        let end = frame(view, self.insets(), band, facts.panel).bottom(facts.keys);
        Some(PlacedMenu::under_or_over(
            x,
            slot.loc.y + slot.size.h - 8,
            slot.loc.y,
            end,
            icon.loc.x + icon.size.w / 2,
            title,
            choices,
        ))
    }

    /// `Some` on the open menu: the choice under `pos`, if any.
    pub fn home_menu_hit(&mut self, pos: Point<f64, Logical>) -> Option<Option<HomeChoice>> {
        let view = self.viewport()?;
        let menu = self.home_menu_on(view, self.band())?;
        menu.contains(pos).then(|| menu.choice_at(pos))
    }

    pub fn home_menu_targets(&mut self) -> Vec<subline_ipc::ControlHit> {
        let Some(view) = self.viewport() else {
            return Vec::new();
        };
        let Some(menu) = self.home_menu_on(view, self.band()) else {
            return Vec::new();
        };
        menu.rows
            .into_iter()
            .map(|r| subline_ipc::ControlHit {
                name: r.text,
                rect: [
                    r.rect.loc.x - view.loc.x,
                    r.rect.loc.y - view.loc.y,
                    r.rect.size.w,
                    r.rect.size.h,
                ],
            })
            .collect()
    }

    pub fn home_menu_choose(&mut self, choice: HomeChoice) {
        let Some(menu) = self.home.menu.take() else {
            return;
        };
        self.request_redraw();
        let Some(app) = self.home.app(menu.app) else {
            return;
        };
        let (id, action) = (
            app.id.clone(),
            match choice {
                HomeChoice::Action(i) => app.actions.get(i).map(|(_, exec)| exec.clone()),
                _ => None,
            },
        );
        tracing::info!(app = id, ?choice, "home menu");
        match choice {
            HomeChoice::Action(_) => {
                let Some(exec) = action else { return };
                self.home_drawer_asked();
                self.home.record(menu.app);
                self.app_run(menu.app, &exec, Some(menu.icon));
            }
            HomeChoice::Pin => {
                let mut pinned = self.settings.dock_pinned.clone();
                pinned.push(id);
                self.dock_pin(pinned);
            }
            HomeChoice::Unpin => {
                let mut pinned = self.settings.dock_pinned.clone();
                pinned.retain(|p| self.home.find(p) != Some(menu.app));
                self.dock_pin(pinned);
            }
            HomeChoice::Hide => {
                let mut hidden = self.settings.home_hidden.clone();
                hidden.push(id);
                if let Err(err) =
                    crate::settings::change(|text| subline_config::edit_home_hidden(text, &hidden))
                {
                    tracing::warn!(%err, "home: the hidden apps are not saved");
                }
                self.settings.home_hidden = hidden;
                self.home.set_hidden(&self.settings.home_hidden);
            }
        }
    }

    /// A right click on home: an app's menu, or away from it the menu closes.
    pub fn home_secondary(&mut self, pos: Point<f64, Logical>) -> bool {
        if self.modal().is_some() || !self.home_here() || self.home_covered() {
            return false;
        }
        match self.home_app_at(pos) {
            Some((app, icon)) => {
                self.home_menu_open(app, icon);
                true
            }
            None => self.home_menu_close(),
        }
    }
}
