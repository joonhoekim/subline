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
