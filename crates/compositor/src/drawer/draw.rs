//! A display's drawers: the bar with the window's title and its buttons, the window under it
//! cut to the drawer (its popups go past it), its dialogs in its middle, all on a ground the
//! window may not fill.

use std::hash::{Hash, Hasher};

use smithay::{
    backend::renderer::element::solid::SolidColorBuffer,
    utils::{Logical, Point, Rectangle, Scale, Size},
};
use subline_i18n::tr;

use super::DrawerButton;
use crate::{
    look::pal,
    render::ShellElement,
    state::Subline,
    surfaces::Here,
    text::Label,
    theme::{FONT_LABEL, RADIUS_SMALL},
};

/// A button's picture, in a box of 24.
fn glyph(button: DrawerButton, maximized: bool, color: [u8; 4]) -> String {
    let stroke = format!(
        "stroke='#{:02x}{:02x}{:02x}' stroke-width='2' fill='none' stroke-linecap='round' stroke-linejoin='round'",
        color[0], color[1], color[2]
    );
    let body = match (button, maximized) {
        (DrawerButton::TakeOut, _) => "<rect x='4' y='5' width='16' height='14' rx='2'/><path d='M12 5v14'/>".to_owned(),
        (DrawerButton::Maximize, false) => "<rect x='5' y='5' width='14' height='14' rx='2'/>".to_owned(),
        (DrawerButton::Maximize, true) => "<rect x='5' y='9' width='10' height='10' rx='2'/><path d='M9 9V7a2 2 0 0 1 2-2h6a2 2 0 0 1 2 2v6a2 2 0 0 1-2 2h-2'/>".to_owned(),
        (DrawerButton::Hide, _) => "<path d='M6 12h12'/>".to_owned(),
        (DrawerButton::Close, _) => "<path d='M7 7l10 10M17 7L7 17'/>".to_owned(),
    };
    format!(
        "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24'><g {stroke}>{body}</g></svg>"
    )
}

impl Subline {
    pub fn drawers_elements<R>(
        &mut self,
        here: &Here,
        renderer: &mut R,
        scale: f64,
    ) -> Vec<ShellElement<R>>
    where
        R: crate::bake::Bake,
    {
        let now = here.frame;
        let mut order: Vec<usize> = (0..self.drawers.slots.len())
            .filter(|&i| {
                self.drawers.slots[i].output.as_ref() == Some(&here.output)
                    && self.drawers.slots[i].showing(now)
            })
            .collect();
        order.sort_by_key(|&i| !self.drawers.slots[i].out());
        let mut elements = Vec::new();
        for i in order {
            let Some((rect, body)) = self.drawer_drawn_in_space(i, now) else {
                continue;
            };
            let (window, maximized, keys) = {
                let slot = &self.drawers.slots[i];
                (
                    slot.window.clone(),
                    slot.maximized,
                    slot.window.is_some() && self.drawers.keys == slot.window,
                )
            };
            let p = pal();
            let bar = Rectangle::new(rect.loc, (rect.size.w, body.loc.y - rect.loc.y).into());
            let pressed = self.drawer_pressed(i);
            let side = (here.mm(3.6).round() as i32).max(8);
            let buttons = self.drawer_buttons(&here.output, rect);
            for (button, at) in &buttons {
                let (button, at) = (*button, *at);
                let color = match button {
                    DrawerButton::TakeOut if window.is_none() => p.faint,
                    DrawerButton::Close => p.muted,
                    _ => p.white,
                };
                let mut h = std::collections::hash_map::DefaultHasher::new();
                (
                    "drawer-button",
                    button.name(),
                    maximized,
                    color,
                    side,
                    crate::look::generation(),
                )
                    .hash(&mut h);
                let size: Size<i32, Logical> = (side, side).into();
                let label = self.paint.figure(h.finish(), scale, || {
                    Label::from_svg(&glyph(button, maximized, color), size, scale)
                });
                let loc = label.centered_in(at);
                elements.extend(label.shell(renderer, loc, scale, 1.0));
                if pressed == Some(button) {
                    let hit = Rectangle::new(
                        (at.loc.x, at.loc.y + 2).into(),
                        (at.size.w, (at.size.h - 4).max(1)).into(),
                    );
                    elements.extend(
                        self.paint
                            .rounded(hit.size, RADIUS_SMALL.min(hit.size.h / 2), p.track, scale)
                            .shell(renderer, hit.loc, scale, 1.0),
                    );
                }
            }
            let pad = here.mm(2.5).round() as i32;
            let rect_of = |b: DrawerButton| buttons.iter().find(|(k, _)| *k == b).map(|(_, r)| *r);
            let start =
                rect_of(DrawerButton::Close).map_or(bar.loc.x + pad, |r| r.loc.x + r.size.w);
            let room = rect_of(DrawerButton::TakeOut).map_or(bar.loc.x + bar.size.w, |r| r.loc.x)
                - start
                - pad;
            let title = match &window {
                Some(window) => crate::ipc::ipc_window(window)
                    .title
                    .filter(|t| !t.is_empty())
                    .or(crate::ipc::ipc_window(window).app_id)
                    .unwrap_or_default(),
                None => tr!("drawer-empty-title"),
            };
            if room > 0 && !title.is_empty() {
                let fitted = self.paint.fit(&title, FONT_LABEL, room);
                let label = self.paint.label(
                    &fitted,
                    FONT_LABEL,
                    if keys || window.is_none() {
                        p.white
                    } else {
                        p.muted
                    },
                    scale,
                );
                let loc = Point::from((start, bar.loc.y + (bar.size.h - label.size.h) / 2));
                elements.extend(label.shell(renderer, loc, scale, 1.0));
            }
            let s = Scale::from(scale);
            match &window {
                Some(window) => {
                    for dialog in self.drawer_dialogs(i) {
                        let Some(origin) = self.surface_origin(&dialog) else {
                            continue;
                        };
                        let origin = origin.to_physical_precise_round(s);
                        elements.extend(
                            crate::render::window_elements(
                                renderer, &dialog, origin, s, 1.0, 1.0, false, None,
                            )
                            .together(),
                        );
                    }
                    if !window.geometry().is_empty()
                        && let Some(origin) = self.surface_origin(window)
                    {
                        let origin = origin.to_physical_precise_round(s);
                        if self.input_popup_window().as_ref() == Some(window) {
                            elements.extend(
                                self.input_method
                                    .popup_elements(renderer, origin, s, 1.0, 1.0),
                            );
                        }
                        elements.extend(
                            crate::render::window_elements(
                                renderer,
                                window,
                                origin,
                                s,
                                1.0,
                                1.0,
                                false,
                                Some(body.to_f64()),
                            )
                            .together(),
                        );
                    }
                }
                None if !self.drawer_pending(i, now) => {
                    let mut baked = std::mem::take(&mut self.drawers.slots[i].home);
                    elements.extend(
                        self.home_drawer_elements(here, i, body, &mut baked, renderer, scale),
                    );
                    self.drawers.slots[i].home = baked;
                }
                None => {
                    let hint = tr!("drawer-opening");
                    let fitted = self.paint.fit(&hint, FONT_LABEL, body.size.w - 2 * pad);
                    let label = self.paint.label(&fitted, FONT_LABEL, p.muted, scale);
                    let loc = label.centered_in(body);
                    elements.extend(label.shell(renderer, loc, scale, 1.0));
                }
            }
            let ground = self.drawers.slots[i]
                .ground
                .get_or_insert_with(|| SolidColorBuffer::new((1, 1), [0.0; 4]));
            let color = [
                p.panel_bg[0] as f32 / 255.0,
                p.panel_bg[1] as f32 / 255.0,
                p.panel_bg[2] as f32 / 255.0,
                1.0,
            ];
            elements.push(ShellElement::Solid(crate::draw::solid(
                ground, rect, color, scale, 1.0,
            )));
        }
        elements
    }
}
