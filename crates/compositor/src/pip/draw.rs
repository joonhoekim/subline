//! A display's picture in picture windows, front first, each scaled to the size it is drawn
//! at; one put away shows a handle on the part left in sight.

use smithay::{
    backend::renderer::element::{
        AsRenderElements, surface::WaylandSurfaceRenderElement, utils::RescaleRenderElement,
    },
    utils::{Logical, Point, Rectangle, Scale},
};

use super::Side;
use crate::look::{Role, role};
use crate::{render::ShellElement, state::Subline, surfaces::Here};

impl Subline {
    pub fn pip_elements<R>(
        &mut self,
        here: &Here,
        renderer: &mut R,
        scale: f64,
    ) -> Vec<ShellElement<R>>
    where
        R: crate::bake::Bake,
    {
        let alpha = self.pip_alpha(&here.output);
        if alpha <= 0.0 || self.pip.entries.is_empty() {
            return Vec::new();
        }
        let now = here.frame;
        let view = here.viewport;
        let mm = here.mm(1.0);
        let drawn: Vec<_> = self
            .pip
            .entries
            .iter()
            .rev()
            .filter(|e| e.output == here.output)
            .filter_map(|e| {
                Some((
                    e.window.clone(),
                    e.stashed,
                    self.pip_drawn_in_space(e, now)?,
                ))
            })
            .collect();
        let mut elements = Vec::new();
        for (window, stashed, rect) in drawn {
            let geo = window.geometry();
            if geo.is_empty() {
                continue;
            }
            if let Some(side) = stashed {
                let tab = self.pip_bounds(&here.output).map_or(0.0, |b| b.tab);
                let (w, h) = (
                    (1.5 * mm).round().max(3.0) as i32,
                    (rect.size.h * 0.4).clamp(8.0 * mm, 16.0 * mm).round() as i32,
                );
                let middle = match side {
                    Side::Left => view.loc.x as f64 + tab / 2.0,
                    Side::Right => (view.loc.x + view.size.w) as f64 - tab / 2.0,
                };
                let at = Point::<i32, Logical>::from((
                    (middle - w as f64 / 2.0).round() as i32,
                    (rect.loc.y + (rect.size.h - h as f64) / 2.0).round() as i32,
                ));
                let handle = Rectangle::new(at, (w, h).into());
                elements.extend(
                    self.paint
                        .rounded(handle.size, w / 2, role(Role::WindowsPipHandle), scale)
                        .shell(renderer, handle.loc, scale, alpha),
                );
            }
            let s = Scale::from((
                rect.size.w / geo.size.w as f64,
                rect.size.h / geo.size.h as f64,
            ));
            let origin: Point<f64, Logical> =
                rect.loc - Point::from((geo.loc.x as f64 * s.x, geo.loc.y as f64 * s.y));
            let origin = origin.to_physical_precise_round(Scale::from(scale));
            for element in window.render_elements::<WaylandSurfaceRenderElement<R>>(
                renderer,
                origin,
                Scale::from(scale),
                alpha,
            ) {
                elements.push(ShellElement::Window(RescaleRenderElement::from_element(
                    element, origin, s,
                )));
            }
        }
        elements
    }
}
