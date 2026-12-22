use std::time::Instant;

use smithay::utils::{Logical, Point, Rectangle, Size};

use crate::{
    look::pal,
    theme::{FONT, FONT_SMALL, RADIUS_SMALL, SPACE_M, SPACE_XS},
};
use subline_i18n::tr;

use super::items::{BUTTONS, ITEMS, SLIDERS, Slider};
use super::model::Hit;
use super::*;
use crate::look::{Role, role};
use crate::theme::{ROW, ROW_TALL, SPACE_L, SPACE_S};
use crate::{
    panel::PageKit,
    providers::Providers,
    render::ShellElement,
    status::Glyph,
    surfaces::{Cx, Draw},
    text::Block,
};

pub(super) const W: i32 = 380;
pub const MARGIN: i32 = SPACE_S;
pub(super) const HEADER_H: i32 = 40;
pub(super) const BUTTON: i32 = 40;
pub(super) const BUTTON_ICON: i32 = 20;
pub(super) const PILL_H: i32 = 56;
pub(super) const SLIDER_LABEL: i32 = 56;
pub(super) const KNOB_D: i32 = 22;
pub(super) const TRACK_H: i32 = 6;
pub(super) const MEDIA_H: i32 = 64;
pub(super) const MEDIA_BUTTON: i32 = 40;
/// The key a power item answers to, as a key cap at its right end.
pub(super) const KEY_CAP: i32 = 26;
/// A slider's right end, which opens its detail.
pub(super) const CHEVRON: i32 = 56;
/// How far beside its track a slider still takes a finger: past it the finger missed.
pub(super) const SLIDER_REACH: i32 = 12;
pub(super) const SWITCH: (i32, i32) = (40, 22);
pub(super) const SWITCH_KNOB: i32 = 18;
/// A meter's dots, and how far apart.
pub(super) const DOT: i32 = 8;
pub(super) const DOT_PITCH: i32 = 13;
/// A tile's dot at its right end, on or off.
pub(super) const PIP: i32 = 10;
pub(super) const NUMERAL_PITCH: f64 = 4.2;
/// The icons layout: four round buttons to a row, each its name under it.
pub(super) const ICONS_PER_ROW: usize = 4;
/// The mark on a tile that opens a detail when held.
pub(super) const MORE_MARK: i32 = 12;
pub(super) const ICON_D: i32 = 56;

/// The dots under the tiles' pages: how high their row is, a dot, and from one to the next.
pub(super) const PAGE_DOTS_H: i32 = 14;
pub(super) const PAGE_DOT: i32 = 6;
pub(super) const PAGE_DOT_PITCH: i32 = 16;

/// How many tiles a page holds: all of them unless `control_center.pages`.
pub(super) fn per_page(settings: &subline_config::Settings) -> usize {
    if !settings.flag("control_center.pages") {
        return usize::MAX;
    }
    let per_row = if icons_layout(settings) {
        ICONS_PER_ROW
    } else {
        2
    };
    per_row * (settings.number("control_center.page_rows").round().max(1.0) as usize)
}

/// `control_center.layout`: round icons four to a row, or the two-column tiles.
pub(super) fn icons_layout(settings: &subline_config::Settings) -> bool {
    settings.choice("control_center.layout") == "icons"
}

/// A tile's symbolic icon, by its state where it has two.
pub(super) fn tile_icon(tile: Tile, on: Option<bool>) -> &'static str {
    let on = on == Some(true);
    match tile {
        Tile::Wifi if on => "network-wireless-signal-excellent-symbolic",
        Tile::Wifi => "network-wireless-offline-symbolic",
        Tile::Bluetooth if on => "bluetooth-active-symbolic",
        Tile::Bluetooth => "bluetooth-disabled-symbolic",
        Tile::Airplane => "subline-airplane-symbolic",
        Tile::RotationLock if on => "rotation-locked-symbolic",
        Tile::RotationLock => "rotation-allowed-symbolic",
        Tile::Keyboard => "input-keyboard-symbolic",
        Tile::DoNotDisturb => "subline-quiet-symbolic",
        Tile::PowerSaver => "subline-saver-symbolic",
        Tile::DarkStyle => "weather-clear-night-symbolic",
        Tile::NightLight => "night-light-symbolic",
        Tile::WhitePoint => "daytime-sunset-symbolic",
        Tile::ScreenShader => "video-display-symbolic",
        Tile::Microphone if on => "audio-input-microphone-symbolic",
        Tile::Microphone => "subline-mic-muted-symbolic",
        Tile::Recording => "media-record-symbolic",
        Tile::Lock => "system-lock-screen-symbolic",
        Tile::InputPad => "input-touchpad-symbolic",
        Tile::LockHold => "subline-lock-hold-symbolic",
        Tile::KeepAwake => "subline-keep-awake-symbolic",
        Tile::ColorPicker => "color-select-symbolic",
        Tile::Torch => "subline-torch-symbolic",
        Tile::Hotspot => "subline-hotspot-symbolic",
        Tile::Haptics => "phone-symbolic",
        Tile::ResourceMonitor => "subline-resource-monitor-symbolic",
        Tile::PowerMode if on => "power-profile-performance-symbolic",
        Tile::PowerMode => "power-profile-balanced-symbolic",
        Tile::Grayscale => "subline-grayscale-symbolic",
        Tile::InvertColors => "subline-invert-colors-symbolic",
        Tile::Vpn => "subline-vpn-symbolic",
        Tile::ChargeLimit => "subline-charge-limit-symbolic",
        Tile::ReduceMotion => "subline-reduce-motion-symbolic",
        Tile::FocusDim => "subline-focus-dim-symbolic",
    }
}

/// The Wi-Fi tile's icon while the radio is on: the signal of the network it is on, as the
/// top bar's, or none while it is on no network.
pub(super) fn wifi_icon(network: &crate::providers::Network) -> &'static str {
    if network.connection.is_none() {
        return "network-wireless-signal-none-symbolic";
    }
    match crate::status::bars(network.signal) {
        4 => "network-wireless-signal-excellent-symbolic",
        3 => "network-wireless-signal-good-symbolic",
        2 => "network-wireless-signal-ok-symbolic",
        1 => "network-wireless-signal-weak-symbolic",
        _ => "network-wireless-signal-none-symbolic",
    }
}

/// A line of text this size takes at the text scale `ts`.
pub(super) fn line_h(size: f32, ts: f64) -> i32 {
    (size as f64 * ts * 1.34).ceil() as i32
}

/// A tile, a menu row, a detail's row: its name over a smaller line, the two never touching
/// whatever the text size.
pub(super) fn two_lines_h(ts: f64, least: i32) -> i32 {
    least.max(line_h(FONT, ts) + line_h(FONT_SMALL, ts) + 18)
}

/// The header: as high as a button, or as the battery's two lines (its percent in the look's
/// numerals, or in text) at the text scale.
pub(super) fn header_h(ts: f64) -> i32 {
    let first = match crate::parts::figured() {
        true => crate::parts::numeral_size("0%", NUMERAL_PITCH).h,
        false => line_h(FONT, ts),
    };
    HEADER_H.max(first + 2 + line_h(FONT_SMALL, ts))
}

/// Where the two lines' middles go in a box `h` high from `top`.
pub(super) fn two_lines_at(top: i32, h: i32, ts: f64) -> (i32, i32) {
    let (a, b) = (line_h(FONT, ts), line_h(FONT_SMALL, ts));
    let y = top + (h - a - b - 2) / 2;
    (y + a / 2, y + a + 2 + b / 2)
}

/// What a body draws, front to back by kind, before it is made elements.
#[derive(Default)]
pub(super) struct Canvas {
    /// Text by its left middle.
    pub texts: Vec<Text>,
    /// Text by its right middle.
    pub rtexts: Vec<Text>,
    /// Text cut to a block, from its top left.
    pub blocks: Vec<(Text, Block)>,
    pub marks: Vec<IconMark>,
    /// An icon, or this letter where the icon theme has none.
    pub icons: Vec<(&'static str, String, Rectangle<i32, Logical>, f32)>,
    pub glyphs: Vec<(Glyph, Point<i32, Logical>)>,
    /// In front of the fills: a key cap is seen through a hold.
    pub caps: Vec<Rectangle<i32, Logical>>,
    pub fills: Vec<(Rectangle<i32, Logical>, [u8; 4], f64)>,
    /// Dot numerals from their top left, and rows of dots.
    pub numerals: Vec<Numeral>,
    pub dots: Vec<Dots>,
    /// QR codes of what they say, each a square.
    pub codes: Vec<(Rectangle<i32, Logical>, String)>,
    pub shapes: Vec<Shape>,
    /// Outlines alone, around fills that let what is under them show.
    pub rings: Vec<Shape>,
}

/// A line of text in its size and colour, by the point its list says.
pub(super) struct Text {
    pub text: String,
    pub size: f32,
    pub at: Point<i32, Logical>,
    pub color: [u8; 4],
    pub alpha: f32,
}

/// An icon by its name in the theme, drawn only where the theme has it.
pub(super) struct IconMark {
    pub name: &'static str,
    pub rect: Rectangle<i32, Logical>,
    pub alpha: f32,
}

/// Dot numerals from their top left, `pitch` apart.
pub(super) struct Numeral {
    pub text: String,
    pub pitch: f64,
    pub at: Point<i32, Logical>,
    pub color: [u8; 4],
}

/// A row of dots, each in its colour.
pub(super) struct Dots {
    pub row: Rectangle<i32, Logical>,
    pub colors: Vec<[u8; 4]>,
}

/// A rounded rectangle, filled or outlined by the list it is in.
pub(super) struct Shape {
    pub rect: Rectangle<i32, Logical>,
    pub radius: i32,
    pub color: [u8; 4],
    pub alpha: f32,
}

impl Canvas {
    pub fn text(&mut self, text: String, size: f32, at: Point<i32, Logical>, color: [u8; 4]) {
        self.texts.push(Text {
            text,
            size,
            at,
            color,
            alpha: 1.0,
        });
    }

    pub fn shape(&mut self, rect: Rectangle<i32, Logical>, radius: i32, color: [u8; 4]) {
        self.shapes.push(Shape {
            rect,
            radius,
            color,
            alpha: 1.0,
        });
    }

    /// A card in `fill`, outlined where the look outlines cards.
    pub fn card(&mut self, rect: Rectangle<i32, Logical>, radius: i32, fill: [u8; 4], alpha: f32) {
        let radius = crate::parts::radius(radius).min(rect.size.h / 2);
        let e = crate::parts::edge();
        if crate::parts::outlined() && rect.size.w > 2 * e && rect.size.h > 2 * e {
            let (inner, r) = crate::parts::inside(rect, radius);
            self.shapes.push(Shape {
                rect: inner,
                radius: r,
                color: fill,
                alpha,
            });
            if crate::parts::see_through(fill) {
                self.rings.push(Shape {
                    rect,
                    radius,
                    color: pal().edge,
                    alpha,
                });
            } else {
                self.shapes.push(Shape {
                    rect,
                    radius,
                    color: pal().edge,
                    alpha,
                });
            }
        } else {
            self.shapes.push(Shape {
                rect,
                radius,
                color: fill,
                alpha,
            });
        }
    }

    /// A short arc of dots going round inside `rect` at `radius` from its middle: something is
    /// on its way. It turns once a second from `since`.
    pub fn ring(
        &mut self,
        rect: Rectangle<i32, Logical>,
        radius: i32,
        since: Instant,
        frame: Instant,
    ) {
        const DOTS: usize = 8;
        let dot = (radius / 5).clamp(3, 5);
        let (cx, cy) = (
            rect.loc.x as f64 + rect.size.w as f64 / 2.0,
            rect.loc.y as f64 + rect.size.h as f64 / 2.0,
        );
        let head = frame.saturating_duration_since(since).as_secs_f64() * std::f64::consts::TAU;
        for i in 0..DOTS {
            let a = head - i as f64 * 0.24;
            let (x, y) = (cx + radius as f64 * a.sin(), cy - radius as f64 * a.cos());
            let at = Rectangle::new(
                (
                    (x - dot as f64 / 2.0).round() as i32,
                    (y - dot as f64 / 2.0).round() as i32,
                )
                    .into(),
                (dot, dot).into(),
            );
            self.shapes.push(Shape {
                rect: at,
                radius: dot / 2,
                color: pal().white,
                alpha: 1.0 - i as f32 / DOTS as f32,
            });
        }
    }

    /// A meter across `track`: a bar to `value` with a knob, or a row of dots lit as far.
    pub fn meter(&mut self, track: Rectangle<i32, Logical>, value: f64, knob: bool) {
        let p = pal();
        if crate::parts::meter_dots() {
            let pitch = DOT_PITCH;
            let n = crate::parts::count(track.size.w, pitch);
            let row = Rectangle::new(
                (track.loc.x, track.loc.y + track.size.h / 2 - DOT / 2).into(),
                (n as i32 * pitch, DOT).into(),
            );
            if knob {
                let on = (value.clamp(0.0, 1.0) * n as f64).round() as i32;
                let at = row.loc.x + (on.max(1) - 1) * pitch + pitch / 2;
                let big = DOT + 6;
                self.shapes.push(Shape {
                    rect: Rectangle::new(
                        (at - big / 2, row.loc.y + DOT / 2 - big / 2).into(),
                        (big, big).into(),
                    ),
                    radius: big / 2,
                    color: p.lit,
                    alpha: 1.0,
                });
            }
            self.dots.push(Dots {
                row,
                colors: crate::parts::lit(n, value),
            });
            return;
        }
        let fill_w = ((track.size.w as f64 * value).round() as i32).max(track.size.h);
        if knob {
            let knob = Rectangle::new(
                (
                    track.loc.x + fill_w - KNOB_D / 2,
                    track.loc.y + TRACK_H / 2 - KNOB_D / 2,
                )
                    .into(),
                (KNOB_D, KNOB_D).into(),
            );
            self.shape(knob, KNOB_D / 2, p.white);
            self.shape(
                Rectangle::new(track.loc, (fill_w, track.size.h).into()),
                TRACK_H / 2,
                p.accent,
            );
        }
        self.shape(track, TRACK_H / 2, p.track);
    }

    pub fn elements<R>(self, draw: &mut Draw<R>) -> Vec<ShellElement<R>>
    where
        R: crate::bake::Bake,
    {
        let Draw {
            renderer,
            paint,
            icons,
            scale,
        } = draw;
        let (renderer, paint, icons, scale) = (&mut **renderer, &mut **paint, &mut **icons, *scale);
        let mut elements = Vec::new();
        for (t, block) in self.blocks {
            let label = paint.block(&t.text, t.size, t.color, scale, block);
            elements.extend(label.shell(renderer, t.at, scale, t.alpha));
        }
        for t in self.rtexts {
            let label = paint.label(&t.text, t.size, t.color, scale);
            let at = t.at - Point::from((label.size.w, label.size.h / 2));
            elements.extend(label.shell(renderer, at, scale, t.alpha));
        }
        for t in self.texts {
            let label = paint.label(&t.text, t.size, t.color, scale);
            let at = t.at - Point::from((0, label.size.h / 2));
            elements.extend(label.shell(renderer, at, scale, t.alpha));
        }
        let px = (BUTTON_ICON as f64 * scale).round() as u32;
        for m in self.marks {
            if let Some(icon) = icons.named(m.name, px).ready() {
                elements.extend(icon.shell(renderer, m.rect, scale, m.alpha));
            }
        }
        for (name, initial, rect, alpha) in self.icons {
            match icons.named(name, px) {
                crate::icons::Lookup::Ready(icon) => {
                    elements.extend(icon.shell(renderer, rect, scale, alpha))
                }
                crate::icons::Lookup::Missing => {
                    let label = paint.label(&initial, FONT, crate::look::pal().white, scale);
                    elements.extend(label.shell(renderer, label.centered_in(rect), scale, alpha));
                }
                _ => {}
            }
        }
        for (glyph, at) in self.glyphs {
            elements.extend(paint.glyph(glyph, scale).shell(renderer, at, scale, 1.0));
        }
        for n in self.numerals {
            elements.extend(crate::parts::numeral(
                paint, renderer, &n.text, n.pitch, n.color, n.at, scale, 1.0,
            ));
        }
        for d in self.dots {
            elements.extend(crate::parts::dots(
                paint, renderer, d.row, &d.colors, scale, 1.0,
            ));
        }
        for (rect, text) in self.codes {
            elements.extend(crate::parts::qr(paint, renderer, rect, &text, scale, 1.0));
        }
        for cap in self.caps {
            elements.extend(
                paint
                    .rounded(cap.size, 6, role(Role::CcKeyCap), scale)
                    .shell(renderer, cap.loc, scale, 1.0),
            );
        }
        for (rect, color, p) in self.fills {
            elements.extend(crate::draw::progress_fill(
                paint,
                renderer,
                rect,
                crate::parts::radius(rect.size.h / 2),
                color,
                p,
                scale,
                1.0,
            ));
        }
        for r in self.rings {
            elements.extend(
                paint
                    .ring(r.rect.size, r.radius, crate::parts::edge(), r.color, scale)
                    .shell(renderer, r.rect.loc, scale, r.alpha),
            );
        }
        for s in self.shapes {
            elements.extend(
                paint
                    .rounded(s.rect.size, s.radius.min(s.rect.size.h / 2), s.color, scale)
                    .shell(renderer, s.rect.loc, scale, s.alpha),
            );
        }
        elements
    }
}

/// One of the panel's bodies (the tiles, the power menu, a detail), laid out where it shows now.
#[derive(Default)]
pub(super) struct Body {
    /// How tall it is, unscrolled.
    pub h: i32,
    pub hits: Vec<(Rectangle<i32, Logical>, Hit)>,
    pub sliders: Vec<SliderAt>,
    pub media: Option<Rectangle<i32, Logical>>,
    /// A detail's rows where they are.
    pub rows: Vec<(Rectangle<i32, Logical>, super::detail::Row)>,
    /// Where the tiles are, a page wide: a finger from here turns the pages.
    pub tiles: Option<Rectangle<i32, Logical>>,
}

/// What a body's drawing reads beside the panel: the providers, the facts and the text scale.
#[derive(Clone, Copy)]
pub(super) struct DrawFrom<'a> {
    pub providers: &'a Providers,
    pub facts: &'a CcFacts,
    pub ts: f64,
}

/// A slider: where its name's left middle is, and its track.
pub(super) struct SliderAt {
    pub slider: Slider,
    pub at: Point<i32, Logical>,
    pub track: Rectangle<i32, Logical>,
}

pub(super) struct CcLayout {
    pub(super) size: Size<i32, Logical>,
    /// Left of the buttons, where the battery goes.
    pub(super) header: Rectangle<i32, Logical>,
    pub(super) header_hits: Vec<(Rectangle<i32, Logical>, Hit)>,
    /// What the bodies are cut to.
    pub(super) clip: Rectangle<i32, Logical>,
    /// The tiles (or the power menu), then the detail while there is one.
    pub(super) bodies: Vec<Body>,
    /// How far each body scrolls.
    pub(super) scroll_max: [f64; 2],
}

impl CcLayout {
    /// Hits in sight, front first.
    pub(super) fn hit(&self, pos: Point<f64, Logical>) -> Option<Hit> {
        if let Some((_, hit)) = self
            .header_hits
            .iter()
            .find(|(r, _)| r.to_f64().contains(pos))
        {
            return Some(*hit);
        }
        if !self.clip.to_f64().contains(pos) {
            return None;
        }
        self.bodies
            .iter()
            .flat_map(|b| &b.hits)
            .find(|(r, _)| r.to_f64().contains(pos))
            .map(|(_, h)| *h)
    }

    /// Every hit in sight, for IPC.
    pub(super) fn hits(&self) -> Vec<(Rectangle<i32, Logical>, Hit)> {
        let inside = |r: &Rectangle<i32, Logical>| {
            self.clip
                .intersection(*r)
                .is_some_and(|i| i.size.w * 2 >= r.size.w && i.size.h * 2 >= r.size.h)
        };
        self.header_hits
            .iter()
            .copied()
            .chain(
                self.bodies
                    .iter()
                    .flat_map(|b| b.hits.iter().copied())
                    .filter(|(r, _)| inside(r)),
            )
            .collect()
    }
}

impl crate::panel::Panel {
    pub(super) fn cc_layout(
        &self,
        cx: &Cx,
        providers: &Providers,
        loc: Point<i32, Logical>,
        width: i32,
    ) -> CcLayout {
        let frame = cx.frame;
        let (x, inner) = (loc.x + SPACE_L, width - 2 * SPACE_L);
        let mut header_hits = Vec::new();
        let y = loc.y + SPACE_L;
        let ts = cx.settings.number("appearance.text_scale");
        let head_h = header_h(ts);
        for (i, row) in BUTTONS
            .iter()
            .filter(|r| r.button.shown(cx.settings))
            .enumerate()
        {
            let bx = loc.x + width - SPACE_L - BUTTON - i as i32 * (BUTTON + SPACE_S);
            header_hits.push((
                Rectangle::new(
                    (bx, y + (head_h - BUTTON) / 2).into(),
                    (BUTTON, BUTTON).into(),
                ),
                Hit::Button(row.button),
            ));
        }
        let buttons = header_hits
            .iter()
            .map(|(r, _)| r.loc.x)
            .min()
            .unwrap_or(loc.x + width - SPACE_L + SPACE_S);
        let header = Rectangle::new(
            (x, y).into(),
            ((buttons - SPACE_S - x).max(0), head_h).into(),
        );
        let top = y + head_h + SPACE_S;
        let depth = if self.cc.detail.is_some() {
            self.cc.depth.value(frame).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let scrolled = |i: usize| self.cc.scroll[i].value(frame).round() as i32;
        let dx = |d: f64| (d * width as f64).round() as i32;
        let mut bodies = vec![if self.cc.power_menu {
            self.cc_power_body(x - dx(depth), top - scrolled(0), inner)
        } else {
            self.cc_tiles_body(
                cx,
                providers,
                x - dx(depth),
                top - scrolled(0),
                inner,
                width,
                ts,
            )
        }];
        if let Some(detail) = self.cc.detail {
            bodies.push(self.cc_detail_body(
                cx,
                providers,
                detail,
                x + dx(1.0 - depth),
                top - scrolled(1),
                inner,
            ));
        }
        let room =
            cx.viewport.size.h - cx.insets.top - MARGIN / 2 - MARGIN - (top - loc.y) - SPACE_L
                + SPACE_S;
        let room = room.max(PILL_H);
        let h = |i: usize| bodies.get(i).map_or(0, |b: &Body| b.h);
        let content = (h(0) as f64
            + (h(1) - h(0)) as f64 * if bodies.len() > 1 { depth } else { 0.0 })
        .round() as i32;
        let body_h = content.min(room);
        let scroll_max = [0, 1].map(|i| (h(i) - room).max(0) as f64);
        let clip = Rectangle::new(
            (loc.x, top).into(),
            (width, (body_h - SPACE_S).max(0) + SPACE_XS).into(),
        );
        CcLayout {
            size: (width, top - loc.y + body_h + SPACE_L - SPACE_S).into(),
            header,
            header_hits,
            clip,
            bodies,
            scroll_max,
        }
    }

    fn cc_power_body(&self, x: i32, top: i32, inner: i32) -> Body {
        let mut body = Body::default();
        let mut y = top;
        for row in &ITEMS {
            body.hits.push((
                Rectangle::new((x, y).into(), (inner, ROW_TALL).into()),
                Hit::Item(row.item),
            ));
            y += ROW_TALL + SPACE_S;
        }
        body.h = y - top;
        body
    }

    /// `pitch`: from a page of the tiles to the next, the panel's width, so the page beside the
    /// one shown is out of the panel.
    #[allow(clippy::too_many_arguments)]
    fn cc_tiles_body(
        &self,
        cx: &Cx,
        providers: &Providers,
        x: i32,
        top: i32,
        inner: i32,
        pitch: i32,
        ts: f64,
    ) -> Body {
        let mut body = Body::default();
        let mut y = top;
        let icons = icons_layout(cx.settings);
        let per_row = if icons { ICONS_PER_ROW } else { 2 };
        let (pill_w, pill_h) = if icons {
            (
                (inner - (per_row as i32 - 1) * SPACE_S) / per_row as i32,
                ICON_D + 6 + line_h(FONT_SMALL, ts),
            )
        } else {
            ((inner - SPACE_S) / 2, two_lines_h(ts, PILL_H))
        };
        for row in SLIDERS.iter().filter(|r| r.over_tiles) {
            y += self.cc_slider_row(&mut body, row.slider, row.detail, x, y, inner, ts);
        }
        y += SPACE_S;
        let tiles = &self.cc.tiles;
        let (per_page, pages) = (per_page(cx.settings), self.cc.pages.max(1));
        let turned = self
            .cc
            .page
            .value(cx.frame)
            .min((pages - 1) as f64 + 1.0)
            .max(-1.0);
        // A detail slides in over where the next page would be: only the page shown goes with it.
        let alone = self.cc.detail.is_some();
        for (i, tile) in tiles.iter().enumerate() {
            let (page, i) = (i / per_page, i % per_page);
            let away = page as f64 - turned;
            if away.abs() >= 1.0 || alone && page != self.cc.page_now(cx.frame) {
                continue;
            }
            let at = Point::from((
                x + (away * pitch as f64).round() as i32
                    + (i % per_row) as i32 * (pill_w + SPACE_S),
                y + (i / per_row) as i32 * (pill_h + SPACE_S),
            ));
            body.hits.push((
                Rectangle::new(at, (pill_w, pill_h).into()),
                Hit::Tile(*tile),
            ));
        }
        let rows = if pages > 1 {
            per_page / per_row
        } else {
            tiles.len().div_ceil(per_row)
        };
        let tiles_h = rows as i32 * (pill_h + SPACE_S);
        if !tiles.is_empty() {
            body.tiles = Some(Rectangle::new(
                (x, y).into(),
                (inner, tiles_h - SPACE_S).into(),
            ));
        }
        y += tiles_h;
        if pages > 1 {
            let left = x + (inner - pages as i32 * PAGE_DOT_PITCH) / 2;
            for page in 0..pages {
                body.hits.push((
                    Rectangle::new(
                        (left + page as i32 * PAGE_DOT_PITCH, y - SPACE_XS).into(),
                        (PAGE_DOT_PITCH, PAGE_DOTS_H + SPACE_S).into(),
                    ),
                    Hit::Page(page),
                ));
            }
            y += PAGE_DOTS_H + SPACE_S;
        }
        if providers.active_player().is_some() {
            let card = Rectangle::new((x, y).into(), (inner, MEDIA_H).into());
            let mut bx = x + inner - SPACE_S - MEDIA_BUTTON;
            for method in ["Next", "PlayPause", "Previous"] {
                body.hits.push((
                    Rectangle::new(
                        (bx, y + (MEDIA_H - MEDIA_BUTTON) / 2).into(),
                        (MEDIA_BUTTON, MEDIA_BUTTON).into(),
                    ),
                    Hit::Media(method),
                ));
                bx -= MEDIA_BUTTON + SPACE_XS;
            }
            body.media = Some(card);
            y += MEDIA_H + SPACE_S;
        }
        body.h = y - top;
        body
    }

    /// A slider's row laid into `body` at `y`: its name (the volume's mutes), its track, and the ›
    /// to `more` where it has one. How high the row is.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn cc_slider_row(
        &self,
        body: &mut Body,
        slider: Slider,
        more: Option<super::Detail>,
        x: i32,
        y: i32,
        inner: i32,
        ts: f64,
    ) -> i32 {
        let slider_h = ROW.max(line_h(FONT, ts) + 18);
        let full = Rectangle::new((x, y).into(), (inner, slider_h).into());
        let label = self.cc.label_w.map_or(SLIDER_LABEL, |(_, w)| w);
        let end = if more.is_some() { CHEVRON } else { 0 };
        let track = Rectangle::new(
            (x + label, y + (slider_h - TRACK_H) / 2).into(),
            (inner - label - KNOB_D / 2 - end, TRACK_H).into(),
        );
        body.sliders.push(SliderAt {
            slider,
            at: Point::from((x, y + slider_h / 2)),
            track,
        });
        let reach = Rectangle::new(
            (track.loc.x - SLIDER_REACH, y).into(),
            (track.size.w + 2 * SLIDER_REACH, slider_h).into(),
        );
        if let Some(detail) = more {
            let from = reach.loc.x + reach.size.w;
            body.hits.push((
                Rectangle::new(
                    (from, y).into(),
                    (full.loc.x + full.size.w - from, slider_h).into(),
                ),
                Hit::More(detail),
            ));
        }
        if slider == Slider::Volume {
            body.hits.push((
                Rectangle::new(full.loc, (reach.loc.x - full.loc.x, slider_h).into()),
                Hit::Mute,
            ));
        }
        body.hits.push((reach, Hit::Slider(slider)));
        slider_h
    }

    /// The sliders of `body`: each its name and its meter, at the held value while held.
    pub(super) fn cc_sliders_draw(&self, providers: &Providers, body: &Body, canvas: &mut Canvas) {
        let held = self.cc.slider;
        for SliderAt { slider, at, track } in &body.sliders {
            let row = slider.row();
            let value = (row.value)(providers);
            let shown = held
                .filter(|h| h.0 == *slider)
                .map(|h| h.1)
                .or(value)
                .unwrap_or(0.0);
            canvas.text((row.name)(providers), FONT, *at, pal().muted);
            canvas.meter(*track, shown, value.is_some());
        }
    }

    pub(crate) fn cc_size(&self, cx: &Cx, kit: &PageKit) -> Size<i32, Logical> {
        let width = W.min(cx.viewport.size.w - 2 * MARGIN);
        self.cc_layout(cx, kit.providers, Point::from((0, 0)), width)
            .size
    }

    pub(crate) fn cc_elements<R>(
        &mut self,
        cx: &Cx,
        kit: &mut PageKit,
        draw: &mut Draw<R>,
        panel: Rectangle<i32, Logical>,
    ) -> Vec<ShellElement<R>>
    where
        R: crate::bake::Bake,
    {
        let lang = subline_i18n::lang();
        if self.cc.label_w.is_none_or(|(l, _)| l != lang) {
            let widest = SLIDERS
                .iter()
                .flat_map(|r| (r.names)())
                .map(|n| draw.paint.width(&n, FONT))
                .max()
                .unwrap_or(0);
            self.cc.label_w = Some((lang, SLIDER_LABEL.max(widest + 12)));
        }
        let facts = kit.cc.clone().unwrap_or_default();
        let providers = &*kit.providers;
        let layout = self.cc_layout(cx, providers, panel.loc, panel.size.w);
        let mut header = Canvas::default();
        if let Some((percent, rest)) = &facts.battery {
            let (r, ts) = (layout.header, cx.settings.number("appearance.text_scale"));
            let figured = crate::parts::figured();
            let first = if figured {
                crate::parts::numeral_size(percent, NUMERAL_PITCH).h
            } else {
                line_h(FONT, ts)
            };
            let small = line_h(FONT_SMALL, ts);
            let top = r.loc.y + (r.size.h - first - 2 - small) / 2;
            match figured {
                true => header.numerals.push(Numeral {
                    text: percent.clone(),
                    pitch: NUMERAL_PITCH,
                    at: Point::from((r.loc.x, top)),
                    color: pal().lit,
                }),
                false => header.text(
                    draw.paint.fit(percent, FONT, r.size.w),
                    FONT,
                    Point::from((r.loc.x, top + first / 2)),
                    pal().white,
                ),
            }
            header.text(
                draw.paint.fit(rest, FONT_SMALL, r.size.w),
                FONT_SMALL,
                Point::from((r.loc.x, top + first + 2 + small / 2)),
                pal().muted,
            );
        }
        let center = |r: &Rectangle<i32, Logical>, side: i32| {
            Rectangle::new(
                (
                    r.loc.x + (r.size.w - side) / 2,
                    r.loc.y + (r.size.h - side) / 2,
                )
                    .into(),
                (side, side).into(),
            )
        };
        for (rect, hit) in &layout.header_hits {
            if let Hit::Button(button) = hit {
                header.marks.push(IconMark {
                    name: button.row().icon,
                    rect: center(rect, BUTTON_ICON),
                    alpha: 1.0,
                });
                let on = *button == super::items::HeaderButton::Power && self.cc.power_menu;
                if crate::parts::outlined() {
                    header.card(
                        *rect,
                        BUTTON / 2,
                        if on { pal().edge } else { pal().panel_bg },
                        1.0,
                    );
                } else {
                    header.shape(
                        *rect,
                        crate::parts::radius(BUTTON / 2),
                        if on { pal().accent } else { pal().raised },
                    );
                }
            }
        }
        let mut elements = Vec::new();
        let clip = layout.clip.to_physical_precise_round(draw.scale);
        let from = DrawFrom {
            providers,
            facts: &facts,
            ts: cx.settings.number("appearance.text_scale"),
        };
        for (i, body) in layout.bodies.iter().enumerate() {
            let mut canvas = Canvas::default();
            let mut front = Vec::new();
            if i == 1 {
                if let Some(detail) = self.cc.detail {
                    self.cc_detail_draw(&from, detail, body, &mut canvas, draw.paint);
                }
            } else {
                self.cc_tiles_draw(cx, &from, body, &mut canvas, draw.paint);
            }
            front.extend(canvas.elements(draw));
            elements.extend(crate::draw::cropped(front, clip, draw.scale));
        }
        elements.splice(0..0, header.elements(draw));
        elements
    }

    fn cc_tiles_draw(
        &self,
        cx: &Cx,
        from: &DrawFrom,
        body: &Body,
        canvas: &mut Canvas,
        paint: &mut crate::text::Paint,
    ) {
        let DrawFrom {
            providers,
            facts,
            ts,
        } = *from;
        let frame = cx.frame;
        let hold = self
            .cc
            .hold
            .filter(|h| !h.fired)
            .map(|h| (h.hit, h.press.fraction(frame)));
        let media = providers.active_player();
        let center = |r: &Rectangle<i32, Logical>, side: i32| {
            Rectangle::new(
                (
                    r.loc.x + (r.size.w - side) / 2,
                    r.loc.y + (r.size.h - side) / 2,
                )
                    .into(),
                (side, side).into(),
            )
        };
        let state = |tile: Tile| {
            facts
                .tiles
                .get(tile as usize)
                .cloned()
                .unwrap_or((None, String::new()))
        };
        for (rect, hit) in &body.hits {
            match *hit {
                Hit::More(_) => canvas.marks.push(IconMark {
                    name: "pan-end-symbolic",
                    rect: center(rect, BUTTON_ICON),
                    alpha: 1.0,
                }),
                Hit::Page(page) => canvas.shape(
                    center(rect, PAGE_DOT),
                    PAGE_DOT / 2,
                    if page == self.cc.page_now(frame) {
                        pal().lit
                    } else {
                        pal().faint
                    },
                ),
                Hit::Tile(tile) if icons_layout(cx.settings) => {
                    let row = super::tiles::tile_row(tile);
                    let (on, line) = state(tile);
                    let circle = Rectangle::new(
                        (rect.loc.x + (rect.size.w - ICON_D) / 2, rect.loc.y).into(),
                        (ICON_D, ICON_D).into(),
                    );
                    let glyph = Rectangle::new(
                        (
                            circle.loc.x + (ICON_D - BUTTON_ICON) / 2,
                            circle.loc.y + (ICON_D - BUTTON_ICON) / 2,
                        )
                            .into(),
                        (BUTTON_ICON, BUTTON_ICON).into(),
                    );
                    if let Some(turn) = row.radio.and_then(|r| providers.turning(r)) {
                        canvas.ring(circle, ICON_D / 2 - 5, turn.since, frame);
                    }
                    let faded = if on == Some(true) || !crate::parts::toggle_dot() {
                        1.0
                    } else {
                        0.55
                    };
                    let name = (row.name)();
                    let initial = crate::draw::initial_of(&name);
                    let icon = match tile {
                        Tile::Wifi if on == Some(true) => wifi_icon(&providers.network),
                        _ => tile_icon(tile, on),
                    };
                    canvas.icons.push((
                        icon,
                        initial,
                        glyph,
                        if on.is_some() { faded } else { 0.4 },
                    ));
                    if row.detail.is_some() {
                        let more = Rectangle::new(
                            (
                                circle.loc.x + ICON_D - MORE_MARK - 3,
                                circle.loc.y + (ICON_D - MORE_MARK) / 2,
                            )
                                .into(),
                            (MORE_MARK, MORE_MARK).into(),
                        );
                        canvas.marks.push(IconMark {
                            name: "pan-end-symbolic",
                            rect: more,
                            alpha: if on.is_some() { 0.6 } else { 0.3 },
                        });
                    }
                    // A radio says where it is (the network it is on, on its way) where the name
                    // would be, and keep awake that an app holds it: the icon tells which it is.
                    let told = (row.radio.is_some() || tile == Tile::KeepAwake)
                        && on.is_some()
                        && !line.is_empty()
                        && line != tr!("control-on")
                        && line != tr!("control-off");
                    let room = rect.size.w + SPACE_S;
                    let name = match told {
                        // Cut, it would not say what holds the machine awake.
                        true if tile == Tile::KeepAwake
                            && paint.width(&line, FONT_SMALL) > room =>
                        {
                            tr!("control-keep-awake-held-short")
                        }
                        true => line,
                        false => name,
                    };
                    let name = paint.fit(&name, FONT_SMALL, room);
                    let w = paint.width(&name, FONT_SMALL);
                    let name_y = circle.loc.y + ICON_D + 6 + line_h(FONT_SMALL, ts) / 2;
                    canvas.texts.push(Text {
                        text: name,
                        size: FONT_SMALL,
                        at: Point::from((rect.loc.x + (rect.size.w - w) / 2, name_y)),
                        color: if on.is_some() {
                            pal().white
                        } else {
                            pal().muted
                        },
                        alpha: 1.0,
                    });
                    if let Some((_, p)) = hold.filter(|(h, _)| h == hit) {
                        canvas.fills.push((
                            circle,
                            if crate::parts::toggle_dot() {
                                pal().raised
                            } else if on == Some(true) {
                                role(Role::CcDetailOn)
                            } else {
                                pal().accent
                            },
                            p,
                        ));
                    }
                    if crate::parts::toggle_dot() {
                        if on == Some(true) {
                            let pip = Rectangle::new(
                                (circle.loc.x + ICON_D - PIP + 1, circle.loc.y - 1).into(),
                                (PIP, PIP).into(),
                            );
                            canvas.shape(pip, PIP / 2, pal().lit);
                        }
                        canvas.card(circle, ICON_D / 2, pal().panel_bg, 1.0);
                    } else {
                        let color = match on {
                            Some(true) => pal().accent,
                            Some(false) => pal().raised,
                            None => pal().field_bg,
                        };
                        canvas.card(circle, ICON_D / 2, color, 1.0);
                    }
                }
                Hit::Tile(tile) => {
                    let row = super::tiles::tile_row(tile);
                    let (on, detail) = state(tile);
                    let (name_y, detail_y) = two_lines_at(rect.loc.y, rect.size.h, ts);
                    let room = rect.size.w - SPACE_L - SPACE_S;
                    canvas.text(
                        paint.fit(&(row.name)(), FONT, room),
                        FONT,
                        Point::from((rect.loc.x + SPACE_L, name_y)),
                        if on.is_some() {
                            pal().white
                        } else {
                            pal().muted
                        },
                    );
                    let room = if crate::parts::toggle_dot() {
                        room - PIP - SPACE_S
                    } else {
                        room
                    };
                    let lit = if crate::parts::toggle_dot() {
                        pal().dim
                    } else {
                        role(Role::CcDetailOn)
                    };
                    canvas.text(
                        paint.fit(&detail, FONT_SMALL, room),
                        FONT_SMALL,
                        Point::from((rect.loc.x + SPACE_L, detail_y)),
                        if on == Some(true) { lit } else { pal().muted },
                    );
                    let pill = *rect;
                    let turning = row.radio.and_then(|r| providers.turning(r));
                    if row.detail.is_some() {
                        let more = Rectangle::new(
                            (rect.loc.x + rect.size.w - MORE_MARK - 2, rect.loc.y + 3).into(),
                            (MORE_MARK, MORE_MARK).into(),
                        );
                        canvas.marks.push(IconMark {
                            name: "pan-end-symbolic",
                            rect: more,
                            alpha: if on.is_some() { 0.6 } else { 0.3 },
                        });
                    }
                    if let Some(turn) = turning {
                        let side = PIP + 12;
                        let at = Rectangle::new(
                            (
                                rect.loc.x + rect.size.w - SPACE_S - (PIP + side) / 2,
                                rect.loc.y + (rect.size.h - side) / 2,
                            )
                                .into(),
                            (side, side).into(),
                        );
                        canvas.ring(at, side / 2, turn.since, frame);
                    }
                    if crate::parts::toggle_dot() {
                        if let Some(on) = on.filter(|_| turning.is_none()) {
                            let at = Point::from((
                                rect.loc.x + rect.size.w - SPACE_S - PIP,
                                rect.loc.y + (rect.size.h - PIP) / 2,
                            ));
                            canvas.shape(
                                Rectangle::new(at, (PIP, PIP).into()),
                                PIP / 2,
                                if on { pal().lit } else { pal().unlit },
                            );
                        }
                        if let Some((_, p)) = hold.filter(|(h, _)| h == hit) {
                            canvas.fills.push((pill, pal().raised, p));
                        }
                        canvas.card(pill, RADIUS_SMALL, pal().panel_bg, 1.0);
                        continue;
                    }
                    if let Some((_, p)) = hold.filter(|(h, _)| h == hit) {
                        canvas.fills.push((
                            pill,
                            if on == Some(true) {
                                role(Role::CcDetailOn)
                            } else {
                                pal().accent
                            },
                            p,
                        ));
                    }
                    let color = match on {
                        Some(true) => pal().accent,
                        Some(false) => pal().raised,
                        None => pal().field_bg,
                    };
                    canvas.card(pill, rect.size.h / 2, color, 1.0);
                }
                Hit::Media(method) => {
                    let icon = match method {
                        "Previous" => "media-skip-backward-symbolic",
                        "Next" => "media-skip-forward-symbolic",
                        _ if media.is_some_and(|m| m.playing()) => "media-playback-pause-symbolic",
                        _ => "media-playback-start-symbolic",
                    };
                    canvas.marks.push(IconMark {
                        name: icon,
                        rect: center(rect, BUTTON_ICON),
                        alpha: 1.0,
                    });
                }
                Hit::Item(item) => {
                    let row = item.row();
                    let mut at = rect.loc + Point::from((SPACE_L, rect.size.h / 2));
                    if let Some(icon) = row.icon {
                        canvas.marks.push(IconMark {
                            name: icon,
                            rect: Rectangle::new(
                                (at.x, at.y - BUTTON_ICON / 2).into(),
                                (BUTTON_ICON, BUTTON_ICON).into(),
                            ),
                            alpha: 1.0,
                        });
                        at.x += BUTTON_ICON + SPACE_M;
                    }
                    canvas.text((row.name)(), FONT, at, pal().white);
                    let mut right = rect.loc.x + rect.size.w - SPACE_L;
                    if self.cc.keys {
                        let w = paint.width(row.cap, FONT_SMALL);
                        let cap_w = (w + 14).max(KEY_CAP);
                        let cap = Rectangle::new(
                            (right - cap_w, rect.loc.y + (rect.size.h - KEY_CAP) / 2).into(),
                            (cap_w, KEY_CAP).into(),
                        );
                        canvas.text(
                            row.cap.to_owned(),
                            FONT_SMALL,
                            Point::from((cap.loc.x + (cap_w - w) / 2, cap.loc.y + KEY_CAP / 2)),
                            pal().white,
                        );
                        canvas.caps.push(cap);
                        right = cap.loc.x - SPACE_S;
                    }
                    if item.held() {
                        canvas.rtexts.push(Text {
                            text: tr!("control-hold"),
                            size: FONT_SMALL,
                            at: Point::from((right, rect.loc.y + rect.size.h / 2)),
                            color: role(Role::CcDetailOn),
                            alpha: 1.0,
                        });
                    }
                    if let Some((_, p)) = hold.filter(|(h, _)| h == hit) {
                        canvas.fills.push((
                            *rect,
                            if item == super::items::PowerItem::PowerOff {
                                role(Role::CcHoldDanger)
                            } else {
                                pal().accent
                            },
                            p,
                        ));
                    }
                    canvas.card(*rect, ROW_TALL / 2, (row.color)(), 1.0);
                }
                _ => {}
            }
        }
        self.cc_sliders_draw(providers, body, canvas);
        if let (Some(card), Some(m)) = (body.media, media) {
            let text_w = card.size.w - 2 * SPACE_L - 3 * (MEDIA_BUTTON + SPACE_XS);
            let one = Block {
                width: text_w,
                lines: 1,
                bold: false,
            };
            let title = if m.title.is_empty() {
                m.name()
            } else {
                m.title.clone()
            };
            canvas.blocks.push((
                Text {
                    text: title,
                    size: FONT,
                    at: card.loc + Point::from((SPACE_L, card.size.h / 2 - 20)),
                    color: pal().white,
                    alpha: 1.0,
                },
                one,
            ));
            if !m.artist.is_empty() {
                canvas.blocks.push((
                    Text {
                        text: m.artist.clone(),
                        size: FONT_SMALL,
                        at: card.loc + Point::from((SPACE_L, card.size.h / 2 + 2)),
                        color: pal().muted,
                        alpha: 1.0,
                    },
                    one,
                ));
            }
            canvas.card(
                card,
                16,
                if crate::parts::outlined() {
                    pal().panel_bg
                } else {
                    role(Role::CcCard)
                },
                1.0,
            );
        }
    }
}

/// A switch whose track's left middle is at `at`.
pub(super) fn switch(canvas: &mut Canvas, at: Point<i32, Logical>, on: bool, alpha: f32) {
    let track = Rectangle::new((at.x, at.y - SWITCH.1 / 2).into(), SWITCH.into());
    if crate::parts::toggle_dot() {
        let d = SWITCH.1 - 6;
        let dot = Rectangle::new(
            (track.loc.x + track.size.w - d, at.y - d / 2).into(),
            (d, d).into(),
        );
        canvas.shapes.push(Shape {
            rect: dot,
            radius: d / 2,
            color: if on { pal().lit } else { pal().unlit },
            alpha,
        });
        return;
    }
    let inset = (SWITCH.1 - SWITCH_KNOB) / 2;
    let kx = if on {
        track.loc.x + track.size.w - inset - SWITCH_KNOB
    } else {
        track.loc.x + inset
    };
    let knob = Rectangle::new(
        (kx, at.y - SWITCH_KNOB / 2).into(),
        (SWITCH_KNOB, SWITCH_KNOB).into(),
    );
    canvas.shapes.push(Shape {
        rect: knob,
        radius: SWITCH_KNOB / 2,
        color: pal().white,
        alpha,
    });
    canvas.shapes.push(Shape {
        rect: track,
        radius: SWITCH.1 / 2,
        color: if on { pal().accent } else { pal().track },
        alpha,
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_lines_never_touch() {
        for ts in [0.8, 1.0, 1.25, 1.5, 1.6] {
            let h = two_lines_h(ts, PILL_H);
            let (a, b) = two_lines_at(0, h, ts);
            assert!(
                a + line_h(FONT, ts) / 2 < b - line_h(FONT_SMALL, ts) / 2,
                "{ts}"
            );
            assert!(
                a - line_h(FONT, ts) / 2 >= 0 && b + line_h(FONT_SMALL, ts) / 2 <= h,
                "{ts}: inside"
            );
        }
        assert_eq!(
            two_lines_h(1.0, PILL_H),
            PILL_H,
            "as it was at the plain size"
        );
    }
}
