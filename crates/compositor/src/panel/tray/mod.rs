//! The tray tab: the apps' status items in a grid, and an item's menu sliding in over it as
//! control center's details do, a submenu one step further in.

mod ipc;
mod touch;
mod view;

use std::{collections::HashMap, sync::Arc, time::Instant};

use smithay::{
    output::Output,
    utils::{Logical, Point, Rectangle, Size},
};

use super::{BACK_PAST, PageId, PageKit, Panel, PanelKind, Way};
use crate::icons::Icon;
use crate::picture::Pixels;
use crate::providers::TrayCommand;
use crate::providers::tray::{Item, Node, Tray};
use crate::theme::{ROW, SPACE_M};
use crate::{
    motion::{Scroller, Slide},
    state::Subline,
    surfaces::Cx,
    text::Paint,
    touch::{LongPress, TouchTrack},
};

/// Items go as many to a row as have cells this wide.
const CELL_MIN_W: i32 = 112;
pub(super) const CELL_H: i32 = 84;
const ICON: i32 = 40;
const DOT: i32 = 8;
pub(super) const HEAD_H: i32 = 48;
const SEPARATOR_H: i32 = 9;
const MARK: i32 = 18;

#[derive(Debug, Clone, PartialEq)]
pub(super) enum Hit {
    Item(String),
    Back,
    Row(i32),
}

/// The items' cells, side by side and row under row, from `loc`.
pub(super) fn cells(
    loc: Point<i32, Logical>,
    width: i32,
    count: usize,
) -> Vec<Rectangle<i32, Logical>> {
    let n = columns(width);
    let w = (width - 2 * SPACE_M) / n;
    (0..count as i32)
        .map(|i| {
            Rectangle::new(
                (
                    loc.x + SPACE_M + (i % n) * w,
                    loc.y + SPACE_M + (i / n) * CELL_H,
                )
                    .into(),
                (w, CELL_H).into(),
            )
        })
        .collect()
}

fn columns(width: i32) -> i32 {
    ((width - 2 * SPACE_M) / CELL_MIN_W).max(1)
}

pub(super) fn grid_h(count: usize, width: i32) -> i32 {
    let n = columns(width);
    2 * SPACE_M + (count.max(1) as i32 + n - 1) / n * CELL_H
}

/// A menu entry's row, and the entry's index among the node's children.
pub(super) type MenuRow = (Rectangle<i32, Logical>, usize);

/// A menu's head (back, and its name), then a row for each entry, from `loc`.
pub(super) fn rows(
    loc: Point<i32, Logical>,
    width: i32,
    node: Option<&Node>,
) -> (Rectangle<i32, Logical>, Vec<MenuRow>) {
    let head = Rectangle::new(loc, (width, HEAD_H).into());
    let mut y = loc.y + HEAD_H;
    let mut out = Vec::new();
    for (i, child) in node.map_or(&[][..], |n| &n.children[..]).iter().enumerate() {
        let h = if child.separator { SEPARATOR_H } else { ROW };
        out.push((Rectangle::new((loc.x, y).into(), (width, h).into()), i));
        y += h;
    }
    (head, out)
}

pub(super) fn menu_h(node: Option<&Node>) -> i32 {
    HEAD_H
        + node.map_or(0, |n| {
            n.children
                .iter()
                .map(|c| if c.separator { SEPARATOR_H } else { ROW })
                .sum::<i32>()
        })
        + SPACE_M / 2
}

struct TrayTouch {
    track: TouchTrack,
    hit: Option<Hit>,
    way: Option<Way>,
    /// The depth and the scroll when it landed.
    depth: f64,
    from: f64,
    /// It landed on something moving, which it stopped.
    caught: bool,
}

#[derive(Debug, Clone)]
struct Hold {
    key: String,
    pos: Point<f64, Logical>,
    press: LongPress,
    fired: bool,
}

/// A display's tray tab as it is shown and touched there.
#[derive(Default)]
pub struct TrayView {
    /// The item whose menu is open, and the submenus gone into by id; kept while a step back
    /// slides out.
    menu: Option<(String, Vec<i32>)>,
    /// How far in the view stands: 0 the items, 1 the item's menu, 2 a submenu of it, between
    /// while it slides.
    depth: Slide,
    touch: Option<TrayTouch>,
    hold: Option<Hold>,
    /// The menu in front.
    scroll: Scroller,
    /// Pixmaps made icons for the size they were last drawn at (device px), by item.
    pixmaps: HashMap<String, (Arc<Pixels>, u32, Icon)>,
    /// The panel went in while it showed: opened again, it is the grid.
    away: bool,
}

impl TrayView {
    fn level(&self) -> usize {
        self.depth.target.round().max(0.0) as usize
    }

    /// The menu `level` steps in (1 the item's own).
    fn node<'a>(&self, tray: &'a Tray, level: usize) -> Option<&'a Node> {
        let (key, path) = self.menu.as_ref()?;
        let root = tray.menu_of(key)?;
        if level == 0 || level > path.len() + 1 {
            return None;
        }
        let (node, depth) = root.down(&path[..level - 1]);
        (depth == level - 1).then_some(node)
    }

    fn title(&self, tray: &Tray, level: usize) -> String {
        let Some((key, path)) = &self.menu else {
            return String::new();
        };
        if level <= 1 {
            return tray
                .item(key)
                .map_or_else(String::new, |i| i.name().to_owned());
        }
        let parent = self.node(tray, level - 1);
        parent
            .and_then(|p| {
                p.children
                    .iter()
                    .find(|c| Some(c.id) == path.get(level - 2).copied())
            })
            .map_or_else(String::new, |c| c.label.clone())
    }

    fn level_h(&self, tray: &Tray, level: usize, width: i32) -> i32 {
        if level == 0 {
            grid_h(tray.shown().count(), width)
        } else {
            menu_h(self.node(tray, level))
        }
    }

    pub fn animating(&self) -> bool {
        self.depth.motion.is_moving() || self.scroll.slide.motion.is_moving()
    }

    /// To step `level`, thrown at `velocity` by a finger or else keeping the speed it has.
    fn go(&mut self, level: usize, velocity: Option<f64>, now: Instant, omega: f64) {
        match velocity {
            Some(velocity) => self.depth.go(level as f64, velocity, now, omega),
            None if self.depth.is_held() => self.depth.go(level as f64, 0.0, now, omega),
            None => self.depth.aim(level as f64, now, omega),
        }
        self.scroll = Scroller::default();
    }

    /// Out of sight, or opened again after the panel went in, it is the grid; a step back that
    /// has slid out is forgotten. True if the menu was let go of.
    fn tick(&mut self, in_sight: bool, open: bool, tray: &Tray, now: Instant, omega: f64) -> bool {
        if in_sight && !open {
            self.away = true;
        }
        if !in_sight || open && self.away {
            self.away = false;
            self.touch = None;
            self.hold = None;
            self.depth = Slide::at(0.0);
            self.scroll = Scroller::default();
            return self.menu.take().is_some();
        }
        self.depth.settled(now, crate::motion::SETTLED);
        if let Some((key, path)) = &mut self.menu {
            if tray.item(key).is_none() {
                self.menu = None;
                self.go(0, None, now, omega);
                return true;
            }
            if let Some(root) = tray.menu_of(key) {
                let (_, found) = root.down(path);
                if found < path.len() {
                    path.truncate(found);
                    if self.depth.target > (found + 1) as f64 {
                        self.go(found + 1, None, now, omega);
                    }
                }
            }
        }
        if !self.depth.motion.is_moving() && !self.depth.is_held() {
            let level = self.level();
            if level == 0 {
                return self.menu.take().is_some();
            }
            if let Some((_, path)) = &mut self.menu {
                path.truncate(level - 1);
            }
        }
        false
    }
}

impl Panel {
    pub(crate) fn tray_size(
        &mut self,
        cx: &Cx,
        kit: &mut PageKit,
        _paint: &mut Paint,
        max_h: i32,
    ) -> Size<i32, Logical> {
        let width = crate::notify::notes_width(cx.viewport);
        let tray = &*kit.providers.tray;
        let pos = self.tray.depth.value(cx.frame).max(0.0);
        let (a, b) = (pos.floor() as usize, pos.ceil() as usize);
        let mut h = self.tray.level_h(tray, a, width) as f64;
        if b != a {
            h += (self.tray.level_h(tray, b, width) as f64 - h) * (pos - a as f64);
        }
        (width, (h.round() as i32).min(max_h)).into()
    }

    pub(super) fn tray_rect(
        &mut self,
        cx: &Cx,
        kit: &mut PageKit,
        paint: &mut Paint,
    ) -> Option<Rectangle<i32, Logical>> {
        self.page_rect(PageId::Tray, cx, kit, paint)
    }

    /// How far the menu in front scrolls.
    pub(super) fn tray_scroll_max(&self, tray: &Tray, rect: Rectangle<i32, Logical>) -> f64 {
        let level = self.tray.level();
        if level == 0 {
            return 0.0;
        }
        (menu_h(self.tray.node(tray, level)) - rect.size.h).max(0) as f64
    }

    pub(super) fn tray_hit(
        &self,
        tray: &Tray,
        rect: Rectangle<i32, Logical>,
        pos: Point<f64, Logical>,
        now: Instant,
    ) -> Option<Hit> {
        let level = self.tray.level();
        if level == 0 {
            let shown: Vec<&Item> = tray.shown().collect();
            return cells(rect.loc, rect.size.w, shown.len())
                .iter()
                .zip(shown)
                .find(|(r, _)| r.to_f64().contains(pos))
                .map(|(_, i)| Hit::Item(i.key.clone()));
        }
        let node = self.tray.node(tray, level);
        let top = rect.loc - Point::from((0, self.tray.scroll.value(now).round() as i32));
        let (head, rows) = rows(top, rect.size.w, node);
        if head.to_f64().contains(pos) {
            return Some(Hit::Back);
        }
        let node = node?;
        rows.iter()
            .find(|(r, _)| r.to_f64().contains(pos))
            .map(|(_, i)| &node.children[*i])
            .filter(|c| !c.separator)
            .map(|c| Hit::Row(c.id))
    }
}

/// Each display's tray tab, for the shell.
impl Subline {
    /// A held item's long press come due: its menu slides in, or the app is asked for its own.
    fn tray_held(&mut self, output: &Output, press: LongPress) {
        let Some(i) = self.displays.index(output) else {
            return;
        };
        let panel = &mut self.displays.list[i].desk.shell.panel;
        let Some(hold) = panel
            .tray
            .hold
            .as_mut()
            .filter(|h| h.press == press && !h.fired)
        else {
            return;
        };
        hold.fired = true;
        let (key, pos) = (hold.key.clone(), hold.pos);
        let Some(item) = self.providers.tray.item(&key).cloned() else {
            return;
        };
        self.cue(crate::feedback::Cue::Tick);
        let (now, omega) = (Instant::now(), self.recognizer.config.spring_omega);
        let panel = &mut self.displays.list[i].desk.shell.panel;
        if item.menu.is_some() {
            panel.tray_open_menu(&self.providers, &key, now, omega);
        } else {
            self.providers.tray_command(TrayCommand::ContextMenu {
                key,
                x: pos.x.round() as i32,
                y: pos.y.round() as i32,
            });
            panel.settle(PanelKind::Notifications, false, now, omega);
        }
        self.request_redraw();
    }

    /// The tab out of sight goes back to its grid; the menu nobody shows is let go of.
    pub(crate) fn tray_tick(&mut self, now: Instant) {
        let tabs = self.panel_tabs(PanelKind::Notifications);
        let omega = self.recognizer.config.spring_omega;
        let tray = self.providers.tray.clone();
        let mut let_go = false;
        let mut menus = false;
        for panel in self.panels_mut() {
            let in_sight = panel.sees_page(&tabs, PageId::Tray, now);
            let open = panel.is_open(PanelKind::Notifications);
            let_go |= panel.tray.tick(in_sight, open, &tray, now, omega);
            menus |= panel.tray.menu.is_some();
        }
        if let_go && !menus {
            self.providers.tray_command(TrayCommand::CloseMenu);
        }
    }

    pub(crate) fn tray_animating(&self) -> bool {
        self.panels().any(|p| p.tray.animating())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_grid_goes_four_to_a_row_and_more_in_a_wider_panel() {
        let c = cells(Point::from((100, 50)), 504, 6);
        assert_eq!(c[0], Rectangle::new((112, 62).into(), (120, CELL_H).into()));
        assert_eq!(c[3].loc.x, 112 + 3 * 120);
        assert_eq!(c[4].loc, Point::from((112, 62 + CELL_H)));
        assert_eq!(grid_h(6, 504), 2 * SPACE_M + 2 * CELL_H);
        assert_eq!(
            grid_h(0, 504),
            2 * SPACE_M + CELL_H,
            "never nothing while it slides away"
        );
        let wide = cells(Point::from((0, 0)), 720, 7);
        assert_eq!(wide[5].loc.y, wide[0].loc.y, "six to a row at 720");
        assert_eq!(wide[6].loc.x, wide[0].loc.x);
        assert_eq!(wide[0].size.w, (720 - 2 * SPACE_M) / 6);
        assert_eq!(grid_h(7, 720), 2 * SPACE_M + 2 * CELL_H);
    }

    #[test]
    fn a_menu_is_its_head_and_rows() {
        let sep = Node {
            id: 2,
            separator: true,
            ..Node::default()
        };
        let row = |id| Node {
            id,
            label: "x".into(),
            enabled: true,
            ..Node::default()
        };
        let node = Node {
            children: vec![row(1), sep, row(3)],
            ..Node::default()
        };
        let (head, rows) = rows(Point::from((0, 10)), 300, Some(&node));
        assert_eq!(head, Rectangle::new((0, 10).into(), (300, HEAD_H).into()));
        assert_eq!(
            rows.iter()
                .map(|(r, _)| (r.loc.y, r.size.h))
                .collect::<Vec<_>>(),
            [
                (10 + HEAD_H, ROW),
                (10 + HEAD_H + ROW, SEPARATOR_H),
                (10 + HEAD_H + ROW + SEPARATOR_H, ROW)
            ]
        );
        assert_eq!(
            menu_h(Some(&node)),
            HEAD_H + 2 * ROW + SEPARATOR_H + SPACE_M / 2
        );
        assert_eq!(menu_h(None), HEAD_H + SPACE_M / 2, "not read yet");
    }
}
