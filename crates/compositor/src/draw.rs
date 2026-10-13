use smithay::{
    backend::renderer::{ImportAll, ImportMem, Renderer, element::utils::CropRenderElement},
    utils::{Logical, Physical, Rectangle},
};

use crate::render::ShellElement;

pub fn cropped<R>(elements: Vec<ShellElement<R>>, clip: Rectangle<i32, Physical>, scale: f64) -> Vec<ShellElement<R>>
where
    R: Renderer + ImportAll + ImportMem,
    R::TextureId: Clone + Send + 'static,
{
    elements
        .into_iter()
        .filter_map(|e| match e {
            ShellElement::Memory(m) => CropRenderElement::from_element(m, scale, clip).map(ShellElement::Cropped),
            other => Some(other),
        })
        .collect()
}

/// `rect`'s rounded shape filled from the left to `fraction` of its width: the whole shape cut
/// off, so its left end keeps the curve at any fraction.
#[allow(clippy::too_many_arguments)]
pub fn progress_fill<R>(
    paint: &mut crate::text::Paint,
    renderer: &mut R,
    rect: Rectangle<i32, Logical>,
    radius: i32,
    color: [u8; 4],
    fraction: f64,
    scale: f64,
    alpha: f32,
) -> Option<ShellElement<R>>
where
    R: Renderer + ImportAll + ImportMem,
    R::TextureId: Clone + Send + 'static,
{
    let w = (rect.size.w as f64 * fraction.clamp(0.0, 1.0)).round() as i32;
    if w <= 0 {
        return None;
    }
    let element = paint.rounded(rect.size, radius, color, scale).element(renderer, rect.loc, scale, alpha)?;
    let clip = Rectangle::<i32, Logical>::new(rect.loc, (w, rect.size.h).into()).to_physical_precise_round(scale);
    CropRenderElement::from_element(element, scale, clip).map(ShellElement::Cropped)
}

/// A sparkline as bars `step` apart, the newest at the right: each of `values` (0..=`max`) a bar
/// `bar` wide up from `rect`'s bottom, at least 1 px tall so a quiet stretch still shows; only as
/// many of the latest as fit.
pub fn spark_bars(values: &[f64], max: f64, rect: Rectangle<i32, Logical>, step: i32, bar: i32) -> Vec<Rectangle<i32, Logical>> {
    let fit = (rect.size.w / step.max(1)).max(0) as usize;
    let shown = &values[values.len().saturating_sub(fit)..];
    let right = rect.loc.x + rect.size.w;
    shown
        .iter()
        .rev()
        .enumerate()
        .map(|(k, v)| {
            let h = ((v / max).clamp(0.0, 1.0) * rect.size.h as f64).round().max(1.0) as i32;
            Rectangle::new((right - k as i32 * step - bar, rect.loc.y + rect.size.h - h).into(), (bar, h).into())
        })
        .collect()
}

pub fn spark<R>(paint: &mut crate::text::Paint, renderer: &mut R, bars: &[Rectangle<i32, Logical>], color: [u8; 4], scale: f64) -> Vec<ShellElement<R>>
where
    R: Renderer + ImportAll + ImportMem,
    R::TextureId: Clone + Send + 'static,
{
    bars.iter().filter_map(|r| paint.rounded(r.size, 0, color, scale).element(renderer, r.loc, scale, 1.0).map(ShellElement::Memory)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spark_bars_stand_on_the_bottom_newest_at_the_right() {
        let rect = Rectangle::new((10, 100).into(), (20, 40).into());
        let bars = spark_bars(&[100.0, 0.0, 50.0, 25.0, 200.0, 50.0], 100.0, rect, 4, 3);
        assert_eq!(bars.len(), 5, "as many as fit");
        assert_eq!(bars[0], Rectangle::new((27, 120).into(), (3, 20).into()), "the newest, half tall, at the right");
        assert_eq!(bars[1], Rectangle::new((23, 100).into(), (3, 40).into()), "over the top is the top");
        assert_eq!(bars[3].size.h, 20);
        assert_eq!(bars[4].size.h, 1, "zero still shows");
        assert_eq!(bars[4].loc.x, 11);
        assert!(bars.iter().all(|b| b.loc.y + b.size.h == 140));
        assert!(spark_bars(&[], 100.0, rect, 4, 3).is_empty());
    }
}
