//! Home: a clock over a searchable grid of the installed apps.

mod apps;
mod at;
mod draw;
mod keys;
mod layout;
mod menu;
mod touch;

pub use apps::{App, Group, strip_field_codes};
pub use draw::HomeBaked;
pub use layout::{Frame, HomeFacts, frame, panel, widget};
pub use menu::HomeChoice;

use std::{collections::HashMap, time::Instant};

use smithay::utils::{Logical, Point, Rectangle};

use crate::theme::{SPACE_M, SPACE_S, SPACE_XS};
use crate::{
    bake::Bake,
    desktop,
    motion::{Camera, Motion, SETTLED_PX, Scroller},
    render::ShellElement,
    state::Subline,
    surfaces::{Cx, Here},
    tile::TileLayout,
};
use layout::{Pick, Sheet};

const SLOT: (i32, i32) = (108, 116);
const ICON: i32 = 60;
/// A found row's icon, and a title over rows.
const ROW_ICON: i32 = 32;
const HEAD_H: i32 = 32;
/// A category on the grid: the row its name takes (the box's top line through its middle), the
/// box's corners and the room under its apps and between boxes.
const GROUP_TITLE: i32 = 30;
const GROUP_RADIUS: i32 = 14;
const GROUP_END: i32 = SPACE_S;
const GROUP_GAP: i32 = SPACE_M;
/// Between the box's line and its name, each side.
const GROUP_NAME_GAP: i32 = SPACE_XS;
/// How far a box reaches past its slots each side; the grid leaves `SPACE_L` on either side.
const GROUP_OUT: i32 = SPACE_S;

/// What the frequent row is worked out from: how many, the opens, the listings and the hidden
/// apps' changes, each counted.
type FrequentFrom = (usize, u64, u64, u64);

#[derive(Default)]
pub struct Home {
    apps: Option<Vec<App>>,
    /// Logical px, 0 or less.
    scroll: Scroller,
    /// Home is an empty drawer's rather than the view's.
    drawer: Option<at::InDrawer>,
    /// Names cut to fit under their icons; shaping text is not cheap.
    fitted: HashMap<usize, String>,
    found: HashMap<String, Option<usize>>,
    /// The session's keyboard layouts, for a query typed with another of them on.
    layouts: crate::typed::Layouts,
    /// `home.hidden`, lowercased: apps the grid and the search leave out, the dock still finds.
    hidden: Vec<String>,
    /// Counts the changes to `hidden`, for the pictures to follow.
    hidden_changes: u64,
    /// `[[home.categories]]`: each name with its apps' ids, lowercased, without `.desktop`.
    categories: Vec<(String, Vec<String>)>,
    categories_changes: u64,
    /// The groups as worked out last, and what from.
    groups: Option<((u64, u64, u64), Vec<Group>)>,
    /// The slot picked with the arrow keys, by its place among those shown, and the search it was
    /// picked in: typing more picks again. While a search has none picked, its first is.
    chosen: Option<(String, usize)>,
    menu: Option<HomeMenu>,
    menu_fade: crate::draw::MenuFade<(smithay::output::Output, usize)>,
    /// When each app was opened, read once, and how many times since.
    launches: Option<crate::launches::Launches>,
    opened: u64,
    /// The frequent row as worked out last, and what from.
    /// The view's, and a drawer's.
    frequent: [Option<(FrequentFrom, Vec<usize>)>; 2],
    /// The search whose answer was copied.
    copied: Option<String>,
    /// How many times home has been drawn into its texture.
    pub bakes: u64,
    /// Counts the times the apps are read again, for the pictures to follow.
    listed: u64,
    dirs: AppDirs,
    /// The finger on home.
    touch: Option<touch::HomeTouch>,
}

/// The folders desktop entries are read from: an app installed or removed changes one.
struct AppDirs(Vec<subline_config::file::Watch>);

impl Default for AppDirs {
    fn default() -> Self {
        Self(
            desktop::data_dirs()
                .into_iter()
                .map(|d| subline_config::file::Watch::new(d.join("applications")))
                .collect(),
        )
    }
}

impl Home {
    pub fn is_moving(&self) -> bool {
        self.scroll.slide.motion.is_moving() || self.menu_fade.is_moving()
    }

    /// The grid is at rest at its top.
    pub fn at_top(&self) -> bool {
        self.scroll.slide.target == 0.0 && !self.is_moving()
    }

    pub fn tick(&mut self, now: Instant, omega: f64) -> bool {
        if self.menu.is_none() {
            self.menu_fade.close(now, omega);
        }
        self.menu_fade.tick(now);
        if let Some(at) = &mut self.drawer {
            at.view_scroll.slide.settled(now, SETTLED_PX);
        }
        !self.scroll.slide.settled(now, SETTLED_PX)
    }

    /// Read the apps again: names in another language, or apps installed or removed.
    pub fn forget_apps(&mut self) {
        self.apps = None;
        self.fitted.clear();
        self.found.clear();
        self.listed += 1;
    }

    /// Whether an app was installed, removed or changed since last asked.
    pub fn apps_changed(&mut self) -> bool {
        self.dirs
            .0
            .iter_mut()
            .fold(false, |any, w| w.changed() | any)
    }

    /// Whether the apps left out changed.
    pub fn set_hidden(&mut self, ids: &[String]) -> bool {
        let hidden: Vec<String> = ids.iter().map(|id| id.to_lowercase()).collect();
        if hidden == self.hidden {
            return false;
        }
        self.hidden = hidden;
        self.hidden_changes += 1;
        true
    }

    /// Whether the categories changed.
    pub fn set_categories(&mut self, categories: &[subline_config::categories::Category]) -> bool {
        let key = |id: &String| {
            let id = id.to_lowercase();
            id.strip_suffix(".desktop").map(str::to_owned).unwrap_or(id)
        };
        let categories: Vec<(String, Vec<String>)> = categories
            .iter()
            .map(|c| (c.name.clone(), c.apps.iter().map(key).collect()))
            .collect();
        if categories == self.categories {
            return false;
        }
        self.categories = categories;
        self.categories_changes += 1;
        true
    }

    pub fn has_categories(&self) -> bool {
        !self.categories.is_empty()
    }

    fn chosen(&self, query: &str) -> Option<usize> {
        match &self.chosen {
            Some((q, at)) if q == query => Some(*at),
            // The palette alone picks nothing, for Enter not to do what happens to be first.
            _ => (!query.trim().is_empty() && query.trim() != ">").then_some(0),
        }
    }

    pub fn forget_chosen(&mut self) {
        self.chosen = None;
    }

    pub fn copy(&mut self, query: &str) {
        self.copied = Some(query.to_owned());
    }

    pub fn copied(&self, query: &str) -> bool {
        self.copied.as_deref() == Some(query)
    }
}

/// An app's menu, opened by a long press or a right click on its icon, on the display it was
/// opened on; it closes if the search changes under it.
struct HomeMenu {
    app: usize,
    output: smithay::output::Output,
    query: String,
    /// The app's icon as it was then.
    icon: Rectangle<i32, Logical>,
}

/// Home as drawn in one cell's place: how far across and down the screen and how strongly.
#[derive(Debug, Clone, Copy)]
pub struct HomeSlot {
    pub dx: i32,
    pub dy: i32,
    pub alpha: f64,
    pub active: bool,
    /// The cell it is in.
    pub index: usize,
    /// Nothing is open there, so what empty cells show stands in for home.
    pub rest: bool,
}

impl Subline {
    /// What home shows that is not its own, now.
    pub fn home_facts(&mut self) -> HomeFacts {
        self.home_facts_in(self.home_drawer())
    }

    pub fn home_panel(&self) -> Option<(f64, f64)> {
        panel(&self.settings, self.layout())
    }

    /// Where home lays itself out on the display at hand.
    fn home_frame(&self, facts: &HomeFacts) -> Option<Frame> {
        Some(frame(
            self.viewport()?,
            self.insets(),
            self.band(),
            facts.panel,
        ))
    }

    /// Home's scrolling part on the display at hand, with what it was laid out from.
    fn home_sheet(&mut self, offset: f64) -> Option<(Sheet, HomeFacts)> {
        let facts = self.home_facts();
        let frame = self.home_frame(&facts)?;
        Some((self.home.sheet(&frame, &facts, offset), facts))
    }

    pub fn home_at_top(&self) -> bool {
        self.home.at_top()
    }

    /// The icons home shows wholly on the display at hand, from its corner: where a tap opens
    /// each app.
    pub fn home_targets(&mut self) -> Vec<subline_ipc::HomeApp> {
        let covered =
            self.home_drawer().is_none() && self.empty_state().is_some_and(|e| e != "home");
        if !self.home_here() || covered {
            return Vec::new();
        }
        let Some(view) = self.viewport() else {
            return Vec::new();
        };
        let Some((sheet, facts)) = self.home_sheet(self.home_offset(self.frame)) else {
            return Vec::new();
        };
        let apps = self.home.apps.as_deref().unwrap_or_default();
        let columns = frame(view, self.insets(), self.band(), facts.panel).columns() as usize;
        let frequent = if facts.query.is_empty() {
            facts.frequent.len().min(columns)
        } else {
            0
        };
        sheet
            .picks
            .iter()
            .enumerate()
            .filter_map(|(at, (pick, _))| match pick {
                Pick::Slot(i) => Some((at, *i, &sheet.slots[*i])),
                Pick::Line(_) => None,
            })
            .filter(|(.., c)| sheet.area.contains_rect(c.icon))
            .filter_map(|(at, i, c)| {
                let app = apps.get(c.app)?;
                let r = c.icon.loc - view.loc;
                Some(subline_ipc::HomeApp {
                    id: app.id.clone(),
                    name: app.name.clone(),
                    rect: [r.x, r.y, c.icon.size.w, c.icon.size.h],
                    chosen: facts.chosen == Some(at),
                    frequent: i < frequent,
                })
            })
            .collect()
    }

    /// The rows found that show wholly on the display at hand, from its corner.
    pub fn home_found_targets(&mut self) -> Vec<subline_ipc::HomeRow> {
        if !self.home_here() {
            return Vec::new();
        }
        let Some(view) = self.viewport() else {
            return Vec::new();
        };
        let Some((sheet, facts)) = self.home_sheet(self.home_offset(self.frame)) else {
            return Vec::new();
        };
        sheet
            .picks
            .iter()
            .enumerate()
            .filter_map(|(at, (pick, _))| match pick {
                Pick::Line(i) => Some((at, &sheet.lines[*i])),
                Pick::Slot(_) => None,
            })
            .filter(|(_, l)| sheet.area.contains_rect(l.rect))
            .filter_map(|(at, l)| {
                let found = facts.found.get(l.found)?;
                let r = l.rect.loc - view.loc;
                Some(subline_ipc::HomeRow {
                    title: found.title.clone(),
                    note: found.note.clone(),
                    rect: [r.x, r.y, l.rect.size.w, l.rect.size.h],
                    chosen: facts.chosen == Some(at),
                })
            })
            .collect()
    }

    fn home_offset(&self, now: Instant) -> f64 {
        self.home.scroll.value(now)
    }

    /// The pick under `pos` on home.
    fn home_pick_at(&mut self, pos: Point<f64, Logical>) -> Option<usize> {
        let offset = self.home_offset(self.frame);
        self.home_sheet(offset)?.0.pick_at(pos)
    }

    /// The app under `pos` on home, and its icon.
    pub fn home_app_at(
        &mut self,
        pos: Point<f64, Logical>,
    ) -> Option<(usize, Rectangle<i32, Logical>)> {
        let offset = self.home_offset(self.frame);
        let (sheet, _) = self.home_sheet(offset)?;
        match sheet.picks.get(sheet.pick_at(pos)?)?.0 {
            Pick::Slot(i) => Some((sheet.slots[i].app, sheet.slots[i].icon)),
            Pick::Line(_) => None,
        }
    }

    /// A tap on home that was not on the shell's own buttons; false if it was on nothing.
    pub fn home_tap(&mut self, pos: Point<f64, Logical>) -> bool {
        let drawer = self.home_drawer();
        if drawer.is_none() && self.empty_tap(pos) {
            return true;
        }
        if let Some(at) = self.home_pick_at(pos) {
            self.home_open_pick(at);
            return true;
        }
        if let Some(i) = drawer {
            if !self.home_search_tap(pos) && self.home_search().is_none() {
                self.home_search_in(i);
            }
            return true;
        }
        if self.home_search_tap(pos) {
            return true;
        }
        if self.empty_applies() {
            self.empty_raise(false, 0.0);
            return true;
        }
        false
    }

    /// The open app menu on display `here`, or one fading out, and how much of it shows.
    fn home_menu_drawn(&mut self, here: &Here) -> Option<(crate::draw::DrawnMenu, f64)> {
        let open = match self
            .home
            .menu
            .as_ref()
            .filter(|m| m.output == here.output)
            .map(|m| m.app)
        {
            Some(app) => self.home_menu_on(here.viewport, here.band).map(|menu| {
                let pressed = self.home_menu_pressed().and_then(|c| menu.index_of(&c));
                ((here.output.clone(), app), menu.drawn(pressed))
            }),
            None => None,
        };
        match open.is_some()
            || self
                .home
                .menu_fade
                .key()
                .is_some_and(|(o, _)| *o == here.output)
        {
            true => self
                .home
                .menu_fade
                .follow(open, here.frame, self.recognizer.config.spring_omega)
                .map(|(m, t)| (m.clone(), t)),
            false => None,
        }
    }

    /// The app menu open in a drawer's home, over the drawer.
    pub fn home_drawer_menu_elements<R>(
        &mut self,
        here: &Here,
        renderer: &mut R,
        scale: f64,
    ) -> Vec<ShellElement<R>>
    where
        R: Bake,
    {
        if self.home.drawer().is_none() {
            return Vec::new();
        }
        let grow = self.settings.number("gesture.menu_grow");
        let menu = self.home_menu_drawn(here);
        self.parts(here, |p| match menu {
            Some((menu, t)) => crate::draw::menu(p.paint, renderer, &menu, t, grow, scale),
            None => Vec::new(),
        })
    }

    /// Home on display `here`.
    pub fn home_elements<R>(
        &mut self,
        here: &Here,
        renderer: &mut R,
        scale: f64,
    ) -> Vec<ShellElement<R>>
    where
        R: Bake,
    {
        let overview = self.overview_zoom();
        let grow = self.settings.number("gesture.menu_grow");
        let menu = match self.home.drawer() {
            Some(_) => None,
            None => self.home_menu_drawn(here),
        };
        // The search runs again for home's facts: not for a display home is not on.
        let desk = &self.displays.list[here.display].desk;
        if menu.is_none()
            && slots_in(
                self.grids.get(here.grid),
                here.viewport,
                overview,
                &desk.scene.camera,
                &desk.scene.motion,
                here.frame,
            )
            .is_empty()
        {
            return Vec::new();
        }
        let (facts, content) = (self.home_facts_in(None), self.empty_content());
        // A plain background is the look's own colour; a picture may be as bright as the text.
        let picture =
            !self.settings.background_image.is_empty() || self.layer_background(&here.output);
        let dim = if picture {
            self.settings.number("home.scrim")
        } else {
            0.0
        };
        self.parts(here, |p| {
            let mut elements = Vec::new();
            if let Some((menu, t)) = menu {
                elements = crate::draw::menu(p.paint, renderer, &menu, t, grow, scale);
            }
            let now = p.cx.frame;
            let crate::displays::Desk {
                empty,
                home_baked,
                scene: crate::scene::Scenery { camera, motion, .. },
                ..
            } = &mut *p.desk;
            let slots: Vec<(HomeSlot, f64)> =
                slots_in(p.cx.layout, p.cx.viewport, overview, camera, motion, now)
                    .into_iter()
                    .map(|s| (s, empty.share(&s, content, now)))
                    .filter(|(_, h)| *h > 0.001)
                    .collect();
            elements.extend(p.home.render(
                &p.cx,
                &mut crate::surfaces::draw!(p, renderer, scale),
                home_baked,
                &facts,
                slots,
                dim,
            ));
            elements
        })
    }
}

/// Home fades in as the cell view fades out. It is the current cell's and what an empty one shows,
/// so it rides the cells' motion, and an empty neighbor brought in by a swipe shows it too.
pub fn slots(cx: &Cx, camera: &Camera, motion: &(Motion, Motion), now: Instant) -> Vec<HomeSlot> {
    slots_in(
        cx.layout,
        cx.viewport,
        cx.settings.number("overview.zoom"),
        camera,
        motion,
        now,
    )
}

pub fn slots_in(
    layout: &TileLayout,
    view: Rectangle<i32, Logical>,
    overview: f64,
    camera: &Camera,
    motion: &(Motion, Motion),
    now: Instant,
) -> Vec<HomeSlot> {
    let presence = camera.presence(now);
    let zoomed_in = ((camera.view_zoom(now) - overview) / (1.0 - overview)).clamp(0.0, 1.0);
    let (w, h) = (view.size.w, view.size.h);
    let moved = (
        motion.0.value(now).round() as i32,
        motion.1.value(now).round() as i32,
    );
    let active = layout.current_cell();
    let (ar, ac) = layout.cell_of(active);
    let cells = layout.cells();
    [(0, 0), (-1, 0), (1, 0), (0, -1), (0, 1)]
        .into_iter()
        .filter_map(|(dx, dy)| layout.cell_beside(dx, dy))
        .filter_map(|i| {
            let (r, c) = layout.cell_of(i);
            let dx = (c as i32 - ac as i32) * w + moved.0;
            let dy = (r as i32 - ar as i32) * h + moved.1;
            let rest = cells[i].windows().is_empty();
            let alpha = match (rest, i == active) {
                (true, _) => (1.0 - presence).max(presence * zoomed_in),
                (false, true) => 1.0 - presence,
                (false, false) => 0.0,
            };
            (dx.abs() < w && dy.abs() < h && alpha > 0.01).then_some(HomeSlot {
                dx,
                dy,
                alpha,
                active: i == active,
                index: i,
                rest,
            })
        })
        .collect()
}
