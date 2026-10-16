//! Meters: a bar, or a row of dots lit as far as the value.

use smithay::{
    backend::renderer::{ImportAll, ImportMem, Renderer},
    utils::{Logical, Rectangle},
};

use crate::{
    look::{Meter, pal, parts},
    render::ShellElement,
    text::Paint,
};

/// A row of round dots across `rect`, one colour each.
pub fn dots<R>(paint: &mut Paint, renderer: &mut R, rect: Rectangle<i32, Logical>, colors: &[[u8; 4]], scale: f64, alpha: f32) -> Option<ShellElement<R>>
where
    R: Renderer + ImportAll + ImportMem,
    R::TextureId: Clone + Send + 'static,
{
    let label = paint.figure(super::figures::dots_key(rect.size, colors), scale, || super::figures::dots(rect.size, colors, scale));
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
