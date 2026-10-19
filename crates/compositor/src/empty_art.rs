//! What an empty cell shows in the overview besides a plain slot (`overview.empty_style`): a
//! translucent pane, the same with the cell's name, frosted glass over the background picture
//! blurred, or a pattern of the accent's hues turned by the cell. Each is drawn once at the size
//! the zoom settles on and kept by `Paint`.

use std::hash::{Hash, Hasher};

use smithay::{
    backend::renderer::{ImportAll, ImportMem, Renderer},
    utils::{Logical, Rectangle, Size},
};

use crate::{
    render::ShellElement,
    text::{Label, Paint},
    theme::RADIUS_SMALL,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Style {
    Hole,
    Translucent,
    Frosted,
    Cover,
    Pattern,
}

impl Style {
    pub fn of(name: &str) -> Self {
        match name {
            "translucent" => Self::Translucent,
            "frosted" => Self::Frosted,
            "cover" => Self::Cover,
            "pattern" => Self::Pattern,
            _ => Self::Hole,
        }
    }
}

/// An empty place as `style` draws it: an empty cell, or the place a lifted tile left.
pub struct Pane<'a> {
    pub style: Style,
    /// The cell's, for the pattern.
    pub index: usize,
    /// The size it is baked at and stretched from.
    pub settled: Size<i32, Logical>,
    /// Nothing moves: frosted glass is cut finer.
    pub resting: bool,
    pub blurred: Option<&'a crate::wallpaper::Blurred>,
}

impl Pane<'_> {
    /// At `rect` on the screen `view`, front first.
    #[allow(clippy::too_many_arguments)]
    pub fn elements<R>(&self, paint: &mut Paint, renderer: &mut R, settings: &subline_config::Settings, view: Rectangle<i32, Logical>, rect: Rectangle<f64, Logical>, scale: f64, alpha: f32) -> Vec<ShellElement<R>>
    where
        R: Renderer + ImportAll + ImportMem,
        R::TextureId: Clone + Send + 'static,
    {
        let (settled, at) = (self.settled, rect.to_i32_round::<i32>());
        let radius = RADIUS_SMALL.min(settled.w / 2).min(settled.h / 2);
        let mut elements = Vec::new();
        if self.style == Style::Frosted
            && let Some(blurred) = self.blurred
        {
            let (dark, light) = (settings.number("overview.frost_dark"), settings.number("overview.frost_light"));
            elements.extend(rim(paint, settled, radius, scale, dark, light).shell_sized(renderer, at.loc, at.size, scale, alpha));
            // Cut anew wherever it is, finer once it rests: the glass stays over what lies under it.
            let place = Rectangle::new(rect.loc - view.loc.to_f64(), rect.size);
            let key = {
                let mut h = std::collections::hash_map::DefaultHasher::new();
                let p = place.to_i32_round::<i32>();
                ("frosted", blurred.id, (p.loc.x, p.loc.y, p.size.w, p.size.h), (settled.w, settled.h), self.resting).hash(&mut h);
                h.finish()
            };
            elements.extend(frosted(paint, key, blurred, place, settled, self.resting, radius, scale).shell_sized(renderer, at.loc, at.size, scale, alpha));
            return elements;
        }
        let slot = match self.style {
            Style::Hole => paint.rounded(settled, radius, crate::look::pal().hole, scale),
            _ => label(paint, self.style, self.index, settled, radius, scale),
        };
        elements.extend(slot.shell_sized(renderer, at.loc, at.size, scale, alpha));
        elements
    }
}

/// Cell `index`'s picture at `size`, drawn once per look.
pub fn label<'a>(paint: &'a mut Paint, style: Style, index: usize, size: Size<i32, Logical>, radius: i32, scale: f64) -> &'a Label {
    let accent = crate::look::pal().accent;
    let mut h = std::collections::hash_map::DefaultHasher::new();
    ("empty-art", style, if style == Style::Pattern { index } else { 0 }, size.w, size.h, radius, accent, crate::look::generation()).hash(&mut h);
    paint.figure(h.finish(), scale, || Label::from_svg(&svg(style, index, size, radius, accent), size, scale))
}

pub fn svg(style: Style, index: usize, size: Size<i32, Logical>, radius: i32, accent: [u8; 4]) -> String {
    let (w, h) = (size.w as f64, size.h as f64);
    let body = match style {
        Style::Hole => String::new(),
        Style::Translucent | Style::Cover => translucent(w, h, radius, 0.38),
        Style::Frosted => frost_rim(w, h, radius, 0.12, 0.16),
        Style::Pattern => pattern(index, w, h, radius, accent),
    };
    format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}">{body}</svg>"#)
}

/// A pane lit from the top with a bright rim, over `dark` of black.
fn translucent(w: f64, h: f64, r: i32, dark: f64) -> String {
    frost_rim(w, h, r, dark, 0.16)
}

/// The rim and sheen over frosted glass at `size`, darkened by `dark` and lit by `light`
/// (`overview.frost_dark`, `overview.frost_light`).
pub fn rim<'a>(paint: &'a mut Paint, size: Size<i32, Logical>, radius: i32, scale: f64, dark: f64, light: f64) -> &'a Label {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    ("frost-rim", size.w, size.h, radius, (dark * 1000.0) as i64, (light * 1000.0) as i64).hash(&mut h);
    paint.figure(h.finish(), scale, || {
        let svg = format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="{}" height="{}">{}</svg>"#, size.w, size.h, frost_rim(size.w as f64, size.h as f64, radius, dark, light));
        Label::from_svg(&svg, size, scale)
    })
}

fn frost_rim(w: f64, h: f64, r: i32, dark: f64, light: f64) -> String {
    format!(
        r##"<defs><linearGradient id="g" x1="0" y1="0" x2="0.35" y2="1"><stop offset="0" stop-color="#ffffff" stop-opacity="{l0}"/><stop offset="0.55" stop-color="#ffffff" stop-opacity="{l1}"/><stop offset="1" stop-color="#ffffff" stop-opacity="{l2}"/></linearGradient>
<linearGradient id="e" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="#ffffff" stop-opacity="0.45"/><stop offset="0.5" stop-color="#ffffff" stop-opacity="0.10"/><stop offset="1" stop-color="#ffffff" stop-opacity="0.25"/></linearGradient></defs>
<rect width="{w}" height="{h}" rx="{r}" fill="#0b0c10" fill-opacity="{dark}"/>
<rect width="{w}" height="{h}" rx="{r}" fill="url(#g)"/>
<rect x="0.75" y="0.75" width="{w2}" height="{h2}" rx="{r}" fill="none" stroke="url(#e)" stroke-width="1.5"/>"##,
        w2 = w - 1.5,
        h2 = h - 1.5,
        l0 = light,
        l1 = light * 0.4,
        l2 = light * 0.2,
    )
}

/// The blurred picture under a cell at `cell` (logical, from the screen's top left) on a screen
/// drawn at `scale`, rounded, at half the logical size of `size` (`fine`) or a quarter while it
/// moves: blurred, it needs no more. Kept by `key`, which is to tell the place.
pub fn frosted<'a>(paint: &'a mut Paint, key: u64, blurred: &crate::wallpaper::Blurred, cell: Rectangle<f64, Logical>, size: Size<i32, Logical>, fine: bool, radius: i32, scale: f64) -> &'a Label {
    use resvg::tiny_skia::{FillRule, FilterQuality, Paint as Brush, Pattern, Pixmap, Rect, SpreadMode, Transform, PathBuilder};
    paint.figure(key, 1.0, || {
        let div = if fine { 2 } else { 4 };
        let (bw, bh) = ((size.w / div).max(1) as u32, (size.h / div).max(1) as u32);
        let Some(mut pixmap) = Pixmap::new(bw, bh) else { return Label::from_svg("<svg/>", size, 1.0) };
        let (kx, ky) = (bw as f64 / cell.size.w.max(1.0), bh as f64 / cell.size.h.max(1.0));
        let k = blurred.step / scale;
        let transform = Transform::from_row((k * kx) as f32, 0.0, 0.0, (k * ky) as f32, (-cell.loc.x * kx) as f32, (-cell.loc.y * ky) as f32);
        let mut brush = Brush::default();
        brush.shader = Pattern::new(blurred.pixmap.as_ref(), SpreadMode::Pad, FilterQuality::Bilinear, 1.0, transform);
        brush.anti_alias = true;
        let r = (radius as f32 / div as f32).min(bw as f32 / 2.0).min(bh as f32 / 2.0);
        let (w, h) = (bw as f32, bh as f32);
        let mut path = PathBuilder::new();
        path.move_to(r, 0.0);
        path.line_to(w - r, 0.0);
        path.quad_to(w, 0.0, w, r);
        path.line_to(w, h - r);
        path.quad_to(w, h, w - r, h);
        path.line_to(r, h);
        path.quad_to(0.0, h, 0.0, h - r);
        path.line_to(0.0, r);
        path.quad_to(0.0, 0.0, r, 0.0);
        path.close();
        if let (Some(path), Some(_)) = (path.finish(), Rect::from_xywh(0.0, 0.0, w, h)) {
            pixmap.fill_path(&path, &brush, FillRule::Winding, Transform::identity(), None);
        }
        let bgra: Vec<u8> = pixmap.data().chunks_exact(4).flat_map(|p| [p[2], p[1], p[0], p[3]]).collect();
        Label::from_pixels(&bgra, (bw as i32, bh as i32), size)
    })
}

/// Hue, saturation, lightness (0..1 each) as `#rrggbb`.
fn hsl(h: f64, s: f64, l: f64) -> String {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let hp = h.rem_euclid(1.0) * 6.0;
    let x = c * (1.0 - (hp % 2.0 - 1.0).abs());
    let (r, g, b) = match hp as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = l - c / 2.0;
    let to = |v: f64| ((v + m).clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("#{:02x}{:02x}{:02x}", to(r), to(g), to(b))
}

fn hue_of([r, g, b, _]: [u8; 4]) -> f64 {
    let (r, g, b) = (r as f64 / 255.0, g as f64 / 255.0, b as f64 / 255.0);
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let d = max - min;
    if d == 0.0 {
        return 0.6;
    }
    let h = if max == r { ((g - b) / d).rem_euclid(6.0) } else if max == g { (b - r) / d + 2.0 } else { (r - g) / d + 4.0 };
    h / 6.0
}

/// Soft light of three hues from the accent's, turned further for each cell, under a fine
/// figure that changes with the cell: dots, rings or lines.
fn pattern(index: usize, w: f64, h: f64, r: i32, accent: [u8; 4]) -> String {
    let base = hue_of(accent) + index as f64 * 0.13;
    let colors = [hsl(base, 0.65, 0.55), hsl(base + 0.12, 0.6, 0.5), hsl(base - 0.1, 0.55, 0.45)];
    let spots = [(0.2, 0.25, 0.75), (0.85, 0.35, 0.65), (0.45, 0.95, 0.8)];
    let mut defs = String::new();
    let mut glow = String::new();
    for (i, ((x, y, k), c)) in spots.iter().zip(&colors).enumerate() {
        let turn = (index % 4) as f64 * 0.17;
        let (x, y) = ((x + turn).rem_euclid(1.0), (y + turn * 0.6).rem_euclid(1.0));
        defs += &format!(r#"<radialGradient id="s{i}" cx="{x}" cy="{y}" r="{k}"><stop offset="0" stop-color="{c}" stop-opacity="0.55"/><stop offset="1" stop-color="{c}" stop-opacity="0"/></radialGradient>"#);
        glow += &format!(r#"<rect width="{w}" height="{h}" fill="url(#s{i})"/>"#);
    }
    let unit = (w.min(h) / 14.0).max(4.0);
    let figure = match index % 3 {
        0 => {
            defs += &format!(r##"<pattern id="p" width="{unit}" height="{unit}" patternUnits="userSpaceOnUse"><circle cx="{c}" cy="{c}" r="{d}" fill="#ffffff" fill-opacity="0.22"/></pattern>"##, c = unit / 2.0, d = unit / 14.0);
            format!(r#"<rect width="{w}" height="{h}" fill="url(#p)"/>"#)
        }
        1 => (1..12)
            .map(|i| format!(r##"<circle cx="{}" cy="{}" r="{}" fill="none" stroke="#ffffff" stroke-opacity="{:.3}" stroke-width="1"/>"##, w * 0.78, h * 0.3, i as f64 * unit * 1.1, 0.2 - i as f64 * 0.014))
            .collect(),
        _ => (-20..20)
            .map(|i| {
                let x = i as f64 * unit * 1.2;
                format!(r##"<line x1="{x}" y1="0" x2="{}" y2="{h}" stroke="#ffffff" stroke-opacity="0.08" stroke-width="1"/>"##, x + h * 0.6)
            })
            .collect(),
    };
    format!(
        r##"<defs><clipPath id="c"><rect width="{w}" height="{h}" rx="{r}"/></clipPath>{defs}</defs>
<g clip-path="url(#c)"><rect width="{w}" height="{h}" fill="#101218" fill-opacity="0.9"/>{glow}{figure}</g>
<rect x="0.5" y="0.5" width="{w1}" height="{h1}" rx="{r}" fill="none" stroke="#ffffff" stroke-opacity="0.12" stroke-width="1"/>"##,
        w1 = w - 1.0,
        h1 = h - 1.0,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_style_is_a_picture_and_patterns_differ_by_cell() {
        let size = Size::from((320, 200));
        for style in [Style::Translucent, Style::Frosted, Style::Cover, Style::Pattern] {
            let svg = svg(style, 0, size, 12, [230, 60, 60, 255]);
            assert!(resvg::usvg::Tree::from_str(&svg, &Default::default()).is_ok(), "{style:?}: {svg}");
        }
        assert_ne!(svg(Style::Pattern, 0, size, 12, [230, 60, 60, 255]), svg(Style::Pattern, 1, size, 12, [230, 60, 60, 255]));
        assert_eq!(hsl(0.0, 1.0, 0.5), "#ff0000");
        assert!((hue_of([0, 0, 255, 255]) - 2.0 / 3.0).abs() < 1e-9);
    }
}

