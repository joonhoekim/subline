use smithay::utils::{Logical, Point, Rectangle, Size};

use super::*;
use subline_i18n::tr;

use crate::picture::shrink;
use crate::providers::tray::{Toggle, TrayIcon};
use crate::theme::SPACE_M;
use crate::{
    look::pal,
    theme::{FONT, FONT_SMALL, RADIUS},
};
use crate::{render::ShellElement, surfaces::Draw, text::Block};

impl Panel {
    pub(crate) fn tray_elements<R>(
        &mut self,
        cx: &mut Cx,
        kit: &mut PageKit,
        draw: &mut Draw<R>,
        rect: Rectangle<i32, Logical>,
    ) -> Vec<ShellElement<R>>
    where
        R: crate::bake::Bake,
    {
        let tray = kit.providers.tray.clone();
        let now = cx.frame;
        let pos = self.tray.depth.value(now).max(0.0);
        let mut elements = Vec::new();
        let width = rect.size.w;
        let deepest = self.tray.menu.as_ref().map_or(0, |(_, p)| p.len() + 1);
        for level in 0..=deepest {
            let off = level as f64 - pos;
            if off.abs() >= 1.0 {
                continue;
            }
            let x = rect.loc.x + (off * width as f64).round() as i32;
            if level == 0 {
                elements.extend(self.tray_grid_elements(
                    cx,
                    &tray,
                    draw,
                    Point::from((x, rect.loc.y)),
                    width,
                ));
            } else {
                let scrolled = if level == self.tray.level() {
                    self.tray.scroll.value(now).round() as i32
                } else {
                    0
                };
                elements.extend(self.tray_menu_elements(
                    &tray,
                    level,
                    draw,
                    Point::from((x, rect.loc.y - scrolled)),
                    width,
                ));
            }
        }
        let clip = rect.to_physical_precise_round(draw.scale);
        crate::draw::cropped(elements, clip, draw.scale)
    }

    fn tray_grid_elements<R>(
        &mut self,
        cx: &Cx,
        tray: &Tray,
        draw: &mut Draw<R>,
        loc: Point<i32, Logical>,
        width: i32,
    ) -> Vec<ShellElement<R>>
    where
        R: crate::bake::Bake,
    {
        let mut elements = Vec::new();
        let shown: Vec<&Item> = tray.shown().collect();
        if shown.is_empty() {
            let l = draw.paint.block(
                &tr!("tray-empty"),
                FONT,
                pal().dim,
                draw.scale,
                Block {
                    width: width - 2 * SPACE_M,
                    lines: 1,
                    bold: false,
                },
            );
            let h = grid_h(0, width);
            elements.extend(l.shell(
                &mut *draw.renderer,
                Point::from((loc.x + (width - l.size.w) / 2, loc.y + (h - l.size.h) / 2)),
                draw.scale,
                1.0,
            ));
            return elements;
        }
        let hold = self
            .tray
            .hold
            .as_ref()
            .filter(|h| !h.fired)
            .map(|h| (h.key.clone(), h.press.fraction(cx.frame)));
        let scale = draw.scale;
        let px = (ICON as f64 * scale).round() as u32;
        let mut shapes = Vec::new();
        for (cell, item) in cells(loc, width, shown.len()).into_iter().zip(shown) {
            let icon = Rectangle::new(
                (cell.loc.x + (cell.size.w - ICON) / 2, cell.loc.y + 10).into(),
                (ICON, ICON).into(),
            );
            let name = item.name().to_owned();
            let block = Block {
                width: cell.size.w - 8,
                lines: 1,
                bold: false,
            };
            let label = draw
                .paint
                .block(&name, FONT_SMALL, pal().white, scale, block);
            let at = Point::from((
                cell.loc.x + (cell.size.w - label.size.w) / 2,
                icon.loc.y + ICON + 8,
            ));
            elements.extend(label.shell(&mut *draw.renderer, at, scale, 1.0));
            if item.status == crate::providers::tray::Status::NeedsAttention {
                shapes.push((
                    Rectangle::new(
                        (icon.loc.x + ICON - DOT / 2, icon.loc.y - DOT / 2).into(),
                        (DOT, DOT).into(),
                    ),
                    DOT / 2,
                    pal().amber,
                ));
            }
            elements.extend(self.tray_icon_elements(draw, item, icon, px));
            let back = Rectangle::new(
                (cell.loc.x + 3, cell.loc.y + 3).into(),
                (cell.size.w - 6, cell.size.h - 6).into(),
            );
            if let Some((_, p)) = hold.as_ref().filter(|(k, _)| *k == item.key) {
                elements.extend(crate::draw::progress_fill(
                    draw.paint,
                    &mut *draw.renderer,
                    back,
                    RADIUS,
                    pal().accent,
                    *p,
                    scale,
                    1.0,
                ));
            }
            shapes.push((back, RADIUS, pal().raised));
        }
        for (r, radius, color) in shapes {
            elements.extend(draw.paint.rounded(r.size, radius, color, scale).shell(
                &mut *draw.renderer,
                r.loc,
                scale,
                1.0,
            ));
        }
        elements
    }

    fn tray_icon_elements<R>(
        &mut self,
        draw: &mut Draw<R>,
        item: &Item,
        rect: Rectangle<i32, Logical>,
        px: u32,
    ) -> Vec<ShellElement<R>>
    where
        R: crate::bake::Bake,
    {
        let scale = draw.scale;
        let initial = || crate::draw::Initial::tiled(item.name(), 18.0, rect.size.w / 5);
        match item.icon_now() {
            TrayIcon::Named(name) => {
                let icon = draw.icons.named(name, px).ready();
                crate::draw::app_mark(
                    &mut *draw.paint,
                    &mut *draw.renderer,
                    icon,
                    Some(initial()),
                    rect,
                    scale,
                    1.0,
                )
            }
            TrayIcon::Pixels(pixels) => {
                let kept = self
                    .tray
                    .pixmaps
                    .get(&item.key)
                    .is_some_and(|(p, at, _)| Arc::ptr_eq(p, pixels) && *at == px);
                if !kept {
                    let (bgra, w, h) = &**pixels;
                    let (bgra, w, h) = shrink(bgra, *w, *h, px);
                    self.tray.pixmaps.insert(
                        item.key.clone(),
                        (pixels.clone(), px, Icon::from_pixels(&bgra, w, h)),
                    );
                }
                let icon = &self.tray.pixmaps[&item.key].2;
                let (w, h) = icon.pixels();
                let k = rect.size.w as f64 / w.max(h).max(1) as f64;
                let size =
                    Size::from(((w as f64 * k).round() as i32, (h as f64 * k).round() as i32));
                let at = rect.loc
                    + Point::from(((rect.size.w - size.w) / 2, (rect.size.h - size.h) / 2));
                icon.shell(&mut *draw.renderer, Rectangle::new(at, size), scale, 1.0)
                    .into_iter()
                    .collect()
            }
            TrayIcon::None => crate::draw::app_mark(
                &mut *draw.paint,
                &mut *draw.renderer,
                None,
                Some(initial()),
                rect,
                scale,
                1.0,
            ),
        }
    }

    fn tray_menu_elements<R>(
        &self,
        tray: &Tray,
        level: usize,
        draw: &mut Draw<R>,
        loc: Point<i32, Logical>,
        width: i32,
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
        let (renderer, paint, icons, scale) = (&mut **renderer, &mut **paint, &mut **icons, *scale);
        let mut elements = Vec::new();
        let node = self.tray.node(tray, level);
        let (head, rows) = rows(loc, width, node);
        let mut marks: Vec<(&str, Rectangle<i32, Logical>, f32)> = Vec::new();
        let mut shapes: Vec<(Rectangle<i32, Logical>, i32, [u8; 4])> = Vec::new();
        let mid = |r: &Rectangle<i32, Logical>, side: i32, x: i32| {
            Rectangle::new(
                (x, r.loc.y + (r.size.h - side) / 2).into(),
                (side, side).into(),
            )
        };
        marks.push((
            "pan-start-symbolic",
            mid(&head, MARK, head.loc.x + SPACE_M),
            1.0,
        ));
        let title = self.tray.title(tray, level);
        let block = Block {
            width: width - 3 * SPACE_M - MARK,
            lines: 1,
            bold: true,
        };
        let l = paint.block(&title, FONT, pal().white, scale, block);
        elements.extend(l.shell(
            renderer,
            Point::from((
                head.loc.x + 2 * SPACE_M + MARK - 4,
                head.loc.y + (HEAD_H - l.size.h) / 2,
            )),
            scale,
            1.0,
        ));
        shapes.push((
            Rectangle::new(
                (head.loc.x + SPACE_M, head.loc.y + HEAD_H - 1).into(),
                (width - 2 * SPACE_M, 1).into(),
            ),
            0,
            pal().track,
        ));
        let Some(node) = node else { return elements };
        let marked = node
            .children
            .iter()
            .any(|c| c.toggle != Toggle::None || c.icon.is_some());
        let text_x = loc.x + SPACE_M + if marked { MARK + SPACE_M } else { 0 };
        for (r, i) in &rows {
            let child = &node.children[*i];
            if child.separator {
                shapes.push((
                    Rectangle::new(
                        (r.loc.x + SPACE_M, r.loc.y + r.size.h / 2).into(),
                        (width - 2 * SPACE_M, 1).into(),
                    ),
                    0,
                    pal().track,
                ));
                continue;
            }
            let color = if child.enabled {
                pal().white
            } else {
                pal().faint_cool
            };
            let right = if child.submenu {
                MARK + 2 * SPACE_M
            } else {
                SPACE_M
            };
            let block = Block {
                width: (r.loc.x + width - right - text_x).max(1),
                lines: 1,
                bold: false,
            };
            let l = paint.block(&child.label, FONT, color, scale, block);
            elements.extend(l.shell(
                renderer,
                Point::from((text_x, r.loc.y + (r.size.h - l.size.h) / 2)),
                scale,
                1.0,
            ));
            let alpha = if child.enabled { 1.0 } else { 0.5 };
            let at = mid(r, MARK, r.loc.x + SPACE_M);
            match child.toggle {
                Toggle::Check(true) => marks.push(("object-select-symbolic", at, alpha)),
                Toggle::Radio(on) => {
                    let dot = Rectangle::new(
                        (at.loc.x + 4, at.loc.y + 4).into(),
                        (MARK - 8, MARK - 8).into(),
                    );
                    shapes.push((
                        dot,
                        dot.size.w / 2,
                        if on { pal().accent } else { pal().track },
                    ));
                }
                _ => {
                    if let Some(icon) = &child.icon {
                        let px = (MARK as f64 * scale).round() as u32;
                        if let Some(icon) = icons.named(icon, px).ready() {
                            elements.extend(icon.shell(renderer, at, scale, alpha));
                        }
                    }
                }
            }
            if child.submenu {
                marks.push((
                    "pan-end-symbolic",
                    mid(r, MARK, r.loc.x + width - SPACE_M - MARK),
                    alpha,
                ));
            }
        }
        let px = (MARK as f64 * scale).round() as u32;
        for (name, rect, alpha) in marks {
            if let Some(icon) = icons.named(name, px).ready() {
                elements.extend(icon.shell(renderer, rect, scale, alpha));
            }
        }
        for (r, radius, color) in shapes {
            elements.extend(
                paint
                    .rounded(r.size, radius, color, scale)
                    .shell(renderer, r.loc, scale, 1.0),
            );
        }
        elements
    }
}
