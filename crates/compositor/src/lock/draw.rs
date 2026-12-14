//! What every lock style draws with: dot-matrix and shell text, rows of dots, rounded shapes,
//! pictures drawn from SVG, status glyphs, app icons from the icon theme, and the pieces A–D
//! share (the status row, the hint, the person's initial, the password field).

use std::hash::{DefaultHasher, Hash, Hasher};

use smithay::utils::{Logical, Point, Rectangle, Size};

use super::model::{Model, Panel};
use crate::{parts::figures as figure, render::ShellElement, status::Glyph, text::Label};

pub const FG: [u8; 4] = [235, 235, 235, 255];
pub const MUTED: [u8; 4] = [160, 163, 170, 255];
pub const FAINT: [u8; 4] = [128, 131, 138, 255];
pub const ACCENT: [u8; 4] = [53, 132, 228, 255];
pub const FIELD: [u8; 4] = [44, 47, 53, 255];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    Left,
    Right,
    Centre,
}

/// What a style draws, in logical px of the display.
#[derive(Debug, Clone, PartialEq)]
pub enum Item {
    /// Dot-matrix text, its top at `top`, starting (or ending, `Right`) at `x`.
    Numeral {
        text: String,
        pitch: f64,
        color: [u8; 4],
        x: i32,
        top: i32,
        align: Align,
    },
    /// The same in the look's numerals: dots or seven segments.
    Figures {
        text: String,
        pitch: f64,
        color: [u8; 4],
        x: i32,
        top: i32,
        align: Align,
    },
    Text {
        text: String,
        size: f32,
        color: [u8; 4],
        x: i32,
        mid: i32,
        align: Align,
    },
    /// A row of round dots across `rect`, one colour each.
    Dots {
        rect: Rectangle<i32, Logical>,
        colors: Vec<[u8; 4]>,
    },
    /// Rounded at half its height.
    Bar {
        rect: Rectangle<i32, Logical>,
        color: [u8; 4],
    },
    /// Straight colour (not premultiplied).
    Round {
        rect: Rectangle<i32, Logical>,
        radius: i32,
        color: [u8; 4],
    },
    /// An SVG of `rect`'s size, drawn at `detail` of the display's pixels and stretched.
    Picture {
        rect: Rectangle<i32, Logical>,
        svg: String,
        detail: f64,
    },
    Glyph {
        glyph: Glyph,
        rect: Rectangle<i32, Logical>,
    },
    /// An app's icon from the icon theme, or its initial on a tile.
    Icon {
        name: Option<String>,
        initial: String,
        rect: Rectangle<i32, Logical>,
    },
    /// The display's background picture, when it has one; `instead` when not.
    Wallpaper {
        rect: Rectangle<i32, Logical>,
        instead: Vec<Item>,
    },
    /// A plain colour, its opacity free to change every frame.
    Solid {
        rect: Rectangle<i32, Logical>,
        color: [u8; 4],
    },
    /// What lies behind `rect` darkened by `DIM`, and blurred where `lock.blur` asks and the GPU
    /// draws.
    Shade { rect: Rectangle<i32, Logical> },
}

/// How dark a shade is.
const DIM: f32 = 0.45;

/// A shade's blur, as glass that only blurs.
const FROST: subline_look::Glass = subline_look::Glass {
    material: subline_look::Material::Frosted,
    blur: 20.0,
    refraction: 0.0,
    rim: 0.0,
    opacity: 0.0,
    fallback: "",
};

/// Each item with its opacity, the topmost first.
pub type Items = Vec<(Item, f32)>;

/// A hundredth of the shorter side: the studies' unit.
pub fn unit(view: Rectangle<i32, Logical>) -> f64 {
    view.size.w.min(view.size.h) as f64 / 100.0
}

pub fn px(v: f64) -> i32 {
    v.round() as i32
}

pub fn svg(size: Size<i32, Logical>, body: &str) -> String {
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 {w} {h}">{body}</svg>"#,
        w = size.w.max(1),
        h = size.h.max(1)
    )
}

pub fn rgb(c: [u8; 4]) -> String {
    format!("rgb({},{},{})", c[0], c[1], c[2])
}

/// Text whose top is at `top`: its middle, as the shell's line is 1.25 of its size.
pub fn mid_of(top: i32, size: f64) -> i32 {
    top + px(size * 1.25 / 2.0)
}

/// A vertical gradient over `rect`, `top` to `bottom`.
pub fn gradient(rect: Rectangle<i32, Logical>, top: [u8; 4], bottom: [u8; 4]) -> Item {
    let body = format!(
        r#"<defs><linearGradient id="g" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="{}"/><stop offset="1" stop-color="{}"/></linearGradient></defs><rect width="100%" height="100%" fill="url(#g)"/>"#,
        rgb(top),
        rgb(bottom)
    );
    Item::Picture {
        rect,
        svg: svg(rect.size, &body),
        detail: 0.125,
    }
}

/// The studies' evening sky, for a style that shows the background picture where there is none.
pub fn dusk(rect: Rectangle<i32, Logical>) -> Item {
    let body = r##"<defs><radialGradient id="g" cx="0.3" cy="0.18" r="1" gradientTransform="translate(0.3 0.18) scale(1.2 0.7) translate(-0.3 -0.18)"><stop offset="0" stop-color="#3a5a8c"/><stop offset="0.45" stop-color="#1d2a44"/><stop offset="1" stop-color="#0f1420"/></radialGradient></defs><rect width="100%" height="100%" fill="url(#g)"/>"##;
    Item::Picture {
        rect,
        svg: svg(rect.size, body),
        detail: 0.125,
    }
}

/// The background picture, or the evening sky; shaded as far as `shade` (0..1).
pub fn backdrop(items: &mut Items, view: Rectangle<i32, Logical>, shade: f32) {
    items.push((Item::Shade { rect: view }, shade.min(1.0)));
    items.push((
        Item::Wallpaper {
            rect: view,
            instead: vec![dusk(view)],
        },
        1.0,
    ));
}

/// The row along the top: Wi-Fi (or the clock, unlocking) on the left, the battery on the right.
pub fn status_row(
    items: &mut Items,
    m: &Model,
    view: Rectangle<i32, Logical>,
    clock: bool,
    alpha: f32,
) {
    let u = unit(view);
    let size = 2.6 * u;
    let mid = view.loc.y + px(2.2 * u) + px(size * 0.6);
    let (left, right) = (
        view.loc.x + px(4.0 * u),
        view.loc.x + view.size.w - px(4.0 * u),
    );
    let color = [235, 235, 235, 217];
    if clock {
        items.push((
            Item::Text {
                text: m.clock.clone(),
                size: size as f32,
                color,
                x: left,
                mid,
                align: Align::Left,
            },
            alpha,
        ));
    } else if let Some(glyph) = m.wifi {
        let base = glyph.size();
        let k = size * 0.8 / base.h.max(1) as f64;
        let s = Size::from((px(base.w as f64 * k), px(base.h as f64 * k)));
        items.push((
            Item::Glyph {
                glyph,
                rect: Rectangle::new((left, mid - s.h / 2).into(), s),
            },
            alpha,
        ));
    }
    if let Some(b) = m.battery {
        items.push((
            Item::Text {
                text: format!("{b}%"),
                size: size as f32,
                color,
                x: right,
                mid,
                align: Align::Right,
            },
            alpha,
        ));
    }
}

/// "위로 밀어 풀기" over a handle, at the bottom.
pub fn hint(
    items: &mut Items,
    view: Rectangle<i32, Logical>,
    text: String,
    color: [u8; 4],
    handle: [u8; 4],
    alpha: f32,
) {
    let u = unit(view);
    let bar = Size::from((px(14.0 * u), px(1.1 * u).max(2)));
    let bottom = view.loc.y + view.size.h - px(4.0 * u);
    let rect = Rectangle::new(
        (view.loc.x + (view.size.w - bar.w) / 2, bottom - bar.h).into(),
        bar,
    );
    items.push((
        Item::Bar {
            rect,
            color: handle,
        },
        alpha,
    ));
    let mid = rect.loc.y - px(1.6 * u) - px(2.6 * u * 0.6);
    items.push((
        Item::Text {
            text,
            size: (2.6 * u) as f32,
            color,
            x: view.loc.x + view.size.w / 2,
            mid,
            align: Align::Centre,
        },
        alpha,
    ));
}

/// The person's initial in a circle `d` across, its top at `top`, centred on `x`.
pub fn avatar(items: &mut Items, m: &Model, x: i32, top: i32, d: i32, alpha: f32) {
    let rect = Rectangle::new((x - d / 2, top).into(), (d, d).into());
    items.push((
        Item::Text {
            text: m.initial(),
            size: (d as f64 * 0.4) as f32,
            color: [255, 255, 255, 255],
            x,
            mid: top + d / 2,
            align: Align::Centre,
        },
        alpha,
    ));
    let body = r##"<defs><linearGradient id="g" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="#5b7fb5"/><stop offset="1" stop-color="#2e4466"/></linearGradient></defs><circle cx="50%" cy="50%" r="50%" fill="url(#g)"/>"##;
    items.push((
        Item::Picture {
            rect,
            svg: svg(rect.size, body),
            detail: 1.0,
        },
        alpha,
    ));
}

/// The rounded password field: a dot for each character typed and the caret, shaken sideways
/// by a wrong one; under it, why it waits.
pub fn field(
    items: &mut Items,
    panel: &Panel,
    rect: Rectangle<i32, Logical>,
    u: f64,
    accent: [u8; 4],
    alpha: f32,
) {
    let border = px(0.3 * u).max(1);
    let shake = px(panel.shake * 1.5 * 1.8 * u);
    let dot = px(1.8 * u).max(2);
    let gap = px(1.6 * u);
    let mut x = rect.loc.x + px(3.5 * u) + shake;
    let room = rect.loc.x + rect.size.w - px(3.5 * u);
    let fits = ((room - x + gap) / (dot + gap)).max(0) as usize;
    let n = panel.typed.min(fits);
    if n > 0 {
        let w = n as i32 * (dot + gap) - gap;
        // A dot's own pitch: `figure::dots` spreads them over the width.
        let pitch_w = n as i32 * (dot + gap);
        items.push((
            Item::Dots {
                rect: Rectangle::new(
                    (x, rect.loc.y + (rect.size.h - dot) / 2).into(),
                    (pitch_w, dot).into(),
                ),
                colors: vec![FG; n],
            },
            alpha,
        ));
        x += w + gap;
    }
    let caret = Size::from((px(0.35 * u).max(1), px(4.4 * u)));
    items.push((
        Item::Round {
            rect: Rectangle::new((x, rect.loc.y + (rect.size.h - caret.h) / 2).into(), caret),
            radius: 0,
            color: accent,
        },
        alpha,
    ));
    let inner = Rectangle::new(
        (rect.loc.x + border, rect.loc.y + border).into(),
        (rect.size.w - 2 * border, rect.size.h - 2 * border).into(),
    );
    items.push((
        Item::Bar {
            rect: inner,
            color: FIELD,
        },
        alpha,
    ));
    items.push((
        Item::Bar {
            rect,
            color: accent,
        },
        alpha,
    ));
    if let Some(note) = &panel.note {
        let size = 2.4 * u;
        items.push((
            Item::Text {
                text: note.clone(),
                size: size as f32,
                color: MUTED,
                x: rect.loc.x + rect.size.w / 2,
                mid: rect.loc.y + rect.size.h + px(2.4 * u) + px(size * 0.6),
                align: Align::Centre,
            },
            alpha,
        ));
    }
}

fn aligned(x: i32, w: i32, align: Align) -> i32 {
    match align {
        Align::Left => x,
        Align::Right => x - w,
        Align::Centre => x - w / 2,
    }
}

fn key(what: impl Hash) -> u64 {
    let mut h = DefaultHasher::new();
    what.hash(&mut h);
    h.finish()
}

/// Draws the display's background picture into a rectangle at an alpha.
pub type Wallpaper<'a, R> =
    dyn FnMut(&mut R, Rectangle<i32, Logical>, f32) -> Option<ShellElement<R>> + 'a;

/// What drawing needs beside the renderer.
pub struct Tools<'a, R: smithay::backend::renderer::Renderer> {
    pub paint: &'a mut crate::text::Paint,
    pub icons: &'a mut crate::icons::Icons,
    /// Plain colours, one a solid item, kept from frame to frame.
    pub solids: &'a mut crate::draw::Solids,
    /// The display's background picture, when it has one.
    pub wallpaper: &'a mut Wallpaper<'a, R>,
    /// `lock.blur`: a shade blurs what it darkens.
    pub blur: bool,
}

/// What a lock text of `size` is set at, before the text scale `ts`: a style sizes its text by
/// the display and lays it out at that size, so the text scale does not reach it.
fn lock_size(size: f32, ts: f32) -> f32 {
    size / ts
}

pub fn elements<R>(
    items: Items,
    tools: &mut Tools<'_, R>,
    renderer: &mut R,
    scale: f64,
) -> Vec<ShellElement<R>>
where
    R: crate::bake::Bake,
{
    let mut out = Vec::new();
    let mut solid = 0;
    for (item, alpha) in items {
        if alpha <= 0.0 {
            continue;
        }
        let paint = &mut *tools.paint;
        match item {
            Item::Numeral {
                text,
                pitch,
                color,
                x,
                top,
                align,
            } => {
                let label = paint.figure(figure::numeral_key(&text, pitch, color), scale, || {
                    figure::numeral(&text, pitch, color, scale)
                });
                let x = aligned(x, label.size.w, align);
                out.extend(label.shell(renderer, Point::from((x, top)), scale, alpha));
            }
            Item::Figures {
                text,
                pitch,
                color,
                x,
                top,
                align,
            } => {
                let x = aligned(x, crate::parts::numeral_size(&text, pitch).w, align);
                out.extend(crate::parts::numeral(
                    paint,
                    renderer,
                    &text,
                    pitch,
                    color,
                    Point::from((x, top)),
                    scale,
                    alpha,
                ));
            }
            Item::Text {
                text,
                size,
                color,
                x,
                mid,
                align,
            } => {
                let label = paint.label(&text, lock_size(size, paint.text_scale()), color, scale);
                let x = aligned(x, label.size.w, align);
                out.extend(label.shell(
                    renderer,
                    Point::from((x, mid - label.size.h / 2)),
                    scale,
                    alpha,
                ));
            }
            Item::Dots { rect, colors } => {
                let label = paint.figure(figure::dots_key(rect.size, &colors), scale, || {
                    figure::dots(rect.size, &colors, scale)
                });
                out.extend(label.shell(renderer, rect.loc, scale, alpha));
            }
            Item::Bar { rect, color } => {
                out.extend(
                    paint
                        .rounded(
                            rect.size,
                            rect.size.h / 2,
                            crate::draw::premultiplied(color),
                            scale,
                        )
                        .shell(renderer, rect.loc, scale, alpha),
                );
            }
            Item::Round {
                rect,
                radius,
                color,
            } => {
                out.extend(
                    paint
                        .rounded(rect.size, radius, crate::draw::premultiplied(color), scale)
                        .shell(renderer, rect.loc, scale, alpha),
                );
            }
            Item::Picture { rect, svg, detail } => {
                let label = paint.figure(key(("lock-picture", &svg)), scale * detail, || {
                    Label::from_svg(&svg, rect.size, scale * detail)
                });
                out.extend(label.shell_sized(renderer, rect.loc, rect.size, scale, alpha));
            }
            Item::Glyph { glyph, rect } => {
                let k = rect.size.h as f64 / glyph.size().h.max(1) as f64;
                let label = paint.figure(
                    key(("lock-glyph", glyph, crate::look::generation())),
                    scale * k,
                    || Label::from_svg(&glyph.svg(), glyph.size(), scale * k),
                );
                out.extend(label.shell_sized(renderer, rect.loc, rect.size, scale, alpha));
            }
            Item::Icon {
                name,
                initial,
                rect,
            } => {
                let px = (rect.size.w as f64 * scale).round() as u32;
                let icon = name
                    .filter(|n| !n.contains('/'))
                    .and_then(|n| tools.icons.get(&n, px).ready());
                let mark = crate::draw::Initial::tiled(
                    &initial,
                    rect.size.h as f32 * 0.5,
                    rect.size.w / 4,
                );
                out.extend(crate::draw::app_mark(
                    paint,
                    renderer,
                    icon,
                    Some(mark),
                    rect,
                    scale,
                    alpha,
                ));
            }
            Item::Wallpaper { rect, instead } => match (tools.wallpaper)(renderer, rect, alpha) {
                Some(picture) => out.push(picture),
                None => out.extend(elements(
                    instead.into_iter().map(|i| (i, alpha)).collect(),
                    tools,
                    renderer,
                    scale,
                )),
            },
            Item::Solid { rect, color } => {
                let color = color.map(|c| c as f32 / 255.0);
                out.push(ShellElement::Solid(
                    tools.solids.nth(solid, rect, color, scale, alpha),
                ));
                solid += 1;
            }
            Item::Shade { rect } => {
                out.push(ShellElement::Solid(tools.solids.nth(
                    solid,
                    rect,
                    [0.0, 0.0, 0.0, 1.0],
                    scale,
                    alpha * DIM,
                )));
                solid += 1;
                if tools.blur {
                    out.push(ShellElement::Glass(crate::glass::GlassSlot::new(
                        rect, 0, [0; 4], alpha, 0, FROST, scale,
                    )));
                }
            }
        }
    }
    out
}

/// The texts drawn, for what a test may ask the lock screen showed.
pub fn texts(items: &Items) -> Vec<String> {
    let mut out = Vec::new();
    for (item, alpha) in items {
        match item {
            Item::Text { text, .. } | Item::Numeral { text, .. } | Item::Figures { text, .. }
                if *alpha > 0.0 =>
            {
                out.push(text.clone())
            }
            Item::Wallpaper { instead, .. } => out.extend(texts(
                &instead.iter().map(|i| (i.clone(), *alpha)).collect(),
            )),
            _ => {}
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::lock_size;

    #[test]
    fn lock_text_keeps_the_size_its_style_gives() {
        for ts in [0.8, 1.0, 1.6] {
            assert!((lock_size(21.0, ts) * ts - 21.0).abs() < 1e-3, "{ts}");
        }
    }
}
