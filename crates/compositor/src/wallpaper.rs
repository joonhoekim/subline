//! The background picture behind empty cells, home and the overview: decoded once and fitted to
//! the screen on a thread of its own, drawn as one texture. Without one the plain colour stays.

use std::sync::mpsc;

use image::{RgbaImage, imageops::FilterType};
use smithay::{
    backend::allocator::Fourcc,
    reexports::calloop::channel,
};

use crate::{
    bake::{Bake, Baked, Textures},
    render::ShellElement,
    state::Subline,
};

/// What the texture shows: the picture, how it is fitted, and the screen's size in pixels.
#[derive(Debug, Clone, PartialEq)]
pub struct Want {
    path: String,
    fit: &'static str,
    size: (i32, i32),
}

type Fitted = (Want, Option<Vec<u8>>);

#[derive(Default)]
pub struct Wallpaper {
    asked: Option<Want>,
    /// The worker's answer for `asked`, BGRA, until each renderer has made it a texture.
    ready: Option<Fitted>,
    textures: Textures<Want>,
    worker: Option<mpsc::Sender<Want>>,
    pub bakes: u64,
}

impl Subline {
    /// The picture as big as the screen, behind everything; `None` for the plain colour.
    pub fn wallpaper_element<R>(&mut self, renderer: &mut R, scale: f64) -> Option<ShellElement<R>>
    where
        R: Bake,
        R::TextureId: Clone + Send + 'static,
    {
        let view = self.viewport()?;
        let path = self.settings.background_image.clone();
        if path.is_empty() {
            self.desk_mut().wallpaper.asked = None;
            self.desk_mut().wallpaper.ready = None;
            *R::kept(&mut self.desk_mut().wallpaper.textures) = None;
            return None;
        }
        let size = view.size.to_f64().to_physical(scale).to_i32_round();
        let want = Want { path, fit: self.settings.choice("background.fit"), size: (size.w, size.h) };
        if self.desk().wallpaper.asked.as_ref() != Some(&want) {
            self.wallpaper_ask(want);
        }
        let context = renderer.context_id();
        let wallpaper = &mut self.desk_mut().wallpaper;
        if let Some((want, pixels)) = &wallpaper.ready {
            let kept = R::kept(&mut wallpaper.textures);
            if !kept.as_ref().is_some_and(|b| b.shows(want, &context)) {
                wallpaper.bakes += 1;
                *kept = pixels.as_ref().and_then(|pixels| {
                    let texture = renderer.import_memory(pixels, Fourcc::Argb8888, want.size.into(), false);
                    texture.inspect_err(|err| tracing::warn!(?err, "background picture")).ok().map(|t| Baked::new(want.clone(), context.clone(), t))
                });
            }
        }
        let baked = R::kept(&mut self.desk_mut().wallpaper.textures).as_mut()?;
        Some(baked.element(0, view.loc, view.size, scale, 1.0))
    }

    fn wallpaper_ask(&mut self, want: Want) {
        if self.desk().wallpaper.worker.is_none() {
            let (requests, pending) = mpsc::channel::<Want>();
            let (done, source) = channel::channel::<Fitted>();
            let inserted = self.loop_handle.insert_source(source, |event, _, state| {
                // Each display asks for its own size; the answer goes to the one that asked.
                if let channel::Event::Msg(fitted) = event {
                    let mut fitted = Some(fitted);
                    for i in 0..state.displays.list.len().max(1) {
                        state.with_screen(i, |s| {
                            if s.desk().wallpaper.asked.as_ref().is_some_and(|a| fitted.as_ref().is_some_and(|f| f.0 == *a)) {
                                s.desk_mut().wallpaper.ready = fitted.take();
                            }
                        });
                    }
                    state.request_redraw();
                }
            });
            if inserted.is_err() {
                return;
            }
            std::thread::spawn(move || work(pending, done));
            self.desk_mut().wallpaper.worker = Some(requests);
        }
        tracing::info!(path = want.path, fit = want.fit, ?want.size, "background picture");
        if let Some(worker) = &self.desk().wallpaper.worker {
            let _ = worker.send(want.clone());
        }
        self.desk_mut().wallpaper.asked = Some(want);
    }
}

/// Keeps the last picture decoded, so a new fit or size only fits it again.
fn work(pending: mpsc::Receiver<Want>, done: channel::Sender<Fitted>) {
    let mut decoded: Option<(String, Option<RgbaImage>)> = None;
    while let Ok(mut want) = pending.recv() {
        let start = std::time::Instant::now();
        while let Ok(newer) = pending.try_recv() {
            want = newer;
        }
        if decoded.as_ref().is_none_or(|(path, _)| *path != want.path) {
            let image = image::open(&want.path).map(|i| i.to_rgba8());
            if let Err(err) = &image {
                tracing::warn!(path = want.path, %err, "background picture");
            }
            decoded = Some((want.path.clone(), image.ok()));
        }
        let pixels = decoded.as_ref().and_then(|(_, image)| image.as_ref()).map(|image| fitted(image, want.fit, want.size));
        tracing::info!(ms = start.elapsed().as_millis() as u64, "background picture fitted");
        if done.send((want, pixels)).is_err() {
            return;
        }
    }
}

/// The plain colour shown without a picture, and around one that does not fill the screen.
const BACKDROP: [u8; 3] = [28, 31, 36];

/// `image` fitted to a screen of `size` pixels, as BGRA: `fill` covers it and crops the
/// overflow, `fit` shows all of it, `center` keeps its size; the plain colour shows around.
fn fitted(image: &RgbaImage, fit: &str, (w, h): (i32, i32)) -> Vec<u8> {
    let (iw, ih) = (image.width() as f64, image.height() as f64);
    let (sx, sy) = (w as f64 / iw, h as f64 / ih);
    let k = match fit {
        "fit" => sx.min(sy),
        "center" => 1.0,
        _ => sx.max(sy),
    };
    let (sw, sh) = (((iw * k).round() as u32).max(1), ((ih * k).round() as u32).max(1));
    let scaled;
    let shown = if (sw, sh) == image.dimensions() {
        image
    } else {
        scaled = image::DynamicImage::ImageRgba8(image.clone()).resize_exact(sw, sh, FilterType::Triangle).into_rgba8();
        &scaled
    };
    let (ox, oy) = ((w - sw as i32) / 2, (h - sh as i32) / 2);
    let backdrop = [BACKDROP[2], BACKDROP[1], BACKDROP[0], 255];
    let mut out = backdrop.repeat((w * h) as usize);
    let (x0, x1) = (ox.max(0), (ox + sw as i32).min(w));
    let row = (sw * 4) as usize;
    for y in oy.max(0)..(oy + sh as i32).min(h) {
        let from = (y - oy) as usize * row + (x0 - ox) as usize * 4;
        let source = &shown.as_raw()[from..from + (x1 - x0) as usize * 4];
        let at = ((y * w + x0) * 4) as usize;
        for (to, rgba) in out[at..at + source.len()].chunks_exact_mut(4).zip(source.chunks_exact(4)) {
            let a = rgba[3] as u32;
            let over = |c: u8, under: u8| ((c as u32 * a + under as u32 * (255 - a)) / 255) as u8;
            if a == 255 {
                to.copy_from_slice(&[rgba[2], rgba[1], rgba[0], 255]);
            } else {
                to.copy_from_slice(&[over(rgba[2], BACKDROP[2]), over(rgba[1], BACKDROP[1]), over(rgba[0], BACKDROP[0]), 255]);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(pixels: &[u8], w: i32, (x, y): (i32, i32)) -> [u8; 3] {
        let i = ((y * w + x) * 4) as usize;
        [pixels[i + 2], pixels[i + 1], pixels[i]]
    }

    #[test]
    fn fits() {
        // A wide picture, red on the left half and blue on the right, on a square screen.
        let image = RgbaImage::from_fn(40, 20, |x, _| if x < 20 { image::Rgba([255, 0, 0, 255]) } else { image::Rgba([0, 0, 255, 255]) });
        let fill = fitted(&image, "fill", (20, 20));
        assert_eq!((at(&fill, 20, (0, 0)), at(&fill, 20, (19, 19))), ([255, 0, 0], [0, 0, 255]), "cropped at the sides");
        let fit = fitted(&image, "fit", (20, 20));
        assert_eq!(at(&fit, 20, (0, 0)), BACKDROP, "the plain colour above");
        assert_eq!((at(&fit, 20, (0, 10)), at(&fit, 20, (19, 10))), ([255, 0, 0], [0, 0, 255]));
        let center = fitted(&image, "center", (60, 60));
        assert_eq!((at(&center, 60, (5, 30)), at(&center, 60, (15, 30)), at(&center, 60, (45, 30))), (BACKDROP, [255, 0, 0], [0, 0, 255]));
        let clear = RgbaImage::from_pixel(2, 2, image::Rgba([255, 255, 255, 0]));
        assert_eq!(at(&fitted(&clear, "fill", (2, 2)), 2, (0, 0)), BACKDROP, "see-through shows the colour");
    }
}
