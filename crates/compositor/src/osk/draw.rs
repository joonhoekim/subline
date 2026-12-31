//! The keyboard drawn: its pictures baked once for what they show, the pressed keys, previews and popups over them, and the skin's shaders.

use super::*;
use subline_i18n::tr;

/// A key's label shown big above it while pressed, or fading after.
struct Preview {
    label: String,
    rect: Rectangle<f64, Logical>,
    color: [u8; 4],
    alpha: f32,
}

impl Subline {
    /// The keys, their labels and the panel are drawn once into two textures (`OskBaked`) and
    /// again only when what they show changes; pressed keys, previews and popups go over them.
    /// The labels' texture is over the pressed keys, which are over the keys' texture.
    pub fn osk_elements<R>(&mut self, renderer: &mut R, scale: f64) -> Vec<ShellElement<R>>
    where
        R: Bake,
    {
        let Some((form, rect)) = self.osk_rect() else {
            return Vec::new();
        };
        let now = self.frame;
        let area = self.osk_key_area(rect);
        let keys = self.osk_keys(form, area);
        let show_preview = self.settings.flag("keyboard.preview");
        let origin = area.loc.to_f64();
        let geometry = Geometry::of(area.size, rows(&keys), self.osk_skin());
        let shades = [
            Role::OskPreview,
            Role::OskShadow,
            Role::OskPreviewPicked,
            Role::OskPreviewText,
            Role::OskPressed,
        ]
        .map(|r| (r, self.osk_color(r)));
        let role = |r: Role| {
            shades
                .iter()
                .find(|(s, _)| *s == r)
                .map_or_else(|| crate::look::role(r), |(_, c)| *c)
        };
        let (radius, width) = (geometry.radius, rect.size.w as f64);
        let on_screen = |r: Rectangle<f64, Logical>| geometry.on_screen(origin, r);

        // Keys under a finger, and keys let go fading back, with how pressed they look.
        let mut pressed: Vec<((f64, f64, f64, f64), f32)> = Vec::new();
        let mut previews: Vec<Preview> = Vec::new();
        let mut popups: Vec<&Popup> = Vec::new();
        let mut flicks: Vec<&Flick> = Vec::new();
        for t in &self.osk.touches {
            if t.swiped || t.menu.is_some() {
                continue;
            }
            let local = t.pressed_at() - origin;
            let Some(key) = hit(&keys, local.x, local.y) else {
                continue;
            };
            pressed.push((key.rect, 1.0));
            if let Some(popup) = &t.popup {
                popups.push(popup);
            } else if let Some(flick) = &t.flick {
                flicks.push(flick);
            } else if show_preview && !t.done && matches!(key.action, Action::Type(_)) {
                previews.push(Preview {
                    label: key.label.clone(),
                    rect: preview_rect(key.rect, width),
                    color: role(Role::OskPreview),
                    alpha: 1.0,
                });
            }
        }
        for fade in &self.osk.fades {
            let t = crate::motion::timed(now.saturating_duration_since(fade.at).as_secs_f64());
            let press = (1.0 - t / PRESS_FADE.as_secs_f64()).max(0.0);
            pressed.push((fade.key, (press * press) as f32));
            if let Some((label, r, color)) = &fade.preview {
                let f = (t / PREVIEW_FADE.as_secs_f64()).min(1.0);
                let r = Rectangle::new(r.loc - Point::from((0.0, 0.08 * r.size.h * f)), r.size);
                previews.push(Preview {
                    label: label.clone(),
                    rect: r,
                    color: *color,
                    alpha: (1.0 - f) as f32,
                });
            }
        }

        let panel = self.osk_panel(rect);
        let mut front = Vec::new();
        let callout =
            |marks: &mut Vec<Mark>, r: Rectangle<i32, Logical>, color: [u8; 4], alpha: f32| {
                marks.push(Mark::Shape {
                    rect: r,
                    radius,
                    color,
                    alpha,
                });
                let shadow =
                    Rectangle::new(r.loc + Point::from((-1, 2)), r.size + Size::from((2, 2)));
                marks.push(Mark::Shape {
                    rect: shadow,
                    radius: radius + 1,
                    color: role(Role::OskShadow),
                    alpha: 0.4 * alpha,
                });
            };
        let picked_or_not = |picked: bool| {
            if picked {
                (role(Role::OskPreviewPicked), role(Role::OskPreviewText))
            } else {
                (role(Role::OskPreview), pal().white)
            }
        };
        if let Some(cursor) = &self.osk.cursor {
            let half = width * self.osk.arrangement.split_width;
            let (span, count) = match form {
                Form::Full => (width, 1),
                Form::Split => (half, 2),
            };
            let h = geometry.row_h.min(span / 3.0);
            let y = area.size.h as f64 / 2.0;
            let ink = role(Role::OskPreviewText);
            let fill = picked_or_not(cursor.selecting).0;
            for x in [span / 2.0, width - span / 2.0].into_iter().take(count) {
                let centered = |dx: f64, w: f64, height: f64| {
                    on_screen(Rectangle::new(
                        (x + dx - w / 2.0, y - height / 2.0).into(),
                        (w, height).into(),
                    ))
                };
                for (dx, arrow) in [(-h, "←"), (h, "→")] {
                    front.push(Mark::Text {
                        text: arrow.into(),
                        font: 0.55 * h as f32 / self.paint.text_scale(),
                        color: ink,
                        center: center(centered(dx, h, h)),
                        alpha: 1.0,
                    });
                }
                let mut bar = |dx, w, alpha| {
                    front.push(Mark::Shape {
                        rect: centered(dx, w, h * 0.55),
                        radius: 0,
                        color: ink,
                        alpha,
                    });
                };
                let stroke = (h * 0.05).max(1.0);
                if cursor.selecting {
                    bar(-0.35 * h, stroke, 1.0);
                    bar(0.35 * h, stroke, 1.0);
                    bar(0.0, 0.7 * h, 0.35);
                } else {
                    bar(0.0, stroke, 1.0);
                }
                callout(&mut front, centered(0.0, 3.0 * h, h), fill, 1.0);
            }
        }
        for popup in popups {
            let (r, n) = (popup.rect, popup.cells.len());
            let mut texts = Vec::new();
            let mut shapes = Vec::new();
            for (i, alt) in popup.cells.iter().enumerate() {
                let picked = popup.picked == Some(i);
                let cell = on_screen(popup_cell_rect(r, n, i));
                let inner = Rectangle::new(
                    cell.loc + Point::from((3, 3)),
                    cell.size - Size::from((6, 6)),
                );
                let (fill, color) = picked_or_not(picked);
                if picked {
                    shapes.push(Mark::Shape {
                        rect: inner,
                        radius,
                        color: fill,
                        alpha: 1.0,
                    });
                }
                texts.push(Mark::Text {
                    text: alt.label.clone(),
                    font: big_font(&mut self.paint, &alt.label, 0.85 * PREVIEW_FONT, inner),
                    color,
                    center: center(cell),
                    alpha: 1.0,
                });
            }
            front.extend(texts);
            front.extend(shapes);
            callout(&mut front, on_screen(r), role(Role::OskPreview), 1.0);
        }
        let below = (panel.loc.y + panel.size.h) as f64 - origin.y;
        for flick in flicks {
            let cells = flick_cells(flick.key.rect, (width, below));
            let mut cells: Vec<_> = flick.key.flick.iter().zip(cells).enumerate().collect();
            // At the keyboard's sides the cells may meet: the one picked is over the others.
            cells.sort_by_key(|(i, _)| *i != flick.picked);
            for (i, (kana, cell)) in cells {
                let cell = on_screen(cell);
                let (fill, color) = picked_or_not(i == flick.picked);
                front.push(Mark::Text {
                    text: kana.label.clone(),
                    font: big_font(&mut self.paint, &kana.label, 0.7 * PREVIEW_FONT, cell),
                    color,
                    center: center(cell),
                    alpha: 1.0,
                });
                callout(&mut front, cell, fill, 1.0);
            }
        }
        for Preview {
            label,
            rect: r,
            color,
            alpha,
        } in previews
        {
            let r = on_screen(r);
            front.push(Mark::Text {
                font: big_font(&mut self.paint, &label, PREVIEW_FONT, r),
                text: label,
                color: role(Role::OskPreviewText),
                center: center(r),
                alpha,
            });
            callout(&mut front, r, color, alpha);
        }

        let board = &self.osk.board;
        let mut presses = Vec::new();
        for key in &keys {
            let press = pressed
                .iter()
                .filter(|p| p.0 == key.rect)
                .map(|p| p.1)
                .fold(0.0, f32::max);
            if press > 0.0 {
                // A latched key keeps showing its state while pressed.
                let press = if latch(board, &key.action) == Latch::Off {
                    press
                } else {
                    0.5 * press
                };
                presses.push(Mark::Shape {
                    rect: geometry.key_rect(origin, key.rect),
                    radius,
                    color: role(Role::OskPressed),
                    alpha: press,
                });
            }
        }

        let mut elements = self.osk_menu_elements(renderer, scale);
        let mut solids = 0;
        draw_marks(
            &mut self.paint,
            &mut self.osk.solids,
            renderer,
            scale,
            &front,
            &mut elements,
            &mut solids,
        );
        elements.extend(self.candidates_strip_elements(renderer, scale));
        let shading = self.osk_shading(renderer, &keys, origin, panel);
        let fill = shading.as_ref().and_then(|s| s.background);
        self.osk_bake(renderer, form, rect.size, panel.size, scale, fill.is_none());
        let shown = |textures: &mut Textures<PictureKey>| {
            R::kept(textures)
                .as_mut()
                .map(|b| b.element(0, panel.loc, panel.size, scale, 1.0))
        };
        let commit = self.osk.shaders.commit;
        let through = |element: Option<ShellElement<R>>, layer: f32| match (element, &shading) {
            (
                Some(ShellElement::Baked(e)),
                Some(Shades {
                    keys: Some(key),
                    inputs,
                    ..
                }),
            ) => Some(ShellElement::Shaded(crate::osk::shader::Shaded::new(
                e,
                *key,
                std::sync::Arc::new(inputs.uniforms(layer)),
                commit,
            ))),
            (element, _) => element,
        };
        if self.osk.cursor.is_none() {
            elements.extend(through(shown(&mut self.osk.baked.labels), 1.0));
        }
        draw_marks(
            &mut self.paint,
            &mut self.osk.solids,
            renderer,
            scale,
            &presses,
            &mut elements,
            &mut solids,
        );
        elements.extend(through(shown(&mut self.osk.baked.keys), 0.0));
        if let (Some(key), Some(s)) = (fill, &shading) {
            let geometry = panel.to_physical_precise_round(scale);
            let id = self
                .osk
                .shaders
                .fill
                .get_or_insert_with(smithay::backend::renderer::element::Id::new)
                .clone();
            elements.push(ShellElement::ShadedFill(
                crate::osk::shader::ShadedFill::new(
                    id,
                    geometry,
                    key,
                    std::sync::Arc::new(s.inputs.uniforms(0.0)),
                    commit,
                ),
            ));
        }

        // A soft shadow over what is behind: the keyboard is a sheet laid on it.
        let mut back = Vec::new();
        for i in 0..SHADOW_PX {
            let f = 1.0 - i as f32 / SHADOW_PX as f32;
            let strip = Rectangle::new(
                panel.loc - Point::from((0, i + 1)),
                (panel.size.w, 1).into(),
            );
            back.push(Mark::Solid {
                rect: strip,
                color: [0.0, 0.0, 0.0, 1.0],
                alpha: 0.28 * f * f,
            });
        }
        draw_marks(
            &mut self.paint,
            &mut self.osk.solids,
            renderer,
            scale,
            &back,
            &mut elements,
            &mut solids,
        );
        elements
    }

    /// The skin's shaders this renderer draws with now, and what they are told; none where it has
    /// no shaders, behind the lock, or where none compiles.
    pub(super) fn osk_shading<R: Bake>(
        &mut self,
        renderer: &mut R,
        keys: &[Key],
        origin: Point<f64, Logical>,
        panel: Rectangle<i32, Logical>,
    ) -> Option<Shades> {
        if self.osk_skin().is_none() || !self.osk.shaders.any() {
            return None;
        }
        let usable =
            |shader: &Option<crate::osk::shader::Shader>, texture: bool, renderer: &mut R| {
                let shader = shader.as_ref()?;
                matches!(renderer.user_shader(shader, texture), Some(Ok(()))).then_some(shader.key)
            };
        let (background, keys_shader) = (
            usable(&self.osk.shaders.background, false, renderer),
            usable(&self.osk.shaders.keys, true, renderer),
        );
        if background.is_none() && keys_shader.is_none() {
            return None;
        }
        let now = self.frame;
        let moving = self.osk.slide.motion.is_moving();
        let awake = self.osk.shaders.awake(now, self.osk.is_up(), moving);
        let time = self.osk.shaders.tick(now, awake);
        let (w, h) = (panel.size.w.max(1) as f64, panel.size.h.max(1) as f64);
        let across = |r: (f64, f64, f64, f64)| {
            let (x, y) = (
                origin.x + r.0 - panel.loc.x as f64,
                origin.y + r.1 - panel.loc.y as f64,
            );
            [
                (x / w) as f32,
                (1.0 - (y + r.3) / h) as f32,
                (r.2 / w) as f32,
                (r.3 / h) as f32,
            ]
        };
        let pressed = self
            .osk
            .touches
            .iter()
            .filter(|t| !t.swiped && t.menu.is_none())
            .filter_map(|t| {
                hit(
                    keys,
                    t.pressed_at().x - origin.x,
                    t.pressed_at().y - origin.y,
                )
            })
            .map(|k| across(k.rect))
            .collect();
        // The ages of the presses stand still with the time.
        let ages = |at: Instant| {
            if awake {
                now.saturating_duration_since(at).as_secs_f32()
            } else {
                1000.0
            }
        };
        let inputs = crate::osk::shader::Inputs {
            time,
            size: (panel.size.w as f32, panel.size.h as f32),
            reveal: self.osk.reveal(now) as f32,
            presses: self
                .osk
                .shaders
                .presses
                .iter()
                .map(|(at, when)| (*at, ages(*when)))
                .collect(),
            pressed,
        };
        Some(Shades {
            background,
            keys: keys_shader,
            inputs,
        })
    }

    /// Draws the keyboard's textures anew if they do not show what it shows now.
    pub(super) fn osk_bake<R>(
        &mut self,
        renderer: &mut R,
        form: Form,
        size: Size<i32, Logical>,
        panel: Size<i32, Logical>,
        scale: f64,
        panel_fill: bool,
    ) where
        R: Bake,
    {
        let hints = self.settings.flag("keyboard.long_press");
        let skinned = self.modal().is_none();
        let context = renderer.context_id();
        // Laying out every key to find the textures still right is most of a frame's work for the
        // keyboard: what the picture is made from is told first.
        let quick = {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            (
                format!("{:?} {form:?}", self.osk.board),
                self.osk.rearranged,
                size.w,
                size.h,
                panel.w,
                panel.h,
                hints,
                skinned,
                panel_fill,
                self.candidates_strip_height(),
            )
                .hash(&mut h);
            (
                (scale * 1000.0) as u64,
                crate::look::generation(),
                self.paint.text_scale().to_bits(),
            )
                .hash(&mut h);
            h.finish()
        };
        let made =
            |t: &mut Textures<PictureKey>| R::kept(t).as_ref().is_some_and(|b| b.made_in(&context));
        if self.osk.baked.quick == Some(quick)
            && made(&mut self.osk.baked.labels)
            && made(&mut self.osk.baked.keys)
        {
            return;
        }
        self.osk.baked.quick = Some(quick);
        let skin = self.osk.skin.as_ref().filter(|_| skinned);
        let area = self.osk_key_area(Rectangle::from_size(size));
        let looks = Looks {
            panel,
            area,
            hints,
            skin,
            fill: panel_fill,
            layouts: self.languages.has_layouts(),
        };
        let board = &self.osk.board;
        let view = View::new(&self.osk.arrangement, board, form, looks.size());
        let picture = Self::osk_picture(&mut self.paint, &view, board, &looks);
        let Osk {
            baked,
            solids_baked,
            ..
        } = &mut self.osk;
        if baked.held != Some((panel, scale)) {
            self.paint.release(PaintHold::Osk);
            baked.held = Some((panel, scale));
        }
        let pixels = panel.to_f64().to_physical(scale).to_i32_round();
        for (textures, marks) in [
            (&mut baked.labels, picture.labels),
            (&mut baked.keys, picture.keys),
        ] {
            let key = (panel, scale, marks);
            let kept = R::kept(textures);
            if kept.as_ref().is_some_and(|b| b.shows(&key, &context)) {
                continue;
            }
            let start = Instant::now();
            self.paint.hold_more(PaintHold::Osk);
            let mut content = Vec::new();
            draw_marks(
                &mut self.paint,
                solids_baked,
                renderer,
                scale,
                &key.2,
                &mut content,
                &mut 0,
            );
            self.paint.hold_end();
            if bake_into(renderer, kept, key, pixels, scale, &content) {
                baked.bakes += 1;
            }
            tracing::debug!(us = start.elapsed().as_micros() as u64, "osk bake");
        }
    }

    /// Once its labels are ready (`osk_prepare`), the keyboard still down on `output` is drawn
    /// into its textures for the state it is in, so that it comes up without drawing them.
    pub fn osk_bake_ahead<R>(
        &mut self,
        output: &smithay::output::Output,
        renderer: &mut R,
        scale: f64,
    ) where
        R: Bake,
    {
        if !self.osk.baked.ahead || !self.osk.baked.waiting.is_empty() {
            return;
        }
        self.osk.baked.ahead = false;
        let Some(view) = self.space.output_geometry(output) else {
            return;
        };
        let (form, rect) = self.osk_form_in(view);
        let panel = Size::from((rect.size.w, view.loc.y + view.size.h - rect.loc.y));
        self.osk_bake(renderer, form, rect.size, panel, scale, true);
    }

    /// What the keyboard's textures show, in the panel's own coordinates: the panel and the
    /// keys, and over them the labels.
    pub(super) fn osk_picture(
        paint: &mut crate::text::Paint,
        view: &View,
        board: &Board,
        looks: &Looks,
    ) -> Picture {
        let &Looks {
            panel, area, skin, ..
        } = looks;
        let role = |r: Role| skinned(skin, r);
        let keys_drawn = skin.map(|s| s.keys).unwrap_or_default();
        let keys = view.keys(board.shown_layer());
        let hints = view.hints(board.shown_layer(), looks.hints);
        let geometry = Geometry::of(area.size, rows(&keys), skin);
        let (row_h, radius) = (geometry.row_h, geometry.radius);
        let panel_color = role(Role::OskPanel);
        let origin = area.loc.to_f64();
        let mut labels = Vec::new();
        let mut bodies = Vec::new();
        for key in &keys {
            let r = geometry.key_rect(origin, key.rect);
            let latch = latch(board, &key.action);
            let color = match (&key.action, latch) {
                (_, Latch::Latched) => role(Role::OskLatched),
                (_, Latch::Locked) => role(Role::OskLocked),
                (Action::Type(_) | Action::CycleKana | Action::Space, _) => role(Role::OskKey),
                (Action::Enter, _) => role(Role::OskEnter),
                _ => role(Role::OskSpecial),
            };
            let ink = match &key.action {
                Action::Type(_) | Action::CycleKana | Action::Space => role(Role::OskKeyText),
                Action::Enter => role(Role::OskEnterText),
                _ => role(Role::OskSpecialText),
            };
            match keys_drawn.style.unwrap_or(KeyStyle::Fill) {
                KeyStyle::Fill => {
                    bodies.push(Mark::Shape {
                        rect: r,
                        radius,
                        color,
                        alpha: 1.0,
                    });
                    bodies.push(Mark::Shape {
                        rect: Rectangle::new(r.loc + Point::from((0, 1)), r.size),
                        radius,
                        color: role(Role::OskEdge),
                        alpha: 1.0,
                    });
                }
                KeyStyle::Flat => bodies.push(Mark::Shape {
                    rect: r,
                    radius,
                    color,
                    alpha: 1.0,
                }),
                KeyStyle::Outline => {
                    let w = i32::from(keys_drawn.outline.unwrap_or(1));
                    let inner = Rectangle::new(
                        r.loc + Point::from((w, w)),
                        r.size - Size::from((2 * w, 2 * w)),
                    );
                    bodies.push(Mark::Shape {
                        rect: inner,
                        radius: (radius - w).max(0),
                        color: panel_color,
                        alpha: 1.0,
                    });
                    bodies.push(Mark::Shape {
                        rect: r,
                        radius,
                        color,
                        alpha: 1.0,
                    });
                }
            }
            if latch == Latch::Locked {
                let w = ((r.size.w as f64 * 0.3).min(row_h * 0.4)).round() as i32;
                let h = (row_h * 0.06).round().max(2.0) as i32;
                let mark = Rectangle::new(
                    (
                        r.loc.x + (r.size.w - w) / 2,
                        r.loc.y + r.size.h - h - (row_h * 0.1).round() as i32,
                    )
                        .into(),
                    (w, h).into(),
                );
                labels.push(Mark::Shape {
                    rect: mark,
                    radius: h / 2,
                    color: role(Role::OskLockMark),
                    alpha: 1.0,
                });
            }
            let c = center(r);
            match &key.action {
                Action::Language => {
                    let side = (row_h * 0.36 * keys_drawn.text_scale.unwrap_or(1.0))
                        .round()
                        .clamp(12.0, 40.0) as u8;
                    let alpha = if board.keys_only && !looks.layouts {
                        0.35
                    } else {
                        1.0
                    };
                    labels.push(Mark::Glyph {
                        glyph: Glyph::Globe {
                            color: ink,
                            size: side,
                        },
                        center: c,
                        alpha,
                    });
                }
                Action::Space if keys_drawn.space_label == Some(false) => {}
                Action::Space => {
                    let name = if board.keys_only && board.letters.composed() {
                        tr!(
                            "osk-keys-only",
                            language = board.letters.language().name.as_str()
                        )
                    } else {
                        board.letters.language().name.clone()
                    };
                    let dim = role(Role::OskLanguageDim);
                    labels.push(Mark::Text {
                        text: name,
                        font: FONT_SMALL,
                        color: dim,
                        center: c,
                        alpha: 1.0,
                    });
                }
                _ if !key.label.is_empty() => {
                    let text = match (&key.action, latch) {
                        (Action::Shift, Latch::Latched) => "⬆",
                        (Action::Shift, Latch::Locked) => "⇪",
                        _ => key.label.as_str(),
                    };
                    let hint = hints.iter().find(|(h, _, _)| *h == key.rect);
                    let hint_em = hint.map(|(_, shift, symbol)| {
                        let wide = [shift, symbol].into_iter().flatten();
                        wide.map(|h| em(paint, h)).fold(1.0, f32::max)
                    });
                    let fonts = label_fonts(
                        text,
                        em(paint, text),
                        (r.size.w as f32, row_h as f32),
                        hint_em,
                        paint.text_scale() * keys_drawn.text_scale.unwrap_or(1.0) as f32,
                    );
                    // Clear of the lock mark beneath.
                    let lift = if latch == Latch::Locked {
                        row_h * 0.06
                    } else {
                        0.0
                    };
                    let c = Point::from((c.x, c.y - lift));
                    labels.push(Mark::Text {
                        text: text.into(),
                        font: fonts.label,
                        color: ink,
                        center: c,
                        alpha: 1.0,
                    });
                    let faint = role(Role::OskHint);
                    if let Some((_, shift, symbol)) = hint {
                        let y = r.loc.y as f64 + row_h * 0.17;
                        if let Some(shift) = shift {
                            let at = Point::from((r.loc.x as f64 + row_h * 0.16, y));
                            labels.push(Mark::Text {
                                text: shift.clone(),
                                font: fonts.hint,
                                color: faint,
                                center: at,
                                alpha: 1.0,
                            });
                        }
                        if let Some(symbol) = symbol {
                            let at =
                                Point::from((r.loc.x as f64 + r.size.w as f64 - row_h * 0.16, y));
                            labels.push(Mark::Text {
                                text: symbol.clone(),
                                font: fonts.hint,
                                color: faint,
                                center: at,
                                alpha: 1.0,
                            });
                        }
                    }
                }
                _ => {}
            }
        }
        bodies.push(Mark::Solid {
            rect: Rectangle::from_size((panel.w, 1).into()),
            color: [1.0; 4],
            alpha: 0.07,
        });
        if looks.fill {
            bodies.push(Mark::Solid {
                rect: Rectangle::from_size(panel),
                color: role(Role::OskPanel).map(|c| c as f32 / 255.0),
                alpha: 1.0,
            });
        }
        Picture {
            labels,
            keys: bodies,
        }
    }

    /// The labels and keys of every layer the keyboard would show on `output` are rasterized a
    /// few at a time while the loop is idle, so that neither its first frame nor a layer change
    /// has to.
    pub fn osk_prepare(&mut self, output: &smithay::output::Output, scale: f64) {
        let Some(view) = self.space.output_geometry(output) else {
            return;
        };
        let (form, rect) = self.osk_form_in(view);
        let panel = Size::from((rect.size.w, view.loc.y + view.size.h - rect.loc.y));
        if self.osk.baked.prepared == Some((panel, scale)) {
            return;
        }
        self.osk.baked.prepared = Some((panel, scale));
        self.osk.baked.ahead = true;
        if self.osk.baked.held != Some((panel, scale)) {
            self.paint.release(PaintHold::Osk);
            self.osk.baked.held = Some((panel, scale));
        }
        let hints = self.settings.flag("keyboard.long_press");
        let mut boards = Vec::new();
        let now = &self.osk.board.letters;
        let others = self.osk.boards.iter().map(|b| b.letters());
        let others = others.filter(|l| !Arc::ptr_eq(l, now));
        for letters in std::iter::once(now).chain(others) {
            let mut board = Board {
                hold: None,
                ..self.osk.board.clone()
            };
            if !Arc::ptr_eq(letters, now) {
                board.show(letters.clone());
            }
            boards.push(board.clone());
            board.set_shift(true);
            boards.push(board.clone());
            board.shift_locked = true;
            boards.push(board.clone());
            board.set_shift(false);
            for page in [Layer::Symbols, Layer::Symbols2, Layer::Function] {
                board.locked = Some(page);
                boards.push(board.clone());
            }
            board.locked = None;
            board.hold = Some((Layer::Function, 0));
            boards.push(board);
        }
        let mut waiting = Vec::new();
        let looks = Looks {
            panel,
            area: self.osk_key_area(Rectangle::from_size(rect.size)),
            hints,
            skin: self.osk.skin.as_ref(),
            fill: true,
            layouts: self.languages.has_layouts(),
        };
        for board in &boards {
            let view = View::new(&self.osk.arrangement, board, form, looks.size());
            let picture = Self::osk_picture(&mut self.paint, &view, board, &looks);
            for mark in picture.labels.into_iter().chain(picture.keys) {
                let raster = match mark {
                    Mark::Text {
                        text, font, color, ..
                    } => Mark::Text {
                        text,
                        font,
                        color,
                        center: Point::default(),
                        alpha: 1.0,
                    },
                    Mark::Shape {
                        rect,
                        radius,
                        color,
                        ..
                    } => Mark::Shape {
                        rect: Rectangle::from_size(rect.size),
                        radius,
                        color,
                        alpha: 1.0,
                    },
                    Mark::Glyph { glyph, .. } => Mark::Glyph {
                        glyph,
                        center: Point::default(),
                        alpha: 1.0,
                    },
                    Mark::Solid { .. } => continue,
                };
                if !waiting.contains(&raster) {
                    waiting.push(raster);
                }
            }
        }
        let idle = self.osk.baked.waiting.is_empty();
        self.osk.baked.waiting = waiting;
        if idle {
            // A step at a time between the loop's other events, not only when it next wakes.
            let _ = self
                .loop_handle
                .insert_source(Timer::immediate(), |_, _, state| {
                    if state.osk_rasterize() {
                        TimeoutAction::ToDuration(Duration::from_millis(1))
                    } else {
                        TimeoutAction::Drop
                    }
                });
        }
    }

    /// Rasterizes a few of what `osk_prepare` left; whether more are left.
    pub(super) fn osk_rasterize(&mut self) -> bool {
        let Some((_, scale)) = self.osk.baked.prepared else {
            return false;
        };
        let waiting = &mut self.osk.baked.waiting;
        let marks = waiting.split_off(waiting.len().saturating_sub(RASTER_STEP));
        self.paint.hold_more(PaintHold::Osk);
        for mark in marks {
            match mark {
                Mark::Text {
                    text, font, color, ..
                } => _ = self.paint.label(&text, font, color, scale),
                Mark::Shape {
                    rect,
                    radius,
                    color,
                    ..
                } => _ = self.paint.rounded(rect.size, radius, color, scale),
                Mark::Glyph { glyph, .. } => _ = self.paint.glyph(glyph, scale),
                Mark::Solid { .. } => {}
            }
        }
        self.paint.hold_end();
        !self.osk.baked.waiting.is_empty()
    }
}

/// How many labels and keys are rasterized at a time: about a millisecond on the device.
pub(super) const RASTER_STEP: usize = 8;

/// A soft shadow this many pixels tall above the keyboard.
pub(super) const SHADOW_PX: i32 = 8;

pub(super) type PictureKey = (Size<i32, Logical>, f64, Vec<Mark>);

impl crate::bake::Picture for PictureKey {
    const KIND: &'static str = "keyboard";
}

/// The keyboard's pictures, each drawn once for what it shows, its size and scale.
#[derive(Default)]
pub struct OskBaked {
    labels: Textures<PictureKey>,
    keys: Textures<PictureKey>,
    /// How many times one of them has been drawn anew.
    pub bakes: u64,
    /// The size and scale of the labels held for them.
    held: Option<(Size<i32, Logical>, f64)>,
    /// The size and scale every layer's labels and keys are being rasterized for, and those
    /// still to go.
    prepared: Option<(Size<i32, Logical>, f64)>,
    waiting: Vec<Mark>,
    /// To be drawn while still down once `waiting` is done.
    ahead: bool,
    /// What the textures were last drawn from, cheaply told: the same again needs no picture.
    quick: Option<u64>,
}

impl OskBaked {
    /// Every layer's labels and keys are rasterized for the display it comes up on.
    pub fn prepared(&self) -> bool {
        self.prepared.is_some() && self.waiting.is_empty()
    }

    /// What it drew shows text of another size now: drawn anew.
    pub fn forget(&mut self) {
        self.labels = Textures::default();
        self.keys = Textures::default();
        self.held = None;
        self.prepared = None;
    }
}

/// How `Subline::osk_picture` draws the keys it is given.
pub(super) struct Looks<'a> {
    panel: Size<i32, Logical>,
    /// The keys' place on the panel.
    area: Rectangle<i32, Logical>,
    /// The short ways on long presses are shown in the keys' corners.
    hints: bool,
    skin: Option<&'a Skin>,
    /// The panel is filled, no shader doing it.
    fill: bool,
    /// The language key does something where only keys go.
    layouts: bool,
}

impl Looks<'_> {
    fn size(&self) -> (f64, f64) {
        (self.area.size.w as f64, self.area.size.h as f64)
    }
}

pub(super) struct Picture {
    labels: Vec<Mark>,
    keys: Vec<Mark>,
}

pub(super) fn latch(board: &Board, action: &Action) -> Latch {
    match action {
        Action::Mod(m) => board.mods.get(*m),
        Action::Symbols if board.locked == Some(Layer::Symbols) => Latch::Locked,
        Action::Symbols | Action::Function if board.hold.map(|h| h.0) == Some(layer_of(action)) => {
            Latch::Latched
        }
        Action::Shift => board.shift_latch(),
        _ => Latch::Off,
    }
}

/// A key's label and corner hints, as sizes before the text scale.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct LabelFonts {
    label: f32,
    hint: f32,
}

/// How wide `text` is drawn, in em.
fn em(paint: &mut crate::text::Paint, text: &str) -> f32 {
    const AT: f32 = 100.0;
    paint.width(text, AT) as f32 / (AT * paint.text_scale())
}

/// The size a label over the keys is set at: `font`, or as much as fits in `room`.
fn big_font(
    paint: &mut crate::text::Paint,
    text: &str,
    font: f32,
    room: Rectangle<i32, Logical>,
) -> f32 {
    let wide = em(paint, text) * paint.text_scale();
    font.min((room.size.w as f32 / wide.max(0.1)).floor())
        .max(MIN_FONT)
}

/// The sizes `text` is set at on a key `w` wide in a row `row_h` tall, at text scale `scale`:
/// the text grows with the scale only as far as it stays inside the key, clear of the corner
/// hints, a row's 0.16 in from the sides. `wide` and `hint_em` are how wide the text and the wider
/// hint are, in em.
pub(super) fn label_fonts(
    text: &str,
    wide: f32,
    (w, row_h): (f32, f32),
    hint_em: Option<f32>,
    scale: f32,
) -> LabelFonts {
    // A mark on its dotted circle is one character.
    let n = text.chars().filter(|&c| !is_mark(c)).count();
    let base = match text.chars().next() {
        _ if n > 1 => WORD_FONT,
        Some(c) if GLYPHS.contains(c) => GLYPH_FONT,
        _ => FONT,
    };
    let hint = (HINT_FONT * scale).min(row_h * 0.26);
    let room = match hint_em {
        Some(em) => w - 2.0 * (row_h * 0.16 + hint * em / 2.0 + 2.0),
        None => 0.85 * w,
    };
    let label = (base * scale)
        .min(room / wide.max(0.6))
        .min(row_h * 0.6)
        .max(MIN_FONT);
    LabelFonts {
        label: (label / scale).floor().max(1.0),
        hint: hint / scale,
    }
}

/// `marks` (front first) as elements; the solid ones take `buffers` from the `solids`th on.
pub(super) fn draw_marks<R>(
    paint: &mut crate::text::Paint,
    buffers: &mut crate::draw::Solids,
    renderer: &mut R,
    scale: f64,
    marks: &[Mark],
    elements: &mut Vec<ShellElement<R>>,
    solids: &mut usize,
) where
    R: crate::bake::Bake,
{
    for mark in marks {
        match mark {
            Mark::Text {
                text,
                font,
                color,
                center,
                alpha,
            } => {
                let label = paint.label(text, *font, *color, scale);
                let loc = Point::from((
                    (center.x - label.size.w as f64 / 2.0).round() as i32,
                    (center.y - label.size.h as f64 / 2.0).round() as i32,
                ));
                elements.extend(label.shell(renderer, loc, scale, *alpha));
            }
            Mark::Shape {
                rect,
                radius,
                color,
                alpha,
            } => {
                let shape = paint.rounded(rect.size, *radius, *color, scale);
                elements.extend(shape.shell(renderer, rect.loc, scale, *alpha));
            }
            Mark::Glyph {
                glyph,
                center,
                alpha,
            } => {
                let label = paint.glyph(*glyph, scale);
                let loc = Point::from((
                    (center.x - label.size.w as f64 / 2.0).round() as i32,
                    (center.y - label.size.h as f64 / 2.0).round() as i32,
                ));
                elements.extend(label.shell(renderer, loc, scale, *alpha));
            }
            Mark::Solid { rect, color, alpha } => {
                elements.push(ShellElement::Solid(
                    buffers.nth(*solids, *rect, *color, scale, *alpha),
                ));
                *solids += 1;
            }
        }
    }
}

pub(super) const GLYPHS: &str = "⌫⏎⇧⬆⇪←→↑↓";

#[derive(Debug, Clone, PartialEq)]
pub(super) enum Mark {
    Text {
        text: String,
        font: f32,
        color: [u8; 4],
        center: Point<f64, Logical>,
        alpha: f32,
    },
    Shape {
        rect: Rectangle<i32, Logical>,
        radius: i32,
        color: [u8; 4],
        alpha: f32,
    },
    Glyph {
        glyph: Glyph,
        center: Point<f64, Logical>,
        alpha: f32,
    },
    Solid {
        rect: Rectangle<i32, Logical>,
        color: [f32; 4],
        alpha: f32,
    },
}

pub(super) fn center(r: Rectangle<i32, Logical>) -> Point<f64, Logical> {
    (
        r.loc.x as f64 + r.size.w as f64 / 2.0,
        r.loc.y as f64 + r.size.h as f64 / 2.0,
    )
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_stay_inside_their_keys_and_clear_of_the_hints() {
        // A letter key of the 952 px portrait keyboard, 50 px rows.
        let (w, row_h) = (57.0, 50.0);
        assert_eq!(
            label_fonts("ㅂ", 1.0, (w, row_h), Some(1.0), 1.0),
            LabelFonts {
                label: FONT,
                hint: HINT_FONT
            },
            "size 1 as it was"
        );
        assert_eq!(
            label_fonts("Super", 2.8, (w, row_h), None, 1.0).label,
            WORD_FONT
        );
        for scale in [0.8, 1.0, 1.25, 1.5, 1.6] {
            for (text, wide, hint_em) in [
                ("ㅂ", 1.0, Some(1.0)),
                ("q", 0.6, Some(1.0)),
                ("щ", 1.1, Some(1.6)),
                ("Super", 2.8, None),
                ("PgUp", 2.5, None),
                ("⌫", 1.0, None),
            ] {
                let f = label_fonts(text, wide, (w, row_h), hint_em, scale);
                let (label, hint) = (f.label * scale, f.hint * scale);
                let half = wide * label / 2.0;
                let inside =
                    hint_em.map_or(w / 2.0, |em| w / 2.0 - (row_h * 0.16 + hint * em / 2.0));
                assert!(half <= inside, "{text} at {scale}: {half} past {inside}");
                assert!(
                    label <= row_h * 0.6 + 0.01,
                    "{text} at {scale}: taller than its row allows"
                );
            }
        }
        assert!(
            label_fonts("ㅂ", 1.0, (12.0, 20.0), Some(1.0), 1.6).label >= 1.0,
            "a key too narrow for its hints still has a size"
        );
    }
}
