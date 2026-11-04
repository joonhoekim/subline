use std::{
    fs::File,
    io::BufWriter,
    path::{Path, PathBuf},
};

use smithay::{
    backend::{
        allocator::Fourcc,
        renderer::{
        ExportMem, TextureMapping,
        element::{
            AsRenderElements,
            surface::WaylandSurfaceRenderElement,
            utils::{Relocate, RelocateRenderElement},
        },
        gles::{GlesMapping, GlesRenderer, GlesTarget},
        pixman::PixmanRenderer,
    },
    },
    desktop::Window,
    output::Output,
    reexports::pixman::Image,
    utils::{Logical, Physical, Point, Rectangle, Size, Transform},
};

use subline_i18n::tr;
use subline_ipc::{CaptureKind, ShotTarget};

use crate::{
    capture::ReadBack,
    chooser::Of,
    state::{Subline, window_id},
};


/// An XDG user directory (`PICTURES`, `VIDEOS`), or `fallback` under home.
pub fn user_dir(name: &str, fallback: &str) -> PathBuf {
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    std::process::Command::new("xdg-user-dir")
        .arg(name)
        .output()
        .ok()
        .map(|o| PathBuf::from(String::from_utf8_lossy(&o.stdout).trim()))
        .filter(|p| p.is_absolute() && *p != home)
        .unwrap_or_else(|| home.join(fallback))
}

pub fn screenshot_path() -> PathBuf {
    let pictures = user_dir("PICTURES", "Pictures");
    let stamp = crate::time::stamp();
    pictures.join("Screenshots").join(format!("Screenshot from {stamp}.png"))
}

/// What a picture is of.
#[derive(Clone, Debug, PartialEq)]
pub enum Shot {
    Display(Output),
    /// Every display as they lie, at the largest scale among them.
    All,
    /// The window alone, upright at its display's scale.
    Window(Window),
    /// Part of a display, in logical pixels from its corner.
    Region(Output, Rectangle<i32, Logical>),
}

/// A picture written, and its PNG for the clipboard.
type Saved = (PathBuf, Result<std::sync::Arc<Vec<u8>>, String>);
type Job = (PathBuf, Vec<u8>, (u32, u32));

#[derive(Default)]
pub struct Shots {
    /// Asked for from the shell: taken once no panel is in its picture.
    soon: Option<Shot>,
    /// The capture sheet, once the panel it was asked from is in.
    sheet: Option<CaptureKind>,
    /// For this display's next frame to take.
    due: Option<(Output, Shot, PathBuf)>,
    /// Hands pictures to the thread that writes them, whose answer comes back here.
    saver: Option<std::sync::mpsc::Sender<Job>>,
}

impl Subline {
    /// The display at hand, once its panel is in.
    pub fn screenshot_soon(&mut self) {
        if let Some(output) = self.current_output().or(self.main_output()).cloned() {
            self.shot_soon(Shot::Display(output));
        }
    }

    /// The window with the keyboard, or the display at hand without one.
    pub fn screenshot_window_soon(&mut self) {
        match self.layout().active_window().cloned() {
            Some(window) => self.shot_soon(Shot::Window(window)),
            None => self.screenshot_soon(),
        }
    }

    /// The capture sheet, once the panel at hand is in.
    pub fn capture_soon(&mut self, kind: CaptureKind) {
        self.shots.sheet = Some(kind);
        self.request_redraw();
    }

    pub fn shot_soon(&mut self, shot: Shot) {
        self.shots.soon = Some(shot);
        self.request_redraw();
    }

    /// The display whose frame takes `shot`.
    fn shot_display(&self, shot: &Shot) -> Option<Output> {
        match shot {
            Shot::Display(output) | Shot::Region(output, _) => Some(output.clone()),
            Shot::Window(window) => self.display_showing(window).or_else(|| self.output_of(window)),
            Shot::All => None,
        }
        .or_else(|| self.current_output().or(self.main_output()).cloned())
    }

    /// A shot asked for from the shell is taken once the panels in its picture are in, by the
    /// display's next frame: the backend draws it as it draws the screen (on the device windows
    /// are GPU buffers).
    pub fn screenshot_tick(&mut self) {
        let panel = |s: &Self, output: &Output| s.displays.index(output).is_some_and(|i| s.panel_of_display(i).kind.is_some());
        if let Some(kind) = self.shots.sheet
            && self.current_output().or(self.main_output()).is_none_or(|o| !panel(self, o))
        {
            self.shots.sheet = None;
            if let Err(err) = self.capture_open(kind) {
                tracing::info!(%err, "no capture sheet");
            }
        }
        if let Some((of, kind)) = self.capture_picked() {
            self.capture_take(of, kind);
        }
        if let Some((output, rect, kind)) = self.chooser.region.picked() {
            match kind {
                CaptureKind::Photo => self.shot_soon(Shot::Region(output, rect)),
                CaptureKind::Video => self.screencast_start_region(output, Some(rect)),
            }
        }
        let Some(shot) = self.shots.soon.clone() else { return };
        let in_picture: Vec<Output> = match &shot {
            Shot::All => self.displays.list.iter().map(|d| d.output.clone()).collect(),
            shot => self.shot_display(shot).into_iter().collect(),
        };
        if in_picture.iter().any(|o| panel(self, o)) {
            return;
        }
        self.shots.soon = None;
        if let Some(output) = self.shot_display(&shot) {
            self.shots.due = Some((output.clone(), shot, screenshot_path()));
            self.queue_redraw(&output);
        }
    }

    fn capture_take(&mut self, of: Of, kind: CaptureKind) {
        match (of, kind) {
            (Of::Stop, _) => self.screencast_stop(),
            (Of::Display(output), CaptureKind::Video) => self.screencast_start_region(output, None),
            (Of::Display(output), CaptureKind::Photo) => self.shot_soon(Shot::Display(output)),
            (Of::All, _) => self.shot_soon(Shot::All),
            (Of::Window(window), _) => self.shot_soon(Shot::Window(window)),
            (Of::Region(output), kind) => self.region_open(output, kind),
        }
    }

    /// The shot `output`'s frame is to take.
    pub fn screenshot_due(&mut self, output: &Output) -> Option<(Shot, PathBuf)> {
        self.shots.due.take_if(|(o, _, _)| o == output).map(|(_, shot, path)| (shot, path))
    }

    pub fn screenshot_done(&mut self, path: PathBuf, result: Result<(), String>) {
        match result {
            Ok(()) => {
                let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                self.notes_post(&tr!("screenshot-app"), &tr!("screenshot-saved"), &name, Some(path.to_string_lossy().into_owned()));
            }
            Err(err) => {
                tracing::warn!(%err, "screenshot");
                self.notes_post(&tr!("screenshot-app"), &tr!("screenshot-failed"), &err, None);
            }
        }
    }

    /// `rgba` (`size`) written to `path` on a thread of its own, so a large PNG does not hold the
    /// frame up; the notice comes when it is written.
    pub fn screenshot_save(&mut self, path: PathBuf, rgba: Vec<u8>, size: (u32, u32)) {
        if self.shots.saver.is_none() {
            let (jobs, pending) = std::sync::mpsc::channel::<Job>();
            let (done, source) = smithay::reexports::calloop::channel::channel::<Saved>();
            let inserted = self.loop_handle.insert_source(source, |event, _, state| {
                if let smithay::reexports::calloop::channel::Event::Msg((path, result)) = event {
                    let result = result.map(|png| state.clipboard_set_png(png));
                    state.screenshot_done(path, result);
                }
            });
            if inserted.is_err() {
                let result = save_png(&path, &rgba, size);
                self.screenshot_done(path, result);
                return;
            }
            std::thread::spawn(move || {
                for (path, rgba, size) in pending {
                    let written = encode_png(&rgba, size).and_then(|png| write_aside(&path, &png).map(|()| std::sync::Arc::new(png)));
                    if done.send((path, written)).is_err() {
                        return;
                    }
                }
            });
            self.shots.saver = Some(jobs);
        }
        if let Some(saver) = &self.shots.saver {
            let _ = saver.send((path, rgba, size));
        }
    }

    /// `shot` drawn by `renderer` as the screen is drawn now: RGBA rows from the top, and the size.
    pub fn shot_with<R: ReadBack>(&mut self, renderer: &mut R, shot: &Shot) -> Result<(Vec<u8>, (u32, u32)), String>
    where
        R::TextureId: Clone + Send + 'static,
    {
        // The capture sheet on its way down is not in the picture it was asked for.
        self.chooser.hide(true);
        let taken = self.shot_drawn(renderer, shot);
        self.chooser.hide(false);
        taken
    }

    fn shot_drawn<R: ReadBack>(&mut self, renderer: &mut R, shot: &Shot) -> Result<(Vec<u8>, (u32, u32)), String>
    where
        R::TextureId: Clone + Send + 'static,
    {
        let pixels = |rgba: Vec<u8>, size: Size<i32, Physical>| (rgba, (size.w as u32, size.h as u32));
        match shot {
            // Upright: a turned display's picture is its mode turned.
            Shot::Display(output) => {
                let mode = output.current_mode().ok_or("the display has no mode")?.size;
                let size = output.current_transform().transform_size(mode);
                let scale = output.current_scale().fractional_scale();
                let elements = self.output_elements(renderer, output, scale);
                Ok(pixels(renderer.read_back(size, scale, Transform::Normal, &elements)?, size))
            }
            Shot::Region(output, rect) => {
                let view = self.space.output_geometry(output).ok_or("no such display")?;
                let rect = rect.intersection(Rectangle::from_size(view.size)).filter(|r| !r.is_empty()).ok_or("the region is not on the display")?;
                let scale = output.current_scale().fractional_scale();
                let px = rect.to_physical_precise_round(scale);
                let elements: Vec<_> =
                    self.output_elements(renderer, output, scale).into_iter().map(|e| RelocateRenderElement::from_element(e, Point::default() - px.loc, Relocate::Relative)).collect();
                Ok(pixels(renderer.read_back(px.size, scale, Transform::Normal, &elements)?, px.size))
            }
            Shot::Window(window) => {
                if self.lock.locked {
                    return Err("the session is locked".into());
                }
                let scale = self.output_of(window).map_or(1.0, |o| o.current_scale().fractional_scale());
                let geometry = window.geometry();
                let size = geometry.size.to_f64().to_physical(scale).to_i32_round::<i32>();
                if size.w <= 0 || size.h <= 0 {
                    return Err("the window has no size".into());
                }
                let at = Point::<i32, Logical>::default() - geometry.loc;
                let elements: Vec<WaylandSurfaceRenderElement<R>> = window.render_elements(renderer, at.to_physical_precise_round(scale), scale.into(), 1.0);
                Ok(pixels(renderer.read_back(size, scale, Transform::Normal, &elements)?, size))
            }
            Shot::All => {
                // Where each lies in the layout: in the space the displays' views lie apart.
                let views: Vec<(Output, Rectangle<i32, Logical>)> = self
                    .displays
                    .list
                    .iter()
                    .filter_map(|d| Some((d.output.clone(), Rectangle::new(d.output.current_location(), self.space.output_geometry(&d.output)?.size))))
                    .collect();
                let bounds = views.iter().map(|(_, v)| *v).reduce(|a, b| a.merge(b)).ok_or("no display")?;
                let scale = views.iter().map(|(o, _)| o.current_scale().fractional_scale()).fold(1.0, f64::max);
                let size = bounds.size.to_f64().to_physical(scale).to_i32_round::<i32>();
                let mut canvas = vec![0u8; size.w as usize * size.h as usize * 4];
                for (output, view) in views {
                    let at = (view.loc - bounds.loc).to_f64().to_physical(scale).to_i32_round::<i32>();
                    let px = view.size.to_f64().to_physical(scale).to_i32_round::<i32>();
                    let elements = self.output_elements(renderer, &output, scale);
                    let rgba = renderer.read_back(px, scale, Transform::Normal, &elements)?;
                    blit(&mut canvas, size, &rgba, px, at);
                }
                Ok(pixels(canvas, size))
            }
        }
    }

    /// `shot` with a renderer of its own, drawn on the CPU from the clients' shm buffers, so it
    /// works the same under every backend.
    pub fn shot_cpu(&mut self, shot: &Shot) -> Result<(Vec<u8>, (u32, u32)), String> {
        let mut renderer = PixmanRenderer::new().map_err(|e| e.to_string())?;
        self.shot_with(&mut renderer, shot)
    }

    /// The `subline msg shot` target as things are now.
    pub fn shot_target(&self, target: &ShotTarget) -> Result<Shot, String> {
        let named = |name: &str| self.displays.named(name).ok_or_else(|| format!("no display {name}"));
        Ok(match target {
            ShotTarget::Display(Some(name)) => Shot::Display(named(name)?),
            ShotTarget::Display(None) => Shot::Display(self.current_output().or(self.main_output()).cloned().ok_or("no display")?),
            ShotTarget::All => Shot::All,
            ShotTarget::Window(Some(id)) => Shot::Window(self.grids.windows().chain(self.pip.windows()).find(|w| window_id(w) == *id).cloned().ok_or_else(|| format!("no window {id}"))?),
            ShotTarget::Window(None) => Shot::Window(self.layout().active_window().cloned().ok_or("no window has the keyboard")?),
            ShotTarget::Region { output, rect: [x, y, w, h] } => {
                if *w <= 0 || *h <= 0 {
                    return Err("the region is empty".into());
                }
                Shot::Region(named(output)?, Rectangle::new((*x, *y).into(), (*w, *h).into()))
            }
        })
    }
}

/// `rgba` (`size`) put into `canvas` (`into`) at `at`, what falls outside left out.
fn blit(canvas: &mut [u8], into: Size<i32, Physical>, rgba: &[u8], size: Size<i32, Physical>, at: Point<i32, Physical>) {
    let x0 = at.x.max(0);
    let x1 = (at.x + size.w).min(into.w);
    if x1 <= x0 {
        return;
    }
    for y in at.y.max(0)..(at.y + size.h).min(into.h) {
        let from = (((y - at.y) * size.w + (x0 - at.x)) * 4) as usize;
        let to = ((y * into.w + x0) * 4) as usize;
        let n = ((x1 - x0) * 4) as usize;
        canvas[to..to + n].copy_from_slice(&rgba[from..from + n]);
    }
}

pub fn save_png(path: &Path, rgba: &[u8], size: (u32, u32)) -> Result<(), String> {
    write_aside(path, &encode_png(rgba, size)?)
}

/// Written aside and renamed, so no one reads half a picture; its folder made if need be.
fn write_aside(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    let part = path.with_extension("png.part");
    std::fs::write(&part, bytes).map_err(|e| format!("{}: {e}", part.display()))?;
    std::fs::rename(&part, path).map_err(|e| e.to_string())
}

fn encode_png(rgba: &[u8], (w, h): (u32, u32)) -> Result<Vec<u8>, String> {
    let mut png = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut png, w, h);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
        writer.write_image_data(rgba).map_err(|e| e.to_string())?;
    }
    Ok(png)
}

/// A pixman image's pixels as RGBA rows from the top.
pub fn pixman_rgba(image: &Image<'static, 'static>) -> Vec<u8> {
    let (w, h) = (image.width(), image.height());
    let stride = image.stride() / 4;
    // Safety: the image owns w×h pixels at `stride` u32s per row and nothing else touches it here.
    let pixels = unsafe { std::slice::from_raw_parts(image.data(), stride * h) };
    let mut rgba = Vec::with_capacity(w * h * 4);
    for row in pixels.chunks(stride) {
        for &p in &row[..w] {
            rgba.extend_from_slice(&[(p >> 16) as u8, (p >> 8) as u8, p as u8, (p >> 24) as u8]);
        }
    }
    rgba
}

/// What the bound `target` holds, `size` from its corner, as RGBA rows from the top.
pub fn gles_rgba(renderer: &mut GlesRenderer, target: &GlesTarget<'_>, size: Size<i32, Physical>) -> Result<Vec<u8>, String> {
    let mapping = renderer.copy_framebuffer(target, Rectangle::from_size((size.w, size.h).into()), Fourcc::Abgr8888).map_err(|e| e.to_string())?;
    rows_from_top(renderer, &mapping, size)
}

/// A read back `mapping` (`size`) as RGBA rows from the top.
pub fn rows_from_top(renderer: &mut GlesRenderer, mapping: &GlesMapping, size: Size<i32, Physical>) -> Result<Vec<u8>, String> {
    // GL reads rows bottom up; a mapping already flipped is the other way round.
    let flipped = mapping.flipped();
    let bytes = renderer.map_texture(mapping).map_err(|e| e.to_string())?;
    let row = size.w as usize * 4;
    let mut rgba = Vec::with_capacity(bytes.len());
    let rows: Box<dyn Iterator<Item = &[u8]>> = if !flipped { Box::new(bytes.chunks(row).rev()) } else { Box::new(bytes.chunks(row)) };
    for r in rows {
        rgba.extend_from_slice(r);
    }
    Ok(rgba)
}

pub fn write_png(path: &Path, rgba: &[u8], w: u32, h: u32) -> Result<(), String> {
    {
        let file = File::create(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let mut encoder = png::Encoder::new(BufWriter::new(file), w, h);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
        writer.write_image_data(rgba).map_err(|e| e.to_string())
    }
}
