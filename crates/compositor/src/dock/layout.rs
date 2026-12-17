use std::rc::Rc;

use smithay::utils::{Logical, Point, Rectangle};
use subline_i18n::tr;
use subline_ipc::View;

use super::draw::name;
use super::{Choice, Dock, DockKit, Item, TILE, dock_key, lift, rising};
use crate::theme::{SPACE_L, SPACE_M};
use crate::{
    draw::{MENU_W, PlacedMenu},
    home::Home,
    scene::Scene,
    surfaces::Cx,
};

const SEPARATOR: (i32, i32) = (2, 32);
/// The separator's place among the icons' places; no app_id has a NUL in it.
const SEPARATOR_KEY: &str = "\0separator";
/// The line before the drawers, a drawer's icon (its number follows) and the place to drop a
/// lifted tile, among the icons' places.
const DRAWERS_KEY: &str = "\0drawers";
const DRAWER_KEY: &str = "\0drawer";
/// Logical px below its place the dock comes back in from.
const RISE: f64 = 12.0;

pub(super) struct DockLayout {
    pub(super) backdrop: Rectangle<i32, Logical>,
    /// Where icons show; past it they are cut off.
    pub(super) clip: Rectangle<i32, Logical>,
    pub(super) tiles: Vec<(Rectangle<i32, Logical>, Item)>,
    /// The lines after the pinned apps and before the drawers, by their keys.
    pub(super) separators: Vec<(Rectangle<i32, Logical>, &'static str)>,
    /// Where a lifted tile is dropped to go into a drawer, and whether the finger is over the dock.
    pub(super) drop: Option<(Rectangle<i32, Logical>, bool)>,
    pub(super) max_scroll: f64,
    pub(super) scroll: i32,
    pub(super) alpha: f32,
}

impl Dock {
    /// Pinned apps in their order, then running apps not pinned in tile order, then the drawers.
    fn items(&self, scene: &Scene, kit: &mut DockKit) -> Vec<Item> {
        let mut items: Vec<Item> = Vec::new();
        let pinned = match self.drag() {
            Some(drag) => drag.outcome(drag.slot),
            None => kit.pinned.clone(),
        };
        for pinned in pinned {
            let (app, key) = dock_key(kit.home, &pinned);
            if !items.iter().any(|i| i.same(app, &key)) {
                items.push(Item {
                    key,
                    app,
                    windows: Vec::new(),
                    pinned: true,
                    focused: false,
                    drawer: None,
                });
            }
        }
        let active = scene.layout.active_window().cloned();
        for window in kit.windows.clone() {
            let app_id = crate::state::window_app_id(&window).unwrap_or_default();
            let (app, key) = dock_key(kit.home, &app_id);
            let focused = active.as_ref() == Some(&window);
            match items.iter_mut().find(|i| i.same(app, &key)) {
                Some(item) => {
                    item.windows.push(window);
                    item.focused |= focused;
                }
                None => items.push(Item {
                    key,
                    app,
                    windows: vec![window],
                    pinned: false,
                    focused,
                    drawer: None,
                }),
            }
        }
        for (i, window) in kit.drawers.clone() {
            let app_id = crate::state::window_app_id(&window).unwrap_or_default();
            let (app, key) = dock_key(kit.home, &app_id);
            items.push(Item {
                key: format!("{DRAWER_KEY}{i}"),
                app,
                windows: vec![window],
                pinned: false,
                focused: false,
                drawer: Some((i, key)),
            });
        }
        items
    }

    /// Where the dock and its icons are this frame.
    pub(super) fn layout(
        &self,
        cx: &Cx,
        scene: &Scene,
        kit: &mut DockKit,
    ) -> Option<Rc<DockLayout>> {
        if let Some(layout) = self.layout.get(cx.stamp, &()) {
            return layout;
        }
        let layout = self.layout_now(cx, scene, kit).map(Rc::new);
        self.layout.put(cx.stamp, (), layout)
    }

    pub(super) fn layout_now(
        &self,
        cx: &Cx,
        scene: &Scene,
        kit: &mut DockKit,
    ) -> Option<DockLayout> {
        if !cx.settings.flag("shell.dock") {
            return None;
        }
        let rising = rising(cx, scene, kit);
        let up = rising.unwrap_or_else(|| self.shown.value(cx.frame).clamp(0.0, 1.0));
        // Home always has it, put away behind the keyboard while that is up.
        let keyboard = kit.keyboard.clamp(0.0, 1.0);
        let slots = crate::home::slots_in(
            scene.layout,
            scene.viewport,
            scene.overview_zoom(),
            scene.camera,
            scene.motion,
            cx.frame,
        );
        let home = slots
            .into_iter()
            .find(|s| s.active)
            .map_or(0.0, |s| s.alpha * (1.0 - keyboard));
        let home = if home > 0.01 { home } else { 0.0 };
        if rising.is_none() && up < crate::motion::SETTLED && home == 0.0 {
            return None;
        }
        let shown = up.max(home);
        let fade = self.fade(scene, cx.frame);
        let view = cx.viewport;
        let items = self.items(scene, kit);
        // An app brought from home finds an empty dock to land on.
        let drop = kit.lifted.filter(|_| scene.view == View::Overview);
        if items.is_empty() && self.drag().is_none() && drop.is_none() {
            return None;
        }
        let apps = items.iter().filter(|i| i.drawer.is_none()).count() as i32;
        let n = items.len() as i32 + drop.is_some() as i32;
        let pinned = items.iter().filter(|i| i.pinned).count() as i32;
        let (separated, drawers) = (pinned > 0 && pinned < apps, apps > 0 && apps < n);
        let room = |on: bool| if on { SEPARATOR.0 + SPACE_M } else { 0 };
        let content = n.max(1) * TILE + (n - 1).max(0) * SPACE_M + room(separated) + room(drawers);
        let inner = content.min(view.size.w - 2 * SPACE_L - 2 * SPACE_M);
        let max_scroll = (content - inner).max(0) as f64;
        let size = (inner + 2 * SPACE_M, TILE + 2 * SPACE_M);
        let lift = lift(cx.band);
        let hidden = ((1.0 - shown) * (lift + size.1) as f64 + (1.0 - fade) * RISE) as i32;
        let origin = (
            view.loc.x + (view.size.w - size.0) / 2,
            view.loc.y + view.size.h - lift - size.1 + hidden,
        );
        let backdrop = Rectangle::new(origin.into(), size.into());
        let clip = Rectangle::new(
            (origin.0 + SPACE_M / 2, origin.1).into(),
            (size.0 - SPACE_M, size.1).into(),
        );
        let scroll = self.scroll.value(cx.frame).round() as i32;
        let left = origin.0 + SPACE_M - scroll;
        let x = |i: i32| {
            left + i * (TILE + SPACE_M)
                + room(separated && i >= pinned)
                + room(drawers && i >= apps)
        };
        let separators = [
            (separated, pinned, SEPARATOR_KEY),
            (drawers, apps, DRAWERS_KEY),
        ]
        .into_iter()
        .filter(|(on, ..)| *on)
        .map(|(_, i, key)| {
            (
                Rectangle::new(
                    (
                        x(i) - room(true),
                        origin.1 + SPACE_M + (TILE - SEPARATOR.1) / 2,
                    )
                        .into(),
                    SEPARATOR.into(),
                ),
                key,
            )
        })
        .collect();
        let drop = drop.map(|pos| {
            (
                Rectangle::new((x(n - 1), origin.1 + SPACE_M).into(), (TILE, TILE).into()),
                backdrop.to_f64().contains(pos),
            )
        });
        let lifted = self.drag().map(|d| d.item.key.clone());
        let tiles = items
            .into_iter()
            .zip(0..)
            .filter(|(item, _)| lifted.as_ref() != Some(&item.key))
            .map(|(item, i)| {
                (
                    Rectangle::new((x(i), origin.1 + SPACE_M).into(), (TILE, TILE).into()),
                    item,
                )
            })
            .collect();
        Some(DockLayout {
            backdrop,
            clip,
            tiles,
            separators,
            drop,
            max_scroll,
            scroll,
            alpha: fade as f32,
        })
    }

    /// `Some` on the dock: the app under `pos`, if any.
    pub(super) fn item_at(
        &self,
        cx: &Cx,
        scene: &Scene,
        kit: &mut DockKit,
        pos: Point<f64, Logical>,
    ) -> Option<Option<(Rectangle<i32, Logical>, Item)>> {
        let layout = self.layout(cx, scene, kit)?;
        if !layout.backdrop.to_f64().contains(pos) {
            return None;
        }
        let clip = layout.clip.to_f64();
        Some(
            layout
                .tiles
                .iter()
                .find(|(r, _)| {
                    let hit = Rectangle::<i32, Logical>::new(
                        (r.loc.x - SPACE_M / 2, layout.backdrop.loc.y).into(),
                        (TILE + SPACE_M, layout.backdrop.size.h).into(),
                    );
                    hit.to_f64().contains(pos) && clip.contains(pos)
                })
                .cloned(),
        )
    }

    /// Over the dock or its open menu: a press there is the dock's.
    pub fn covers(
        &self,
        cx: &Cx,
        scene: &Scene,
        kit: &mut DockKit,
        pos: Point<f64, Logical>,
    ) -> bool {
        self.menu.is_some() || self.item_at(cx, scene, kit, pos).is_some()
    }

    /// The open menu, over the dock at its app's icon: the window's title for a drawer, else the
    /// app's name.
    pub(super) fn menu(
        &self,
        cx: &Cx,
        layout: &DockLayout,
        home: &mut Home,
    ) -> Option<PlacedMenu<Choice>> {
        let menu = self.menu.as_ref()?;
        let view = cx.viewport;
        let (tile, item) = layout.tiles.iter().find(|(_, i)| i.key == menu.key)?;
        let x = (tile.loc.x + TILE / 2 - MENU_W / 2).clamp(
            view.loc.x + SPACE_L,
            view.loc.x + view.size.w - SPACE_L - MENU_W,
        );
        let title = item
            .drawer
            .as_ref()
            .and_then(|_| crate::state::window_title(item.windows.first()?))
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| name(home, item));
        let mut choices = Vec::new();
        if item.drawer.is_some() {
            choices.push((Choice::TakeOut, tr!("dock-drawer-take-out")));
            choices.push((Choice::Close, tr!("dock-drawer-close")));
        } else {
            if item.windows.len() > 1 {
                let height = layout.backdrop.loc.y - view.loc.y - crate::top_bar::TOP_BAR_H;
                let room = crate::draw::menu_rows_in(height).saturating_sub(2);
                let count = item.windows.len();
                let per_page = if count <= room {
                    count
                } else {
                    room.saturating_sub(1).max(1)
                };
                let pages = count.div_ceil(per_page);
                let page = menu.page.min(pages - 1);
                for (i, window) in item
                    .windows
                    .iter()
                    .enumerate()
                    .skip(page * per_page)
                    .take(per_page)
                {
                    let label = crate::state::window_title(window)
                        .filter(|t| !t.trim().is_empty())
                        .unwrap_or_else(|| title.clone());
                    choices.push((
                        Choice::Window(crate::state::window_id(window)),
                        format!("{} · {label}", i + 1),
                    ));
                }
                if pages > 1 {
                    choices.push((
                        Choice::NextPage((page + 1) % pages),
                        format!("{}  {}/{pages}", tr!("dock-next-page"), page + 1),
                    ));
                }
            }
            if !item.windows.is_empty() {
                choices.push((Choice::CloseAll, tr!("dock-close-all")));
            }
            choices.push(if item.pinned {
                (Choice::Unpin, tr!("dock-unpin"))
            } else {
                (Choice::Pin, tr!("dock-pin"))
            });
        }
        Some(PlacedMenu::over(
            x,
            layout.backdrop.loc.y,
            tile.loc.x + tile.size.w / 2,
            title,
            choices,
        ))
    }
}
