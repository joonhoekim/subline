use std::{
    fs::File,
    io::BufWriter,
    path::{Path, PathBuf},
};

use smithay::{
    backend::{
        allocator::Fourcc,
        renderer::{
            Bind, ExportMem, Offscreen, TextureMapping,
            damage::OutputDamageTracker,
            gles::{GlesRenderer, GlesTarget, GlesTexture},
            pixman::PixmanRenderer,
        },
    },
    output::Output,
    reexports::pixman::{FormatCode, Image},
    utils::{Physical, Rectangle, Size, Transform},
};

use subline_i18n::tr;

use crate::{render::clear, state::Subline};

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

fn screenshot_path() -> PathBuf {
    let pictures = user_dir("PICTURES", "Pictures");
    let stamp = crate::time::stamp();
    pictures.join("Screenshots").join(format!("Screenshot from {stamp}.png"))
}

impl Subline {
    pub fn screenshot_soon(&mut self) {
        self.cc.screenshot = self.current_output().or(self.main_output()).cloned();
        self.request_redraw();
    }

    /// A screenshot asked for from the control center is taken once the panel is closed, by the
    /// display's next frame: the backend draws it as it draws the screen (on the device windows
    /// are GPU buffers).
    pub fn screenshot_tick(&mut self) {
        let clear = |s: &Self, output: &Output| s.displays.index(output).is_none_or(|i| s.panel_of_display(i).kind.is_none());
        if let Some(output) = self.cc.screenshot.clone().filter(|o| clear(self, o)) {
            self.cc.screenshot = None;
            self.screenshot_request = Some((output.clone(), screenshot_path()));
            self.queue_redraw(&output);
        }
    }

    /// The screenshot `output`'s frame is to take.
    pub fn screenshot_due(&mut self, output: &Output) -> Option<PathBuf> {
        self.screenshot_request.take_if(|(o, _)| o == output).map(|(_, path)| path)
    }

    /// `screenshot` of the display named, its folder made if need be.
    pub fn screenshot_to(&mut self, path: &Path, name: &str) -> Result<(), String> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        self.screenshot(path, Some(name))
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
        if self.screenshot_saver.is_none() {
            let (jobs, pending) = std::sync::mpsc::channel::<(PathBuf, Vec<u8>, (u32, u32))>();
            let (done, source) = smithay::reexports::calloop::channel::channel::<(PathBuf, Result<(), String>)>();
            let inserted = self.loop_handle.insert_source(source, |event, _, state| {
                if let smithay::reexports::calloop::channel::Event::Msg((path, result)) = event {
                    state.screenshot_done(path, result);
                }
            });
            if inserted.is_err() {
                let result = write_png(&path, &rgba, size.0, size.1);
                self.screenshot_done(path, result);
                return;
            }
            std::thread::spawn(move || {
                for (path, rgba, (w, h)) in pending {
                    // Written aside and renamed, so no one reads half a picture.
                    let part = path.with_extension("png.part");
                    let made = path.parent().map_or(Ok(()), |dir| std::fs::create_dir_all(dir).map_err(|e| e.to_string()));
                    let written = made.and_then(|()| write_png(&part, &rgba, w, h)).and_then(|()| std::fs::rename(&part, &path).map_err(|e| e.to_string()));
                    if done.send((path.clone(), written)).is_err() {
                        return;
                    }
                }
            });
            self.screenshot_saver = Some(jobs);
        }
        if let Some(saver) = &self.screenshot_saver {
            let _ = saver.send((path, rgba, size));
        }
    }

    /// Renders on the CPU from the clients' shm buffers, so it works the same under every backend.
    /// The main display, or the one named, upright whatever the rotation.
    pub fn screenshot(&mut self, path: &Path, name: Option<&str>) -> Result<(), String> {
        let (rgba, (w, h)) = self.screenshot_rgba(name)?;
        write_png(path, &rgba, w, h)
    }

    /// As `screenshot`, the pixels.
    pub fn screenshot_rgba(&mut self, name: Option<&str>) -> Result<(Vec<u8>, (u32, u32)), String> {
        let output = match name {
            Some(name) => self.displays.named(name).ok_or_else(|| format!("no display {name}"))?,
            None => self.main_output().ok_or("no output")?.clone(),
        };
        // Upright, as screenshot_gles: a turned display's picture is the mode turned.
        let size = output.current_transform().transform_size(output.current_mode().ok_or("output has no mode")?.size);
        let scale = output.current_scale().fractional_scale();
        let (w, h) = (size.w as usize, size.h as usize);

        let mut renderer = PixmanRenderer::new().map_err(|e| e.to_string())?;
        let mut image = Image::new(FormatCode::A8R8G8B8, w, h, true).map_err(|_| "pixman image")?;
        {
            let mut framebuffer = renderer.bind(&mut image).map_err(|e| e.to_string())?;
            let elements = self.output_elements(&mut renderer, &output, scale);
            let mut damage = OutputDamageTracker::new(size, scale, Transform::Normal);
            damage.render_output(&mut renderer, &mut framebuffer, 0, &elements, clear()).map_err(|e| format!("{e:?}"))?;
        }
        Ok((pixman_rgba(&image), (w as u32, h as u32)))
    }

    /// The frame as the GPU draws it, windows' dmabufs included, upright whatever the rotation.
    pub fn screenshot_gles(&mut self, renderer: &mut GlesRenderer, output: &Output, path: &Path) -> Result<(), String> {
        let (rgba, (w, h)) = self.screenshot_gles_rgba(renderer, output)?;
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        write_png(path, &rgba, w, h)
    }

    /// As `screenshot_gles`, the pixels.
    pub fn screenshot_gles_rgba(&mut self, renderer: &mut GlesRenderer, output: &Output) -> Result<(Vec<u8>, (u32, u32)), String> {
        let mode = output.current_mode().ok_or("output has no mode")?.size;
        let size = output.current_transform().transform_size(mode);
        let scale = output.current_scale().fractional_scale();
        let elements = self.output_elements(renderer, output, scale);
        let mut texture: GlesTexture = renderer.create_buffer(Fourcc::Abgr8888, (size.w, size.h).into()).map_err(|e| e.to_string())?;
        let rgba = {
            let mut target = renderer.bind(&mut texture).map_err(|e| e.to_string())?;
            let mut damage = OutputDamageTracker::new(size, scale, Transform::Normal);
            damage.render_output(renderer, &mut target, 0, &elements, clear()).map_err(|e| format!("{e:?}"))?;
            gles_rgba(renderer, &target, size)?
        };
        Ok((rgba, (size.w as u32, size.h as u32)))
    }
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
    // GL reads rows bottom up; a mapping already flipped is the other way round.
    let flipped = mapping.flipped();
    let bytes = renderer.map_texture(&mapping).map_err(|e| e.to_string())?;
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
