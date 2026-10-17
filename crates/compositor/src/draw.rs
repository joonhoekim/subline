use smithay::{
    backend::renderer::{
        ImportAll, ImportMem, Renderer,
        element::{
            Kind,
            solid::{SolidColorBuffer, SolidColorRenderElement},
            utils::CropRenderElement,
        },
    },
    utils::{Logical, Physical, Point, Rectangle, Size},
};

use crate::{icons::Icon, render::ShellElement, text::{Label, Paint}};

impl Label {
    pub fn shell<R>(&self, renderer: &mut R, loc: Point<i32, Logical>, scale: f64, alpha: f32) -> Option<ShellElement<R>>
    where
        R: Renderer + ImportAll + ImportMem,
        R::TextureId: Clone + Send + 'static,
    {
        self.element(renderer, loc, scale, alpha).map(ShellElement::Memory)
    }

    pub fn shell_sized<R>(&self, renderer: &mut R, loc: Point<i32, Logical>, size: Size<i32, Logical>, scale: f64, alpha: f32) -> Option<ShellElement<R>>
    where
        R: Renderer + ImportAll + ImportMem,
        R::TextureId: Clone + Send + 'static,
    {
        self.element_sized(renderer, loc, size, scale, alpha).map(ShellElement::Memory)
    }

    /// Where it sits centered in `rect`.
    pub fn centered_in(&self, rect: Rectangle<i32, Logical>) -> Point<i32, Logical> {
        rect.loc + Point::from(((rect.size.w - self.size.w) / 2, (rect.size.h - self.size.h) / 2))
    }
}

impl Icon {
    pub fn shell<R>(&self, renderer: &mut R, rect: Rectangle<i32, Logical>, scale: f64, alpha: f32) -> Option<ShellElement<R>>
    where
        R: Renderer + ImportAll + ImportMem,
        R::TextureId: Clone + Send + 'static,
    {
        self.element(renderer, rect, scale, alpha).map(ShellElement::Memory)
    }
}

/// `text` centered in `rect`.
#[allow(clippy::too_many_arguments)]
pub fn centered<R>(paint: &mut Paint, renderer: &mut R, text: &str, font: f32, color: [u8; 4], rect: Rectangle<i32, Logical>, scale: f64, alpha: f32) -> Option<ShellElement<R>>
where
    R: Renderer + ImportAll + ImportMem,
    R::TextureId: Clone + Send + 'static,
{
    let label = paint.label(text, font, color, scale);
    label.shell(renderer, label.centered_in(rect), scale, alpha)
}

/// A straight colour premultiplied by its alpha, as the shell's shapes take it.
pub fn premultiplied(c: [u8; 4]) -> [u8; 4] {
    let a = c[3] as u32;
    [(c[0] as u32 * a / 255) as u8, (c[1] as u32 * a / 255) as u8, (c[2] as u32 * a / 255) as u8, c[3]]
}

/// A pill (or a badge): `text` centered on a shape rounded to half its height.
#[allow(clippy::too_many_arguments)]
pub fn pill<R>(paint: &mut Paint, renderer: &mut R, text: &str, font: f32, color: [u8; 4], bg: [u8; 4], rect: Rectangle<i32, Logical>, scale: f64, alpha: f32) -> Vec<ShellElement<R>>
where
    R: Renderer + ImportAll + ImportMem,
    R::TextureId: Clone + Send + 'static,
{
    let mut elements: Vec<_> = centered(paint, renderer, text, font, color, rect, scale, alpha).into_iter().collect();
    elements.extend(paint.rounded(rect.size, rect.size.h / 2, bg, scale).shell(renderer, rect.loc, scale, alpha));
    elements
}

/// A close button: × on a disc filling `circle`.
pub fn close_disc<R>(paint: &mut Paint, renderer: &mut R, circle: Rectangle<i32, Logical>, font: f32, bg: [u8; 4], scale: f64, alpha: f32) -> Vec<ShellElement<R>>
where
    R: Renderer + ImportAll + ImportMem,
    R::TextureId: Clone + Send + 'static,
{
    let mut elements: Vec<_> = centered(paint, renderer, "×", font, crate::look::pal().white, circle, scale, alpha).into_iter().collect();
    elements.extend(paint.rounded(circle.size, circle.size.w / 2, bg, scale).shell(renderer, circle.loc, scale, alpha));
    elements
}

pub const MENU_W: i32 = 220;
pub const MENU_PAD: i32 = 6;
const MENU_TITLE: i32 = 40;
const MENU_ROW: i32 = 56;
/// Between a menu and what it is for.
pub const MENU_GAP: i32 = 8;

/// A menu of `rows` finger-sized rows under its title, its panel `MENU_W` wide from `x`: above
/// the line `y` when `up`, else below it. The panel and each row.
pub fn menu_place(x: i32, y: i32, rows: usize, up: bool) -> (Rectangle<i32, Logical>, Vec<Rectangle<i32, Logical>>) {
    let h = 2 * MENU_PAD + MENU_TITLE + rows as i32 * MENU_ROW;
    let top = if up { y - MENU_GAP - h } else { y + MENU_GAP };
    let panel = Rectangle::new((x, top).into(), (MENU_W, h).into());
    let rows = (0..rows as i32).map(|i| Rectangle::new((x + MENU_PAD, top + MENU_PAD + MENU_TITLE + i * MENU_ROW).into(), (MENU_W - 2 * MENU_PAD, MENU_ROW).into())).collect();
    (panel, rows)
}

/// A menu placed by `menu_place`: its title, its rows' words, the row a finger is on shaded.
pub fn menu<R>(paint: &mut Paint, renderer: &mut R, panel: Rectangle<i32, Logical>, title: &str, rows: &[(Rectangle<i32, Logical>, String)], pressed: Option<usize>, scale: f64) -> Vec<ShellElement<R>>
where
    R: Renderer + ImportAll + ImportMem,
    R::TextureId: Clone + Send + 'static,
{
    use crate::theme::{FONT, RADIUS};
    let pal = crate::look::pal();
    let mut elements = Vec::new();
    let title = paint.fit(title, FONT, MENU_W - 4 * MENU_PAD);
    let label = paint.block(&title, FONT, pal.muted, scale, crate::text::Block { width: 0, lines: 1, bold: true });
    let loc = Point::from((panel.loc.x + 3 * MENU_PAD, panel.loc.y + MENU_PAD + (MENU_TITLE - label.size.h) / 2));
    elements.extend(label.shell(renderer, loc, scale, 1.0));
    let mut shades = Vec::new();
    for (i, (row, text)) in rows.iter().enumerate() {
        let text = paint.fit(text, FONT, row.size.w - 4 * MENU_PAD);
        let label = paint.label(&text, FONT, pal.white, scale);
        let loc = Point::from((row.loc.x + 2 * MENU_PAD, row.loc.y + (row.size.h - label.size.h) / 2));
        elements.extend(label.shell(renderer, loc, scale, 1.0));
        if pressed == Some(i) {
            shades.extend(paint.rounded(row.size, crate::parts::radius(RADIUS - MENU_PAD), pal.raised, scale).shell(renderer, row.loc, scale, 1.0));
        }
    }
    elements.extend(shades);
    elements.extend(paint.rounded(panel.size, crate::parts::radius(RADIUS), pal.panel_bg, scale).shell(renderer, panel.loc, scale, 1.0));
    elements
}

/// What stands for an app without an icon: the first letter of its name, on a shape if it has one.
pub struct Initial<'a> {
    pub name: &'a str,
    pub font: f32,
    /// The shape's color and corner radius.
    pub tile: Option<([u8; 4], i32)>,
}

pub fn initial_of(name: &str) -> String {
    name.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default()
}

/// The color an app without an icon is shown in, premultiplied.
pub fn app_tile_color(name: Option<&str>) -> [u8; 4] {
    crate::icons::app_color(name).map(|c| (c * 255.0) as u8)
}

/// An app's icon filling `rect`, or else its initial; nothing while neither is given.
#[allow(clippy::too_many_arguments)]
pub fn app_mark<R>(paint: &mut Paint, renderer: &mut R, icon: Option<&Icon>, initial: Option<Initial>, rect: Rectangle<i32, Logical>, scale: f64, alpha: f32) -> Vec<ShellElement<R>>
where
    R: Renderer + ImportAll + ImportMem,
    R::TextureId: Clone + Send + 'static,
{
    if let Some(icon) = icon {
        return icon.shell(renderer, rect, scale, alpha).into_iter().collect();
    }
    let Some(initial) = initial else { return Vec::new() };
    // On a tile the initial stands for the app's icon, which no look recolours.
    let ink = if initial.tile.is_some() { crate::theme::WHITE } else { crate::look::pal().white };
    let mut elements: Vec<_> = centered(paint, renderer, &initial_of(initial.name), initial.font, ink, rect, scale, alpha).into_iter().collect();
    if let Some((color, radius)) = initial.tile {
        elements.extend(paint.rounded(rect.size, radius, color, scale).shell(renderer, rect.loc, scale, alpha));
    }
    elements
}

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

/// `rect` filled with a shape rounded by `radius` (`color` premultiplied RGBA), for a big one
/// whose size keeps changing (a panel growing to its page): its ends are cut from small shapes
/// and its middle is `middle` filled, the same pixels as the whole shape without rasterizing
/// millions of them at every size.
#[allow(clippy::too_many_arguments)]
pub fn rounded_slab<R>(paint: &mut Paint, renderer: &mut R, middle: &mut SolidColorBuffer, rect: Rectangle<i32, Logical>, radius: i32, color: [u8; 4], scale: f64, alpha: f32) -> Vec<ShellElement<R>>
where
    R: Renderer + ImportAll + ImportMem,
    R::TextureId: Clone + Send + 'static,
{
    let Size { w, h, .. } = rect.size;
    let small = (w as f64 * h as f64 * scale * scale) < (256 * 256) as f64;
    if small || radius <= 0 || h <= 2 * radius || w < 2 * radius {
        return paint.rounded(rect.size, radius, color, scale).shell(renderer, rect.loc, scale, alpha).into_iter().collect();
    }
    let cap = Size::from((w, radius));
    let rows = (radius as f64 * scale).round() as i32;
    let mut elements = Vec::new();
    // Rows counted from a rounded shape's end are the same at any height past both corners. The
    // bottom end comes from a shape a pixel taller so that its buffer, and so its element id, is
    // its own.
    let top = paint.rounded((w, 2 * radius).into(), radius, color, scale);
    elements.extend(top.element_rows(renderer, 0..rows, rect.loc, cap, scale, alpha).map(ShellElement::Memory));
    let bottom = paint.rounded((w, 2 * radius + 1).into(), radius, color, scale);
    let end = bottom.pixel_height();
    let at = rect.loc + Point::from((0, h - radius));
    elements.extend(bottom.element_rows(renderer, end - rows..end, at, cap, scale, alpha).map(ShellElement::Memory));
    let [r, g, b, a] = color.map(|c| c as f32 / 255.0);
    middle.update((w, h - 2 * radius), [r, g, b, a]);
    let loc = (rect.loc + Point::from((0, radius))).to_physical_precise_round(scale);
    elements.push(ShellElement::Solid(SolidColorRenderElement::from_buffer(middle, loc, scale, alpha, Kind::Unspecified)));
    elements
}

/// A sparkline as bars `step` apart, the newest at the right: each of `values` (0..=`max`) a bar
/// `bar` wide up from `rect`'s bottom, at least 1 px tall so a quiet stretch still shows; only as
/// many of the latest as fit.
pub fn spark_bars(values: impl DoubleEndedIterator<Item = f64>, max: f64, rect: Rectangle<i32, Logical>, step: i32, bar: i32) -> Vec<Rectangle<i32, Logical>> {
    let fit = (rect.size.w / step.max(1)).max(0) as usize;
    let right = rect.loc.x + rect.size.w;
    values
        .rev()
        .take(fit)
        .enumerate()
        .map(|(k, v)| {
            let h = ((v / max).clamp(0.0, 1.0) * rect.size.h as f64).round().max(1.0) as i32;
            Rectangle::new((right - k as i32 * step - bar, rect.loc.y + rect.size.h - h).into(), (bar, h).into())
        })
        .collect()
}

pub fn spark<R>(paint: &mut crate::text::Paint, renderer: &mut R, bars: &[Rectangle<i32, Logical>], color: [u8; 4], scale: f64) -> Vec<ShellElement<R>>
where
    R: Renderer + ImportAll + ImportMem,
    R::TextureId: Clone + Send + 'static,
{
    bars.iter().filter_map(|r| paint.rounded(r.size, 0, color, scale).element(renderer, r.loc, scale, 1.0).map(ShellElement::Memory)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spark_bars_stand_on_the_bottom_newest_at_the_right() {
        let rect = Rectangle::new((10, 100).into(), (20, 40).into());
        let bars = spark_bars([100.0, 0.0, 50.0, 25.0, 200.0, 50.0].into_iter(), 100.0, rect, 4, 3);
        assert_eq!(bars.len(), 5, "as many as fit");
        assert_eq!(bars[0], Rectangle::new((27, 120).into(), (3, 20).into()), "the newest, half tall, at the right");
        assert_eq!(bars[1], Rectangle::new((23, 100).into(), (3, 40).into()), "over the top is the top");
        assert_eq!(bars[3].size.h, 20);
        assert_eq!(bars[4].size.h, 1, "zero still shows");
        assert_eq!(bars[4].loc.x, 11);
        assert!(bars.iter().all(|b| b.loc.y + b.size.h == 140));
        assert!(spark_bars(std::iter::empty(), 100.0, rect, 4, 3).is_empty());
    }
}
