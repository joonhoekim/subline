//! Cards: filled, or outlined in the look's edge; their corners round or square.

use smithay::utils::{Logical, Point, Rectangle, Size};

use crate::{
    look::{Card, pal, parts},
    render::ShellElement,
    text::Paint,
};

/// Whether `fill` lets what is under it show: its outline is drawn alone, not under it.
pub fn see_through(fill: [u8; 4]) -> bool {
    fill[3] < 255
}

pub fn outlined() -> bool {
    parts().card == Card::Outline
}

/// How wide an outline is.
pub fn edge() -> i32 {
    parts().edge
}

/// A card's, panel's or button's corner radius: `r` where the look's corners are round.
pub fn radius(r: i32) -> i32 {
    parts().radius(r)
}

/// `rect` in by the edge's width, and the radius inside it.
pub fn inside(rect: Rectangle<i32, Logical>, radius: i32) -> (Rectangle<i32, Logical>, i32) {
    let e = edge();
    (
        Rectangle::new(
            rect.loc + Point::from((e, e)),
            rect.size - Size::from((2 * e, 2 * e)),
        ),
        (radius - e).max(0),
    )
}

/// A card: `fill`, outlined with the look's edge where cards are outlined. Front first.
#[allow(clippy::too_many_arguments)]
pub fn card<R>(
    paint: &mut Paint,
    renderer: &mut R,
    rect: Rectangle<i32, Logical>,
    radius: i32,
    fill: [u8; 4],
    scale: f64,
    alpha: f32,
) -> Vec<ShellElement<R>>
where
    R: crate::bake::Bake,
{
    edged(
        paint,
        renderer,
        rect,
        radius,
        fill,
        pal().edge,
        scale,
        alpha,
    )
}

/// A card outlined in `edge` where cards are outlined.
#[allow(clippy::too_many_arguments)]
pub fn edged<R>(
    paint: &mut Paint,
    renderer: &mut R,
    rect: Rectangle<i32, Logical>,
    radius: i32,
    fill: [u8; 4],
    edge: [u8; 4],
    scale: f64,
    alpha: f32,
) -> Vec<ShellElement<R>>
where
    R: crate::bake::Bake,
{
    let radius = self::radius(radius)
        .min(rect.size.h / 2)
        .min(rect.size.w / 2);
    let mut elements = Vec::new();
    if outlined() && rect.size.w > 2 * self::edge() && rect.size.h > 2 * self::edge() {
        let (inner, r) = inside(rect, radius);
        elements.extend(
            paint
                .rounded(inner.size, r, fill, scale)
                .shell(renderer, inner.loc, scale, alpha),
        );
        if see_through(fill) {
            elements.extend(
                paint
                    .ring(rect.size, radius, self::edge(), edge, scale)
                    .shell(renderer, rect.loc, scale, alpha),
            );
        } else {
            elements.extend(
                paint
                    .rounded(rect.size, radius, edge, scale)
                    .shell(renderer, rect.loc, scale, alpha),
            );
        }
    } else {
        elements.extend(
            paint
                .rounded(rect.size, radius, fill, scale)
                .shell(renderer, rect.loc, scale, alpha),
        );
    }
    elements
}
