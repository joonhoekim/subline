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
        let keys = self.osk_keys(form, rect);
        let show_preview = self.settings.flag("keyboard.preview");
        let origin = rect.loc.to_f64();
        let geometry = Geometry::of(rect.size, rows(&keys), self.osk_skin());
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
            } else if show_preview && !t.done && matches!(key.action, Action::Char(_)) {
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
        for popup in popups {
            let (r, picked) = (popup.rect, popup.picked);
            let n = popup.cells.len();
            let mut texts = Vec::new();
            let mut shapes = Vec::new();
            for (i, alt) in popup.cells.iter().enumerate() {
                let cell = on_screen(popup_cell_rect(r, n, i));
                let inner = Rectangle::new(
                    cell.loc + Point::from((3, 3)),
                    cell.size - Size::from((6, 6)),
                );
                if picked == Some(i) {
                    shapes.push(Mark::Shape {
                        rect: inner,
                        radius,
                        color: role(Role::OskPreviewPicked),
                        alpha: 1.0,
                    });
                }
                let color = if picked == Some(i) {
                    role(Role::OskPreviewText)
                } else {
                    pal().white
                };
                texts.push(Mark::Text {
                    text: alt.label.clone(),
                    font: PREVIEW_FONT * 0.85,
                    color,
                    center: center(cell),
                    alpha: 1.0,
                });
            }
            front.extend(texts);
            front.extend(shapes);
            callout(&mut front, on_screen(r), role(Role::OskPreview), 1.0);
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
                text: label,
                font: PREVIEW_FONT,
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
                let press = if latch(board, key.action) == Latch::Off {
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

        let panel = self.osk_panel(rect);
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
        let shading = self.osk_shading(renderer, &keys, origin, panel);
        let fill = shading.as_ref().and_then(|s| s.background);
        self.osk_bake(renderer, form, rect.size, panel.size, scale, fill.is_none());
        let mut shown = [&mut self.osk.baked.labels, &mut self.osk.baked.keys]
            .map(|textures| {
                R::kept(textures)
                    .as_mut()
                    .map(|b| b.element(0, panel.loc, panel.size, scale, 1.0))
            })
            .into_iter();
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
        elements.extend(through(shown.next().flatten(), 1.0));
        draw_marks(
            &mut self.paint,
            &mut self.osk.solids,
            renderer,
            scale,
            &presses,
            &mut elements,
            &mut solids,
        );
        elements.extend(through(shown.next().flatten(), 0.0));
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
        let dark = self.lock.locked();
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
                dark,
                panel_fill,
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
        let skin = self.osk.skin.as_ref().filter(|_| !dark);
        let picture = Self::osk_picture(
            &mut self.paint,
            &self.osk.arrangement,
            &self.osk.board,
            form,
            size,
            panel,
            hints,
            dark,
            skin,
            panel_fill,
        );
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
    /// `dark`: the lock's keyboard, black keys and a white Enter.
    #[allow(clippy::too_many_arguments)]
    #[allow(clippy::too_many_arguments)]
    pub(super) fn osk_picture(
        paint: &mut crate::text::Paint,
        arrangement: &Arrangement,
        board: &Board,
        form: Form,
        size: Size<i32, Logical>,
        panel: Size<i32, Logical>,
        hints_on: bool,
        dark: bool,
        skin: Option<&Skin>,
        panel_fill: bool,
    ) -> Picture {
        let role = |r: Role| skinned(skin, r);
        let keys_drawn = skin.map(|s| s.keys).unwrap_or_default();
        let area = (size.w as f64, size.h as f64);
        let keys = layout(arrangement, form, board.shown_layer(), area);
        let hints = if hints_on {
            hints(arrangement, form, board.shown_layer(), area)
        } else {
            Vec::new()
        };
        let geometry = Geometry::of(size, rows(&keys), skin);
        let (row_h, radius) = (geometry.row_h, geometry.radius);
        let panel_color = if dark {
            [11, 11, 11, 255]
        } else {
            role(Role::OskPanel)
        };
        let origin = Point::default();
        let mut labels = Vec::new();
        let mut bodies = Vec::new();
        for key in &keys {
            let r = geometry.key_rect(origin, key.rect);
            let latch = latch(board, key.action);
            let color = match (key.action, latch) {
                (_, Latch::Latched) => role(Role::OskLatched),
                (_, Latch::Locked) => role(Role::OskLocked),
                (Action::Enter, _) if dark => DARK_ENTER,
                (Action::Char(_) | Action::Space, _) if dark => DARK_KEY,
                (Action::Char(_) | Action::Space, _) => role(Role::OskKey),
                _ if dark => DARK_SPECIAL,
                (Action::Enter, _) => role(Role::OskEnter),
                _ => role(Role::OskSpecial),
            };
            let ink = match key.action {
                Action::Enter if dark => DARK_PANEL_INK,
                _ if dark => pal().white,
                Action::Char(_) | Action::Space => role(Role::OskKeyText),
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
            match key.action {
                Action::Language => {
                    let side = (row_h * 0.36 * keys_drawn.text_scale.unwrap_or(1.0))
                        .round()
                        .clamp(12.0, 40.0) as u8;
                    let alpha = if board.latin_only { 0.35 } else { 1.0 };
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
                    let name = match (board.hangul, board.latin_only) {
                        (true, true) => tr!("osk-latin-only"),
                        (true, false) => "한국어".into(),
                        (false, _) => "English".into(),
                    };
                    let dim = if dark {
                        pal().faint_cool
                    } else {
                        role(Role::OskLanguageDim)
                    };
                    labels.push(Mark::Text {
                        text: name,
                        font: FONT_SMALL,
                        color: dim,
                        center: c,
                        alpha: 1.0,
                    });
                }
                _ if !key.label.is_empty() => {
                    let text = match (key.action, latch) {
                        (Action::Shift, Latch::Latched) => "⬆",
                        (Action::Shift, Latch::Locked) => "⇪",
                        _ => key.label.as_str(),
                    };
                    let hint = hints.iter().find(|(h, _, _)| *h == key.rect);
                    let fonts = label_fonts(
                        text,
                        r.size.w as f32,
                        row_h as f32,
                        hint.is_some(),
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
                    let faint = if dark {
                        pal().faint_cool
                    } else {
                        role(Role::OskHint)
                    };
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
        if panel_fill {
            bodies.push(Mark::Solid {
                rect: Rectangle::from_size(panel),
                color: if dark {
                    DARK_PANEL
                } else {
                    role(Role::OskPanel).map(|c| c as f32 / 255.0)
                },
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
        for hangul in [self.osk.board.hangul, !self.osk.board.hangul] {
            let mut board = Board {
                hold: None,
                ..self.osk.board.clone()
            };
            board.set_hangul(hangul);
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
        for board in &boards {
            let picture = Self::osk_picture(
                &mut self.paint,
                &self.osk.arrangement,
                board,
                form,
                rect.size,
                panel,
                hints,
                false,
                self.osk.skin.as_ref(),
                true,
            );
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

pub(super) struct Picture {
    labels: Vec<Mark>,
    keys: Vec<Mark>,
}

pub(super) fn latch(board: &Board, action: Action) -> Latch {
    match action {
        Action::Mod(m) => board.mods.get(m),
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

/// How wide a character is, in em: a Hangul syllable or jamo is square, most else about 0.6.
pub(super) fn em(c: char) -> f32 {
    if c.is_ascii() { 0.6 } else { 1.0 }
}

/// The sizes `text` is set at on a key `w` wide in a row `row_h` tall, at text scale `scale`:
/// the text grows with the scale only as far as it stays inside the key, clear of the corner
/// hints (one character each, a row's 0.16 in from the sides).
pub(super) fn label_fonts(text: &str, w: f32, row_h: f32, hinted: bool, scale: f32) -> LabelFonts {
    let n = text.chars().count();
    let base = match text.chars().next() {
        _ if n > 1 => WORD_FONT,
        Some(c) if GLYPHS.contains(c) => GLYPH_FONT,
        _ => FONT,
    };
    let hint = (HINT_FONT * scale).min(row_h * 0.26);
    let room = if hinted {
        w - 2.0 * (row_h * 0.16 + hint / 2.0 + 2.0)
    } else {
        0.85 * w
    };
    let wide: f32 = text.chars().map(em).sum();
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
            label_fonts("ㅂ", w, row_h, true, 1.0),
            LabelFonts {
                label: FONT,
                hint: HINT_FONT
            },
            "size 1 as it was"
        );
        assert_eq!(label_fonts("Super", w, row_h, false, 1.0).label, WORD_FONT);
        for scale in [0.8, 1.0, 1.25, 1.5, 1.6] {
            for (text, hinted) in [
                ("ㅂ", true),
                ("q", true),
                ("Super", false),
                ("PgUp", false),
                ("⌫", false),
            ] {
                let f = label_fonts(text, w, row_h, hinted, scale);
                let (label, hint) = (f.label * scale, f.hint * scale);
                let half = text.chars().map(em).sum::<f32>() * label / 2.0;
                let inside = if hinted {
                    w / 2.0 - (row_h * 0.16 + hint / 2.0)
                } else {
                    w / 2.0
                };
                assert!(half <= inside, "{text} at {scale}: {half} past {inside}");
                assert!(
                    label <= row_h * 0.6 + 0.01,
                    "{text} at {scale}: taller than its row allows"
                );
            }
        }
        assert!(
            label_fonts("ㅂ", 12.0, 20.0, true, 1.6).label >= 1.0,
            "a key too narrow for its hints still has a size"
        );
    }
}
