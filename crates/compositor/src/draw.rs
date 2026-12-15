use smithay::{
    backend::renderer::element::{
        Kind,
        solid::{SolidColorBuffer, SolidColorRenderElement},
        utils::CropRenderElement,
    },
    utils::{Logical, Physical, Point, Rectangle, Size},
};

use crate::theme::{ROW, SPACE_S, SPACE_XS};
use crate::{
    home::Home,
    icons::{Icon, Icons},
    render::ShellElement,
    text::{Label, Paint},
    theme::RADIUS_SMALL,
};

impl Label {
    pub fn shell<R>(
        &self,
        renderer: &mut R,
        loc: Point<i32, Logical>,
        scale: f64,
        alpha: f32,
    ) -> Option<ShellElement<R>>
    where
        R: crate::bake::Bake,
    {
        self.element(renderer, loc, scale, alpha)
            .map(ShellElement::Memory)
    }

    pub fn shell_sized<R>(
        &self,
        renderer: &mut R,
        loc: Point<i32, Logical>,
        size: Size<i32, Logical>,
        scale: f64,
        alpha: f32,
    ) -> Option<ShellElement<R>>
    where
        R: crate::bake::Bake,
    {
        self.element_sized(renderer, loc, size, scale, alpha)
            .map(ShellElement::Memory)
    }

    /// Where it sits centered in `rect`.
    pub fn centered_in(&self, rect: Rectangle<i32, Logical>) -> Point<i32, Logical> {
        rect.loc
            + Point::from((
                (rect.size.w - self.size.w) / 2,
                (rect.size.h - self.size.h) / 2,
            ))
    }
}

impl Icon {
    pub fn shell<R>(
        &self,
        renderer: &mut R,
        rect: Rectangle<i32, Logical>,
        scale: f64,
        alpha: f32,
    ) -> Option<ShellElement<R>>
    where
        R: crate::bake::Bake,
    {
        self.element(renderer, rect, scale, alpha)
            .map(ShellElement::Memory)
    }
}

/// `text` centered in `rect`.
#[allow(clippy::too_many_arguments)]
pub fn centered<R>(
    paint: &mut Paint,
    renderer: &mut R,
    text: &str,
    font: f32,
    color: [u8; 4],
    rect: Rectangle<i32, Logical>,
    scale: f64,
    alpha: f32,
) -> Option<ShellElement<R>>
where
    R: crate::bake::Bake,
{
    let label = paint.label(text, font, color, scale);
    label.shell(renderer, label.centered_in(rect), scale, alpha)
}

/// How wide the widest digit is: what each digit takes in a time that must not shift.
fn digit_w(paint: &mut Paint, font: f32) -> i32 {
    ('0'..='9')
        .map(|d| paint.width(d.encode_utf8(&mut [0; 4]), font))
        .max()
        .unwrap_or(0)
}

/// How wide `text` is with each digit as wide as the widest (tabular figures).
pub fn tabular_width(paint: &mut Paint, text: &str, font: f32) -> i32 {
    let digit = digit_w(paint, font);
    text.chars()
        .map(|c| match c {
            '0'..='9' => digit,
            c => paint.width(c.encode_utf8(&mut [0; 4]), font),
        })
        .sum()
}

/// Text to draw in tabular figures.
pub struct Figures<'a> {
    pub text: &'a str,
    pub font: f32,
    pub color: [u8; 4],
}

/// `figures` from `at`, each digit centered in a cell as wide as the widest: a time that goes
/// on keeps its width and its colon in place.
pub fn tabular<R>(
    paint: &mut Paint,
    renderer: &mut R,
    Figures { text, font, color }: Figures,
    at: Point<i32, Logical>,
    scale: f64,
    alpha: f32,
) -> Vec<ShellElement<R>>
where
    R: crate::bake::Bake,
{
    let digit = digit_w(paint, font);
    let mut x = at.x;
    let mut elements = Vec::new();
    for c in text.chars() {
        let s = c.encode_utf8(&mut [0; 4]).to_owned();
        let cell = match c {
            '0'..='9' => digit,
            _ => paint.width(&s, font),
        };
        let label = paint.label(&s, font, color, scale);
        elements.extend(label.shell(
            renderer,
            Point::from((x + (cell - label.size.w) / 2, at.y)),
            scale,
            alpha,
        ));
        x += cell;
    }
    elements
}

/// A straight colour premultiplied by its alpha, as the shell's shapes take it.
pub fn premultiplied(c: [u8; 4]) -> [u8; 4] {
    let a = c[3] as u32;
    [
        (c[0] as u32 * a / 255) as u8,
        (c[1] as u32 * a / 255) as u8,
        (c[2] as u32 * a / 255) as u8,
        c[3],
    ]
}

/// A pill (or a badge): `text` centered on a shape rounded to half its height.
#[allow(clippy::too_many_arguments)]
pub fn pill<R>(
    paint: &mut Paint,
    renderer: &mut R,
    text: &str,
    font: f32,
    color: [u8; 4],
    bg: [u8; 4],
    rect: Rectangle<i32, Logical>,
    scale: f64,
    alpha: f32,
) -> Vec<ShellElement<R>>
where
    R: crate::bake::Bake,
{
    let mut elements: Vec<_> = centered(paint, renderer, text, font, color, rect, scale, alpha)
        .into_iter()
        .collect();
    elements.extend(
        paint
            .rounded(rect.size, rect.size.h / 2, bg, scale)
            .shell(renderer, rect.loc, scale, alpha),
    );
    elements
}

/// A close button: × on a disc filling `circle`.
pub fn close_disc<R>(
    paint: &mut Paint,
    renderer: &mut R,
    circle: Rectangle<i32, Logical>,
    font: f32,
    bg: [u8; 4],
    scale: f64,
    alpha: f32,
) -> Vec<ShellElement<R>>
where
    R: crate::bake::Bake,
{
    let mut elements: Vec<_> = centered(
        paint,
        renderer,
        "×",
        font,
        crate::look::pal().white,
        circle,
        scale,
        alpha,
    )
    .into_iter()
    .collect();
    elements.extend(
        paint
            .rounded(circle.size, circle.size.w / 2, bg, scale)
            .shell(renderer, circle.loc, scale, alpha),
    );
    elements
}

pub const MENU_W: i32 = 220;
pub const MENU_PAD: i32 = SPACE_S;
const MENU_TITLE: i32 = 40;
const MENU_ROW: i32 = 56;
/// A pad's keys to a row.
const MENU_KEYS_ACROSS: usize = 3;
/// Between a menu and what it is for.
pub const MENU_GAP: i32 = SPACE_S;

/// What a menu offers: a pad of keys under its title, three to a row, then its rows.
pub struct Choices<C> {
    pub keys: Vec<(C, String, KeyLook)>,
    pub rows: Vec<(C, String)>,
}

impl<C> From<Vec<(C, String)>> for Choices<C> {
    fn from(rows: Vec<(C, String)>) -> Self {
        Self {
            keys: Vec::new(),
            rows,
        }
    }
}

/// A pad's key: lit for what is chosen now, raised for what something else has, else plain.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyLook {
    Lit,
    Taken,
    Free,
}

/// A menu of a pad of `keys` and `rows` finger-sized rows under its title, its panel `MENU_W`
/// wide from `x`: above the line `y` when `up`, else below it. The panel, and each key then
/// each row.
pub fn menu_place(
    x: i32,
    y: i32,
    keys: usize,
    rows: usize,
    up: bool,
) -> (Rectangle<i32, Logical>, Vec<Rectangle<i32, Logical>>) {
    let h = menu_height(keys, rows);
    let top = if up { y - MENU_GAP - h } else { y + MENU_GAP };
    let panel = Rectangle::new((x, top).into(), (MENU_W, h).into());
    let inner = MENU_W - 2 * MENU_PAD;
    let key_w = inner / MENU_KEYS_ACROSS as i32;
    let pad_top = top + MENU_PAD + MENU_TITLE;
    let rows_top = pad_top + pad_height(keys);
    let keys = (0..keys).map(|i| {
        let (column, row) = ((i % MENU_KEYS_ACROSS) as i32, (i / MENU_KEYS_ACROSS) as i32);
        Rectangle::new(
            (x + MENU_PAD + column * key_w, pad_top + row * ROW).into(),
            (key_w, ROW).into(),
        )
    });
    let rows = (0..rows as i32).map(|i| {
        Rectangle::new(
            (x + MENU_PAD, rows_top + i * MENU_ROW).into(),
            (inner, MENU_ROW).into(),
        )
    });
    (panel, keys.chain(rows).collect())
}

fn pad_height(keys: usize) -> i32 {
    keys.div_ceil(MENU_KEYS_ACROSS) as i32 * ROW
}

fn menu_height(keys: usize, rows: usize) -> i32 {
    2 * MENU_PAD + MENU_TITLE + pad_height(keys) + rows as i32 * MENU_ROW
}

/// How many rows a menu `h` high with its gap has room for.
pub fn menu_rows_in(h: i32) -> usize {
    ((h - MENU_GAP - menu_height(0, 0)) / MENU_ROW).max(0) as usize
}

/// A row of a placed menu, or a key of its pad: where it is, the choice it makes and its words.
pub struct MenuRow<C> {
    pub rect: Rectangle<i32, Logical>,
    pub choice: C,
    pub text: String,
    /// How it looks when it is a key of the pad.
    pub key: Option<KeyLook>,
}

/// A menu placed by what it is for: its panel, title, keys and rows, and the point on its edge
/// nearest what it belongs to, which it grows from.
pub struct PlacedMenu<C> {
    pub panel: Rectangle<i32, Logical>,
    pub title: String,
    /// The pad's keys first, then the rows.
    pub rows: Vec<MenuRow<C>>,
    pub from: Point<i32, Logical>,
}

impl<C> PlacedMenu<C> {
    /// From `x` over the line `y`, growing from `from_x` on its bottom edge.
    pub fn over(
        x: i32,
        y: i32,
        from_x: i32,
        title: String,
        choices: impl Into<Choices<C>>,
    ) -> Self {
        Self::at(x, y, true, from_x, title, choices.into())
    }

    /// From `x` under the line `under`, or over the line `over` when it would end below `end`;
    /// growing from `from_x` on the edge nearer what it is for.
    pub fn under_or_over(
        x: i32,
        under: i32,
        over: i32,
        end: i32,
        from_x: i32,
        title: String,
        choices: impl Into<Choices<C>>,
    ) -> Self {
        let choices = choices.into();
        match under + MENU_GAP + menu_height(choices.keys.len(), choices.rows.len()) > end {
            true => Self::at(x, over, true, from_x, title, choices),
            false => Self::at(x, under, false, from_x, title, choices),
        }
    }

    fn at(x: i32, y: i32, up: bool, from_x: i32, title: String, choices: Choices<C>) -> Self {
        let (panel, rects) = menu_place(x, y, choices.keys.len(), choices.rows.len(), up);
        let from_y = match up {
            true => panel.loc.y + panel.size.h,
            false => panel.loc.y,
        };
        let keys = choices
            .keys
            .into_iter()
            .map(|(choice, text, look)| (choice, text, Some(look)));
        let rows = choices
            .rows
            .into_iter()
            .map(|(choice, text)| (choice, text, None));
        let rows = rects
            .into_iter()
            .zip(keys.chain(rows))
            .map(|(rect, (choice, text, key))| MenuRow {
                rect,
                choice,
                text,
                key,
            })
            .collect();
        Self {
            panel,
            title,
            rows,
            from: Point::from((from_x, from_y)),
        }
    }

    pub fn contains(&self, pos: Point<f64, Logical>) -> bool {
        self.panel.to_f64().contains(pos)
    }

    /// The row under `pos`, if any.
    pub fn row_at(&self, pos: Point<f64, Logical>) -> Option<usize> {
        self.rows.iter().position(|r| r.rect.to_f64().contains(pos))
    }

    /// The choice under `pos`, if any.
    pub fn choice_at(self, pos: Point<f64, Logical>) -> Option<C> {
        self.rows
            .into_iter()
            .find(|r| r.rect.to_f64().contains(pos))
            .map(|r| r.choice)
    }

    /// The same, `w` wide from its left end.
    pub fn wide(mut self, w: i32) -> Self {
        let more = w - self.panel.size.w;
        self.panel.size.w = w;
        for row in &mut self.rows {
            row.rect.size.w += more;
        }
        self
    }

    /// As drawn, row `pressed` under a finger, no row marked.
    pub fn drawn(self, pressed: Option<usize>) -> DrawnMenu {
        DrawnMenu {
            panel: self.panel,
            title: self.title,
            keys: self.rows.iter().map_while(|r| r.key).collect(),
            rows: self.rows.into_iter().map(|r| (r.rect, r.text)).collect(),
            marks: Vec::new(),
            heads: Vec::new(),
            pressed,
            from: self.from,
        }
    }
}

impl<C: PartialEq> PlacedMenu<C> {
    /// The row of `choice`.
    pub fn index_of(&self, choice: &C) -> Option<usize> {
        self.rows.iter().position(|r| r.choice == *choice)
    }
}

/// A menu placed by `menu_place` as drawn: its panel, title, how its pad's keys look, its keys'
/// and rows' words and whether a row is a setting on or off, the key or row a finger is on, and
/// the point on its edge nearest what it belongs to, which it grows from.
#[derive(Clone)]
pub struct DrawnMenu {
    pub panel: Rectangle<i32, Logical>,
    pub title: String,
    /// The first of `rows` are the pad's keys, one look each.
    pub keys: Vec<KeyLook>,
    pub rows: Vec<(Rectangle<i32, Logical>, String)>,
    pub marks: Vec<Option<bool>>,
    /// The rows that are a title over those after them, with a line above.
    pub heads: Vec<usize>,
    pub pressed: Option<usize>,
    pub from: Point<i32, Logical>,
}

/// The mark of a row that is a setting: a dot, lit when on.
const MARK: i32 = 14;

/// A menu growing and fading in from what it belongs to as it opens, and fading back out once
/// closed, as it showed last; `K` tells one menu from the next.
pub struct MenuFade<K> {
    reveal: crate::motion::Reveal,
    shown: Option<(K, DrawnMenu)>,
}

impl<K> Default for MenuFade<K> {
    fn default() -> Self {
        Self {
            reveal: crate::motion::Reveal::at(0.0),
            shown: None,
        }
    }
}

impl<K: PartialEq> MenuFade<K> {
    /// The menu open now under `key`, or none. What to draw this frame and how far it is in.
    pub fn follow(
        &mut self,
        open: Option<(K, DrawnMenu)>,
        now: std::time::Instant,
        omega: f64,
    ) -> Option<(&DrawnMenu, f64)> {
        match open {
            Some((key, menu)) => {
                if self.shown.as_ref().is_none_or(|(k, _)| *k != key) {
                    self.reveal = crate::motion::Reveal::at(0.0);
                }
                if !self.reveal.is_open() {
                    self.reveal.aim(true, now, omega);
                }
                self.shown = Some((key, menu));
            }
            None => self.close(now, omega),
        }
        let (_, menu) = self.shown.as_ref()?;
        Some((menu, self.reveal.value(now).clamp(0.0, 1.0)))
    }

    pub fn close(&mut self, now: std::time::Instant, omega: f64) {
        if self.reveal.is_open() {
            self.reveal.aim(false, now, omega);
        }
    }

    pub fn key(&self) -> Option<&K> {
        self.shown.as_ref().map(|(k, _)| k)
    }

    pub fn tick(&mut self, now: std::time::Instant) {
        if self.reveal.settled(now, crate::motion::SETTLED) && !self.reveal.is_open() {
            self.shown = None;
        }
    }

    /// Moving, or closed and still to be let go of.
    pub fn is_moving(&self) -> bool {
        self.reveal.is_moving() || (!self.reveal.is_open() && self.shown.is_some())
    }
}

/// A menu as `MenuFade` has it `t` of the way in: from `grow` of its size at its `from`, and
/// faded as much.
pub fn menu<R>(
    paint: &mut Paint,
    renderer: &mut R,
    menu: &DrawnMenu,
    t: f64,
    grow: f64,
    scale: f64,
) -> Vec<ShellElement<R>>
where
    R: crate::bake::Bake,
{
    use crate::theme::{FONT, RADIUS};
    let DrawnMenu {
        panel,
        title,
        keys,
        rows,
        marks,
        heads,
        pressed,
        from,
    } = menu;
    let (panel, pressed, from) = (*panel, *pressed, *from);
    let (alpha, k) = (t as f32, grow + (1.0 - grow) * t);
    let place = |loc: Point<i32, Logical>, size: Size<i32, Logical>| {
        let at = |v: i32, o: i32| o + ((v - o) as f64 * k).round() as i32;
        let loc = Point::from((at(loc.x, from.x), at(loc.y, from.y)));
        (
            loc,
            Size::from((
                (size.w as f64 * k).round() as i32,
                (size.h as f64 * k).round() as i32,
            )),
        )
    };
    let put = |label: &Label, renderer: &mut R, loc: Point<i32, Logical>| match k >= 0.999 {
        true => label.shell(renderer, loc, scale, alpha),
        false => {
            let (loc, size) = place(loc, label.size);
            label.shell_sized(renderer, loc, size, scale, alpha)
        }
    };
    let pal = crate::look::pal();
    let mut elements = Vec::new();
    let title = paint.fit(title, FONT, MENU_W - 4 * MENU_PAD);
    let label = paint.block(
        &title,
        FONT,
        pal.muted,
        scale,
        crate::text::Block {
            width: 0,
            lines: 1,
            bold: true,
        },
    );
    let loc = Point::from((
        panel.loc.x + 3 * MENU_PAD,
        panel.loc.y + MENU_PAD + (MENU_TITLE - label.size.h) / 2,
    ));
    elements.extend(put(label, renderer, loc));
    let mut shades = Vec::new();
    for (i, ((key, text), &look)) in rows.iter().zip(keys).enumerate() {
        let label = paint.label(text, FONT, pal.white, scale);
        let loc = Point::from((
            key.loc.x + (key.size.w - label.size.w) / 2,
            key.loc.y + (key.size.h - label.size.h) / 2,
        ));
        elements.extend(put(label, renderer, loc));
        let shade = match (look, pressed == Some(i)) {
            (KeyLook::Lit, _) => Some(pal.accent),
            (KeyLook::Taken, true) => Some(pal.track),
            (KeyLook::Taken, false) | (KeyLook::Free, true) => Some(pal.raised),
            (KeyLook::Free, false) => None,
        };
        if let Some(shade) = shade {
            let inset = SPACE_XS / 2;
            shades.extend(put(
                paint.rounded(
                    (key.size.w - 2 * inset, key.size.h - 2 * inset).into(),
                    crate::parts::radius(RADIUS - MENU_PAD),
                    shade,
                    scale,
                ),
                renderer,
                key.loc + Point::from((inset, inset)),
            ));
        }
    }
    for (i, (row, text)) in rows.iter().enumerate().skip(keys.len()) {
        if heads.contains(&i) {
            let text = paint.fit(text, FONT, row.size.w - 4 * MENU_PAD);
            let label = paint.block(
                &text,
                FONT,
                pal.muted,
                scale,
                crate::text::Block {
                    width: 0,
                    lines: 1,
                    bold: true,
                },
            );
            let loc = Point::from((
                row.loc.x + 2 * MENU_PAD,
                row.loc.y + (row.size.h - label.size.h) / 2,
            ));
            elements.extend(put(label, renderer, loc));
            let line = Size::from((row.size.w - 4 * MENU_PAD, crate::parts::edge()));
            let line = paint.rounded(line, 0, pal.track, scale);
            elements.extend(put(
                line,
                renderer,
                row.loc + Point::from((2 * MENU_PAD, 0)),
            ));
            continue;
        }
        let mark = marks.get(i).copied().flatten();
        let room = if mark.is_some() {
            MARK + 2 * MENU_PAD
        } else {
            0
        };
        let text = paint.fit(text, FONT, row.size.w - 4 * MENU_PAD - room);
        let label = paint.label(&text, FONT, pal.white, scale);
        let loc = Point::from((
            row.loc.x + 2 * MENU_PAD,
            row.loc.y + (row.size.h - label.size.h) / 2,
        ));
        elements.extend(put(label, renderer, loc));
        if let Some(on) = mark {
            let loc = Point::from((
                row.loc.x + row.size.w - 2 * MENU_PAD - MARK,
                row.loc.y + (row.size.h - MARK) / 2,
            ));
            elements.extend(put(
                paint.rounded(
                    (MARK, MARK).into(),
                    MARK / 2,
                    if on { pal.accent } else { pal.track },
                    scale,
                ),
                renderer,
                loc,
            ));
        }
        if pressed == Some(i) {
            shades.extend(put(
                paint.rounded(
                    row.size,
                    crate::parts::radius(RADIUS - MENU_PAD),
                    pal.raised,
                    scale,
                ),
                renderer,
                row.loc,
            ));
        }
    }
    elements.extend(shades);
    elements.extend(put(
        paint.rounded(
            panel.size,
            crate::parts::radius(RADIUS),
            pal.panel_bg,
            scale,
        ),
        renderer,
        panel.loc,
    ));
    elements
}

/// What stands for an app without an icon: the first letter of its name, on a shape if it has one.
pub struct Initial<'a> {
    pub name: &'a str,
    pub font: f32,
    /// The shape's color and corner radius.
    pub tile: Option<([u8; 4], i32)>,
}

impl<'a> Initial<'a> {
    /// On a rounded tile of the app's own color.
    pub fn tiled(name: &'a str, font: f32, corner: i32) -> Self {
        Self {
            name,
            font,
            tile: Some((app_tile_color(Some(name)), corner)),
        }
    }
}

/// A window's app as the window lists (Alt+Tab, the share chooser) show it: home's entry for its
/// app_id, else the app_id for its name and the icon the entries or the theme give it.
pub struct WindowApp {
    pub name: String,
    icon: Option<String>,
}

impl WindowApp {
    pub fn of(home: &mut Home, icons: &mut Icons, app_id: &str) -> Self {
        let app = home.find(app_id).and_then(|i| home.app(i));
        let name = app
            .map(|a| a.name.clone())
            .unwrap_or_else(|| app_id.to_owned());
        let icon = app
            .and_then(|a| a.icon.clone())
            .or_else(|| (!app_id.is_empty()).then(|| icons.name_of(app_id)));
        Self { name, icon }
    }

    /// Its icon cut like a tile, `side` logical px across, once it is there.
    pub fn icon<'i>(&self, icons: &'i mut Icons, side: i32, scale: f64) -> Option<&'i Icon> {
        self.icon
            .as_deref()
            .and_then(|i| icons.tile(i, side, scale).ready())
    }

    pub fn initial(&self) -> Initial<'_> {
        Initial::tiled(&self.name, 26.0, RADIUS_SMALL)
    }
}

pub fn initial_of(name: &str) -> String {
    name.chars()
        .next()
        .map(|c| c.to_uppercase().collect())
        .unwrap_or_default()
}

/// The color an app without an icon is shown in, premultiplied.
pub fn app_tile_color(name: Option<&str>) -> [u8; 4] {
    crate::icons::app_color(name).map(|c| (c * 255.0) as u8)
}

/// An app's icon filling `rect`, or else its initial; nothing while neither is given.
#[allow(clippy::too_many_arguments)]
pub fn app_mark<R>(
    paint: &mut Paint,
    renderer: &mut R,
    icon: Option<&Icon>,
    initial: Option<Initial>,
    rect: Rectangle<i32, Logical>,
    scale: f64,
    alpha: f32,
) -> Vec<ShellElement<R>>
where
    R: crate::bake::Bake,
{
    if let Some(icon) = icon {
        return icon
            .shell(renderer, rect, scale, alpha)
            .into_iter()
            .collect();
    }
    let Some(initial) = initial else {
        return Vec::new();
    };
    // On a tile the initial stands for the app's icon, which no look recolours.
    let ink = if initial.tile.is_some() {
        crate::theme::WHITE
    } else {
        crate::look::pal().white
    };
    let mut elements: Vec<_> = centered(
        paint,
        renderer,
        &initial_of(initial.name),
        initial.font,
        ink,
        rect,
        scale,
        alpha,
    )
    .into_iter()
    .collect();
    if let Some((color, radius)) = initial.tile {
        elements.extend(
            paint
                .rounded(rect.size, radius, color, scale)
                .shell(renderer, rect.loc, scale, alpha),
        );
    }
    elements
}

/// `buffer` made `rect` in `color`, drawn. A solid keeps its buffer from frame to frame, so it is
/// drawn again only when its size or color changes.
pub fn solid(
    buffer: &mut SolidColorBuffer,
    rect: Rectangle<i32, Logical>,
    color: [f32; 4],
    scale: f64,
    alpha: f32,
) -> SolidColorRenderElement {
    buffer.update(rect.size, color);
    SolidColorRenderElement::from_buffer(
        buffer,
        rect.loc.to_physical_precise_round(scale),
        scale,
        alpha,
        Kind::Unspecified,
    )
}

/// Solids a screen draws in a number that changes, each keeping the buffer of its place in the
/// frame.
#[derive(Default)]
pub struct Solids(Vec<SolidColorBuffer>);

impl Solids {
    /// The solid at place `i` of this frame.
    pub fn nth(
        &mut self,
        i: usize,
        rect: Rectangle<i32, Logical>,
        color: [f32; 4],
        scale: f64,
        alpha: f32,
    ) -> SolidColorRenderElement {
        if self.0.len() <= i {
            self.0.resize_with(i + 1, SolidColorBuffer::default);
        }
        solid(&mut self.0[i], rect, color, scale, alpha)
    }
}

pub fn cropped<R>(
    elements: Vec<ShellElement<R>>,
    clip: Rectangle<i32, Physical>,
    scale: f64,
) -> Vec<ShellElement<R>>
where
    R: crate::bake::Bake,
{
    let crop = |e| match e {
        ShellElement::Memory(m) => {
            CropRenderElement::from_element(m, scale, clip).map(ShellElement::Cropped)
        }
        other => Some(other),
    };
    let mut out = Vec::with_capacity(elements.len());
    let mut elements = elements.into_iter();
    while let Some(e) = elements.next() {
        let ShellElement::Glass(mut slot) = e else {
            out.extend(crop(e));
            continue;
        };
        let fill: Vec<_> = elements
            .by_ref()
            .take(slot.covers)
            .filter_map(crop)
            .collect();
        let Some(clip) = slot
            .clip
            .map_or(Some(clip), |c| c.intersection(clip))
            .filter(|_| !fill.is_empty())
        else {
            out.extend(fill);
            continue;
        };
        slot.covers = fill.len();
        slot.clip = Some(clip);
        out.push(ShellElement::Glass(slot));
        out.extend(fill);
    }
    out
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
    R: crate::bake::Bake,
{
    let w = (rect.size.w as f64 * fraction.clamp(0.0, 1.0)).round() as i32;
    if w <= 0 {
        return None;
    }
    let element = paint
        .rounded(rect.size, radius, color, scale)
        .element(renderer, rect.loc, scale, alpha)?;
    let clip = Rectangle::<i32, Logical>::new(rect.loc, (w, rect.size.h).into())
        .to_physical_precise_round(scale);
    CropRenderElement::from_element(element, scale, clip).map(ShellElement::Cropped)
}

/// `rect` filled with a shape rounded by `radius` (`color` premultiplied RGBA), for a big one
/// whose size keeps changing (a panel growing to its page): its ends are cut from small shapes
/// and its middle is `middle` filled, the same pixels as the whole shape without rasterizing
/// millions of them at every size.
#[allow(clippy::too_many_arguments)]
pub fn rounded_slab<R>(
    paint: &mut Paint,
    renderer: &mut R,
    middle: &mut SolidColorBuffer,
    rect: Rectangle<i32, Logical>,
    radius: i32,
    color: [u8; 4],
    scale: f64,
    alpha: f32,
) -> Vec<ShellElement<R>>
where
    R: crate::bake::Bake,
{
    let Size { w, h, .. } = rect.size;
    let small = (w as f64 * h as f64 * scale * scale) < (256 * 256) as f64;
    if small || radius <= 0 || h <= 2 * radius || w < 2 * radius {
        return paint
            .rounded(rect.size, radius, color, scale)
            .shell(renderer, rect.loc, scale, alpha)
            .into_iter()
            .collect();
    }
    let cap = Size::from((w, radius));
    let rows = (radius as f64 * scale).round() as i32;
    let mut elements = Vec::new();
    // Rows counted from a rounded shape's end are the same at any height past both corners. The
    // bottom end comes from a shape a pixel taller so that its buffer, and so its element id, is
    // its own.
    let top = paint.rounded((w, 2 * radius).into(), radius, color, scale);
    elements.extend(
        top.element_rows(renderer, 0..rows, rect.loc, cap, scale, alpha)
            .map(ShellElement::Memory),
    );
    let bottom = paint.rounded((w, 2 * radius + 1).into(), radius, color, scale);
    let end = bottom.pixel_height();
    let at = rect.loc + Point::from((0, h - radius));
    elements.extend(
        bottom
            .element_rows(renderer, end - rows..end, at, cap, scale, alpha)
            .map(ShellElement::Memory),
    );
    let [r, g, b, a] = color.map(|c| c as f32 / 255.0);
    let between = Rectangle::new(
        rect.loc + Point::from((0, radius)),
        (w, h - 2 * radius).into(),
    );
    elements.push(ShellElement::Solid(solid(
        middle,
        between,
        [r, g, b, a],
        scale,
        alpha,
    )));
    elements
}

/// `rect` filled with a shape rounded by `radius`, for one whose width keeps changing (a label
/// row zooming with the overview): its ends are cut from shapes of its height and its middle is
/// a straight column stretched, so no width is rasterized anew. Each piece is a shape of its own
/// width, so that its buffer, and so its element id, is its own.
#[allow(clippy::too_many_arguments)]
pub fn rounded_band<R>(
    paint: &mut Paint,
    renderer: &mut R,
    rect: Rectangle<i32, Logical>,
    radius: i32,
    color: [u8; 4],
    scale: f64,
    alpha: f32,
) -> Vec<ShellElement<R>>
where
    R: crate::bake::Bake,
{
    let Size { w, h, .. } = rect.size;
    let r = radius.min(h / 2);
    if r <= 0 || w <= 2 * r + 2 {
        return paint
            .rounded(rect.size, radius, color, scale)
            .shell(renderer, rect.loc, scale, alpha)
            .into_iter()
            .collect();
    }
    let cols = (r as f64 * scale).round() as i32;
    let cap = Size::from((r, h));
    let mut elements = Vec::new();
    let left = paint.rounded((2 * r, h).into(), radius, color, scale);
    elements.extend(
        left.element_columns(renderer, 0..cols, rect.loc, cap, scale, alpha)
            .map(ShellElement::Memory),
    );
    let right = paint.rounded((2 * r + 1, h).into(), radius, color, scale);
    let end = right.pixel_width();
    elements.extend(
        right
            .element_columns(
                renderer,
                end - cols..end,
                rect.loc + Point::from((w - r, 0)),
                cap,
                scale,
                alpha,
            )
            .map(ShellElement::Memory),
    );
    let middle = paint.rounded((2 * r + 2, h).into(), radius, color, scale);
    elements.extend(
        middle
            .element_columns(
                renderer,
                cols..cols + 1,
                rect.loc + Point::from((r, 0)),
                (w - 2 * r, h).into(),
                scale,
                alpha,
            )
            .map(ShellElement::Memory),
    );
    elements
}

/// A sparkline as bars `step` apart, the newest at the right: each of `values` (0..=`max`) a bar
/// `bar` wide up from `rect`'s bottom, at least 1 px tall so a quiet stretch still shows; only as
/// many of the latest as fit.
pub fn spark_bars(
    values: impl DoubleEndedIterator<Item = f64>,
    max: f64,
    rect: Rectangle<i32, Logical>,
    step: i32,
    bar: i32,
) -> Vec<Rectangle<i32, Logical>> {
    let fit = (rect.size.w / step.max(1)).max(0) as usize;
    let right = rect.loc.x + rect.size.w;
    values
        .rev()
        .take(fit)
        .enumerate()
        .map(|(k, v)| {
            let h = ((v / max).clamp(0.0, 1.0) * rect.size.h as f64)
                .round()
                .max(1.0) as i32;
            Rectangle::new(
                (right - k as i32 * step - bar, rect.loc.y + rect.size.h - h).into(),
                (bar, h).into(),
            )
        })
        .collect()
}

pub fn spark<R>(
    paint: &mut crate::text::Paint,
    renderer: &mut R,
    bars: &[Rectangle<i32, Logical>],
    color: [u8; 4],
    scale: f64,
) -> Vec<ShellElement<R>>
where
    R: crate::bake::Bake,
{
    bars.iter()
        .filter_map(|r| {
            paint
                .rounded(r.size, 0, color, scale)
                .element(renderer, r.loc, scale, 1.0)
                .map(ShellElement::Memory)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spark_bars_stand_on_the_bottom_newest_at_the_right() {
        let rect = Rectangle::new((10, 100).into(), (20, 40).into());
        let bars = spark_bars(
            [100.0, 0.0, 50.0, 25.0, 200.0, 50.0].into_iter(),
            100.0,
            rect,
            4,
            3,
        );
        assert_eq!(bars.len(), 5, "as many as fit");
        assert_eq!(
            bars[0],
            Rectangle::new((27, 120).into(), (3, 20).into()),
            "the newest, half tall, at the right"
        );
        assert_eq!(
            bars[1],
            Rectangle::new((23, 100).into(), (3, 40).into()),
            "over the top is the top"
        );
        assert_eq!(bars[3].size.h, 20);
        assert_eq!(bars[4].size.h, 1, "zero still shows");
        assert_eq!(bars[4].loc.x, 11);
        assert!(bars.iter().all(|b| b.loc.y + b.size.h == 140));
        assert!(spark_bars(std::iter::empty(), 100.0, rect, 4, 3).is_empty());
    }

    #[test]
    fn a_menu_grows_in_and_fades_out_even_unseen() {
        use std::time::{Duration, Instant};
        let menu = DrawnMenu {
            panel: Rectangle::new((0, 0).into(), (100, 100).into()),
            title: "a".into(),
            keys: Vec::new(),
            rows: Vec::new(),
            marks: Vec::new(),
            heads: Vec::new(),
            pressed: None,
            from: (50, 100).into(),
        };
        let (mut fade, t0, omega) = (MenuFade::<u32>::default(), Instant::now(), 20.0);
        assert_eq!(
            fade.follow(Some((1, menu.clone())), t0, omega)
                .map(|(_, t)| t),
            Some(0.0),
            "from nothing"
        );
        let t1 = t0 + Duration::from_secs(2);
        fade.tick(t1);
        assert!(
            fade.follow(Some((1, menu.clone())), t1, omega)
                .is_some_and(|(_, t)| t > 0.99)
        );
        assert!(!fade.is_moving());
        fade.close(t1, omega);
        assert!(fade.is_moving(), "closed, it fades out");
        let t2 = t1 + Duration::from_secs(2);
        fade.tick(t2);
        assert!(
            fade.key().is_none() && !fade.is_moving(),
            "gone without being drawn"
        );
        assert!(
            fade.follow(None, t2, omega).is_none(),
            "and not drawn again later"
        );
        assert_eq!(
            fade.follow(Some((2, menu)), t2, omega).map(|(_, t)| t),
            Some(0.0),
            "another menu starts over"
        );
    }
}
