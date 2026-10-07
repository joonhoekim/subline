use std::{fs::File, io::BufWriter, path::Path};

use smithay::{
    backend::renderer::{Bind, damage::OutputDamageTracker, pixman::PixmanRenderer},
    desktop::space::space_render_elements,
    reexports::pixman::{FormatCode, Image},
    utils::Transform,
};

use crate::state::Subline;

impl Subline {
    /// Renders on the CPU from the clients' shm buffers, so it works the same under every backend.
    pub fn screenshot(&self, path: &Path) -> Result<(), String> {
        let output = self.space.outputs().next().ok_or("no output")?;
        let mode = output.current_mode().ok_or("output has no mode")?;
        let scale = output.current_scale().fractional_scale();
        let (w, h) = (mode.size.w as usize, mode.size.h as usize);

        let mut renderer = PixmanRenderer::new().map_err(|e| e.to_string())?;
        let mut image = Image::new(FormatCode::A8R8G8B8, w, h, true).map_err(|_| "pixman image")?;
        {
            let mut framebuffer = renderer.bind(&mut image).map_err(|e| e.to_string())?;
            let elements = space_render_elements(&mut renderer, [&self.space], output, 1.0).map_err(|e| e.to_string())?;
            let mut damage = OutputDamageTracker::new(mode.size, scale, Transform::Normal);
            damage
                .render_output(&mut renderer, &mut framebuffer, 0, &elements, [0.05, 0.05, 0.05, 1.0])
                .map_err(|e| format!("{e:?}"))?;
        }

        let stride = image.stride() / 4;
        // Safety: the image owns w×h pixels at `stride` u32s per row and nothing else touches it here.
        let pixels = unsafe { std::slice::from_raw_parts(image.data(), stride * h) };
        let mut rgba = Vec::with_capacity(w * h * 4);
        for row in pixels.chunks(stride) {
            for &p in &row[..w] {
                rgba.extend_from_slice(&[(p >> 16) as u8, (p >> 8) as u8, p as u8, (p >> 24) as u8]);
            }
        }

        let file = File::create(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let mut encoder = png::Encoder::new(BufWriter::new(file), w as u32, h as u32);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
        writer.write_image_data(&rgba).map_err(|e| e.to_string())
    }
}
