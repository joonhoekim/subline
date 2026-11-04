//! Picking a region of one display for the capture: the display goes dim but for the rectangle a
//! finger or the pointer draws, moves by its inside and sizes by its corners, with its size and
//! a cancel and a take button beside it. The screen goes on drawing under it.

use std::collections::HashMap;

use smithay::{
    backend::renderer::{
        ImportAll, ImportMem, Renderer,
        element::{
            Kind,
            solid::{SolidColorBuffer, SolidColorRenderElement},
        },
    },
    input::keyboard::Keysym,
    output::Output,
    utils::{Logical, Point, Rectangle, Size, Transform},
};
use subline_gesture::TouchEvent;
use subline_i18n::tr;
use subline_ipc::{CaptureKind, RegionState};

use crate::{
    look::pal,
    render::ShellElement,
    surfaces::{Cx, Draw, Fx, Here},
    theme::{FONT, FONT_SMALL},
};

const SHADE: f32 = 0.5;
const EDGE: i32 = 2;
/// A corner's dot, and the reach of a finger around it.
const HANDLE: i32 = 28;
const REACH: f64 = 24.0;
const BUTTON: (i32, i32) = (96, 44);
const SIZE_W: i32 = 132;
const GAP: i32 = 10;
/// Smaller than this, a drawn rectangle was a slip.
const LEAST: f64 = 8.0;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Hold {
    Draw(Point<f64, Logical>),
    Move(Point<f64, Logical>, Rectangle<f64, Logical>),
    /// A corner, by the one across from it, which stays.
    Corner(Point<f64, Logical>),
    Button(bool),
}

struct Picking {
    output: Output,
    /// How the display was turned; turned again, the picking is over.
    turn: Transform,
    kind: CaptureKind,
    /// In the space's logical pixels, on the display's view.
    rect: Option<Rectangle<f64, Logical>>,
    /// The finger's slot, what it holds, where it is.
    hold: Option<(u32, Hold, Point<f64, Logical>)>,
}

#[derive(Default)]
pub struct RegionPicker {
    open: Option<Picking>,
    /// The last rectangle taken on each display, from its corner, for the session.
    last: HashMap<String, Rectangle<i32, Logical>>,
    /// What was taken: the display, the rectangle from its corner, photo or video.
    picked: Option<(Output, Rectangle<i32, Logical>, CaptureKind)>,
    shade: Vec<SolidColorBuffer>,
    /// Left out of what is drawn, for the picture taken.
    hidden: bool,
}

/// The bar of the size and the two buttons: under the rectangle, over it when there is no room,
/// in it when neither.
struct Bar {
    size: Rectangle<i32, Logical>,
    cancel: Rectangle<i32, Logical>,
    take: Rectangle<i32, Logical>,
}

fn bar(rect: Rectangle<i32, Logical>, area: Rectangle<i32, Logical>) -> Bar {
    let w = SIZE_W + 2 * (BUTTON.0 + GAP);
    let h = BUTTON.1;
    let x = (rect.loc.x + rect.size.w / 2 - w / 2).clamp(area.loc.x + GAP, (area.loc.x + area.size.w - w - GAP).max(area.loc.x + GAP));
    let below = rect.loc.y + rect.size.h + GAP;
    let above = rect.loc.y - GAP - h;
    let y = if below + h <= area.loc.y + area.size.h - GAP {
        below
    } else if above >= area.loc.y + GAP {
        above
    } else {
        rect.loc.y + rect.size.h - GAP - h
    };
    let at = |dx: i32, w: i32| Rectangle::new((x + dx, y).into(), (w, h).into());
    Bar { size: at(0, SIZE_W), cancel: at(SIZE_W + GAP, BUTTON.0), take: at(SIZE_W + 2 * GAP + BUTTON.0, BUTTON.0) }
}

fn corners(r: Rectangle<f64, Logical>) -> [Point<f64, Logical>; 4] {
    let (x0, y0, x1, y1) = (r.loc.x, r.loc.y, r.loc.x + r.size.w, r.loc.y + r.size.h);
    [(x0, y0).into(), (x1, y0).into(), (x1, y1).into(), (x0, y1).into()]
}

fn spanning(a: Point<f64, Logical>, b: Point<f64, Logical>, view: Rectangle<f64, Logical>) -> Rectangle<f64, Logical> {
    let clamp = |p: Point<f64, Logical>| -> Point<f64, Logical> { Point::from((p.x.clamp(view.loc.x, view.loc.x + view.size.w), p.y.clamp(view.loc.y, view.loc.y + view.size.h))) };
    let (a, b) = (clamp(a), clamp(b));
    Rectangle::new((a.x.min(b.x), a.y.min(b.y)).into(), ((a.x - b.x).abs(), (a.y - b.y).abs()).into())
}

fn rounded(r: Rectangle<f64, Logical>) -> Rectangle<i32, Logical> {
    let (x0, y0) = (r.loc.x.round() as i32, r.loc.y.round() as i32);
    let (x1, y1) = ((r.loc.x + r.size.w).round() as i32, (r.loc.y + r.size.h).round() as i32);
    Rectangle::new((x0, y0).into(), (x1 - x0, y1 - y0).into())
}

impl Picking {
    fn bar(&self, here: &Here) -> Option<Bar> {
        Some(bar(rounded(self.rect?), here.work_area()))
    }
}

impl RegionPicker {
    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    /// The display it is on, and how that was turned.
    pub fn at(&self) -> Option<(Output, Transform)> {
        self.open.as_ref().map(|o| (o.output.clone(), o.turn))
    }

    pub fn over(&self, output: &Output) -> bool {
        self.open.as_ref().is_some_and(|o| &o.output == output)
    }

    pub fn hide(&mut self, hidden: bool) {
        self.hidden = hidden;
    }

    /// Over `view` of `output`, starting from the rectangle last taken there.
    pub fn open(&mut self, output: Output, view: Rectangle<i32, Logical>, kind: CaptureKind) {
        let rect = self.last.get(&output.name()).and_then(|r| r.intersection(Rectangle::from_size(view.size))).map(|r| Rectangle::new(view.loc + r.loc, r.size).to_f64());
        self.open = Some(Picking { turn: output.current_transform(), output, kind, rect, hold: None });
    }

    pub fn cancel(&mut self) {
        self.open = None;
    }

    /// What was taken, once.
    pub fn picked(&mut self) -> Option<(Output, Rectangle<i32, Logical>, CaptureKind)> {
        self.picked.take()
    }

    fn take(&mut self, view: Rectangle<i32, Logical>) {
        let Some(open) = self.open.take() else { return };
        let Some(rect) = open.rect.map(rounded) else { return };
        let local = Rectangle::new(rect.loc - view.loc, rect.size);
        tracing::info!(?local, kind = ?open.kind, "region picked");
        self.last.insert(open.output.name(), local);
        self.picked = Some((open.output, local, open.kind));
    }

    pub fn claims(&self, output: &Output, event: TouchEvent) -> bool {
        let Some(open) = &self.open else { return false };
        match event {
            TouchEvent::Down { .. } => open.hold.is_none() && &open.output == output,
            TouchEvent::Motion { slot, .. } | TouchEvent::Up { slot } => open.hold.is_some_and(|(s, _, _)| s == slot),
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
                let bar = open.bar(cx);
                let hold = if let Some(bar) = bar.as_ref().filter(|b| b.cancel.to_f64().contains(at) || b.take.to_f64().contains(at)) {
                    Hold::Button(bar.take.to_f64().contains(at))
                } else if let Some(rect) = open.rect {
                    let near = corners(rect).iter().position(|c| (c.x - at.x).hypot(c.y - at.y) <= REACH);
                    match near {
                        Some(i) => Hold::Corner(corners(rect)[(i + 2) % 4]),
                        None if rect.contains(at) => Hold::Move(at, rect),
                        None => Hold::Draw(at),
                    }
                } else {
                    Hold::Draw(at)
                };
                if let Hold::Draw(from) = hold {
                    open.rect = Some(Rectangle::new(from, Size::default()));
                }
                open.hold = Some((slot, hold, at));
                cx.redraw();
            }
            TouchEvent::Motion { x, y, .. } => {
                let at = cx.at(x, y);
                let view = view.to_f64();
                let Some((_, hold, last)) = &mut open.hold else { return };
                *last = at;
                match *hold {
                    Hold::Draw(from) | Hold::Corner(from) => open.rect = Some(spanning(from, at, view)),
                    Hold::Move(from, start) => {
                        let x = (start.loc.x + at.x - from.x).clamp(view.loc.x, view.loc.x + view.size.w - start.size.w);
                        let y = (start.loc.y + at.y - from.y).clamp(view.loc.y, view.loc.y + view.size.h - start.size.h);
                        open.rect = Some(Rectangle::new((x, y).into(), start.size));
                    }
                    _ => return,
                }
                cx.redraw();
            }
            TouchEvent::Up { .. } => {
                let Some((_, hold, last)) = open.hold.take() else { return };
                cx.redraw();
                match hold {
                    Hold::Button(take) => {
                        let still = open.bar(cx).is_some_and(|b| if take { b.take } else { b.cancel }.to_f64().contains(last));
                        if still {
                            cx.fx.push(Fx::Cue(crate::feedback::Cue::Tap));
                            if take {
                                self.take(view);
                            } else {
                                self.cancel();
                            }
                        }
                    }
                    Hold::Draw(_) if open.rect.is_some_and(|r| r.size.w < LEAST || r.size.h < LEAST) => open.rect = None,
                    _ => {}
                }
            }
            TouchEvent::Cancel => {
                open.hold = None;
                cx.redraw();
            }
            TouchEvent::Frame => {}
        }
    }

    /// Enter takes the rectangle, Esc cancels; the rest is swallowed but modifiers.
    pub fn key(&mut self, sym: Keysym, view: Rectangle<i32, Logical>) -> bool {
        if self.open.is_none() {
            return false;
        }
        match sym {
            Keysym::Escape => self.cancel(),
            Keysym::Return | Keysym::KP_Enter => self.take(view),
            sym if (Keysym::Shift_L.raw()..=Keysym::Hyper_R.raw()).contains(&sym.raw()) || sym == Keysym::ISO_Level3_Shift => return false,
            _ => {}
        }
        true
    }

    pub fn render<R>(&mut self, cx: &Cx, draw: &mut Draw<R>) -> Vec<ShellElement<R>>
    where
        R: Renderer + ImportAll + ImportMem,
        R::TextureId: Clone + Send + 'static,
    {
        let Some(open) = self.open.as_ref().filter(|o| o.output == cx.output && !self.hidden) else { return Vec::new() };
        let Draw { renderer, paint, scale, .. } = draw;
        let (renderer, scale) = (&mut **renderer, *scale);
        let view = cx.viewport;
        let mut elements = Vec::new();
        let mut solids: Vec<(Rectangle<i32, Logical>, [f32; 4])> = Vec::new();
        let shade = [0.0, 0.0, 0.0, SHADE];
        match open.rect.map(rounded) {
            None => {
                let hint = paint.label(&tr!("capture-region-hint"), FONT, pal().white, scale);
                elements.extend(hint.shell(renderer, hint.centered_in(view), scale, 1.0));
                solids.push((view, shade));
            }
            Some(r) => {
                if let Some(bar) = open.bar(cx) {
                    let size = r.size.to_f64().to_physical(cx.output.current_scale().fractional_scale()).to_i32_round::<i32>();
                    let take = if open.kind == CaptureKind::Video { tr!("capture-record") } else { tr!("capture-take") };
                    for (text, rect, color) in [
                        (format!("{} × {}", size.w, size.h), bar.size, pal().osd_bg),
                        (tr!("capture-cancel"), bar.cancel, pal().raised),
                        (take, bar.take, pal().accent),
                    ] {
                        let label = paint.label(&text, FONT_SMALL, pal().white, scale);
                        elements.extend(label.shell(renderer, label.centered_in(rect), scale, 1.0));
                        elements.extend(paint.rounded(rect.size, rect.size.h / 2, color, scale).shell(renderer, rect.loc, scale, 1.0));
                    }
                }
                for c in corners(r.to_f64()) {
                    let at = Point::from(((c.x as i32) - HANDLE / 2, (c.y as i32) - HANDLE / 2));
                    elements.extend(paint.rounded((HANDLE, HANDLE).into(), HANDLE / 2, pal().white, scale).shell(renderer, at, scale, 1.0));
                }
                let (x0, y0, x1, y1) = (r.loc.x, r.loc.y, r.loc.x + r.size.w, r.loc.y + r.size.h);
                let white = [1.0, 1.0, 1.0, 0.9];
                solids.push((Rectangle::new((x0 - EDGE, y0 - EDGE).into(), (r.size.w + 2 * EDGE, EDGE).into()), white));
                solids.push((Rectangle::new((x0 - EDGE, y1).into(), (r.size.w + 2 * EDGE, EDGE).into()), white));
                solids.push((Rectangle::new((x0 - EDGE, y0).into(), (EDGE, r.size.h).into()), white));
                solids.push((Rectangle::new((x1, y0).into(), (EDGE, r.size.h).into()), white));
                let (vx0, vy0, vx1, vy1) = (view.loc.x, view.loc.y, view.loc.x + view.size.w, view.loc.y + view.size.h);
                solids.push((Rectangle::new((vx0, vy0).into(), (view.size.w, y0 - vy0).into()), shade));
                solids.push((Rectangle::new((vx0, y1).into(), (view.size.w, vy1 - y1).into()), shade));
                solids.push((Rectangle::new((vx0, y0).into(), (x0 - vx0, r.size.h).into()), shade));
                solids.push((Rectangle::new((x1, y0).into(), (vx1 - x1, r.size.h).into()), shade));
            }
        }
        let first = if open.rect.is_some() { 1 } else { 0 };
        while self.shade.len() < first + solids.len() {
            self.shade.push(SolidColorBuffer::new((1, 1), [0.0; 4]));
        }
        for ((rect, color), buffer) in solids.iter().zip(&mut self.shade[first..]) {
            if rect.size.w <= 0 || rect.size.h <= 0 {
                continue;
            }
            buffer.update(rect.size, *color);
            elements.push(ShellElement::Solid(SolidColorRenderElement::from_buffer(buffer, rect.loc.to_physical_precise_round(scale), scale, 1.0, Kind::Unspecified)));
        }
        elements
    }

    pub fn state(&self, here: &Here) -> Option<RegionState> {
        let open = self.open.as_ref().filter(|o| o.output == here.output)?;
        let corner = here.viewport.loc;
        let local = |r: Rectangle<i32, Logical>| [r.loc.x - corner.x, r.loc.y - corner.y, r.size.w, r.size.h];
        let bar = open.bar(here);
        Some(RegionState {
            output: open.output.name(),
            kind: open.kind,
            rect: open.rect.map(|r| local(rounded(r))),
            buttons: bar.map(|b| [local(b.cancel), local(b.take)]),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bar_goes_where_there_is_room() {
        let area = Rectangle::new((0, 0).into(), (952, 1520).into());
        let low = bar(Rectangle::new((100, 100).into(), (300, 200).into()), area);
        assert_eq!(low.size.loc.y, 310, "under it");
        let high = bar(Rectangle::new((100, 1300).into(), (300, 200).into()), area);
        assert_eq!(high.size.loc.y + BUTTON.1, 1290, "over it");
        let all = bar(Rectangle::new((0, 0).into(), (952, 1520).into()), area);
        assert!(all.take.loc.y + BUTTON.1 <= 1520 && all.take.loc.x + BUTTON.0 <= 952, "in it");
    }

    #[test]
    fn a_drawn_rectangle_stays_on_the_display() {
        let view = Rectangle::new((0.0, 0.0).into(), (100.0, 100.0).into());
        let r = spanning((80.0, 90.0).into(), (150.0, -20.0).into(), view);
        assert_eq!(r, Rectangle::new((80.0, 0.0).into(), (20.0, 90.0).into()));
    }
}
