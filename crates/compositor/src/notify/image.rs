use zbus::zvariant::Value;

use crate::{
    icons::Icon,
    picture::{Pixels, image_pixels, shrink},
};

/// px; enough for the icon at 3×.
pub(super) const IMAGE_KEPT: u32 = 128;

pub(super) struct NoteImage {
    pub(super) pixels: Pixels,
    /// Shrunk for the icon at the last size drawn (device px).
    pub(super) shown: Option<(u32, Icon)>,
}

impl NoteImage {
    pub(super) fn at(&mut self, px: u32) -> &Icon {
        if self.shown.as_ref().is_none_or(|(at, _)| *at != px) {
            let (pixels, w, h) = &self.pixels;
            let (bgra, w, h) = shrink(pixels, *w, *h, px);
            self.shown = Some((px, Icon::from_pixels(&bgra, w, h)));
        }
        &self.shown.as_ref().unwrap().1
    }
}

/// The spec's (iiibiiay) image: width, height, rowstride, has_alpha, bits_per_sample, channels, data.
pub(super) fn image_data(value: &Value) -> Option<NoteImage> {
    let (w, h, stride, alpha, bits, channels, data) =
        <(i32, i32, i32, bool, i32, i32, Vec<u8>)>::try_from(value).ok()?;
    let (pixels, w, h) = image_pixels(w, h, stride, alpha, bits, channels, &data)?;
    Some(NoteImage {
        pixels: shrink(&pixels, w, h, IMAGE_KEPT),
        shown: None,
    })
}
