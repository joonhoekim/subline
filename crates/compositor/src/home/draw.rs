use std::time::Instant;

use smithay::utils::{Logical, Point, Rectangle, Size};
use subline_i18n::tr;

use super::layout::{Frame, categories_button, frame, search_box, widget};
use super::{
    GROUP_NAME_GAP, GROUP_RADIUS, Group, HEAD_H, Home, HomeFacts, HomeSlot, ICON, ROW_ICON, SLOT,
};
use crate::look::{Role, role};
use crate::theme::{SPACE_L, SPACE_M, SPACE_S};

/// Between a clock in dots and the date under it.
const CLOCK_GAP: i32 = SPACE_M;
use crate::{
    bake::{Bake, Baked, Textures, bake_into},
    render::ShellElement,
    surfaces::{Cx, Draw},
};
use crate::{
    look::pal,
    theme::{FONT_BODY, FONT_CLOCK, FONT_DATE, FONT_LABEL, RADIUS_LARGE},
};

const TILE_FONT: f32 = 28.0;
/// How far home sits below its place while it fades in, rising as it comes.
const RISE: f64 = 40.0;
/// Home as a panel over windows: how dark the windows around it go.
const PANEL_DIM: f64 = 0.5;

impl Home {
    fn key(
        &self,
        cx: &Cx,
        frame: &Frame,
        facts: &HomeFacts,
        icons: &crate::icons::Icons,
        scale: f64,
    ) -> BakeKey {
        let view = frame.view;
        BakeKey {
            layers: LayerKey {
                view,
                insets: cx.insets,
                scale: scale.to_bits(),
                clock: if frame.panel {
                    String::new()
                } else {
                    crate::time::clock()
                },
                date: if frame.panel {
                    String::new()
                } else {
                    crate::time::date()
                },
                query: facts.query.clone(),
                field: facts.field,
                apps: self.apps.as_ref().map_or(0, Vec::len),
                listed: self.listed,
                hidden: self.hidden_changes,
                found: facts.found.clone(),
                frequent: facts.frequent.clone(),
                groups: facts.groups.clone(),
                categorize: facts.categorize,
                icons: icons.generation,
                text: cx.settings.number("appearance.text_scale").to_bits(),
                look: crate::look::generation(),
                shadow: cx.settings.number("home.label_shadow").to_bits(),
            },
            offset: facts.offset.round() as i32,
            bottom: frame.bottom(facts.keys),
        }
    }

    /// Home is drawn once into a texture, again only when what it shows changes; each slot is
    /// that texture moved and faded, however many there are and however they move. Home's layers
    /// are drawn once (`Bands`): a slot shown fully is the layers, so that scrolling only moves
    /// the grid's, and the texture a fading slot shows is put together from them.
    /// `slots`: where it is drawn and how much of it shows over what an empty cell shows instead.
    /// `dim`: how much the background is dimmed behind it where it shows fully.
    pub fn render<R>(
        &mut self,
        cx: &Cx,
        draw: &mut Draw<R>,
        baked: &mut HomeBaked,
        facts: &HomeFacts,
        slots: Vec<(HomeSlot, f64)>,
        dim: f64,
    ) -> Vec<ShellElement<R>>
    where
        R: Bake,
    {
        if slots.is_empty() {
            return Vec::new();
        }
        let (screen, frame) = (
            cx.viewport,
            frame(cx.viewport, cx.insets, cx.band, facts.panel),
        );
        let view = frame.view;
        let scale = draw.scale;
        let key = self.key(cx, &frame, facts, draw.icons, scale);
        let start = Instant::now();
        let context = draw.renderer.context_id();
        let sheet = self.sheet(&frame, facts, 0.0);
        let area = sheet.area;
        // As tall as every app shown, so that a search does not make a new texture at each key.
        let all = match facts.query.is_empty() {
            true => sheet.height,
            false => {
                self.sheet(
                    &frame,
                    &HomeFacts {
                        query: String::new(),
                        found: Vec::new(),
                        ..facts.clone()
                    },
                    0.0,
                )
                .height
            }
        };
        let icons = !facts.found.is_empty()
            || self
                .apps
                .as_deref()
                .unwrap_or_default()
                .iter()
                .any(|a| a.icon.is_some());
        let bands = Bands::new(area.loc.y - view.loc.y, all.max(sheet.height), icons);
        let layered = bands.height as f64 * scale <= MAX_BANDS;
        let opaque = |slot: &HomeSlot| layered && slot.alpha >= 1.0;
        let mut baked_now = false;

        if layered
            && !(R::kept(&mut baked.bands)
                .as_ref()
                .is_some_and(|b| b.shows(&key.layers, &context))
                && baked.layout == Some(bands))
        {
            draw.paint.hold_begin(crate::text::PaintHold::Home);
            // Each layer at its band, laid out once.
            let mut at = [Point::from((-view.loc.x, 0)); 4];
            for (layer, y) in bands.layers() {
                let from = if layer == 0 || layer == 2 {
                    area.loc.y
                } else {
                    view.loc.y
                };
                at[layer] = Point::from((-view.loc.x, y - from));
            }
            let mut layers = self.content(cx, draw, &frame, facts, at, 0.0, false);
            let mut content = Vec::new();
            for (layer, _) in bands.layers() {
                content.append(&mut layers[layer]);
            }
            if !facts.query.is_empty() {
                // Every app's name and mark stay ready for when the search is cleared.
                let all = HomeFacts {
                    query: String::new(),
                    ..facts.clone()
                };
                self.content(cx, draw, &frame, &all, [Point::from((0, 0)); 4], 0.0, false);
            }
            draw.paint.hold_end();
            let size = Size::<i32, Logical>::from((view.size.w, bands.height))
                .to_f64()
                .to_physical(scale)
                .to_i32_round();
            baked_now |= bake_into(
                &mut *draw.renderer,
                R::kept(&mut baked.bands),
                key.layers.clone(),
                size,
                scale,
                &content,
            );
            baked.layout = Some(bands);
        }

        // The grid's part in sight at this offset, as the whole picture leaves out what is
        // wholly outside the grid's area.
        let showing = sheet.showing(key.offset);
        // The layers with the display's corner at `origin`, as the `n`th place they are drawn.
        let layers_at = |layers: &mut Baked<R::TextureId, LayerKey>,
                         n: usize,
                         origin: Point<i32, Logical>,
                         alpha: f64|
         -> Vec<ShellElement<R>> {
            let mut elements = Vec::new();
            for (layer, y) in bands.layers() {
                let n = 4 * n + layer;
                if layer == 0 || layer == 2 {
                    let Some((first, last)) = showing else {
                        continue;
                    };
                    // In a panel nothing may reach past its end; on the screen rows go under the dock.
                    let last = if frame.panel {
                        last.min(area.size.h - key.offset)
                    } else {
                        last
                    };
                    let first = if frame.panel {
                        first.max(-key.offset)
                    } else {
                        first
                    }
                    .max(0);
                    if last <= first {
                        continue;
                    }
                    let part = Rectangle::new(
                        (0, y + first).into(),
                        (view.size.w, last.min(bands.grid) - first).into(),
                    );
                    let at =
                        origin + Point::from((0, area.loc.y - view.loc.y + key.offset + first));
                    elements.push(layers.element_part(n, part, at, scale, alpha));
                } else {
                    let part = Rectangle::new((0, y).into(), (view.size.w, bands.top).into());
                    elements.push(layers.element_part(n, part, origin, scale, alpha));
                }
            }
            elements
        };

        if slots.iter().any(|(s, _)| !opaque(s))
            && !R::kept(&mut baked.whole)
                .as_ref()
                .is_some_and(|b| b.shows(&key, &context))
        {
            let content = match R::kept(&mut baked.bands).as_mut().filter(|_| layered) {
                Some(layers) => layers_at(layers, 0, Point::from((0, 0)), 1.0),
                None => {
                    draw.paint.hold_begin(crate::text::PaintHold::Home);
                    let content = self.content(
                        cx,
                        draw,
                        &frame,
                        facts,
                        [Point::from((-view.loc.x, -view.loc.y)); 4],
                        key.offset as f64,
                        true,
                    );
                    draw.paint.hold_end();
                    content.into_iter().flatten().collect()
                }
            };
            let size = view.size.to_f64().to_physical(scale).to_i32_round();
            baked_now |= bake_into(
                &mut *draw.renderer,
                R::kept(&mut baked.whole),
                key.clone(),
                size,
                scale,
                &content,
            );
        }
        if baked_now {
            self.bakes += 1;
        }

        // The picked slot's plate goes behind the picture, never drawn into it.
        let plate = facts
            .chosen
            .and_then(|at| sheet.plate(at))
            .map(|p| Rectangle::new(p.loc + Point::from((0, key.offset)), p.size))
            .filter(|p| area.contains_rect(*p));
        let mut elements = Vec::new();
        for (i, (slot, share)) in slots.iter().enumerate() {
            let lift =
                ((1.0 - slot.alpha) * RISE + (1.0 - share) * screen.size.h as f64).round() as i32;
            let origin = view.loc + Point::from((slot.dx, slot.dy + lift));
            if opaque(slot) {
                if let Some(layers) = R::kept(&mut baked.bands).as_mut() {
                    elements.extend(layers_at(layers, i + 1, origin, 1.0));
                }
            } else if let Some(whole) = R::kept(&mut baked.whole).as_mut() {
                elements.push(whole.element(i, origin, view.size, scale, slot.alpha));
            }
            if let Some(plate) = plate.filter(|_| slot.active) {
                let at = plate.loc - view.loc + origin;
                elements.extend(
                    draw.paint
                        .rounded(
                            plate.size,
                            crate::parts::radius(14),
                            role(Role::HomeSelection),
                            scale,
                        )
                        .shell(&mut *draw.renderer, at, scale, 0.6 * slot.alpha as f32),
                );
            }
            if frame.panel && !frame.bare {
                let card = Rectangle::new(origin, view.size);
                let [r, g, b, _] = pal().osd_bg;
                elements.extend(crate::parts::card(
                    draw.paint,
                    &mut *draw.renderer,
                    card,
                    crate::parts::radius(RADIUS_LARGE),
                    [r, g, b, 255],
                    scale,
                    (slot.alpha * share) as f32,
                ));
            }
        }
        // Behind the picture, the background dimmed as much as home shows, where it shows; around
        // a panel, the windows.
        let dim = match (frame.bare, frame.panel) {
            (true, _) => 0.0,
            (false, true) => dim.max(PANEL_DIM),
            (false, false) => dim,
        };
        if dim > 0.0 {
            let color = role(Role::HomeScrim).map(|c| c as f32 / 255.0);
            for (i, (slot, share)) in slots.iter().enumerate() {
                let at = Rectangle::new(screen.loc + Point::from((slot.dx, slot.dy)), screen.size);
                let alpha = (dim * slot.alpha * share) as f32;
                elements.push(ShellElement::Solid(
                    baked.scrims.nth(i, at, color, scale, alpha),
                ));
            }
        }
        tracing::debug!(
            slots = slots.len(),
            baked = baked_now,
            us = start.elapsed().as_micros() as u64,
            "home frame"
        );
        elements
    }

    /// Everything home shows, fully opaque, as layers front to back: the grid's icons, the text
    /// above the grid, the rest of the grid, the search field; each layer moved by its `at`.
    /// `cull`: without the rows wholly outside the grid's area.
    #[allow(clippy::too_many_arguments)]
    fn content<R>(
        &mut self,
        cx: &Cx,
        draw: &mut Draw<R>,
        frame: &Frame,
        facts: &HomeFacts,
        at: [Point<i32, Logical>; 4],
        offset: f64,
        cull: bool,
    ) -> [Vec<ShellElement<R>>; 4]
    where
        R: crate::bake::Bake,
    {
        let alpha = 1.0;
        let view = frame.view;
        let sheet = self.sheet(frame, facts, offset);
        let (slots, area) = (&sheet.slots, sheet.area);
        let Draw {
            renderer,
            paint,
            icons,
            scale,
        } = draw;
        let (renderer, paint, icons, scale) = (&mut **renderer, &mut **paint, &mut **icons, *scale);
        let [at_icons, at_above, at_grid, at_search] = at;
        let mut elements = Vec::new();

        let mut texts: Vec<Words> = Vec::new();
        let mut grid_texts: Vec<Words> = Vec::new();
        let mut initials: Vec<Words> = Vec::new();
        let halo = role(Role::HomeLabelShadow)
            .map(|c| (c as f64 * cx.settings.number("home.label_shadow")).round() as u8);
        let center_x = view.loc.x + view.size.w / 2 + at_above.x;
        let widget_top = view.loc.y + frame.top + SPACE_L + at_above.y;
        let mut numerals = Vec::new();
        // A panel has no room for the clock.
        if !frame.panel {
            if crate::parts::figured() {
                let clock = crate::time::clock();
                let pitch = (widget(facts.text).date - CLOCK_GAP) as f64 / 7.0;
                let size = crate::parts::numeral_size(&clock, pitch);
                numerals.extend(crate::parts::numeral(
                    paint,
                    renderer,
                    &clock,
                    pitch,
                    pal().lit,
                    Point::from((center_x - size.w / 2, widget_top)),
                    scale,
                    alpha,
                ));
            } else {
                texts.push(Words::new(
                    crate::time::clock(),
                    FONT_CLOCK,
                    pal().white,
                    (center_x, widget_top).into(),
                ));
            }
            texts.push(Words::new(
                crate::time::date(),
                FONT_DATE,
                pal().dim,
                (center_x, widget_top + widget(facts.text).date).into(),
            ));
        }
        let query = facts.query.clone();
        let mut search = Vec::new();
        {
            let field = search_box(frame, facts.text);
            let line = (FONT_BODY as f64 * facts.text * 1.25).round() as i32;
            // The field's text is with the text above the grid, its plate and mark with the field.
            let (text_y, field) = (
                field.loc.y + at_above.y,
                Rectangle::new(field.loc + at_search, field.size),
            );
            let selected = facts.field == Some(true);
            let (text, color) = match (facts.field, query.is_empty()) {
                (Some(_), false) if selected => (query.clone(), pal().white),
                (Some(_), false) => (format!("{query}|"), pal().white),
                (Some(_), true) => ("|".to_owned(), pal().white),
                (None, _) => (tr!("home-search"), pal().dim),
            };
            let top = text_y + (field.size.h - line) / 2;
            if selected {
                let w = paint.width(&text, FONT_BODY) + 8;
                let mark_top = field.loc.y + (field.size.h - line) / 2;
                let mark = Rectangle::new(
                    (
                        view.loc.x + view.size.w / 2 + at_search.x - w / 2,
                        mark_top - 2,
                    )
                        .into(),
                    (w, line + 4).into(),
                );
                search.extend(
                    paint
                        .rounded(mark.size, 4, role(Role::HomeSelection), scale)
                        .shell(renderer, mark.loc, scale, alpha),
                );
            }
            texts.push(Words::new(
                text,
                FONT_BODY,
                color,
                Point::from((center_x, top)),
            ));
            if crate::parts::outlined() {
                let e = crate::parts::edge();
                let line = Rectangle::new(
                    (field.loc.x, field.loc.y + field.size.h - e).into(),
                    (field.size.w, e).into(),
                );
                search.extend(
                    paint
                        .rounded(line.size, 0, pal().edge, scale)
                        .shell(renderer, line.loc, scale, alpha),
                );
            } else {
                search.extend(
                    paint
                        .rounded(
                            field.size,
                            crate::parts::radius(field.size.h / 2),
                            pal().field_bg,
                            scale,
                        )
                        .shell(renderer, field.loc, scale, alpha),
                );
            }
            if let Some(on) = facts.categorize {
                // In front of the field: first.
                let button = categories_button(frame, facts.text);
                let button = Rectangle::new(button.loc + at_search, button.size);
                let mut front = Vec::new();
                let side = 20;
                if let Some(icon) = icons
                    .named("view-list-symbolic", (side as f64 * scale).round() as u32)
                    .ready()
                {
                    let at = button.loc
                        + Point::from(((button.size.w - side) / 2, (button.size.h - side) / 2));
                    front.extend(icon.shell(
                        renderer,
                        Rectangle::new(at, (side, side).into()),
                        scale,
                        if on { 1.0 } else { 0.5 },
                    ));
                }
                if on {
                    front.extend(
                        paint
                            .rounded(
                                button.size,
                                crate::parts::radius(button.size.h / 2),
                                role(Role::HomeSelection),
                                scale,
                            )
                            .shell(renderer, button.loc, scale, alpha),
                    );
                }
                front.append(&mut search);
                search = front;
            }
        }
        if sheet.picks.is_empty() && !query.is_empty() {
            texts.push(Words::new(
                tr!("home-no-apps"),
                FONT_LABEL + 2.0,
                pal().dim,
                (center_x, area.loc.y + at_above.y + 24).into(),
            ));
        }

        let px = (ICON as f64 * scale).round() as u32;
        let mut tiles = Vec::new();
        for slot in slots {
            let place = slot.icon;
            if cull && (place.loc.y + ICON < area.loc.y || place.loc.y > area.loc.y + area.size.h) {
                continue;
            }
            let icon = Rectangle::new(place.loc + at_icons, place.size);
            let tile = Rectangle::new(place.loc + at_grid, place.size);
            let Some(app) = self.apps.as_ref().and_then(|a| a.get(slot.app)) else {
                continue;
            };
            let name = &app.name;
            let lookup = match app.icon.as_deref() {
                Some(n) => icons.named(n, px),
                None => crate::icons::Lookup::Missing,
            };
            if let crate::icons::Lookup::Ready(i) = lookup {
                elements.extend(i.shell(renderer, icon, scale, alpha));
            } else if let crate::icons::Lookup::Missing = lookup {
                // Set with home's other text, by its top centre.
                initials.push(Words::new(
                    crate::draw::initial_of(name),
                    TILE_FONT,
                    crate::theme::WHITE,
                    tile.loc + Point::from((ICON / 2, (ICON - TILE_FONT as i32 * 5 / 4) / 2)),
                ));
                tiles.push((tile, crate::draw::app_tile_color(Some(name))));
            }
            let label = self
                .fitted
                .entry(slot.app)
                .or_insert_with(|| paint.fit(name, FONT_LABEL, SLOT.0 - 8))
                .clone();
            grid_texts.push(Words::new(
                label,
                FONT_LABEL,
                pal().white,
                slot.label + at_grid,
            ));
        }

        // Rows and titles, by their left or right end and their middle.
        let mut aligned: Vec<(Words, End)> = Vec::new();
        let row_px = (ROW_ICON as f64 * scale).round() as u32;
        for line in &sheet.lines {
            if cull && !line.rect.overlaps(area) {
                continue;
            }
            let rect = Rectangle::new(line.rect.loc + at_grid, line.rect.size);
            let Some(found) = facts.found.get(line.found) else {
                continue;
            };
            let middle = rect.loc.y + rect.size.h / 2;
            let icon = Rectangle::<i32, Logical>::new(
                (rect.loc.x + SPACE_S, middle - ROW_ICON / 2).into(),
                (ROW_ICON, ROW_ICON).into(),
            );
            let lookup = found
                .icon
                .as_deref()
                .map_or(crate::icons::Lookup::Missing, |n| icons.named(n, row_px));
            if let crate::icons::Lookup::Ready(i) = lookup {
                elements.extend(i.shell(
                    renderer,
                    Rectangle::new(icon.loc - at_grid + at_icons, icon.size),
                    scale,
                    alpha,
                ));
            } else if let crate::icons::Lookup::Missing = lookup {
                initials.push(Words::new(
                    crate::draw::initial_of(&found.title),
                    FONT_BODY,
                    crate::theme::WHITE,
                    icon.loc
                        + Point::from((ROW_ICON / 2, (ROW_ICON - FONT_BODY as i32 * 5 / 4) / 2)),
                ));
                tiles.push((icon, crate::draw::app_tile_color(Some(&found.title))));
            }
            let note_w = paint.width(&found.note, FONT_LABEL).min(rect.size.w / 3);
            let note = paint.fit(&found.note, FONT_LABEL, note_w + 1);
            let title_x = icon.loc.x + ROW_ICON + SPACE_M;
            let title = paint.fit(
                &found.title,
                FONT_BODY,
                rect.loc.x + rect.size.w - SPACE_M - note_w - SPACE_L - title_x,
            );
            aligned.push((
                Words::new(
                    title,
                    FONT_BODY,
                    pal().white,
                    Point::from((title_x, middle)),
                ),
                End::Left,
            ));
            aligned.push((
                Words::new(
                    note,
                    FONT_LABEL,
                    pal().dim,
                    Point::from((rect.loc.x + rect.size.w - SPACE_M, middle)),
                ),
                End::Right,
            ));
        }
        for (head, loc) in &sheet.heads {
            let loc = *loc + at_grid;
            aligned.push((
                Words::new(
                    head.clone(),
                    FONT_LABEL,
                    pal().dim,
                    Point::from((loc.x, loc.y + HEAD_H / 2 - 4)),
                ),
                End::Left,
            ));
        }
        let mut rule = Vec::new();
        for b in &sheet.boxes {
            let rect = Rectangle::new(b.rect.loc + at_grid, b.rect.size);
            if cull && !rect.overlaps(Rectangle::new(area.loc + at_grid, area.size)) {
                continue;
            }
            let name = paint.fit(
                &b.name,
                FONT_BODY,
                rect.size.w - 2 * (GROUP_RADIUS + 2 * GROUP_NAME_GAP),
            );
            let w = paint.width(&name, FONT_BODY);
            let x = b.name_x + at_grid.x;
            aligned.push((
                Words::new(name, FONT_BODY, pal().white, Point::from((x, rect.loc.y))),
                End::Left,
            ));
            rule.extend(group_box(
                paint,
                renderer,
                rect,
                (x - GROUP_NAME_GAP, x + w + GROUP_NAME_GAP),
                pal().edge,
                scale,
            ));
        }
        if let Some(mut line) = sheet.rule {
            line.loc += at_grid;
            rule.extend(
                paint
                    .rounded(line.size, 0, pal().edge, scale)
                    .shell(renderer, line.loc, scale, alpha),
            );
        }

        let tile_elements: Vec<_> = tiles
            .into_iter()
            .filter_map(|(rect, color)| {
                paint
                    .rounded(rect.size, rect.size.w / 4, color, scale)
                    .element(renderer, rect.loc, scale, alpha)
            })
            .map(ShellElement::Memory)
            .collect();
        let mut set = |texts: Vec<Words>, halo: [u8; 4]| -> Vec<ShellElement<R>> {
            let mut out = Vec::new();
            for Words {
                text,
                font,
                color,
                at,
            } in texts
            {
                let label = paint.haloed(&text, font, color, scale, crate::text::LINE, halo);
                let loc = at - Point::from((label.size.w / 2, 0));
                out.extend(label.shell(renderer, loc, scale, alpha));
            }
            out
        };
        let mut above = set(texts, halo);
        above.extend(numerals);
        let mut grid = set(initials, [0; 4]);
        grid.extend(set(grid_texts, halo));
        for (
            Words {
                text,
                font,
                color,
                at,
            },
            end,
        ) in aligned
        {
            let label = paint.haloed(&text, font, color, scale, crate::text::LINE, halo);
            let x = match end {
                End::Left => at.x,
                End::Right => at.x - label.size.w,
            };
            grid.extend(label.shell(
                renderer,
                Point::from((x, at.y - label.size.h / 2)),
                scale,
                alpha,
            ));
        }
        grid.extend(tile_elements);
        grid.extend(rule);
        [elements, above, grid, search]
    }
}

/// A line of home's text in its font and colour, set by `at`: its top centre, or for a row or a
/// title the middle of its left or right end.
struct Words {
    text: String,
    font: f32,
    color: [u8; 4],
    at: Point<i32, Logical>,
}

impl Words {
    fn new(text: String, font: f32, color: [u8; 4], at: Point<i32, Logical>) -> Self {
        Self {
            text,
            font,
            color,
            at,
        }
    }
}

/// Which end of a row's text its point is.
enum End {
    Left,
    Right,
}

/// A box's rounded outline, its top line left out between `gap`'s two x.
fn group_box<R>(
    paint: &mut crate::text::Paint,
    renderer: &mut R,
    rect: Rectangle<i32, Logical>,
    gap: (i32, i32),
    color: [u8; 4],
    scale: f64,
) -> Vec<ShellElement<R>>
where
    R: crate::bake::Bake,
{
    use crate::text::Corner::*;
    let r = GROUP_RADIUS.min(rect.size.w / 2).min(rect.size.h / 2);
    let (x0, y0, x1, y1) = (
        rect.loc.x,
        rect.loc.y,
        rect.loc.x + rect.size.w,
        rect.loc.y + rect.size.h,
    );
    let mut out = Vec::new();
    for (corner, at) in [
        (TopLeft, (x0, y0)),
        (TopRight, (x1 - r, y0)),
        (BottomLeft, (x0, y1 - r)),
        (BottomRight, (x1 - r, y1 - r)),
    ] {
        out.extend(paint.ring_corner(corner, r, 1, color, scale).shell(
            renderer,
            at.into(),
            scale,
            1.0,
        ));
    }
    let mut line = |from: (i32, i32), size: (i32, i32)| {
        if size.0 > 0 && size.1 > 0 {
            out.extend(paint.rounded(size.into(), 0, color, scale).shell(
                renderer,
                from.into(),
                scale,
                1.0,
            ));
        }
    };
    line((x0 + r, y0), (gap.0 - x0 - r, 1));
    line((gap.1, y0), (x1 - r - gap.1, 1));
    line((x0 + r, y1 - 1), (x1 - x0 - 2 * r, 1));
    line((x0, y0 + r), (1, y1 - y0 - 2 * r));
    line((x1 - 1, y0 + r), (1, y1 - y0 - 2 * r));
    out
}

/// Home's layers in one texture, top to bottom in their order front to back: the grid's icons
/// (when it has any), the text above the grid, the rest of the grid, the search field. The grid's
/// bands hold all its rows; the other two reach from the display's top past the grid's top, as
/// far as the line that says a search found nothing. A gap keeps one band from bleeding into the
/// next where the scale is not whole.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bands {
    top: i32,
    grid: i32,
    icons: bool,
    height: i32,
}

const GAP: i32 = 2;
/// The most texture height (px) the layers take; a longer grid is drawn whole at every offset.
const MAX_BANDS: f64 = 8192.0;

impl Bands {
    /// `grid`: how tall the grid's content is.
    fn new(grid_top: i32, grid: i32, icons: bool) -> Self {
        let top = grid_top + 64;
        let height = if icons { grid + GAP } else { 0 } + 2 * (top + GAP) + grid;
        Self {
            top,
            grid,
            icons,
            height,
        }
    }

    /// The layers there are, with where each band starts.
    fn layers(self) -> Vec<(usize, i32)> {
        let mut y = 0;
        let mut out = Vec::new();
        for (layer, h) in [(0, self.grid), (1, self.top), (2, self.grid), (3, self.top)] {
            if layer == 0 && !self.icons {
                continue;
            }
            out.push((layer, y));
            y += h + GAP;
        }
        out
    }
}

/// Home's pictures on one display.
#[derive(Default)]
pub struct HomeBaked {
    whole: Textures<BakeKey>,
    bands: Textures<LayerKey>,
    layout: Option<Bands>,
    /// The dimming behind each slot.
    scrims: crate::draw::Solids,
}

impl crate::bake::Picture for BakeKey {
    const KIND: &'static str = "home";
}

impl crate::bake::Picture for LayerKey {
    const KIND: &'static str = "home";
}

#[derive(Clone, PartialEq)]
pub struct BakeKey {
    layers: LayerKey,
    offset: i32,
    bottom: i32,
}

/// What home shows but where its grid is scrolled to and how far down it reaches.
#[derive(Clone, PartialEq)]
pub struct LayerKey {
    view: Rectangle<i32, Logical>,
    insets: crate::state::Insets,
    scale: u64,
    clock: String,
    date: String,
    query: String,
    field: Option<bool>,
    apps: usize,
    listed: u64,
    hidden: u64,
    found: Vec<crate::found::Found>,
    frequent: Vec<usize>,
    groups: Vec<Group>,
    categorize: Option<bool>,
    icons: u64,
    text: u64,
    look: u64,
    shadow: u64,
}
