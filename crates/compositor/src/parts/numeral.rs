//! Big numbers: in the shell's font, or as figures (dots or seven segments) where the look says.

use smithay::{
    backend::renderer::{ImportAll, ImportMem, Renderer},
    utils::{Logical, Point, Size},
};

use super::figures as figure;
use crate::{
    look::{Numbers, pal, parts},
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
