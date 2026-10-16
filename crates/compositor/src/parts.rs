//! The parts surfaces share, drawn the way the look in use says: dot-matrix or seven-segment
//! numerals, rows of dots, cards filled or outlined, meters and toggles.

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

/// Whether big numbers are drawn as figures (dots or segments) rather than in the shell's font.
pub fn figured() -> bool {
    parts().numbers != Numbers::Shell
}

/// The size of `text` in the look's numerals `pitch` apart: as tall as seven pitches.
pub fn numeral_size(text: &str, pitch: f64) -> Size<i32, Logical> {
    let text = text.to_uppercase();
    match parts().numbers {
        Numbers::Segment => figure::segment_size(&text, pitch),
        _ => figure::numeral_size(&text, pitch),
    }
}

/// `text` in the look's numerals, its top left at `at`; segments show their dark bars in the
/// look's unlit colour.
#[allow(clippy::too_many_arguments)]
pub fn numeral<R>(paint: &mut Paint, renderer: &mut R, text: &str, pitch: f64, color: [u8; 4], at: Point<i32, Logical>, scale: f64, alpha: f32) -> Option<ShellElement<R>>
where
    R: Renderer + ImportAll + ImportMem,
    R::TextureId: Clone + Send + 'static,
{
    let text = text.to_uppercase();
    let label = match parts().numbers {
        Numbers::Segment => {
            let ghost = Some(pal().unlit);
            paint.figure(figure::segment_key(&text, pitch, color, ghost), scale, || figure::segment(&text, pitch, color, ghost, scale))
        }
        _ => paint.figure(figure::numeral_key(&text, pitch, color), scale, || figure::numeral(&text, pitch, color, scale)),
    };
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
    (Rectangle::new(rect.loc + Point::from((e, e)), rect.size - Size::from((2 * e, 2 * e))), (radius - e).max(0))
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
    let radius = self::radius(radius).min(rect.size.h / 2).min(rect.size.w / 2);
    let mut elements = Vec::new();
    if outlined() && rect.size.w > 2 * self::edge() && rect.size.h > 2 * self::edge() {
        let (inner, r) = inside(rect, radius);
        elements.extend(paint.rounded(inner.size, r, fill, scale).shell(renderer, inner.loc, scale, alpha));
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
