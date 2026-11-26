//! Home: a clock over a searchable grid of the installed apps.

mod apps;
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
use subline_ipc::View;

use crate::{
    bake::Bake,
    desktop,
    motion::{Camera, Motion, SETTLED_PX, Scroller},
    render::ShellElement,
    state::Subline,
    surfaces::{Cx, Here},
    tile::Layout,
};
use layout::{Pick, Sheet};

const SLOT: (i32, i32) = (108, 116);
const ICON: i32 = 60;
const PAD: i32 = 16;
/// A found row, its icon, a title over rows.
const ROW_H: i32 = 52;
const ROW_ICON: i32 = 32;
const HEAD_H: i32 = 32;
/// A category on the grid: the row its name takes (the box's top line through its middle), the
/// box's corners and the room under its apps and between boxes.
const GROUP_TITLE: i32 = 30;
const GROUP_RADIUS: i32 = 14;
const GROUP_END: i32 = 6;
const GROUP_GAP: i32 = 12;
/// Between the box's line and its name, each side.
const GROUP_NAME_GAP: i32 = 6;
/// How far a box reaches past its slots each side; the grid leaves `PAD` on either side.
const GROUP_OUT: i32 = 8;

#[derive(Default)]
pub struct Home {
    apps: Option<Vec<App>>,
    /// Logical px, 0 or less.
    scroll: Scroller,
    /// Names cut to fit under their icons; shaping text is not cheap.
    fitted: HashMap<usize, String>,
    found: HashMap<String, Option<usize>>,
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
    /// The frequent row as worked out last, for how many, what it was worked out from.
    frequent: Option<((usize, u64, u64, u64), Vec<usize>)>,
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
        let query = self.home_query();
        let chosen = self.home.chosen(&query);
        let found = self.home_found(&query);
        let panel = self.home_panel();
        let frequent = match query.is_empty() && self.settings.flag("home.frequent") {
            true => {
                let n = self.viewport().map_or(0, |v| {
                    frame(v, self.insets(), self.band(), panel).columns() as usize
                });
                self.home.frequent(n)
            }
            false => Vec::new(),
        };
        let (field, keys, text) = (
            self.home_search().map(|f| f.selected),
            self.osk_rect().map(|(_, r)| r.loc.y),
            self.settings.number("appearance.text_scale"),
        );
        let categorize = self
            .home
            .has_categories()
            .then(|| self.settings.flag("home.categorize"));
        let groups = match categorize {
            Some(true) => self.home.groups(),
            _ => Vec::new(),
        };
        HomeFacts {
            query,
            field,
            keys,
            text,
            chosen,
            found,
            frequent,
            groups,
            categorize,
            panel,
        }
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
        if self.desk().shell.view != View::Home || self.empty_state().is_some_and(|e| e != "home") {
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
        if self.desk().shell.view != View::Home {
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
        if self.empty_tap(pos) {
            return true;
        }
        if let Some(at) = self.home_pick_at(pos) {
            self.home_open_pick(at);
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
        let open = match self
            .home
            .menu
            .as_ref()
            .filter(|m| m.output == here.output)
            .map(|m| (m.app, m.icon))
        {
            Some((app, icon)) => {
                self.home_menu_on(here.viewport, here.band)
                    .map(|(panel, title, rows)| {
                        let pressed = self
                            .home_menu_pressed()
                            .and_then(|c| rows.iter().position(|(_, r, _)| *r == c));
                        let below = panel.loc.y > icon.loc.y;
                        let from = Point::from((
                            icon.loc.x + icon.size.w / 2,
                            if below {
                                panel.loc.y
                            } else {
                                panel.loc.y + panel.size.h
                            },
                        ));
                        let rows = rows.into_iter().map(|(r, _, t)| (r, t)).collect();
                        (
                            (here.output.clone(), app),
                            crate::draw::Menu {
                                panel,
                                title,
                                rows,
                                marks: Vec::new(),
                                pressed,
                                from,
                            },
                        )
                    })
            }
            None => None,
        };
        let grow = self.settings.number("gesture.menu_grow");
        let menu = match open.is_some()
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
        };
        // The search runs again for home's facts: not for a display home is not on.
        let desk = &self.displays.list[here.display].desk;
        if menu.is_none()
            && slots_in(
                self.grids.get(here.grid),
                here.viewport,
                overview,
                &desk.camera,
                &desk.motion,
                here.frame,
            )
            .is_empty()
        {
            return Vec::new();
        }
        let (facts, content) = (self.home_facts(), self.empty_content());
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
                camera,
                motion,
                empty,
                home_baked,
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
    layout: &Layout,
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
