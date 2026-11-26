//! Capture mode: the display at hand goes dim, and what is taken is picked on it. A drag takes
//! the rectangle drawn, a tap the window under it (lit while a finger or the pointer is over
//! it), and a bar at the bottom takes the display or every display, picks a photo or a video,
//! and whether a photo is also saved to a file. The screen goes on drawing under it.

use smithay::{
    backend::renderer::element::{
        Kind,
        solid::{SolidColorBuffer, SolidColorRenderElement},
    },
    input::keyboard::Keysym,
    output::Output,
    utils::{Logical, Point, Rectangle, Transform},
};
use subline_gesture::TouchEvent;
use subline_i18n::tr;
use subline_ipc::{ButtonRect, CaptureKind, CaptureState};

use crate::{
    look::pal,
    render::ShellElement,
    screenshot::Shot,
    state::Subline,
    surfaces::{Cx, Draw, Fx, Here},
    theme::{FONT_SMALL, RADIUS_LARGE},
    touch::{Claim, TouchTrack},
};

const EDGE: i32 = 2;
const BUTTON: (i32, i32) = (88, 44);
const GAP: i32 = 8;
const PAD: i32 = 8;
const MARGIN: i32 = 16;
const HINT_GAP: i32 = 12;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Button {
    Display,
    All,
    Photo,
    Video,
    Save,
    Stop,
    Close,
}

impl Button {
    fn name(self) -> &'static str {
        match self {
            Button::Display => "display",
            Button::All => "all",
            Button::Photo => "photo",
            Button::Video => "video",
            Button::Save => "save",
            Button::Stop => "stop",
            Button::Close => "close",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Hold {
    /// A rectangle from where it landed, once it moved past the threshold.
    Draw {
        drawing: bool,
    },
    Button(Button),
}

/// What capture mode was left with, for the shell to take.
#[derive(Debug, Clone, PartialEq)]
pub enum Pick {
    /// A rectangle of the display, from its corner.
    Region(Rectangle<i32, Logical>),
    /// The window lit there, in the space.
    Window(Rectangle<i32, Logical>),
    Display,
    All,
    Stop,
}

/// The bar, and each of its buttons where it lies.
type Bar = (
    Rectangle<i32, Logical>,
    Vec<(Button, Rectangle<i32, Logical>)>,
);

struct Open {
    output: Output,
    /// How the display was turned; turned again, capture mode is over.
    turn: Transform,
    kind: CaptureKind,
    save: bool,
    /// How dark what is not picked is.
    shade: f32,
    recording: bool,
    /// A recorder is there to make a video with.
    video: bool,
    displays: usize,
    /// The rectangle being drawn, in the space.
    rect: Option<Rectangle<f64, Logical>>,
    /// The window under the finger or the pointer, in the space; set by the shell.
    under: Option<Rectangle<i32, Logical>>,
    hold: Option<Claim<Hold>>,
    /// Tapped here: the window there is taken, if there is one.
    tapped: Option<Point<f64, Logical>>,
}

#[derive(Default)]
pub struct CaptureMode {
    open: Option<Open>,
    picked: Option<(Output, Pick, CaptureKind, bool)>,
    shade: Vec<SolidColorBuffer>,
}

fn rounded(r: Rectangle<f64, Logical>) -> Rectangle<i32, Logical> {
    let (x0, y0) = (r.loc.x.round() as i32, r.loc.y.round() as i32);
    let (x1, y1) = (
        (r.loc.x + r.size.w).round() as i32,
        (r.loc.y + r.size.h).round() as i32,
    );
    Rectangle::new((x0, y0).into(), (x1 - x0, y1 - y0).into())
}

fn spanning(
    a: Point<f64, Logical>,
    b: Point<f64, Logical>,
    view: Rectangle<f64, Logical>,
) -> Rectangle<f64, Logical> {
    let clamp = |p: Point<f64, Logical>| -> Point<f64, Logical> {
        Point::from((
            p.x.clamp(view.loc.x, view.loc.x + view.size.w),
            p.y.clamp(view.loc.y, view.loc.y + view.size.h),
        ))
    };
    let (a, b) = (clamp(a), clamp(b));
    Rectangle::new(
        (a.x.min(b.x), a.y.min(b.y)).into(),
        ((a.x - b.x).abs(), (a.y - b.y).abs()).into(),
    )
}

impl Open {
    fn buttons(&self) -> Vec<Button> {
        let mut buttons = vec![Button::Display];
        if self.displays > 1 {
            buttons.push(Button::All);
        }
        if self.recording {
            buttons.push(Button::Stop);
        } else if self.video {
            buttons.extend([Button::Photo, Button::Video]);
        }
        buttons.extend([Button::Save, Button::Close]);
        buttons
    }

    /// The bar at the bottom of the work area and its buttons.
    fn bar(&self, here: &Here) -> Bar {
        let buttons = self.buttons();
        let n = buttons.len() as i32;
        let w = n * BUTTON.0 + (n - 1) * GAP + 2 * PAD;
        let h = BUTTON.1 + 2 * PAD;
        let area = here.work_area();
        let bar = Rectangle::new(
            (
                area.loc.x + (area.size.w - w) / 2,
                area.loc.y + area.size.h - MARGIN - h,
            )
                .into(),
            (w, h).into(),
        );
        let rects = buttons
            .into_iter()
            .enumerate()
            .map(|(i, b)| {
                (
                    b,
                    Rectangle::new(
                        bar.loc + Point::from((PAD + i as i32 * (BUTTON.0 + GAP), PAD)),
                        BUTTON.into(),
                    ),
                )
            })
            .collect();
        (bar, rects)
    }

    /// Where a finger rests without drawing: what it would take if let go.
    fn probe(&self) -> Option<Point<f64, Logical>> {
        match &self.hold {
            Some(Claim {
                track,
                on: Hold::Draw { drawing: false },
            }) => Some(track.start),
            _ => None,
        }
    }

    fn label(&self, button: Button) -> String {
        match button {
            Button::Display => tr!("capture-display"),
            Button::All => tr!("capture-all"),
            Button::Photo => tr!("capture-photo"),
            Button::Video => tr!("capture-video"),
            Button::Save => tr!("capture-save"),
            Button::Stop => tr!("capture-stop"),
            Button::Close => tr!("capture-close"),
        }
    }

    fn lit(&self, button: Button) -> bool {
        match button {
            Button::Photo => self.kind == CaptureKind::Photo,
            Button::Video => self.kind == CaptureKind::Video,
            Button::Save => self.save,
            _ => false,
        }
    }
}

impl CaptureMode {
    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    pub fn output(&self) -> Option<Output> {
        self.open.as_ref().map(|o| o.output.clone())
    }

    pub fn over(&self, output: &Output) -> bool {
        self.open.as_ref().is_some_and(|o| &o.output == output)
    }

    pub fn cancel(&mut self) {
        self.open = None;
    }

    /// What was taken, once: the display, what of it, a photo or a video, saved or not.
    pub fn picked(&mut self) -> Option<(Output, Pick, CaptureKind, bool)> {
        self.picked.take()
    }

    pub fn pick(&mut self, pick: Pick) {
        let Some(open) = self.open.take() else { return };
        tracing::info!(?pick, kind = ?open.kind, save = open.save, "capture picked");
        self.picked = Some((open.output, pick, open.kind, open.save));
    }

    fn press(&mut self, button: Button, cx: &mut Cx) {
        let Some(open) = &mut self.open else { return };
        match button {
            Button::Display => self.pick(Pick::Display),
            Button::All => self.pick(Pick::All),
            Button::Stop => self.pick(Pick::Stop),
            Button::Photo => open.kind = CaptureKind::Photo,
            Button::Video => open.kind = CaptureKind::Video,
            Button::Save => {
                open.save = !open.save;
                cx.fx.push(Fx::Settings(vec![(
                    "capture.save",
                    subline_config::Value::Bool(open.save),
                )]));
            }
            Button::Close => self.cancel(),
        }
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
        let threshold = cx.mm(cx.config.move_threshold_mm);
        let Some(open) = &mut self.open else { return };
        match event {
            TouchEvent::Down { slot, x, y } => {
                let at = cx.at(x, y);
                let (bar, buttons) = open.bar(cx);
                let hold = match buttons.iter().find(|(_, r)| r.to_f64().contains(at)) {
                    Some(&(button, _)) => Hold::Button(button),
                    None if bar.to_f64().contains(at) => return,
                    None => Hold::Draw { drawing: false },
                };
                open.hold = Some(Claim {
                    track: TouchTrack::new(slot, at, cx.config.velocity_window_us),
                    on: hold,
                });
                cx.redraw();
            }
            TouchEvent::Motion { x, y, .. } => {
                let at = cx.at(x, y);
                let Some(Claim { track, on }) = &mut open.hold else {
                    return;
                };
                track.last = at;
                if let Hold::Draw { drawing } = on {
                    *drawing |= track.past(threshold);
                    if *drawing {
                        open.rect = Some(spanning(track.start, at, view.to_f64()));
                    }
                    cx.redraw();
                }
            }
            TouchEvent::Up { .. } => {
                let Some(Claim { track, on }) = open.hold.take() else {
                    return;
                };
                cx.redraw();
                match on {
                    Hold::Button(button) => {
                        if open
                            .bar(cx)
                            .1
                            .iter()
                            .any(|(b, r)| *b == button && r.to_f64().contains(track.last))
                        {
                            cx.fx.push(Fx::Cue(crate::feedback::Cue::Tap));
                            self.press(button, cx);
                        }
                    }
                    Hold::Draw { drawing: true } => match open
                        .rect
                        .take()
                        .map(rounded)
                        .filter(|r| r.size.w > 0 && r.size.h > 0)
                    {
                        Some(r) => {
                            self.pick(Pick::Region(Rectangle::new(r.loc - view.loc, r.size)))
                        }
                        None => open.rect = None,
                    },
                    Hold::Draw { drawing: false } => open.tapped = Some(track.start),
                }
            }
            TouchEvent::Cancel => {
                open.hold = None;
                open.rect = None;
                cx.redraw();
            }
            TouchEvent::Frame => {}
        }
    }

    /// Enter takes the display, A every display, V and P a video or a photo, S saving, Esc
    /// leaves; the rest is swallowed but modifiers.
    pub fn key(&mut self, sym: Keysym, cx: &mut Cx) -> bool {
        let Some(open) = &self.open else { return false };
        let button = match sym {
            Keysym::Escape => Some(Button::Close),
            Keysym::Return | Keysym::KP_Enter => Some(Button::Display),
            Keysym::a | Keysym::A if open.displays > 1 => Some(Button::All),
            Keysym::v | Keysym::V if open.video && !open.recording => Some(Button::Video),
            Keysym::p | Keysym::P if open.video && !open.recording => Some(Button::Photo),
            Keysym::s | Keysym::S => Some(Button::Save),
            sym if (Keysym::Shift_L.raw()..=Keysym::Hyper_R.raw()).contains(&sym.raw())
                || sym == Keysym::ISO_Level3_Shift =>
            {
                return false;
            }
            _ => None,
        };
        if let Some(button) = button {
            self.press(button, cx);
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
        let Draw {
            renderer,
            paint,
            scale,
            ..
        } = draw;
        let (renderer, scale) = (&mut **renderer, *scale);
        let view = cx.viewport;
        let mut elements = Vec::new();

        let (bar, buttons) = open.bar(cx);
        let hint = match (open.kind, open.recording) {
            (_, true) | (CaptureKind::Photo, false) => tr!("capture-hint-photo"),
            (CaptureKind::Video, false) => tr!("capture-hint-video"),
        };
        let hint = paint.label(&hint, FONT_SMALL, pal().white, scale);
        let at = Point::from((
            bar.loc.x + (bar.size.w - hint.size.w) / 2,
            bar.loc.y - HINT_GAP - hint.size.h,
        ));
        elements.extend(hint.shell(renderer, at, scale, 1.0));
        let mut backs = Vec::new();
        for (button, rect) in &buttons {
            let lit = open.lit(*button);
            let label = paint.label(
                &open.label(*button),
                FONT_SMALL,
                if lit || matches!(button, Button::Display | Button::All | Button::Stop) {
                    pal().white
                } else {
                    pal().faint
                },
                scale,
            );
            elements.extend(label.shell(renderer, label.centered_in(*rect), scale, 1.0));
            let color = match button {
                _ if lit => pal().accent,
                Button::Display | Button::All | Button::Stop => pal().raised,
                _ => pal().hole,
            };
            backs.push((*rect, color));
        }
        for (rect, color) in backs {
            elements.extend(
                paint
                    .rounded(rect.size, rect.size.h / 2, color, scale)
                    .shell(renderer, rect.loc, scale, 1.0),
            );
        }
        elements.extend(
            paint
                .rounded(bar.size, RADIUS_LARGE, pal().osd_bg, scale)
                .shell(renderer, bar.loc, scale, 1.0),
        );

        let lit = open
            .rect
            .map(rounded)
            .or(open.under.and_then(|u| u.intersection(view)));
        let shade = [0.0, 0.0, 0.0, open.shade];
        let white = [1.0, 1.0, 1.0, 0.9];
        let mut solids = [None; 8];
        match lit {
            None => solids[4] = Some((view, shade)),
            Some(r) => {
                let (x0, y0, x1, y1) = (r.loc.x, r.loc.y, r.loc.x + r.size.w, r.loc.y + r.size.h);
                let (vx0, vy0, vx1, vy1) = (
                    view.loc.x,
                    view.loc.y,
                    view.loc.x + view.size.w,
                    view.loc.y + view.size.h,
                );
                solids[0] = Some((
                    Rectangle::new(
                        (x0 - EDGE, y0 - EDGE).into(),
                        (r.size.w + 2 * EDGE, EDGE).into(),
                    ),
                    white,
                ));
                solids[1] = Some((
                    Rectangle::new((x0 - EDGE, y1).into(), (r.size.w + 2 * EDGE, EDGE).into()),
                    white,
                ));
                solids[2] = Some((
                    Rectangle::new((x0 - EDGE, y0).into(), (EDGE, r.size.h).into()),
                    white,
                ));
                solids[3] = Some((
                    Rectangle::new((x1, y0).into(), (EDGE, r.size.h).into()),
                    white,
                ));
                solids[4] = Some((
                    Rectangle::new((vx0, vy0).into(), (view.size.w, y0 - vy0).into()),
                    shade,
                ));
                solids[5] = Some((
                    Rectangle::new((vx0, y1).into(), (view.size.w, vy1 - y1).into()),
                    shade,
                ));
                solids[6] = Some((
                    Rectangle::new((vx0, y0).into(), (x0 - vx0, r.size.h).into()),
                    shade,
                ));
                solids[7] = Some((
                    Rectangle::new((x1, y0).into(), (vx1 - x1, r.size.h).into()),
                    shade,
                ));
            }
        }
        while self.shade.len() < solids.len() {
            self.shade.push(SolidColorBuffer::new((1, 1), [0.0; 4]));
        }
        // Each rectangle keeps its own buffer from frame to frame.
        for (solid, buffer) in solids.iter().zip(&mut self.shade) {
            let Some((rect, color)) = solid.filter(|(r, _)| r.size.w > 0 && r.size.h > 0) else {
                continue;
            };
            buffer.update(rect.size, color);
            elements.push(ShellElement::Solid(SolidColorRenderElement::from_buffer(
                buffer,
                rect.loc.to_physical_precise_round(scale),
                scale,
                1.0,
                Kind::Unspecified,
            )));
        }
        elements
    }

    pub fn state(&self, here: &Here) -> Option<CaptureState> {
        let open = self.open.as_ref().filter(|o| o.output == here.output)?;
        let corner = here.viewport.loc;
        let local = |r: Rectangle<i32, Logical>| {
            [r.loc.x - corner.x, r.loc.y - corner.y, r.size.w, r.size.h]
        };
        Some(CaptureState {
            output: open.output.name(),
            kind: open.kind,
            save: open.save,
            rect: open.rect.map(|r| local(rounded(r))),
            under: open.under.map(local),
            buttons: open
                .bar(here)
                .1
                .into_iter()
                .map(|(b, r)| ButtonRect {
                    name: b.name().into(),
                    rect: local(r),
                })
                .collect(),
        })
    }
}

impl Subline {
    /// Capture mode on the display at hand, for a photo or a video; again, it leaves.
    pub fn capture_mode_toggle(&mut self, kind: CaptureKind) {
        if self.capture_mode.is_open() {
            self.capture_mode.cancel();
            self.request_redraw();
            return;
        }
        if self.lock.locked || self.chooser.is_open() || self.picker.is_open() {
            return;
        }
        let Some(output) = self.current_output().or(self.main_output()).cloned() else {
            return;
        };
        self.switcher_cancel();
        let recording = self.screencast.since().is_some();
        let video = self.screencast.available();
        let kind = if recording || !video {
            CaptureKind::Photo
        } else {
            kind
        };
        self.capture_mode.open = Some(Open {
            turn: output.current_transform(),
            output: output.clone(),
            kind,
            save: self.settings.flag("capture.save"),
            shade: self.settings.number("capture.shade") as f32,
            recording,
            video,
            displays: self.displays.list.len(),
            rect: None,
            under: None,
            hold: None,
            tapped: None,
        });
        self.queue_redraw(&output);
    }

    /// Once a frame: what is under the finger or the pointer is lit, and capture mode leaves
    /// when its display does, turns, or the session locks.
    pub fn capture_mode_tick(&mut self) {
        let tapped = self
            .capture_mode
            .open
            .as_mut()
            .and_then(|o| o.tapped.take());
        if let Some(at) = tapped
            && let Some(window) = self
                .space
                .element_under(at)
                .and_then(|(w, _)| self.space.element_geometry(w))
        {
            self.capture_mode.pick(Pick::Window(window));
        }
        self.capture_mode_take();
        let Some(open) = &self.capture_mode.open else {
            return;
        };
        let output = open.output.clone();
        if self.lock.locked
            || self.displays.index(&output).is_none()
            || output.current_transform() != open.turn
        {
            self.capture_mode.cancel();
            self.request_redraw();
            return;
        }
        let pointer = self
            .seat
            .get_pointer()
            .map(|p| p.current_location())
            .filter(|&at| self.output_at(at).as_ref() == Some(&output));
        let at = if open.hold.is_some() {
            open.probe()
        } else {
            pointer
        };
        let under = at
            .and_then(|at| self.space.element_under(at))
            .and_then(|(w, _)| self.space.element_geometry(w))
            .filter(|_| open.rect.is_none());
        if let Some(open) = &mut self.capture_mode.open
            && open.under != under
        {
            open.under = under;
            self.queue_redraw(&output);
        }
    }

    /// What capture mode was left with is taken, or recorded.
    fn capture_mode_take(&mut self) {
        if let Some((output, pick, kind, save)) = self.capture_mode.picked() {
            self.request_redraw();
            let Some(view) = self.space.output_geometry(&output) else {
                return;
            };
            let local = |r: Rectangle<i32, Logical>| {
                r.intersection(view)
                    .map(|r| Rectangle::new(r.loc - view.loc, r.size))
            };
            match (pick, kind) {
                (Pick::Stop, _) => self.screencast_stop(),
                (Pick::Display, CaptureKind::Photo) => self.shot_soon(Shot::Display(output), save),
                (Pick::Display, CaptureKind::Video) => self.screencast_start_region(output, None),
                (Pick::All, _) => self.shot_soon(Shot::All, save),
                (Pick::Region(r), CaptureKind::Photo) => {
                    self.shot_soon(Shot::Region(output, r), save)
                }
                (Pick::Region(r), CaptureKind::Video) => {
                    self.screencast_start_region(output, Some(r))
                }
                (Pick::Window(r), CaptureKind::Photo) => {
                    let window = self
                        .space
                        .elements()
                        .find(|w| self.space.element_geometry(w) == Some(r))
                        .cloned();
                    match window {
                        Some(window) => self.shot_soon(Shot::Window(window), save),
                        None => self.shot_soon(
                            Shot::Region(output.clone(), local(r).unwrap_or_default()),
                            save,
                        ),
                    }
                }
                (Pick::Window(r), CaptureKind::Video) => {
                    if let Some(r) = local(r) {
                        self.screencast_start_region(output, Some(r));
                    }
                }
            }
            // Ticked in the frame, before the stage that takes it: this frame takes it, without
            // capture mode, now gone.
            self.screenshot_tick();
            self.screencast_tick();
        }
    }

    /// A key while capture mode is up; whether it is taken.
    pub fn capture_mode_key(&mut self, sym: Keysym) -> bool {
        let Some(output) = self.capture_mode.output() else {
            return false;
        };
        let Some(here) = self.displays.index(&output).and_then(|i| self.here(i)) else {
            return false;
        };
        self.parts(&here, |p| p.capture_mode.key(sym, &mut p.cx))
    }

    pub fn capture_mode_state(&self) -> Option<CaptureState> {
        let output = self.capture_mode.output()?;
        let here = self.displays.index(&output).and_then(|i| self.here(i))?;
        self.capture_mode.state(&here)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drawn_rectangle_stays_on_the_display() {
        let view = Rectangle::new((0.0, 0.0).into(), (100.0, 100.0).into());
        let r = spanning((80.0, 90.0).into(), (150.0, -20.0).into(), view);
        assert_eq!(r, Rectangle::new((80.0, 0.0).into(), (20.0, 90.0).into()));
    }
}
