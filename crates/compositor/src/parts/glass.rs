//! A panel's backdrop as glass where the look's panels are: a slot for the GPU to fill, in front of
//! the plain fill drawn where it cannot.

use smithay::utils::{Logical, Rectangle};

use crate::{glass::GlassSlot, look::current, render::ShellElement};

/// `fill` (the panel's plain backdrop, `rect` with corners `radius` in `tint`) as glass where the
/// look's panels are, or as it is.
pub fn glassed<R>(
    rect: Rectangle<i32, Logical>,
    radius: i32,
    tint: [u8; 4],
    scale: f64,
    alpha: f32,
    fill: Vec<ShellElement<R>>,
) -> Vec<ShellElement<R>>
where
    R: crate::bake::Bake,
{
    let Some(glass) = current().glass else {
        return fill;
    };
    let mut elements = Vec::with_capacity(fill.len() + 1);
    elements.push(ShellElement::Glass(GlassSlot::new(
        rect,
        radius,
        tint,
        alpha,
        fill.len(),
        glass,
        scale,
    )));
    elements.extend(fill);
    elements
}
