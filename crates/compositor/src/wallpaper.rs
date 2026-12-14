//! The background picture behind empty cells, home and the overview: decoded once and fitted to
//! the screen on a thread of its own, drawn as one texture. Without one the plain colour stays.

use std::sync::{Arc, mpsc};
use subline_config::BackgroundFit;

use image::{RgbaImage, imageops::FilterType};
use smithay::{
    backend::{allocator::Fourcc, renderer::element::solid::SolidColorBuffer},
    reexports::calloop::{LoopHandle, channel},
    utils::{Logical, Rectangle},
};

use crate::{
    bake::{Bake, Baked, Textures},
    render::ShellElement,
    state::State,
};

/// What the texture shows: the picture, how it is fitted, and the screen's size in pixels.
#[derive(Debug, Clone, PartialEq)]
pub struct Want {
    path: String,
    fit: BackgroundFit,
    size: (i32, i32),
    /// The look's ground, shown around a picture that does not fill the screen.
    ground: [u8; 3],
    /// `overview.frost_blur`: how far the blurred copy is blurred, in its own pixels.
    blur: usize,
}

type Fitted = (Want, Option<Vec<u8>>, Option<Arc<Blurred>>);

/// Screen pixels to one of the blurred picture's.
const BLUR_STEP: usize = 8;

/// The fitted picture made small and blurred, for glass to show what lies under it.
pub struct Blurred {
    /// Tells one from the next.
    pub id: u64,
    pub pixmap: resvg::tiny_skia::Pixmap,
    /// Screen pixels to one of `pixmap`'s.
    pub step: f64,
}

#[derive(Default)]
pub struct Wallpaper {
    /// The plain colour, without a picture.
    pub backdrop: Option<SolidColorBuffer>,
    asked: Option<Want>,
    /// The worker's answer for `asked`; its BGRA is let go once made a texture.
    ready: Option<Fitted>,
    /// `ready`'s pixels were let go: another renderer needs them fitted again.
    let_go: bool,
    textures: Textures<Want>,
    worker: Option<mpsc::Sender<Want>>,
    /// The fit asked for ahead, for the size the screen is about to turn to, and its answer.
    next: Option<Want>,
    next_ready: Option<Fitted>,
    pub bakes: u64,
    /// The picture shown, blurred.
    pub blurred: Option<Arc<Blurred>>,
}

impl Wallpaper {
    /// The picture as big as `view`, behind everything; `None` for the plain colour.
    pub fn element<R>(
        &mut self,
        renderer: &mut R,
        settings: &subline_config::Settings,
        loop_handle: &LoopHandle<'static, State>,
        view: Rectangle<i32, Logical>,
        scale: f64,
        alpha: f32,
    ) -> Option<ShellElement<R>>
    where
        R: Bake,
    {
        let path = settings.background_image.clone();
        if path.is_empty() {
            self.asked = None;
            self.ready = None;
            self.blurred = None;
            *R::kept(&mut self.textures) = None;
            return None;
        }
        let size = view.size.to_f64().to_physical(scale).to_i32_round();
        let want = Want {
            path,
            fit: settings.chosen("background.fit"),
            size: (size.w, size.h),
            ground: ground(),
            blur: settings.number("overview.frost_blur").round() as usize,
        };
        if self.asked.as_ref() != Some(&want) {
            if self.next.as_ref() == Some(&want) {
                self.asked = self.next.take();
                if let Some(ready) = self.next_ready.take() {
                    self.ready = Some(ready);
                    self.let_go = false;
                }
            } else {
                self.ask(loop_handle, want.clone());
                self.asked = Some(want.clone());
            }
        }
        let context = renderer.context_id();
        let mut again = None;
        if let Some((want, pixels, blurred)) = &mut self.ready {
            self.blurred = blurred.clone();
            let kept = R::kept(&mut self.textures);
            if !kept.as_ref().is_some_and(|b| b.shows(want, &context)) {
                if self.let_go {
                    *kept = None;
                    again = Some(want.clone());
                } else {
                    self.bakes += 1;
                    *kept = pixels.take().and_then(|pixels| {
                        self.let_go = true;
                        let texture = renderer.import_memory(
                            &pixels,
                            Fourcc::Argb8888,
                            want.size.into(),
                            false,
                        );
                        texture
                            .inspect_err(|err| tracing::warn!(?err, "background picture"))
                            .ok()
                            .map(|t| Baked::new(want.clone(), context.clone(), t))
                    });
                }
            }
        }
        if let Some(want) = again {
            self.ready = None;
            self.ask(loop_handle, want);
        }
        let baked = R::kept(&mut self.textures).as_mut()?;
        // Until the new fit comes, the old one is cropped to the screen's shape, not stretched.
        let (tw, th) = (baked.key().size.0 as f64, baked.key().size.1 as f64);
        let (w, h) = (want.size.0 as f64, want.size.1 as f64);
        let k = (w / tw).max(h / th);
        let src = Rectangle::new(
            ((tw - w / k) / 2.0, (th - h / k) / 2.0).into(),
            (w / k, h / k).into(),
        );
        Some(baked.element_src(0, src, view.loc, view.size, scale, alpha as f64))
    }

    /// Fits the picture ahead for a screen of `size` pixels, which it is about to become.
    pub fn prepare(
        &mut self,
        settings: &subline_config::Settings,
        loop_handle: &LoopHandle<'static, State>,
        size: (i32, i32),
    ) {
        let path = settings.background_image.clone();
        let want = Want {
            path,
            fit: settings.chosen("background.fit"),
            size,
            ground: ground(),
            blur: settings.number("overview.frost_blur").round() as usize,
        };
        if want.path.is_empty()
            || self.asked.as_ref() == Some(&want)
            || self.next.as_ref() == Some(&want)
        {
            return;
        }
        self.ask(loop_handle, want.clone());
        self.next = Some(want);
        self.next_ready = None;
    }

    fn ask(&mut self, loop_handle: &LoopHandle<'static, State>, want: Want) {
        if self.worker.is_none() {
            let (requests, pending) = mpsc::channel::<Want>();
            let (done, source) = channel::channel::<Fitted>();
            let inserted = loop_handle.insert_source(source, |event, _, state| {
                // Each display asks for its own size; the answer goes to the one that asked.
                if let channel::Event::Msg(fitted) = event {
                    let mut fitted = Some(fitted);
                    for desk in state.displays.desks_mut() {
                        let wallpaper = &mut desk.wallpaper;
                        let is = |want: &Option<Want>| {
                            want.as_ref()
                                .is_some_and(|a| fitted.as_ref().is_some_and(|f| f.0 == *a))
                        };
                        if is(&wallpaper.asked) {
                            wallpaper.ready = fitted.take();
                            wallpaper.let_go = false;
                        } else if is(&wallpaper.next) {
                            wallpaper.next_ready = fitted.take();
                        }
                    }
                    state.request_redraw();
                }
            });
            if inserted.is_err() {
                return;
            }
            std::thread::spawn(move || work(pending, done));
            self.worker = Some(requests);
        }
        tracing::info!(path = want.path, fit = want.fit.name(), ?want.size, "background picture");
        if let Some(worker) = &self.worker {
            let _ = worker.send(want);
        }
    }
}

/// The picture is decoded once for the fits asked together and let go after: a picture
/// that compresses well is many times its file decoded.
fn work(pending: mpsc::Receiver<Want>, done: channel::Sender<Fitted>) {
    while let Ok(first) = pending.recv() {
        let mut decoded: Option<(String, Option<RgbaImage>)> = None;
        // The screen's fit and the one asked ahead: only the last two asked still matter.
        let mut wants = vec![first];
        while let Ok(newer) = pending.try_recv() {
            wants.retain(|w| *w != newer);
            wants.push(newer);
        }
        let skip = wants.len().saturating_sub(2);
        for want in wants.into_iter().skip(skip) {
            if fit_one(&mut decoded, want, &done).is_err() {
                return;
            }
        }
    }
}

fn fit_one(
    decoded: &mut Option<(String, Option<RgbaImage>)>,
    want: Want,
    done: &channel::Sender<Fitted>,
) -> Result<(), ()> {
    let start = std::time::Instant::now();
    if decoded.as_ref().is_none_or(|(path, _)| *path != want.path) {
        let image = image::open(&want.path).map(|i| i.to_rgba8());
        if let Err(err) = &image {
            tracing::warn!(path = want.path, %err, "background picture");
        }
        *decoded = Some((want.path.clone(), image.ok()));
    }
    let pixels = decoded
        .as_ref()
        .and_then(|(_, image)| image.as_ref())
        .map(|image| fitted(image, want.fit, want.size, want.ground));
    let blurred = pixels
        .as_ref()
        .and_then(|bgra| blur(bgra, want.size, &want))
        .map(Arc::new);
    tracing::info!(ms = start.elapsed().as_millis() as u64, ?want.size, "background picture fitted");
    done.send((want, pixels, blurred)).map_err(|_| ())
}

/// The fitted picture `BLUR_STEP` times smaller, blurred by three box passes each way.
fn blur(bgra: &[u8], (w, h): (i32, i32), want: &Want) -> Option<Blurred> {
    let (rgba, sw, sh) = blurred_small(bgra, w as usize, h as usize, BLUR_STEP, want.blur);
    let mut pixmap = resvg::tiny_skia::Pixmap::new(sw as u32, sh as u32)?;
    pixmap.data_mut().copy_from_slice(&rgba);
    let id = {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (&want.path, want.fit, want.size, want.ground, want.blur).hash(&mut h);
        h.finish()
    };
    Some(Blurred {
        id,
        pixmap,
        step: BLUR_STEP as f64,
    })
}

/// Opaque BGRA `w`×`h` averaged in `step`×`step` squares, then blurred `radius` each way three
/// times: RGBA, and its size.
fn blurred_small(
    bgra: &[u8],
    w: usize,
    h: usize,
    step: usize,
    radius: usize,
) -> (Vec<u8>, usize, usize) {
    let (sw, sh) = (w.div_ceil(step).max(1), h.div_ceil(step).max(1));
    let mut small = vec![[0f32; 3]; sw * sh];
    for sy in 0..sh {
        for sx in 0..sw {
            let (mut sum, mut n) = ([0f32; 3], 0f32);
            for y in sy * step..((sy + 1) * step).min(h) {
                for x in sx * step..((sx + 1) * step).min(w) {
                    let i = (y * w + x) * 4;
                    sum = [
                        sum[0] + bgra[i + 2] as f32,
                        sum[1] + bgra[i + 1] as f32,
                        sum[2] + bgra[i] as f32,
                    ];
                    n += 1.0;
                }
            }
            small[sy * sw + sx] = sum.map(|c| c / n.max(1.0));
        }
    }
    let pass = |src: &[[f32; 3]], horizontal: bool| -> Vec<[f32; 3]> {
        let mut out = vec![[0f32; 3]; src.len()];
        for y in 0..sh {
            for x in 0..sw {
                let (mut sum, mut n) = ([0f32; 3], 0f32);
                for d in -(radius as isize)..=radius as isize {
                    let (xx, yy) = if horizontal {
                        (x as isize + d, y as isize)
                    } else {
                        (x as isize, y as isize + d)
                    };
                    let (xx, yy) = (
                        xx.clamp(0, sw as isize - 1) as usize,
                        yy.clamp(0, sh as isize - 1) as usize,
                    );
                    let p = src[yy * sw + xx];
                    sum = [sum[0] + p[0], sum[1] + p[1], sum[2] + p[2]];
                    n += 1.0;
                }
                out[y * sw + x] = sum.map(|c| c / n);
            }
        }
        out
    };
    for _ in 0..3 {
        small = pass(&small, true);
        small = pass(&small, false);
    }
    let rgba = small
        .iter()
        .flat_map(|p| {
            [
                p[0].round() as u8,
                p[1].round() as u8,
                p[2].round() as u8,
                255,
            ]
        })
        .collect();
    (rgba, sw, sh)
}

fn ground() -> [u8; 3] {
    let [r, g, b, _] = crate::look::pal().ground;
    [r, g, b]
}

/// `image` fitted to a screen of `size` pixels, as BGRA: `fill` covers it and crops the
/// overflow, `fit` shows all of it, `center` keeps its size; `ground` shows around.
fn fitted(image: &RgbaImage, fit: BackgroundFit, (w, h): (i32, i32), ground: [u8; 3]) -> Vec<u8> {
    let (iw, ih) = (image.width() as f64, image.height() as f64);
    let (sx, sy) = (w as f64 / iw, h as f64 / ih);
    let k = match fit {
        BackgroundFit::Fit => sx.min(sy),
        BackgroundFit::Center => 1.0,
        BackgroundFit::Fill => sx.max(sy),
    };
    let (sw, sh) = (
        ((iw * k).round() as i32).max(1),
        ((ih * k).round() as i32).max(1),
    );
    let (ox, oy) = ((w - sw) / 2, (h - sh) / 2);
    let backdrop = [ground[2], ground[1], ground[0], 255];
    let mut out = backdrop.repeat((w * h) as usize);
    let (x0, x1, y0, y1) = (ox.max(0), (ox + sw).min(w), oy.max(0), (oy + sh).min(h));
    if x0 >= x1 || y0 >= y1 {
        return out;
    }
    // Only the part on the screen is scaled.
    let (kx, ky) = (sw as f64 / iw, sh as f64 / ih);
    let (cx0, cx1) = (
        (((x0 - ox) as f64 / kx).floor() as u32),
        (((x1 - ox) as f64 / kx).ceil().min(iw) as u32),
    );
    let (cy0, cy1) = (
        (((y0 - oy) as f64 / ky).floor() as u32),
        (((y1 - oy) as f64 / ky).ceil().min(ih) as u32),
    );
    let (px0, px1) = (
        ox + (cx0 as f64 * kx).round() as i32,
        ox + (cx1 as f64 * kx).round() as i32,
    );
    let (py0, py1) = (
        oy + (cy0 as f64 * ky).round() as i32,
        oy + (cy1 as f64 * ky).round() as i32,
    );
    let crop = image::imageops::crop_imm(image, cx0, cy0, cx1 - cx0, cy1 - cy0);
    let (pw, ph) = (((px1 - px0).max(1)) as u32, ((py1 - py0).max(1)) as u32);
    let shown = if (pw, ph) == (cx1 - cx0, cy1 - cy0) {
        crop.to_image()
    } else {
        image::imageops::resize(&*crop, pw, ph, FilterType::Triangle)
    };
    let row = (pw * 4) as usize;
    let (x1, y1) = (x1.min(px0 + pw as i32), y1.min(py0 + ph as i32));
    for y in y0..y1 {
        let from = (y - py0) as usize * row + (x0 - px0) as usize * 4;
        let source = &shown.as_raw()[from..from + (x1 - x0) as usize * 4];
        let at = ((y * w + x0) * 4) as usize;
        for (to, rgba) in out[at..at + source.len()]
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(source.as_chunks::<4>().0.iter())
        {
            let a = rgba[3] as u32;
            let over = |c: u8, under: u8| ((c as u32 * a + under as u32 * (255 - a)) / 255) as u8;
            if a == 255 {
                to.copy_from_slice(&[rgba[2], rgba[1], rgba[0], 255]);
            } else {
                to.copy_from_slice(&[
                    over(rgba[2], ground[2]),
                    over(rgba[1], ground[1]),
                    over(rgba[0], ground[0]),
                    255,
                ]);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const BACKDROP: [u8; 3] = [28, 31, 36];

    fn at(pixels: &[u8], w: i32, (x, y): (i32, i32)) -> [u8; 3] {
        let i = ((y * w + x) * 4) as usize;
        [pixels[i + 2], pixels[i + 1], pixels[i]]
    }

    #[test]
    fn blurring_keeps_the_mean_and_smooths_an_edge() {
        let (w, h) = (64usize, 32usize);
        let bgra: Vec<u8> = (0..w * h)
            .flat_map(|i| {
                if i % w < w / 2 {
                    [0, 0, 255, 255]
                } else {
                    [255, 0, 0, 255]
                }
            })
            .collect();
        let (rgba, sw, sh) = blurred_small(&bgra, w, h, 8, 1);
        assert_eq!((sw, sh), (8, 4));
        let red = |x: usize| rgba[(sh / 2 * sw + x) * 4];
        assert!(
            red(0) > 200 && red(sw - 1) < 55,
            "the far ends keep their colours"
        );
        assert!(
            red(sw / 2 - 1) < 230 && red(sw / 2) > 25,
            "the edge is soft"
        );
    }

    #[test]
    fn fits() {
        // A wide picture, red on the left half and blue on the right, on a square screen.
        let image = RgbaImage::from_fn(40, 20, |x, _| {
            if x < 20 {
                image::Rgba([255, 0, 0, 255])
            } else {
                image::Rgba([0, 0, 255, 255])
            }
        });
        let fill = fitted(&image, BackgroundFit::Fill, (20, 20), BACKDROP);
        assert_eq!(
            (at(&fill, 20, (0, 0)), at(&fill, 20, (19, 19))),
            ([255, 0, 0], [0, 0, 255]),
            "cropped at the sides"
        );
        let fit = fitted(&image, BackgroundFit::Fit, (20, 20), BACKDROP);
        assert_eq!(at(&fit, 20, (0, 0)), BACKDROP, "the plain colour above");
        assert_eq!(
            (at(&fit, 20, (0, 10)), at(&fit, 20, (19, 10))),
            ([255, 0, 0], [0, 0, 255])
        );
        let center = fitted(&image, BackgroundFit::Center, (60, 60), BACKDROP);
        assert_eq!(
            (
                at(&center, 60, (5, 30)),
                at(&center, 60, (15, 30)),
                at(&center, 60, (45, 30))
            ),
            (BACKDROP, [255, 0, 0], [0, 0, 255])
        );
        let tall = fitted(&image, BackgroundFit::Fill, (20, 40), BACKDROP);
        assert_eq!(
            (
                at(&tall, 20, (0, 0)),
                at(&tall, 20, (5, 39)),
                at(&tall, 20, (14, 0)),
                at(&tall, 20, (19, 39))
            ),
            ([255, 0, 0], [255, 0, 0], [0, 0, 255], [0, 0, 255]),
            "only the middle, scaled"
        );
        let clear = RgbaImage::from_pixel(2, 2, image::Rgba([255, 255, 255, 0]));
        assert_eq!(
            at(
                &fitted(&clear, BackgroundFit::Fill, (2, 2), BACKDROP),
                2,
                (0, 0)
            ),
            BACKDROP,
            "see-through shows the colour"
        );
    }
}
