//! Pictures a theme for the eye: `cargo run -p subline-cursor --example sheet -- OUT.png NAME [PX]`.
//! NAME is a built-in theme, one's own, an installed one, or the path of a `theme.toml`. The first
//! row is every shape; each one below is a shape's frames, then those while it moves, then those
//! as it comes to rest.

use subline_cursor::{Colours, Cursors, Image, Part, SHAPES};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [out, name, rest @ ..] = &args[..] else {
        return Err("OUT.png NAME [PX]".into());
    };
    let px: u32 = rest.first().map_or(Ok(48), |n| n.parse())?;
    let mut theme = if name.ends_with(".toml") {
        Cursors::Drawn(subline_cursor::read(name.as_ref())?)
    } else {
        subline_cursor::load(name)?
    };
    let colours = Colours::default();
    let mut rows: Vec<Vec<Image>> = Vec::new();
    let mut shapes: Vec<Image> = Vec::new();
    for shape in SHAPES {
        let own = match &theme {
            Cursors::Drawn(theme) => theme.has(shape.icon),
            Cursors::Installed(_) => true,
        };
        if !own {
            continue;
        }
        shapes.extend(theme.image(shape.icon, Part::Frames, 0, px, &colours));
        let timing = theme.timing(shape.icon, px);
        let counts = [
            (Part::Frames, timing.frames.len()),
            (Part::Moving, timing.moving.len()),
            (Part::Rest, timing.rest.len()),
        ];
        if counts.iter().map(|(_, n)| n).sum::<usize>() > 1 {
            let frames = counts
                .into_iter()
                .flat_map(|(part, n)| (0..n).map(move |i| (part, i)))
                .filter_map(|(part, i)| theme.image(shape.icon, part, i, px, &colours));
            rows.push(frames.collect());
        }
    }
    let across = 12;
    let mut all: Vec<Vec<Image>> = shapes.chunks(across).map(<[Image]>::to_vec).collect();
    all.extend(
        rows.iter()
            .flat_map(|r| r.chunks(across))
            .map(<[Image]>::to_vec),
    );
    let cell = all
        .iter()
        .flatten()
        .map(|i| i.width.max(i.height))
        .max()
        .unwrap_or(1)
        + 12;
    let (w, h) = (cell * across as u32, cell * all.len() as u32);
    // Half on light, half on dark, as a cursor is seen on both.
    let mut data: Vec<u8> = (0..w * h)
        .flat_map(|i| {
            let light = (i % w) / cell % 2 == 0;
            [if light { 0xe8 } else { 0x38 }; 3]
        })
        .collect();
    for (y, row) in all.iter().enumerate() {
        for (x, image) in row.iter().enumerate() {
            let (left, top) = (x as u32 * cell + 6, y as u32 * cell + 6);
            for (i, p) in image.rgba.as_chunks::<4>().0.iter().enumerate() {
                let (px, py) = (left + i as u32 % image.width, top + i as u32 / image.width);
                let at = ((py * w + px) * 3) as usize;
                for c in 0..3 {
                    let under = data[at + c] as u32 * (255 - p[3] as u32) / 255;
                    data[at + c] = (p[c] as u32 + under).min(255) as u8;
                }
            }
        }
    }
    let mut encoder = png::Encoder::new(std::fs::File::create(out)?, w, h);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header()?.write_image_data(&data)?;
    Ok(())
}
