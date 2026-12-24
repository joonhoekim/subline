use std::time::Instant;

use smithay::{
    input::keyboard::{Keysym, ModifiersState},
    utils::{Logical, Point, Rectangle},
};
use subline_ipc::View;

use super::layout::{Pick, categories_button, search_box};
use crate::{state::Subline, theme::FONT_BODY};

impl Subline {
    /// The shell's field while it is home's search, not another's (a Wi-Fi password).
    pub(super) fn home_search(&self) -> Option<&crate::field::Field> {
        self.field
            .as_ref()
            .filter(|f| f.purpose == crate::field::Purpose::Search)
    }

    pub(super) fn home_query(&self) -> String {
        match (self.home_search(), self.modal().is_none()) {
            (Some(field), true) => field.shown(),
            _ => String::new(),
        }
    }

    /// Where the search's caret is, while it is typed into at hand.
    pub fn home_caret(&mut self) -> Option<Rectangle<i32, Logical>> {
        self.home_search()?;
        let facts = self.home_facts();
        let field = search_box(&self.home_frame(&facts)?, facts.text);
        let w = self.paint.width(&format!("{}|", facts.query), FONT_BODY);
        let x = field.loc.x + (field.size.w + w) / 2;
        Some(Rectangle::new(
            (x, field.loc.y).into(),
            (0, field.size.h).into(),
        ))
    }

    pub fn home_search_tap(&mut self, pos: Point<f64, Logical>) -> bool {
        let text = self.settings.number("appearance.text_scale");
        let facts = self.home_facts();
        let Some(frame) = self.home_frame(&facts) else {
            return false;
        };
        if self.home.has_categories() && categories_button(&frame, text).to_f64().contains(pos) {
            self.home_categorize(!self.settings.flag("home.categorize"));
            return true;
        }
        if search_box(&frame, text).to_f64().contains(pos) {
            self.home_search_start();
            self.osk_wake();
            return true;
        }
        if self.home_search().is_some() && self.home_drawer().is_none() {
            self.home_search_end();
            return true;
        }
        false
    }

    /// Home's grid under its categories or not, here and in the file.
    pub fn home_categorize(&mut self, on: bool) {
        tracing::info!(on, "home: categories");
        self.home.scroll.slide.target = 0.0;
        self.home.chosen = None;
        self.settings_set(&[("home.categorize", subline_config::Value::Bool(on))]);
        self.request_redraw();
    }

    /// The button that turns the categories on and off, from the display's corner, while home
    /// shows it.
    pub fn home_buttons(&mut self) -> Vec<subline_ipc::ControlHit> {
        if !self.home_here() || !self.home.has_categories() {
            return Vec::new();
        }
        let Some(view) = self.viewport() else {
            return Vec::new();
        };
        let facts = self.home_facts();
        let Some(frame) = self.home_frame(&facts) else {
            return Vec::new();
        };
        let r = categories_button(&frame, self.settings.number("appearance.text_scale"));
        vec![subline_ipc::ControlHit {
            name: "categories".into(),
            rect: [
                r.loc.x - view.loc.x,
                r.loc.y - view.loc.y,
                r.size.w,
                r.size.h,
            ],
        }]
    }

    pub(super) fn home_search_start(&mut self) {
        if self.home_search().is_none() {
            let search = crate::field::Field::new(crate::field::Purpose::Search);
            self.field_to(Some(search));
            self.home.scroll.slide.target = 0.0;
        }
    }

    /// A physical key that types something starts the search, the on-screen keyboard left down.
    /// A window over home has the keys (a drawer's, a picture in picture): what is typed is its,
    /// not home's search.
    pub(super) fn keys_over_home(&self) -> bool {
        self.drawers.keys.is_some() || self.pip.keys.is_some()
    }

    pub fn home_type_to_search(&mut self, evdev: u32, mods: &ModifiersState, sym: Keysym) -> bool {
        if self.modal().is_some()
            || self.field.is_some()
            || self.desk().shell.view != View::Home
            || self.keys_over_home()
            || mods.ctrl
            || mods.alt
            || mods.logo
        {
            return false;
        }
        // Any key that types: a sum starts with a digit or a bracket, a command with ">".
        let letter =
            subline_osk_layout::us_char(evdev, false).is_some_and(|c| c.is_ascii_alphabetic());
        if !(letter
            || crate::languages::accent::begins(sym)
            || sym
                .key_char()
                .is_some_and(|c| !c.is_control() && !c.is_whitespace()))
        {
            return false;
        }
        if self.home_covered() {
            self.empty_raise(true, 0.0);
        }
        self.home_search_start();
        self.osk_put_away();
        true
    }

    /// Esc on home: the search first, then home itself.
    pub fn home_escape(&mut self) -> bool {
        // A menu in a drawer is home's though a window has the keys.
        if self.home_drawer().is_some() && self.home_menu_close() {
            return true;
        }
        if !self.home_has_keys() {
            return false;
        }
        if self.home_menu_close() {
            return true;
        }
        if let Some(i) = self.home_drawer() {
            // What is typed first, then the drawer.
            if self.home_query().is_empty() {
                self.drawer_close(i);
            } else {
                self.home_search_clear();
            }
            return true;
        }
        if self.home_search().is_some() {
            self.home_search_end();
            return true;
        }
        if self.empty_applies() {
            if self.empty_shown() {
                return false;
            }
            self.empty_raise(false, 0.0);
            return true;
        }
        self.shell_action(subline_ipc::Action::Home);
        true
    }

    fn home_search_clear(&mut self) {
        self.compose_flush();
        if let Some(field) = &mut self.field {
            field.clear();
        }
        self.home.chosen = None;
        self.home.scroll.slide.target = 0.0;
        self.request_redraw();
    }

    /// The keyboard leaves this display, as focus leaves Spotlight: the search ends and home
    /// called over windows goes. An empty cell's home is the cell: it stays, its cover back
    /// down.
    pub fn home_leave(&mut self) {
        self.home_to(None);
        if self.modal().is_some() || self.desk().shell.view != View::Home {
            return;
        }
        if !self.layout().active_is_empty() {
            self.set_view(View::Cell);
        } else if self.empty_content() == crate::empty::Content::Cover && !self.empty_shown() {
            self.empty_raise(false, 0.0);
        } else {
            self.home_search_end();
        }
    }

    pub fn home_search_end(&mut self) {
        if self.modal().is_some() || self.home_search().is_none() {
            return;
        }
        self.field_to(None);
        self.home.scroll.slide.target = 0.0;
        self.osk_wake();
    }

    /// Enter in the search: what is picked, or else the first.
    pub fn home_submit(&mut self) {
        let query = self.home_query();
        self.home_open_pick(self.home.chosen(&query).unwrap_or(0));
    }

    /// Does what pick `at` stands for: opens its app (and the search ends), or its row's thing.
    pub(super) fn home_open_pick(&mut self, at: usize) {
        let offset = self.home_offset(self.frame);
        let Some((sheet, facts)) = self.home_sheet(offset) else {
            return;
        };
        match sheet.picks.get(at).map(|p| p.0) {
            Some(Pick::Slot(i)) => {
                let slot = &sheet.slots[i];
                if let Some(drawer) = self.home_drawer() {
                    if let Some(window) = self.app_raised(slot.app) {
                        self.drawer_pick_window(drawer, &window);
                        return;
                    }
                    self.home_drawer_asked();
                }
                self.app_launch(slot.app, Some(slot.icon));
                self.home_search_end();
            }
            Some(Pick::Line(i)) => {
                if let Some(found) = facts.found.get(sheet.lines[i].found) {
                    self.home_found_open(found, &facts.query);
                }
            }
            None => {}
        }
    }

    /// The arrow keys pick a slot or a row, line by line and one by one, and the grid scrolls to
    /// it; Enter opens it. In the search, or on home with no field.
    pub fn home_key(&mut self, sym: Keysym, mods: &ModifiersState) -> bool {
        if !self.home_has_keys() || self.home_covered() || mods.ctrl || mods.alt || mods.logo {
            return false;
        }
        if self.field.is_some() && self.home_search().is_none() {
            return false;
        }
        let query = self.home_query();
        let chosen = self.home.chosen(&query);
        if matches!(sym, Keysym::Return | Keysym::KP_Enter) {
            if self.field.is_some() {
                return false;
            }
            let Some(at) = chosen else { return false };
            self.home_open_pick(at);
            self.home.chosen = None;
            return true;
        }
        if !matches!(
            sym,
            Keysym::Up | Keysym::Down | Keysym::Left | Keysym::Right
        ) {
            return false;
        }
        let Some((sheet, _)) = self.home_sheet(0.0) else {
            return false;
        };
        let count = sheet.picks.len();
        let Some(at) = chosen.filter(|_| count > 0) else {
            if count > 0 {
                self.home.chosen = Some((query, 0));
                self.home_show_pick(0);
                self.request_redraw();
            }
            return true;
        };
        let to = match sym {
            Keysym::Left => at.saturating_sub(1),
            Keysym::Right => (at + 1).min(count - 1),
            Keysym::Up => sheet.step(at, false),
            _ => sheet.step(at, true),
        };
        self.home.chosen = Some((query, to));
        self.home_show_pick(to);
        self.request_redraw();
        true
    }

    /// Scrolls the grid as little as brings pick `at` wholly into its area.
    fn home_show_pick(&mut self, at: usize) {
        let Some((sheet, _)) = self.home_sheet(0.0) else {
            return;
        };
        let Some(rect) = sheet.rect(at) else { return };
        let now = Instant::now();
        let (top, h) = (
            (rect.loc.y - sheet.area.loc.y) as f64,
            sheet.area.size.h as f64,
        );
        let (lo, hi) = (-top, h - top - rect.size.h as f64);
        self.home.scroll.within(sheet.min, 0.0).show(
            lo,
            hi,
            now,
            self.recognizer.config.spring_omega,
        );
    }

    /// A wheel or two fingers on a touchpad over home: the grid scrolls by as much, within its ends,
    /// each turn on from where the last one goes. `drawer`: home in that drawer, or the view's. A
    /// search going on in the other keeps its place and its keys.
    pub fn home_wheel(&mut self, drawer: Option<usize>, delta: Point<f64, Logical>) {
        let view = self.desk().shell.view == View::Home && !self.empty_shown();
        if self.modal().is_some() || (drawer.is_none() && !view) || delta.y == 0.0 {
            return;
        }
        if self.home.drawer() != drawer && self.home_search().is_none() {
            self.home_to(drawer);
        }
        let facts = self.home_facts_in(drawer);
        let Some(frame) = self.home_frame(&facts) else {
            return;
        };
        let min = self.home.sheet(&frame, &facts, 0.0).min;
        let omega = self.recognizer.config.spring_omega;
        let Some(scroll) = self.home.scroller(drawer) else {
            return;
        };
        scroll
            .within(min, 0.0)
            .wheel(-delta.y, Instant::now(), omega);
        self.home_menu_close();
        self.request_redraw();
    }
}
