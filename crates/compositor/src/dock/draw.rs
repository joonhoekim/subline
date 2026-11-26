use std::time::Instant;

use smithay::utils::{Logical, Point, Rectangle};
use subline_i18n::tr;

use super::layout::DockLayout;
use super::{Choice, DROP_KEY, Dock, DockKit, DockTouch, Item, PRESSED, TILE, Target};
use crate::look::{Role, role};
use crate::{
    draw::{self, Initial, MENU_GAP, MENU_PAD, app_tile_color},
    home::Home,
    render::ShellElement,
    scene::Scene,
    surfaces::{Cx, Draw},
    touch::TouchTrack,
};
use crate::{
    look::pal,
    theme::{RADIUS_LARGE, RADIUS_SMALL},
};

/// A drawer's mark on an icon: a drawer's front, and the handle in its middle.
const MARK: (i32, i32) = (22, 14);
const MARK_HANDLE: (i32, i32) = (8, 2);
const MARK_OUT: i32 = 3;
/// How much of the place to drop a lifted tile shows, and with the finger over the dock.
const DROP_ALPHA: f32 = 0.25;
const DROP_LIT: f32 = 0.6;
const DOT: i32 = 5;
const BAR: i32 = 16;
const DOT_GAP: i32 = 2;
const INITIAL_FONT: f32 = 24.0;
const HINT_FONT: f32 = 14.0;

impl Dock {
    pub fn render<R>(
        &mut self,
        cx: &Cx,
        scene: &Scene,
        kit: &mut DockKit,
        draw: &mut Draw<R>,
    ) -> Vec<ShellElement<R>>
    where
        R: crate::bake::Bake,
    {
        let Some(layout) = self.layout(cx, scene, kit) else {
            return Vec::new();
        };
        let now = cx.frame;
        let mut elements = self.lifted_elements(kit.home, draw, now);
        elements.extend(self.menu_elements(cx, kit.home, draw, &layout));
        let Draw {
            renderer,
            paint,
            icons,
            scale,
        } = draw;
        let (renderer, scale) = (&mut **renderer, *scale);
        let mut parts = Vec::new();
        for (tile, item) in &layout.tiles {
            let k = self.size(&item.key, now);
            let (dx, dy) = self
                .shifts
                .get(&item.key)
                .map_or((0.0, 0.0), |(x, y)| (x.value(now), y.value(now)));
            let tile = Rectangle::new(
                tile.loc + Point::from((dx.round() as i32, dy.round() as i32)),
                tile.size,
            );
            if item.drawer.is_some() {
                let corner =
                    tile.loc + Point::from((TILE - MARK.0 + MARK_OUT, TILE - MARK.1 + MARK_OUT));
                parts.extend(drawer_mark(paint, renderer, corner, scale, layout.alpha));
            } else if !item.windows.is_empty() {
                let w = if item.focused && !crate::parts::toggle_dot() {
                    BAR
                } else {
                    DOT
                };
                let mark = Rectangle::<i32, Logical>::new(
                    (tile.loc.x + (TILE - w) / 2, tile.loc.y + TILE + DOT_GAP).into(),
                    (w, DOT).into(),
                );
                let color = match (item.focused, crate::parts::toggle_dot()) {
                    (true, _) => pal().white,
                    (false, true) => pal().muted,
                    (false, false) => role(Role::DockDot),
                };
                parts.extend(paint.rounded(mark.size, DOT / 2, color, scale).shell(
                    renderer,
                    mark.loc,
                    scale,
                    layout.alpha,
                ));
            }
            let center = tile.to_f64().loc + Point::from((TILE as f64 / 2.0, TILE as f64 / 2.0));
            parts.extend(icon(
                kit.home,
                &mut Draw {
                    renderer: &mut *renderer,
                    paint: &mut **paint,
                    icons: &mut **icons,
                    scale,
                },
                item,
                center,
                k,
                layout.alpha,
            ));
        }
        for (line, key) in &layout.separators {
            let dx = self
                .shifts
                .get(*key)
                .map_or(0, |(x, _)| x.value(now).round() as i32);
            let line = Rectangle::new(line.loc + Point::from((dx, 0)), line.size);
            parts.extend(
                paint
                    .rounded(line.size, 1, role(Role::DockSeparator), scale)
                    .shell(renderer, line.loc, scale, layout.alpha),
            );
        }
        if let Some((place, lit)) = layout.drop {
            let dx = self
                .shifts
                .get(DROP_KEY)
                .map_or(0, |(x, _)| x.value(now).round() as i32);
            let place = Rectangle::new(place.loc + Point::from((dx, 0)), place.size);
            let mark = place.loc + Point::from(((TILE - MARK.0) / 2, (TILE - MARK.1) / 2));
            parts.extend(drawer_mark(paint, renderer, mark, scale, layout.alpha));
            let alpha = if lit { DROP_LIT } else { DROP_ALPHA } * layout.alpha;
            parts.extend(
                paint
                    .rounded(
                        place.size,
                        crate::parts::radius(RADIUS_SMALL),
                        pal().white,
                        scale,
                    )
                    .shell(renderer, place.loc, scale, alpha),
            );
        }
        let wider = self
            .width
            .as_ref()
            .map_or(0, |(_, m)| m.value(now).round() as i32);
        let widen = |r: Rectangle<i32, Logical>| {
            Rectangle::<i32, Logical>::new(
                (r.loc.x - wider / 2, r.loc.y).into(),
                (r.size.w + wider, r.size.h).into(),
            )
        };
        let (clip, backdrop) = (widen(layout.clip), widen(layout.backdrop));
        elements.extend(crate::draw::cropped(
            parts,
            clip.to_physical_precise_round(scale),
            scale,
        ));
        let looked = crate::parts::outlined();
        let outline = looked || cx.settings.choice("dock.backdrop") == "outline";
        let fill = match (looked, outline) {
            (true, _) => pal().osd_bg,
            (false, true) => role(Role::DockBackdrop),
            (false, false) => role(Role::DockBackdropLight),
        };
        let radius = crate::parts::radius(RADIUS_LARGE);
        let mut plain: Vec<ShellElement<R>> = paint
            .rounded(backdrop.size, radius, fill, scale)
            .shell(renderer, backdrop.loc, scale, layout.alpha)
            .into_iter()
            .collect();
        if outline {
            let e = if looked { crate::parts::edge() } else { 1 };
            let ring = Rectangle::<i32, Logical>::new(
                (backdrop.loc.x - e, backdrop.loc.y - e).into(),
                (backdrop.size.w + 2 * e, backdrop.size.h + 2 * e).into(),
            );
            let edge = paint.rounded(
                ring.size,
                radius + e,
                if looked {
                    pal().edge
                } else {
                    role(Role::DockOutline)
                },
                scale,
            );
            plain.extend(edge.shell(renderer, ring.loc, scale, layout.alpha));
        }
        elements.extend(crate::parts::glassed(
            backdrop,
            radius,
            fill,
            scale,
            layout.alpha,
            plain,
        ));
        elements
    }

    pub(super) fn size(&self, key: &str, now: Instant) -> f64 {
        match &self.press {
            Some((pressed, size)) if pressed == key => size.value(now),
            _ => 1.0,
        }
    }

    /// The lifted icon under the finger with "Unpin" over it while letting go would unpin it,
    /// and an app just dropped off the dock.
    fn lifted_elements<R>(
        &self,
        home: &mut Home,
        draw: &mut Draw<R>,
        now: Instant,
    ) -> Vec<ShellElement<R>>
    where
        R: crate::bake::Bake,
    {
        let mut elements = Vec::new();
        if let Some((item, center, size)) = self.ghost.clone() {
            elements.extend(icon(home, draw, &item, center, size.value(now), 1.0));
        }
        let lifted = self.touch.as_ref().and_then(|t| match &t.target {
            Target::Drag(drag) => Some((
                drag.item.clone(),
                t.track.last + drag.grab,
                drag.unpinning.value(now),
            )),
            _ => None,
        });
        let Some((item, corner, unpinning)) = lifted else {
            return elements;
        };
        let center = corner + Point::from((TILE as f64 / 2.0, TILE as f64 / 2.0));
        let k = self.size(&item.key, now);
        let alpha = unpinning.clamp(0.0, 1.0) as f32;
        if alpha > 0.0 {
            let Draw {
                renderer,
                paint,
                scale,
                ..
            } = draw;
            let (renderer, scale) = (&mut **renderer, *scale);
            let text = &tr!("dock-unpin");
            let size = paint.label(text, HINT_FONT, pal().white, scale).size
                + (2 * MENU_PAD + 8, 2 * MENU_PAD).into();
            let pill = Point::from((
                (center.x - size.w as f64 / 2.0).round() as i32,
                (center.y - TILE as f64 * k / 2.0).round() as i32 - MENU_GAP - size.h,
            ));
            elements.extend(draw::pill(
                paint,
                renderer,
                text,
                HINT_FONT,
                pal().white,
                pal().panel_bg,
                Rectangle::new(pill, size),
                scale,
                alpha,
            ));
        }
        elements.extend(icon(home, draw, &item, center, k, 1.0));
        elements
    }

    fn menu_elements<R>(
        &mut self,
        cx: &Cx,
        home: &mut Home,
        draw: &mut Draw<R>,
        layout: &DockLayout,
    ) -> Vec<ShellElement<R>>
    where
        R: crate::bake::Bake,
    {
        let open = self
            .menu(cx, layout)
            .map(|(panel, item, rows)| self.menu_drawn(home, layout, panel, item, rows));
        let Some((menu, t)) = self
            .menu_fade
            .follow(open, cx.frame, cx.config.spring_omega)
        else {
            return Vec::new();
        };
        draw::menu(
            draw.paint,
            &mut *draw.renderer,
            menu,
            t,
            cx.settings.number("gesture.menu_grow"),
            draw.scale,
        )
    }

    /// The open menu as drawn, keyed by its app, growing from the app's icon.
    fn menu_drawn(
        &self,
        home: &mut Home,
        layout: &DockLayout,
        panel: Rectangle<i32, Logical>,
        item: Item,
        rows: Vec<(Rectangle<i32, Logical>, Choice)>,
    ) -> (String, draw::Menu) {
        let pressed = match &self.touch {
            Some(DockTouch {
                target: Target::Menu(Some(c)),
                track: TouchTrack { axis: None, .. },
                ..
            }) => Some(*c),
            _ => None,
        };
        let title = item
            .drawer
            .as_ref()
            .and_then(|_| crate::state::window_title(item.windows.first()?))
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| name(home, &item));
        let pressed = pressed.and_then(|p| rows.iter().position(|(_, c)| *c == p));
        let x = layout
            .tiles
            .iter()
            .find(|(_, i)| i.key == item.key)
            .map_or(panel.loc.x + panel.size.w / 2, |(r, _)| {
                r.loc.x + r.size.w / 2
            });
        let from = Point::from((x, panel.loc.y + panel.size.h));
        let rows: Vec<_> = rows
            .into_iter()
            .map(|(row, choice)| {
                let text = match choice {
                    Choice::CloseAll => tr!("dock-close-all"),
                    Choice::Pin => tr!("dock-pin"),
                    Choice::Unpin => tr!("dock-unpin"),
                    Choice::TakeOut => tr!("dock-drawer-take-out"),
                    Choice::Close => tr!("dock-drawer-close"),
                };
                (row, text)
            })
            .collect();
        (
            item.key,
            draw::Menu {
                panel,
                title,
                rows,
                marks: Vec::new(),
                pressed,
                from,
            },
        )
    }
}

/// The app's name as home shows it, else the app_id's last part.
fn name(home: &mut Home, item: &Item) -> String {
    match item.app.and_then(|i| home.app(i)) {
        Some(app) => app.name.clone(),
        None => item
            .app_key()
            .rsplit('.')
            .next()
            .unwrap_or(item.app_key())
            .to_owned(),
    }
}

/// A drawer's front with its handle, its corner at `loc`.
fn drawer_mark<R>(
    paint: &mut crate::text::Paint,
    renderer: &mut R,
    loc: Point<i32, Logical>,
    scale: f64,
    alpha: f32,
) -> Vec<ShellElement<R>>
where
    R: crate::bake::Bake,
{
    let handle = loc + Point::from(((MARK.0 - MARK_HANDLE.0) / 2, (MARK.1 - MARK_HANDLE.1) / 2));
    let mut mark: Vec<ShellElement<R>> = paint
        .rounded(MARK_HANDLE.into(), 1, pal().white, scale)
        .shell(renderer, handle, scale, alpha)
        .into_iter()
        .collect();
    mark.extend(
        paint
            .rounded(MARK.into(), 4, pal().panel_bg, scale)
            .shell(renderer, loc, scale, alpha),
    );
    mark
}

/// The icon (or its initial on the app's color) of size `k` around `center`, fading as it
/// shrinks below the pressed size.
fn icon<R>(
    home: &mut Home,
    draw: &mut Draw<R>,
    item: &Item,
    center: Point<f64, Logical>,
    k: f64,
    fade: f32,
) -> Vec<ShellElement<R>>
where
    R: crate::bake::Bake,
{
    let Draw {
        renderer,
        paint,
        icons,
        scale,
    } = draw;
    let scale = *scale;
    let px = (TILE as f64 * scale).round() as u32;
    let radius = (RADIUS_SMALL as f64 * scale).round() as u32;
    let alpha = ((k - 0.5) / (PRESSED - 0.5)).clamp(0.0, 1.0) as f32 * fade;
    let side = (TILE as f64 * k).round() as i32;
    let loc = Point::from((
        (center.x - side as f64 / 2.0).round() as i32,
        (center.y - side as f64 / 2.0).round() as i32,
    ));
    let rect = Rectangle::<i32, Logical>::new(loc, (side, side).into());
    let name = name(home, item);
    let icon = match item.app.and_then(|i| home.app(i)) {
        Some(app) => app.icon.clone(),
        None if item.app_key().is_empty() => None,
        None => Some(icons.name_of(item.app_key())),
    };
    let icon = icon
        .as_deref()
        .and_then(|name| icons.rounded(name, px, radius).ready());
    let corner = (RADIUS_SMALL as f64 * k).round() as i32;
    let initial = Initial {
        name: &name,
        font: INITIAL_FONT,
        tile: Some((app_tile_color(Some(&name)), corner)),
    };
    draw::app_mark(
        paint,
        &mut **renderer,
        icon,
        Some(initial),
        rect,
        scale,
        alpha,
    )
}
