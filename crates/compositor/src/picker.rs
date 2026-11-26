//! The colour picker: the display at hand is taken once, without the screen shader, and shown
//! still while a magnifier follows the finger or the pointer. Let go (or clicked, or Enter), the
//! pixel under it is copied in the format the settings name, every format, or shown with a copy
//! button for each.

use smithay::{
    backend::renderer::element::{
        Kind,
        solid::{SolidColorBuffer, SolidColorRenderElement},
    },
    input::keyboard::Keysym,
    output::Output,
    utils::{Logical, Point, Rectangle, Transform},
};
use subline_color::picked::{FORMATS, write, write_all};
use subline_gesture::TouchEvent;
use subline_i18n::tr;
use subline_ipc::{ButtonRect, PickerRow, PickerState};

use crate::{
    look::pal,
    render::ShellElement,
    state::Subline,
    surfaces::{Cx, Draw, Fx, Here},
    text::Label,
    theme::{FONT, FONT_BODY, FONT_SMALL, RADIUS, RADIUS_LARGE},
    touch::{Claim, TouchTrack},
};

/// The magnifier's diameter, and how many of the display's pixels it shows across.
const LOUPE: i32 = 132;
const CELLS: i32 = 11;
/// From the pixel picked up to the magnifier's bottom: clear of a fingertip.
const LIFT: i32 = 60;
const BUTTON: (i32, i32) = (88, 44);
const PAD: i32 = 8;
const MARGIN: i32 = 16;
const HINT_GAP: i32 = 12;
const CARD_W: i32 = 340;
const CARD_PAD: i32 = 16;
const SWATCH: i32 = 56;
const ROW_H: i32 = 44;
const COPY: (i32, i32) = (72, 32);
const NAME_W: i32 = 52;

/// Answers who asked through IPC, with the colour or none.
pub type Answer = Box<dyn FnOnce(Option<[u8; 3]>)>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Button {
    Close,
    /// The copy button of the format at that place in `FORMATS`.
    Copy(usize),
}

impl Button {
    fn name(self) -> String {
        match self {
            Button::Close => "close".into(),
            Button::Copy(i) => format!("copy:{}", FORMATS[i]),
        }
    }
}

/// The display as it was, upright, in its own pixels.
struct Snap {
    rgba: Vec<u8>,
    size: (i32, i32),
    picture: Label,
}

impl Snap {
    fn pixel(&self, (x, y): (i32, i32)) -> Option<[u8; 3]> {
        if x < 0 || y < 0 || x >= self.size.0 || y >= self.size.1 {
            return None;
        }
        let i = (y as usize * self.size.0 as usize + x as usize) * 4;
        Some([self.rgba[i], self.rgba[i + 1], self.rgba[i + 2]])
    }
}

enum Stage {
    Picking,
    /// The result, and which format was copied last.
    Shown([u8; 3], Option<usize>),
}

enum Hold {
    /// Moving the magnifier; let go, the pixel under it is picked.
    Aim,
    Button(Button),
    /// Outside the result's card: let go, it closes.
    Away,
}

struct Open {
    output: Output,
    turn: Transform,
    snap: Option<Snap>,
    /// The pixel under the magnifier.
    px: Option<(i32, i32)>,
    /// Where the pointer was last seen, so the keys may move off it.
    pointer: Option<Point<f64, Logical>>,
    hold: Option<Claim<Hold>>,
    stage: Stage,
    answer: Option<Answer>,
}

#[derive(Default)]
pub struct Picker {
    open: Option<Open>,
    /// While its picture is taken: the cursor stays out of it.
    pub snapping: bool,
    /// The magnifier, kept while its pixel and scale stay.
    loupe: Option<((i32, i32), f64, Label)>,
    scrim: SolidColorBuffer,
}

/// The card showing the result: the card, the swatch, each format's row and copy button, and
/// the close button.
struct Card {
    card: Rectangle<i32, Logical>,
    swatch: Rectangle<i32, Logical>,
    rows: Vec<(Rectangle<i32, Logical>, Rectangle<i32, Logical>)>,
    close: Rectangle<i32, Logical>,
}

fn card(here: &Here) -> Card {
    let area = here.work_area();
    let n = FORMATS.len() as i32;
    let h = 2 * CARD_PAD + SWATCH + PAD + n * ROW_H + PAD + BUTTON.1;
    let card = Rectangle::new(
        (
            area.loc.x + (area.size.w - CARD_W) / 2,
            area.loc.y + (area.size.h - h) / 2,
        )
            .into(),
        (CARD_W, h).into(),
    );
    let x = card.loc.x + CARD_PAD;
    let swatch = Rectangle::new((x, card.loc.y + CARD_PAD).into(), (SWATCH, SWATCH).into());
    let top = swatch.loc.y + SWATCH + PAD;
    let rows = (0..n)
        .map(|i| {
            let row = Rectangle::new(
                (x, top + i * ROW_H).into(),
                (CARD_W - 2 * CARD_PAD, ROW_H).into(),
            );
            let copy = Rectangle::new(
                (
                    row.loc.x + row.size.w - COPY.0,
                    row.loc.y + (ROW_H - COPY.1) / 2,
                )
                    .into(),
                COPY.into(),
            );
            (row, copy)
        })
        .collect();
    let close = Rectangle::new(
        (card.loc.x + (CARD_W - BUTTON.0) / 2, top + n * ROW_H + PAD).into(),
        BUTTON.into(),
    );
    Card {
        card,
        swatch,
        rows,
        close,
    }
}

/// The close button at the bottom of the work area while picking.
fn close_button(here: &Here) -> Rectangle<i32, Logical> {
    let area = here.work_area();
    Rectangle::new(
        (
            area.loc.x + (area.size.w - BUTTON.0) / 2,
            area.loc.y + area.size.h - MARGIN - BUTTON.1,
        )
            .into(),
        BUTTON.into(),
    )
}

/// The magnifier's pixels, BGRA premultiplied, `d` across: the display's pixels around `px`
/// as cells, a thin grid, the middle one outlined, cut round with a rim.
fn loupe_pixels(snap: &Snap, px: (i32, i32), d: i32, scale: f64) -> Vec<u8> {
    let mut out = vec![0u8; (d * d * 4) as usize];
    let r = d as f64 / 2.0;
    let cell = d as f64 / CELLS as f64;
    let rim = (2.0 * scale).max(1.0);
    let mid = CELLS / 2;
    let centre = snap.pixel(px).unwrap_or([0, 0, 0]);
    let light =
        0.2126 * centre[0] as f64 + 0.7152 * centre[1] as f64 + 0.0722 * centre[2] as f64 > 140.0;
    let outline = if light { [0, 0, 0] } else { [255, 255, 255] };
    for y in 0..d {
        for x in 0..d {
            let dist = ((x as f64 + 0.5 - r).powi(2) + (y as f64 + 0.5 - r).powi(2)).sqrt();
            if dist > r {
                continue;
            }
            let (cx, cy) = (((x as f64) / cell) as i32, ((y as f64) / cell) as i32);
            let (fx, fy) = (x as f64 - cx as f64 * cell, y as f64 - cy as f64 * cell);
            let mut c = snap
                .pixel((px.0 + cx - mid, px.1 + cy - mid))
                .unwrap_or([24, 24, 24]);
            if fx < 1.0 || fy < 1.0 {
                c = c.map(|v| (v as f64 * 0.8) as u8);
            }
            let edge = fx.min(fy).min(cell - fx).min(cell - fy);
            if cx == mid && cy == mid && edge < rim {
                c = outline;
            }
            if dist > r - rim {
                c = [235, 235, 235];
            }
            let i = ((y * d + x) * 4) as usize;
            out[i..i + 4].copy_from_slice(&[c[2], c[1], c[0], 255]);
        }
    }
    out
}

impl Open {
    /// The pixel at `at` in the space.
    fn px_at(&self, view: Rectangle<i32, Logical>, at: Point<f64, Logical>) -> Option<(i32, i32)> {
        let snap = self.snap.as_ref()?;
        let (kx, ky) = (
            snap.size.0 as f64 / view.size.w as f64,
            snap.size.1 as f64 / view.size.h as f64,
        );
        let x = (((at.x - view.loc.x as f64) * kx).floor() as i32).clamp(0, snap.size.0 - 1);
        let y = (((at.y - view.loc.y as f64) * ky).floor() as i32).clamp(0, snap.size.1 - 1);
        Some((x, y))
    }

    /// Where pixel `px` lies in the space, its middle.
    fn px_point(
        &self,
        view: Rectangle<i32, Logical>,
        px: (i32, i32),
    ) -> Option<Point<f64, Logical>> {
        let snap = self.snap.as_ref()?;
        let (kx, ky) = (
            view.size.w as f64 / snap.size.0 as f64,
            view.size.h as f64 / snap.size.1 as f64,
        );
        Some(Point::from((
            view.loc.x as f64 + (px.0 as f64 + 0.5) * kx,
            view.loc.y as f64 + (px.1 as f64 + 0.5) * ky,
        )))
    }

    fn color(&self) -> Option<[u8; 3]> {
        self.snap.as_ref()?.pixel(self.px?)
    }

    fn buttons(&self, here: &Here) -> Vec<(Button, Rectangle<i32, Logical>)> {
        match self.stage {
            Stage::Picking => vec![(Button::Close, close_button(here))],
            Stage::Shown(..) => {
                let card = card(here);
                let mut buttons: Vec<_> = card
                    .rows
                    .iter()
                    .enumerate()
                    .map(|(i, (_, copy))| (Button::Copy(i), *copy))
                    .collect();
                buttons.push((Button::Close, card.close));
                buttons
            }
        }
    }
}

impl Picker {
    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    pub fn output(&self) -> Option<Output> {
        self.open.as_ref().map(|o| o.output.clone())
    }

    pub fn over(&self, output: &Output) -> bool {
        self.open.as_ref().is_some_and(|o| &o.output == output)
    }

    /// Put away; who asked is told none.
    pub fn cancel(&mut self) {
        if let Some(answer) = self.open.take().and_then(|o| o.answer) {
            answer(None);
        }
        self.loupe = None;
    }

    /// The pixel under the magnifier picked: answered, copied, or shown.
    fn pick(&mut self, cx: &mut Cx) {
        let Some(open) = &mut self.open else { return };
        let Some(color) = open.color() else { return };
        tracing::info!(?color, "colour picked");
        cx.fx.push(Fx::Cue(crate::feedback::Cue::Tap));
        if let Some(answer) = open.answer.take() {
            answer(Some(color));
            self.cancel();
            return;
        }
        match cx.settings.choice("picker.result") {
            "show" => open.stage = Stage::Shown(color, None),
            "copy-all" => {
                cx.fx.push(Fx::Copy(write_all(color), true));
                self.cancel();
            }
            _ => {
                cx.fx.push(Fx::Copy(
                    write(color, cx.settings.choice("picker.format")),
                    true,
                ));
                self.cancel();
            }
        }
        cx.redraw();
    }

    fn press(&mut self, button: Button, cx: &mut Cx) {
        let Some(open) = &mut self.open else { return };
        match (button, &mut open.stage) {
            (Button::Copy(i), Stage::Shown(color, copied)) => {
                cx.fx.push(Fx::Copy(write(*color, FORMATS[i]), false));
                *copied = Some(i);
            }
            (Button::Close, _) => self.cancel(),
            _ => {}
        }
        cx.redraw();
    }

    pub fn claims(&self, output: &Output, event: TouchEvent) -> bool {
        let Some(open) = &self.open else { return false };
        match event {
            TouchEvent::Down { .. } => open.hold.is_none() && &open.output == output,
            TouchEvent::Motion { slot, .. } | TouchEvent::Up { slot } => {
                open.hold.as_ref().is_some_and(|h| h.track.slot == slot)
            }
            TouchEvent::Cancel => open.hold.is_some(),
            TouchEvent::Frame => false,
        }
    }

    pub fn touch(&mut self, cx: &mut Cx, event: TouchEvent) {
        let view = cx.viewport;
        let Some(open) = &mut self.open else { return };
        match event {
            TouchEvent::Down { slot, x, y } => {
                let at = cx.at(x, y);
                let hold = match open
                    .buttons(cx)
                    .into_iter()
                    .find(|(_, r)| r.to_f64().contains(at))
                {
                    Some((button, _)) => Hold::Button(button),
                    None => match open.stage {
                        Stage::Picking => {
                            open.px = open.px_at(view, at).or(open.px);
                            Hold::Aim
                        }
                        Stage::Shown(..) if card(cx).card.to_f64().contains(at) => return,
                        Stage::Shown(..) => Hold::Away,
                    },
                };
                open.hold = Some(Claim {
                    track: TouchTrack::new(slot, at, cx.config.velocity_window_us),
                    on: hold,
                });
                cx.redraw();
            }
            TouchEvent::Motion { x, y, .. } => {
                let at = cx.at(x, y);
                let Some(hold) = &mut open.hold else {
                    return;
                };
                hold.track.last = at;
                if matches!(hold.on, Hold::Aim) {
                    open.px = open.px_at(view, at).or(open.px);
                    cx.redraw();
                }
            }
            TouchEvent::Up { .. } => {
                let Some(Claim { track, on }) = open.hold.take() else {
                    return;
                };
                cx.redraw();
                match on {
                    Hold::Aim => self.pick(cx),
                    Hold::Button(button) => {
                        if open
                            .buttons(cx)
                            .iter()
                            .any(|(b, r)| *b == button && r.to_f64().contains(track.last))
                        {
                            cx.fx.push(Fx::Cue(crate::feedback::Cue::Tap));
                            self.press(button, cx);
                        }
                    }
                    Hold::Away => self.cancel(),
                }
            }
            TouchEvent::Cancel => {
                open.hold = None;
                cx.redraw();
            }
            TouchEvent::Frame => {}
        }
    }

    /// Picking, the arrows move a pixel (with Shift ten) and Enter picks; shown, 1 to 4 copy a
    /// format. Esc leaves; the rest is swallowed but modifiers.
    pub fn key(&mut self, sym: Keysym, shift: bool, cx: &mut Cx) -> bool {
        let Some(open) = &mut self.open else {
            return false;
        };
        if (Keysym::Shift_L.raw()..=Keysym::Hyper_R.raw()).contains(&sym.raw())
            || sym == Keysym::ISO_Level3_Shift
        {
            return false;
        }
        let step = if shift { 10 } else { 1 };
        match (sym, &open.stage) {
            (Keysym::Escape, _) => self.cancel(),
            (Keysym::Return | Keysym::KP_Enter, Stage::Picking) => self.pick(cx),
            (Keysym::Return | Keysym::KP_Enter, Stage::Shown(..)) => self.cancel(),
            (Keysym::Left | Keysym::Right | Keysym::Up | Keysym::Down, Stage::Picking) => {
                let (dx, dy) = match sym {
                    Keysym::Left => (-step, 0),
                    Keysym::Right => (step, 0),
                    Keysym::Up => (0, -step),
                    _ => (0, step),
                };
                if let (Some((x, y)), Some(snap)) = (open.px, &open.snap) {
                    open.px = Some((
                        (x + dx).clamp(0, snap.size.0 - 1),
                        (y + dy).clamp(0, snap.size.1 - 1),
                    ));
                }
            }
            (sym, Stage::Shown(..)) => {
                if let Some(i) = sym
                    .key_char()
                    .and_then(|c| c.to_digit(10))
                    .filter(|i| (1..=FORMATS.len() as u32).contains(i))
                {
                    self.press(Button::Copy(i as usize - 1), cx);
                }
            }
            _ => {}
        }
        cx.redraw();
        true
    }

    pub fn render<R>(&mut self, cx: &Cx, draw: &mut Draw<R>) -> Vec<ShellElement<R>>
    where
        R: crate::bake::Bake,
    {
        let Some(open) = self.open.as_ref().filter(|o| o.output == cx.output) else {
            return Vec::new();
        };
        let Some(snap) = &open.snap else {
            return Vec::new();
        };
        let Draw {
            renderer,
            paint,
            scale,
            ..
        } = draw;
        let (renderer, scale) = (&mut **renderer, *scale);
        let view = cx.viewport;
        let mut elements = Vec::new();
        let button = |paint: &mut crate::text::Paint,
                      renderer: &mut R,
                      elements: &mut Vec<ShellElement<R>>,
                      rect: Rectangle<i32, Logical>,
                      text: &str,
                      lit: bool| {
            let label = paint.label(text, FONT_SMALL, pal().white, scale);
            elements.extend(label.shell(renderer, label.centered_in(rect), scale, 1.0));
            elements.extend(
                paint
                    .rounded(
                        rect.size,
                        rect.size.h / 2,
                        if lit { pal().accent } else { pal().raised },
                        scale,
                    )
                    .shell(renderer, rect.loc, scale, 1.0),
            );
        };
        match open.stage {
            Stage::Shown(color, copied) => {
                let card = card(cx);
                button(
                    paint,
                    renderer,
                    &mut elements,
                    card.close,
                    &tr!("picker-close"),
                    false,
                );
                for (i, (row, copy)) in card.rows.iter().enumerate() {
                    let lit = copied == Some(i);
                    button(
                        paint,
                        renderer,
                        &mut elements,
                        *copy,
                        &if lit {
                            tr!("picker-copied-button")
                        } else {
                            tr!("picker-copy")
                        },
                        lit,
                    );
                    let name =
                        paint.label(&FORMATS[i].to_uppercase(), FONT_SMALL, pal().faint, scale);
                    elements.extend(name.shell(
                        renderer,
                        Point::from((row.loc.x, row.loc.y + (ROW_H - name.size.h) / 2)),
                        scale,
                        1.0,
                    ));
                    let value = paint.label(&write(color, FORMATS[i]), FONT, pal().white, scale);
                    elements.extend(value.shell(
                        renderer,
                        Point::from((row.loc.x + NAME_W, row.loc.y + (ROW_H - value.size.h) / 2)),
                        scale,
                        1.0,
                    ));
                }
                let hex = paint.label(&write(color, "hex"), FONT_BODY, pal().white, scale);
                elements.extend(hex.shell(
                    renderer,
                    Point::from((
                        card.swatch.loc.x + SWATCH + CARD_PAD,
                        card.swatch.loc.y + (SWATCH - hex.size.h) / 2,
                    )),
                    scale,
                    1.0,
                ));
                let [r, g, b] = color;
                elements.extend(
                    paint
                        .rounded(card.swatch.size, RADIUS, [r, g, b, 255], scale)
                        .shell(renderer, card.swatch.loc, scale, 1.0),
                );
                elements.extend(
                    paint
                        .rounded(card.card.size, RADIUS_LARGE, pal().osd_bg, scale)
                        .shell(renderer, card.card.loc, scale, 1.0),
                );
                self.scrim.update(view.size, [0.0, 0.0, 0.0, 0.4]);
                elements.push(ShellElement::Solid(SolidColorRenderElement::from_buffer(
                    &self.scrim,
                    view.loc.to_physical_precise_round(scale),
                    scale,
                    1.0,
                    Kind::Unspecified,
                )));
            }
            Stage::Picking => {
                let close = close_button(cx);
                button(
                    paint,
                    renderer,
                    &mut elements,
                    close,
                    &tr!("picker-close"),
                    false,
                );
                let hint = paint.label(&tr!("picker-hint"), FONT_SMALL, pal().white, scale);
                let at = Point::from((
                    close.loc.x + (close.size.w - hint.size.w) / 2,
                    close.loc.y - HINT_GAP - hint.size.h,
                ));
                elements.extend(hint.shell(renderer, at, scale, 1.0));
                let back = Rectangle::new(
                    at - Point::from((PAD * 2, PAD)),
                    (hint.size.w + PAD * 4, hint.size.h + PAD * 2).into(),
                );
                elements.extend(
                    paint
                        .rounded(back.size, back.size.h / 2, pal().osd_bg, scale)
                        .shell(renderer, back.loc, scale, 1.0),
                );
                if let (Some(px), Some(point)) =
                    (open.px, open.px.and_then(|px| open.px_point(view, px)))
                {
                    let d = ((LOUPE as f64 * scale).round() as i32).max(CELLS);
                    if self
                        .loupe
                        .as_ref()
                        .is_none_or(|(p, s, _)| *p != px || *s != scale)
                    {
                        let bgra = loupe_pixels(snap, px, d, scale);
                        self.loupe = Some((
                            px,
                            scale,
                            Label::from_pixels(&bgra, (d, d), (LOUPE, LOUPE).into()),
                        ));
                    }
                    let point = point.to_i32_round::<i32>();
                    let above = point.y - LIFT - LOUPE >= view.loc.y;
                    let x =
                        (point.x - LOUPE / 2).clamp(view.loc.x, view.loc.x + view.size.w - LOUPE);
                    let y = if above {
                        point.y - LIFT - LOUPE
                    } else {
                        point.y + LIFT
                    };
                    let text = open.color().map(|c| write(c, "hex")).unwrap_or_default();
                    let label = paint.label(&text, FONT, pal().white, scale);
                    let pill = Rectangle::new(
                        (0, 0).into(),
                        (label.size.w + 4 * PAD, label.size.h + PAD).into(),
                    );
                    let pill = Rectangle::new(
                        Point::from((x + (LOUPE - pill.size.w) / 2, y + LOUPE + PAD / 2)),
                        pill.size,
                    );
                    elements.extend(label.shell(renderer, label.centered_in(pill), scale, 1.0));
                    elements.extend(
                        paint
                            .rounded(pill.size, pill.size.h / 2, pal().osd_bg, scale)
                            .shell(renderer, pill.loc, scale, 1.0),
                    );
                    if let Some((_, _, loupe)) = &self.loupe {
                        elements.extend(loupe.shell(renderer, Point::from((x, y)), scale, 1.0));
                    }
                }
            }
        }
        elements.extend(snap.picture.shell(renderer, view.loc, scale, 1.0));
        elements
    }

    pub fn state(&self, here: &Here) -> Option<PickerState> {
        let open = self.open.as_ref().filter(|o| o.output == here.output)?;
        let corner = here.viewport.loc;
        let local = |r: Rectangle<i32, Logical>| {
            [r.loc.x - corner.x, r.loc.y - corner.y, r.size.w, r.size.h]
        };
        let rows = match open.stage {
            Stage::Shown(color, copied) => FORMATS
                .iter()
                .enumerate()
                .map(|(i, f)| PickerRow {
                    format: (*f).into(),
                    value: write(color, f),
                    copied: copied == Some(i),
                })
                .collect(),
            Stage::Picking => Vec::new(),
        };
        Some(PickerState {
            output: open.output.name(),
            ready: open.snap.is_some(),
            px: open.px.map(|(x, y)| [x, y]),
            color: match open.stage {
                Stage::Shown(color, _) => Some(color),
                Stage::Picking => open.color(),
            },
            rows,
            buttons: open
                .buttons(here)
                .into_iter()
                .map(|(b, r)| ButtonRect {
                    name: b.name(),
                    rect: local(r),
                })
                .collect(),
        })
    }
}

impl Subline {
    /// The picker on the display at hand, answering `answer` if given (and then copying
    /// nothing); refused while something else holds the screen.
    pub fn picker_open(&mut self, answer: Option<Answer>) -> Result<(), String> {
        if self.picker.is_open() {
            return Err("the colour picker is up already".into());
        }
        if self.lock.locked || self.chooser.is_open() || self.capture_mode.is_open() {
            return Err("the screen is held by something else".into());
        }
        let output = self
            .current_output()
            .or(self.main_output())
            .cloned()
            .ok_or("no display")?;
        self.switcher_cancel();
        self.picker.open = Some(Open {
            turn: output.current_transform(),
            output: output.clone(),
            snap: None,
            px: None,
            pointer: None,
            hold: None,
            stage: Stage::Picking,
            answer,
        });
        self.queue_redraw(&output);
        Ok(())
    }

    /// The action: up, or away again.
    pub fn picker_toggle(&mut self) {
        if self.picker.is_open() {
            self.picker.cancel();
            self.request_redraw();
        } else if let Err(err) = self.picker_open(None) {
            tracing::debug!(%err, "colour picker");
        }
    }

    /// Whether `output`'s frame is to take the picker's picture first: once no panel is in it.
    pub fn picker_snap_due(&self, output: &Output) -> bool {
        self.picker
            .open
            .as_ref()
            .is_some_and(|o| &o.output == output && o.snap.is_none())
            && self
                .displays
                .index(output)
                .is_some_and(|i| self.panel_of_display(i).kind.is_none())
    }

    /// The picture taken, RGBA rows from the top; the magnifier starts under the pointer if it
    /// is on the display, else in the middle.
    pub fn picker_snapped(&mut self, taken: Result<(Vec<u8>, (u32, u32)), String>) {
        let (rgba, (w, h)) = match taken {
            Ok(taken) => taken,
            Err(err) => {
                tracing::warn!(%err, "colour picker: no picture");
                self.picker.cancel();
                return;
            }
        };
        let Some(open) = &mut self.picker.open else {
            return;
        };
        let Some(view) = self.space.output_geometry(&open.output) else {
            return;
        };
        let bgra: Vec<u8> = rgba
            .chunks_exact(4)
            .flat_map(|p| [p[2], p[1], p[0], 0xff])
            .collect();
        let picture = Label::from_pixels(&bgra, (w as i32, h as i32), view.size);
        open.snap = Some(Snap {
            rgba,
            size: (w as i32, h as i32),
            picture,
        });
        let pointer = self
            .seat
            .get_pointer()
            .map(|p| p.current_location())
            .filter(|&at| view.to_f64().contains(at));
        open.pointer = pointer;
        open.px = open.px_at(
            view,
            pointer.unwrap_or_else(|| {
                view.to_f64().loc
                    + Point::from((view.size.w as f64 / 2.0, view.size.h as f64 / 2.0))
            }),
        );
        let output = open.output.clone();
        self.queue_redraw(&output);
    }

    /// Once a frame: its display draws again once the panel it was asked from is in, the
    /// magnifier follows the pointer when it moves, and the picker leaves when its display does,
    /// turns, or the session locks.
    pub fn picker_tick(&mut self) {
        let Some(open) = &self.picker.open else {
            return;
        };
        let output = open.output.clone();
        if self.lock.locked
            || self.displays.index(&output).is_none()
            || output.current_transform() != open.turn
        {
            self.picker.cancel();
            self.request_redraw();
            return;
        }
        if self.picker_snap_due(&output) {
            self.queue_redraw(&output);
        }
        let Some(view) = self.space.output_geometry(&output) else {
            return;
        };
        let pointer = self
            .seat
            .get_pointer()
            .map(|p| p.current_location())
            .filter(|&at| view.to_f64().contains(at));
        let Some(open) = &mut self.picker.open else {
            return;
        };
        if open.hold.is_none()
            && matches!(open.stage, Stage::Picking)
            && pointer.is_some()
            && pointer != open.pointer
        {
            open.pointer = pointer;
            let px = pointer.and_then(|at| open.px_at(view, at));
            if px.is_some() && px != open.px {
                open.px = px;
                self.queue_redraw(&output);
            }
        }
    }

    /// A key while the picker is up; whether it is taken.
    pub fn picker_key(&mut self, sym: Keysym, shift: bool) -> bool {
        let Some(output) = self.picker.output() else {
            return false;
        };
        let Some(here) = self.displays.index(&output).and_then(|i| self.here(i)) else {
            return false;
        };
        self.parts(&here, |p| p.picker.key(sym, shift, &mut p.cx))
    }

    pub fn picker_state(&self) -> Option<PickerState> {
        let output = self.picker.output()?;
        let here = self.displays.index(&output).and_then(|i| self.here(i))?;
        self.picker.state(&here)
    }

    /// `text` on the clipboard, told in a notification when `tell`.
    pub fn picker_copy(&mut self, text: String, tell: bool) {
        if tell {
            self.notes_post(&tr!("picker-app"), &tr!("picker-copied"), &text, None);
        }
        self.clipboard_set(text.clone());
        self.clipboard_remember(text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snap(size: (i32, i32)) -> Snap {
        let rgba = (0..size.0 * size.1)
            .flat_map(|i| [(i % 256) as u8, 0, 0, 255])
            .collect();
        Snap {
            rgba,
            size,
            picture: Label::from_pixels(&[0; 4], (1, 1), (1, 1).into()),
        }
    }

    #[test]
    fn the_middle_cell_is_the_pixel_picked() {
        let s = snap((40, 40));
        let d = 110;
        let out = loupe_pixels(&s, (20, 20), d, 1.0);
        let (x, y) = (d / 2, d / 2);
        let i = ((y * d + x) * 4) as usize;
        assert_eq!(out[i + 2], s.pixel((20, 20)).unwrap()[0], "red as BGRA");
        assert_eq!(out[3], 0, "outside the circle is clear");
    }

    #[test]
    fn off_the_picture_is_no_colour() {
        let s = snap((4, 4));
        assert_eq!(s.pixel((4, 0)), None);
        assert_eq!(s.pixel((-1, 0)), None);
        assert_eq!(s.pixel((3, 3)), Some([15, 0, 0]));
    }
}
