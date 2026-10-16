//! The parts surfaces share, drawn the way the look in use says: dot-matrix numerals, rows of
//! dots, cards filled or outlined, meters and toggles.

use smithay::{
    backend::renderer::{ImportAll, ImportMem, Renderer},
    utils::{Logical, Point, Rectangle, Size},
};

use crate::{
    look::{Card, Meter, Numbers, Toggle, pal, parts},
    panel::monitor::figure,
    render::ShellElement,
    text::Paint,
};

pub use figure::numeral_size;

/// Whether big numbers are drawn in dots.
pub fn dotted() -> bool {
    parts().numbers == Numbers::Dots
}

/// `text` in dot numerals, its top left at `at`.
#[allow(clippy::too_many_arguments)]
pub fn numeral<R>(paint: &mut Paint, renderer: &mut R, text: &str, pitch: f64, color: [u8; 4], at: Point<i32, Logical>, scale: f64, alpha: f32) -> Option<ShellElement<R>>
where
    R: Renderer + ImportAll + ImportMem,
    R::TextureId: Clone + Send + 'static,
{
    let text = text.to_uppercase();
    let label = paint.figure(figure::numeral_key(&text, pitch, color), scale, || figure::numeral(&text, pitch, color, scale));
    label.shell(renderer, at, scale, alpha)
}

/// A row of round dots across `rect`, one colour each.
pub fn dots<R>(paint: &mut Paint, renderer: &mut R, rect: Rectangle<i32, Logical>, colors: &[[u8; 4]], scale: f64, alpha: f32) -> Option<ShellElement<R>>
where
    R: Renderer + ImportAll + ImportMem,
    R::TextureId: Clone + Send + 'static,
{
    let label = paint.figure(figure::dots_key(rect.size, colors), scale, || figure::dots(rect.size, colors, scale));
    label.shell(renderer, rect.loc, scale, alpha)
}

/// `n` dots lit up to `fraction`, as a meter shows it.
pub fn lit(n: usize, fraction: f64) -> Vec<[u8; 4]> {
    let p = pal();
    let on = (fraction.clamp(0.0, 1.0) * n as f64).round() as usize;
    (0..n).map(|i| if i < on { p.lit } else { p.unlit }).collect()
}

/// How many dots a meter `w` wide has, each `pitch` apart.
pub fn count(w: i32, pitch: i32) -> usize {
    (w / pitch.max(1)).max(1) as usize
}

pub fn meter_dots() -> bool {
    parts().meter == Meter::Dots
}

pub fn toggle_dot() -> bool {
    parts().toggle == Toggle::Dot
}

pub fn outlined() -> bool {
    parts().card == Card::Outline
}

/// A card: `fill`, outlined with the look's edge where cards are outlined. Front first.
#[allow(clippy::too_many_arguments)]
pub fn card<R>(paint: &mut Paint, renderer: &mut R, rect: Rectangle<i32, Logical>, radius: i32, fill: [u8; 4], scale: f64, alpha: f32) -> Vec<ShellElement<R>>
where
    R: Renderer + ImportAll + ImportMem,
    R::TextureId: Clone + Send + 'static,
{
    edged(paint, renderer, rect, radius, fill, pal().edge, scale, alpha)
}

/// A card outlined in `edge` where cards are outlined.
#[allow(clippy::too_many_arguments)]
pub fn edged<R>(paint: &mut Paint, renderer: &mut R, rect: Rectangle<i32, Logical>, radius: i32, fill: [u8; 4], edge: [u8; 4], scale: f64, alpha: f32) -> Vec<ShellElement<R>>
where
    R: Renderer + ImportAll + ImportMem,
    R::TextureId: Clone + Send + 'static,
{
    let radius = radius.min(rect.size.h / 2).min(rect.size.w / 2);
    let mut elements = Vec::new();
    if outlined() && rect.size.w > 2 && rect.size.h > 2 {
        let inner = Rectangle::new(rect.loc + Point::from((1, 1)), rect.size - Size::from((2, 2)));
        elements.extend(paint.rounded(inner.size, (radius - 1).max(0), fill, scale).shell(renderer, inner.loc, scale, alpha));
        elements.extend(paint.rounded(rect.size, radius, edge, scale).shell(renderer, rect.loc, scale, alpha));
    } else {
        elements.extend(paint.rounded(rect.size, radius, fill, scale).shell(renderer, rect.loc, scale, alpha));
    }
    elements
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_meter_lights_its_share() {
        let p = pal();
        assert_eq!(lit(4, 0.5), [p.lit, p.lit, p.unlit, p.unlit]);
        assert_eq!(lit(3, 2.0).len(), 3);
        assert_eq!((count(100, 10), count(5, 10)), (10, 1));
    }
}
