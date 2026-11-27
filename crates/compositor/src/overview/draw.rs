use smithay::utils::{Logical, Point, Rectangle, Size};
use subline_i18n::tr;
use subline_ipc::View;

use super::{
    CLOSE_FONT, DISPLAY_W, GridFacts, Held, Overview, ROW_CLOSE_D, ROW_H, ROW_PAD, ROW_TEXT_GAP,
};
use crate::look::{Role, role};
use crate::scene::Scene;
use crate::{
    ipc::ipc_window,
    motion::Motion,
    render::ShellElement,
    state::Subline,
    surfaces::{Draw, Here},
    text::Block,
    tile::Tile,
};
use crate::{
    look::pal,
    theme::{FONT_BODY, FONT_LABEL, RADIUS_SMALL},
};

impl Scene<'_> {
    fn overview_alpha(&self) -> f32 {
        let now = self.frame;
        let zoom = self.camera.view_zoom(now);
        (((1.0 - zoom) / (1.0 - self.overview_rest()).max(1e-6)).clamp(0.0, 1.0)
            * self.camera.presence(now)) as f32
    }

    /// In over the first 10 mm of a cell move, out over the last.
    fn cell_move_alpha(&self, motion: &(Motion, Motion)) -> f32 {
        let now = self.frame;
        let sideways = motion.0.value(now).abs();
        ((motion.1.value(now).abs().max(sideways) / self.mm(10.0)).min(1.0)
            * self.camera.presence(now)) as f32
    }
}

impl Overview {
    /// The list of cells, the grids' buttons, the settings row, the empty cells' places and
    /// the tiles' labels.
    pub fn render<R>(
        scene: &Scene,
        draw: &mut Draw<R>,
        motion: &(Motion, Motion),
        held: Held,
        facts: Option<GridFacts>,
        blurred: Option<&crate::wallpaper::Blurred>,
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
        let (renderer, scale) = (&mut **renderer, *scale);
        let alpha = scene.overview_alpha();
        let shown = alpha.max(scene.cell_move_alpha(motion));
        let view = scene.viewport;
        if shown < 0.01 {
            return Vec::new();
        }
        let screen = view.to_f64();
        let mut elements = Vec::new();
        let hint = scene
            .overview
            .hint
            .as_ref()
            .map(|(i, _, fill)| (*i, fill.value(scene.frame)));
        for row in scene.cell_rows().iter() {
            let held_here = held.progress.filter(|_| held.row == Some(row.index));
            let hinted = hint.filter(|(i, _)| *i == row.index).map(|(_, fill)| fill);
            let room = row.row.size.w - (ROW_PAD + ROW_CLOSE_D + ROW_TEXT_GAP) - ROW_PAD;
            let title = paint.fit(&row.title, FONT_BODY, room);
            let block = Block {
                width: 0,
                lines: 1,
                bold: row.current,
            };
            let label = paint.block(&title, FONT_BODY, pal().white, scale, block);
            let text_at = Point::from((
                row.row.loc.x + ROW_PAD + ROW_CLOSE_D + ROW_TEXT_GAP,
                row.row.loc.y + (ROW_H - label.size.h) / 2,
            ));
            elements.extend(label.shell(renderer, text_at, scale, shown));
            if !row.tiles.is_empty() {
                elements.extend(crate::draw::close_disc(
                    paint,
                    renderer,
                    row.close.to_i32_round(),
                    CLOSE_FONT + 4.0,
                    role(Role::OverviewRaised),
                    scale,
                    shown,
                ));
            }
            if let Some(p) = held_here.or(hinted) {
                elements.extend(crate::draw::progress_fill(
                    paint,
                    renderer,
                    row.row,
                    ROW_H / 2,
                    role(Role::OverviewClosing),
                    p,
                    scale,
                    shown,
                ));
            }
            if crate::parts::outlined() {
                let edge = if row.current { pal().lit } else { pal().edge };
                elements.extend(crate::parts::edged(
                    paint,
                    renderer,
                    row.row,
                    ROW_H / 2,
                    pal().osd_bg,
                    edge,
                    scale,
                    shown,
                ));
            } else {
                let bg = paint.rounded(
                    row.row.size,
                    ROW_H / 2,
                    if row.current {
                        role(Role::OverviewCurrent)
                    } else {
                        role(Role::OverviewButton)
                    },
                    scale,
                );
                elements.extend(bg.shell(renderer, row.row.loc, scale, shown));
            }
        }
        if alpha < 0.01 {
            return elements;
        }
        let dragged = held.grid;
        let (names, used, shown) = facts
            .as_ref()
            .map(|f| (f.names.clone(), f.used.clone(), f.shown.clone()))
            .unwrap_or_default();
        let rows = scene.grid_rows(|| facts);
        let mut chips: Vec<(usize, bool, Rectangle<i32, Logical>)> = Vec::new();
        if let Some((grid, at)) = dragged {
            let size = Size::from((ROW_H, ROW_H));
            chips.push((
                grid,
                false,
                Rectangle::new(
                    at.to_i32_round() - Point::from((ROW_H / 2, ROW_H / 2)),
                    size,
                ),
            ));
        }
        chips.extend(
            rows.iter()
                .flat_map(|(_, _, c)| c)
                .filter(|c| dragged.is_none_or(|(g, _)| g != c.grid || c.new))
                .map(|c| (c.grid, c.new, c.rect)),
        );
        for (grid, new, chip) in chips {
            let current = scene.grid;
            let text = if new {
                "+".to_owned()
            } else {
                (grid + 1).to_string()
            };
            let label = paint.block(
                &text,
                FONT_BODY + 2.0,
                pal().white,
                scale,
                Block {
                    width: 0,
                    lines: 1,
                    bold: !new && grid == current,
                },
            );
            let at = chip.loc
                + Point::from((
                    (chip.size.w - label.size.w) / 2,
                    (chip.size.h - label.size.h) / 2 - if new { 0 } else { 3 },
                ));
            elements.extend(label.shell(renderer, at, scale, alpha));
            if !new && used.contains(&grid) {
                let dot = paint.rounded((6, 6).into(), 3, pal().white, scale);
                let at = chip.loc + Point::from(((chip.size.w - 6) / 2, chip.size.h - 11));
                elements.extend(dot.shell(renderer, at, scale, alpha));
            }
            let bg = match (new, grid == current, shown.contains(&grid)) {
                (false, true, _) => role(Role::OverviewCurrent),
                (false, false, true) => role(Role::OverviewRaised),
                _ => role(Role::OverviewButton),
            };
            let shape = paint.rounded(chip.size, RADIUS_SMALL, bg, scale);
            elements.extend(shape.shell(renderer, chip.loc, scale, alpha));
        }
        if names.len() > 1 {
            for (display, band, _) in rows.iter() {
                let name = paint.fit(&names[*display], FONT_LABEL, DISPLAY_W - 2 * ROW_PAD);
                let label = paint.label(&name, FONT_LABEL, pal().white, scale);
                let at = band.loc
                    + Point::from(((DISPLAY_W - label.size.w) / 2, (ROW_H - label.size.h) / 2));
                elements.extend(label.shell(renderer, at, scale, alpha));
                let over = dragged.is_some_and(|(_, at)| band.to_f64().contains(at));
                let tag = paint.rounded(
                    (DISPLAY_W, ROW_H).into(),
                    ROW_H / 2,
                    role(Role::OverviewButton),
                    scale,
                );
                elements.extend(tag.shell(renderer, band.loc, scale, alpha));
                if dragged.is_some() {
                    let fill = paint.rounded(
                        band.size + Size::from((2 * ROW_PAD, 2 * ROW_PAD)),
                        ROW_H / 2 + ROW_PAD,
                        if over {
                            role(Role::OverviewRaised)
                        } else {
                            role(Role::OverviewButton)
                        },
                        scale,
                    );
                    elements.extend(fill.shell(
                        renderer,
                        band.loc - Point::from((ROW_PAD, ROW_PAD)),
                        scale,
                        alpha,
                    ));
                }
            }
        }
        if let Some(row) = scene.settings_row() {
            let label = paint.label(&tr!("overview-settings"), FONT_BODY, pal().white, scale);
            let text_at = Point::from((
                row.loc.x + ROW_PAD + ROW_CLOSE_D + ROW_TEXT_GAP,
                row.loc.y + (ROW_H - label.size.h) / 2,
            ));
            elements.extend(label.shell(renderer, text_at, scale, alpha));
            let icon = Rectangle::new(
                (
                    row.loc.x + ROW_PAD + (ROW_CLOSE_D - 20) / 2,
                    row.loc.y + (ROW_H - 20) / 2,
                )
                    .into(),
                (20, 20).into(),
            );
            if let Some(i) = icons
                .named("preferences-system-symbolic", (20.0 * scale).round() as u32)
                .ready()
            {
                elements.extend(i.shell(renderer, icon, scale, alpha));
            }
            let fill = if crate::parts::outlined() {
                pal().osd_bg
            } else {
                role(Role::OverviewButton)
            };
            elements.extend(crate::parts::card(
                paint,
                renderer,
                row,
                ROW_H / 2,
                fill,
                scale,
                alpha,
            ));
        }
        let zoom = scene.camera.zoom(scene.frame);
        let fit_zoom = if scene.view == View::Overview {
            scene.camera_target().0
        } else {
            scene.overview_zoom()
        };
        // Drawn once at the size the zoom settles on and stretched on the way there.
        let settled = view.size.to_f64().upscale(fit_zoom).to_i32_round::<i32>();
        let style = scene.settings.chosen("overview.empty_style");
        let resting = !motion.0.is_moving()
            && !motion.1.is_moving()
            && (zoom - scene.camera_target().0).abs() < 1e-3;
        for (_, cell) in scene.empty_cells() {
            if !cell.overlaps(screen) {
                continue;
            }
            let pane = crate::empty_art::Pane {
                style,
                settled,
                resting,
                blurred,
            };
            elements.extend(pane.elements(
                paint,
                renderer,
                scene.settings,
                view,
                cell,
                scale,
                alpha,
            ));
        }
        if !scene.settings.flag("overview.labels") {
            return elements;
        }
        let size = scene.label_size();
        for (held, tile) in scene.tiles() {
            if !tile.overlaps(screen) {
                continue;
            }
            let window = held.window();
            let (Some(row), Some((circle, _))) = (scene.tile_label(tile), scene.tile_close(tile))
            else {
                continue;
            };
            let row = row.to_i32_round::<i32>();
            elements.extend(crate::draw::close_disc(
                paint,
                renderer,
                circle.to_i32_round(),
                size.close_font,
                role(Role::OverviewRaised),
                scale,
                alpha,
            ));
            if let Some((circle, _)) = window.and_then(|w| scene.tile_unfull(w, tile)) {
                let circle = circle.to_i32_round::<i32>();
                let side = circle.size.w * 3 / 5;
                let mark = Rectangle::new(
                    circle.loc
                        + Point::from(((circle.size.w - side) / 2, (circle.size.h - side) / 2)),
                    (side, side).into(),
                );
                if let Some(icon) = icons
                    .named(
                        "view-restore-symbolic",
                        (side as f64 * scale).round() as u32,
                    )
                    .ready()
                {
                    elements.extend(icon.shell(renderer, mark, scale, alpha));
                }
                elements.extend(
                    paint
                        .rounded(
                            circle.size,
                            circle.size.w / 2,
                            role(Role::OverviewRaised),
                            scale,
                        )
                        .shell(renderer, circle.loc, scale, alpha),
                );
            }

            // Fitted to the tile as the overview shows it, so the cut holds still while the
            // camera moves.
            let info = match &held {
                Tile::Window(window) => ipc_window(window),
                Tile::Coming(id) => {
                    let Some(carded) = scene.comings.iter().find(|c| c.id == *id) else {
                        continue;
                    };
                    subline_ipc::Window {
                        id: *id,
                        app_id: Some(carded.app.clone()),
                        title: Some(carded.name.clone()),
                    }
                }
            };
            let title_x = size.pad + size.icon + size.pad / 2;
            let room = (tile.size.w * fit_zoom / zoom) as i32 - title_x - (size.h - size.inset);
            let text = info.title.or(info.app_id.clone()).unwrap_or_default();
            if room > size.font as i32 && !text.is_empty() {
                let title = paint.fit(&text, size.font, room);
                let label = paint.label(&title, size.font, pal().white, scale);
                let loc = row.loc + Point::from((title_x, (size.h - label.size.h) / 2));
                elements.extend(label.shell(renderer, loc, scale, alpha));
            }
            let icon = Rectangle::new(
                row.loc + Point::from((size.pad, (size.h - size.icon) / 2)),
                (size.icon, size.icon).into(),
            );
            let px = (size.icon as f64 * scale).round() as u32;
            match info
                .app_id
                .as_deref()
                .and_then(|id| icons.get(id, px).ready())
            {
                Some(i) => elements.extend(i.shell(renderer, icon, scale, alpha)),
                None => {
                    let color = crate::draw::app_tile_color(info.app_id.as_deref());
                    let tile = paint.rounded(icon.size, size.icon / 4, color, scale);
                    elements.extend(tile.shell(renderer, icon.loc, scale, alpha));
                }
            }
            elements.extend(crate::draw::rounded_band(
                paint,
                renderer,
                row,
                RADIUS_SMALL,
                role(Role::OverviewLabelOver),
                scale,
                alpha,
            ));
        }
        elements
    }
}

impl Subline {
    /// The overview of display `here`.
    pub fn overview_elements<R>(
        &mut self,
        here: &Here,
        renderer: &mut R,
        scale: f64,
    ) -> Vec<ShellElement<R>>
    where
        R: crate::bake::Bake,
    {
        let held = self.overview_held(here.display);
        let overview = self.displays.list[here.display].desk.shell.view == View::Overview;
        let facts = (overview || held.grid.is_some()).then(|| self.grid_facts(here.display));
        let pressed = self.grid_menu_pressed();
        let menu = self.grid_menu_shown(here.display, here.viewport, pressed, here.frame);
        let grow = self.settings.number("gesture.menu_grow");
        self.parts(here, |p| {
            let active = p.cx.layout.current_cell();
            let (focused, zoom) = {
                let scene = Scene::of(
                    &p.cx,
                    &p.desk.shell,
                    &p.desk.scene,
                    p.drag,
                    p.space,
                    p.dialogs,
                );
                (
                    scene
                        .empty_cells()
                        .into_iter()
                        .find(|(i, _)| *i == active)
                        .map(|(_, r)| r),
                    scene.camera.zoom(scene.frame),
                )
            };
            let mut elements = match focused {
                Some(rect) => p.desk.highlight.cell_elements(
                    renderer,
                    p.cx.settings,
                    p.cx.frame,
                    active,
                    rect,
                    zoom,
                    scale,
                ),
                None => Vec::new(),
            };
            let desk = &*p.desk;
            let scene = Scene::of(&p.cx, &desk.shell, &desk.scene, p.drag, p.space, p.dialogs);
            elements.extend(Overview::render(
                &scene,
                &mut crate::surfaces::draw!(p, renderer, scale),
                &desk.scene.motion,
                held,
                facts,
                desk.wallpaper.blurred.as_deref(),
            ));
            match &menu {
                Some((menu, t)) => {
                    let mut over = crate::draw::menu(p.paint, renderer, menu, *t, grow, scale);
                    over.extend(elements);
                    over
                }
                None => elements,
            }
        })
    }
}
