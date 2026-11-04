//! The sheet up from the bottom of the keyboard's display with each display as it looks and each
//! window by its app: the screen sharing picker, xdg-desktop-portal-wlr's chooser (`subline msg
//! choose-share`), and the capture sheet, which also picks a photo or a video. It follows a finger
//! pulling it down and springs back, or goes.

use std::time::Instant;

use smithay::{
    backend::renderer::{
        ImportAll, ImportMem, Renderer,
        element::{
            Kind,
            solid::{SolidColorBuffer, SolidColorRenderElement},
            utils::RescaleRenderElement,
        },
    },
    desktop::Window,
    input::keyboard::Keysym,
    output::Output,
    utils::{IsAlive, Logical, Point, Rectangle, Size, Transform},
};
use subline_gesture::{Axis, TouchEvent};
use subline_i18n::tr;
use subline_ipc::{CaptureCard, CaptureKind, CaptureState, CaptureTarget, ChooserCard, ChooserState, ShareTarget};

use crate::{
    capture::ReadBack,
    draw::{Initial, app_mark, app_tile_color},
    home::Home,
    motion::{Reveal, SETTLED},
    render::ShellElement,
    state::Subline,
    surfaces::{Cx, Draw, Fx, Here},
    text::Label,
    theme::{FONT, FONT_LABEL, FONT_SMALL, RADIUS, RADIUS_LARGE, RADIUS_SMALL}, look::pal,
    touch::TouchTrack,
};

const MARGIN: i32 = 16;
const PAD: i32 = 20;
const GAP: i32 = 12;
const TITLE_H: i32 = 32;
const HEAD_H: i32 = 26;
const SECTION_GAP: i32 = 14;
const MAX_W: i32 = 760;
const THUMB: (i32, i32) = (192, 120);
const DISPLAY_CARD: (i32, i32) = (208, 168);
const WINDOW_CARD: (i32, i32) = (132, 124);
const ICON: i32 = 56;
const KIND_W: i32 = 84;
const KIND_H: i32 = 32;
/// The thumbnails' width in pixels.
const THUMB_PX: f64 = 384.0;
/// A release that would leave less than this much of the sheet up puts it away.
const STAYS: f64 = 2.0 / 3.0;
const BACKDROP: f32 = 0.45;
const GIVE: f64 = 0.04;
/// Less of the way up than this, the sheet's edge and the shade are under a pixel or two.
const OUT_OF_SIGHT: f64 = 0.01;

/// Told what was picked, or none; once.
pub type Answer = Box<dyn FnOnce(Option<ShareTarget>)>;

/// What a card stands for.
#[derive(Clone, Debug, PartialEq)]
pub enum Of {
    Display(Output),
    Window(Window),
    All,
    Region(Output),
    Stop,
}

impl Of {
    /// In the first group, with the displays.
    fn wide(&self) -> bool {
        !matches!(self, Of::Window(_))
    }
}

struct Card {
    /// What a screen share answers.
    share: Option<ShareTarget>,
    of: Of,
    label: String,
    thumb: Option<Label>,
}

struct SheetTouch {
    track: TouchTrack,
    from: f64,
    card: Option<usize>,
    kind: Option<CaptureKind>,
}

enum Asker {
    Share(Answer, usize),
    Capture,
}

struct Open {
    output: Output,
    cards: Vec<Card>,
    at: usize,
    reveal: Reveal,
    /// Who asked and how to answer; none once answered, while the sheet goes down.
    asker: Option<Asker>,
    /// A capture sheet's; its cards are those the kind can take.
    capture: Option<CaptureKind>,
    /// What the capture sheet was answered with, for the shell to take.
    picked: Option<(Of, CaptureKind)>,
    touch: Option<SheetTouch>,
    /// Displays whose picture is still to be taken.
    thumbs: Vec<Output>,
}

#[derive(Default)]
pub struct Chooser {
    open: Option<Open>,
    /// Picking a region, after the capture sheet.
    pub region: crate::region::RegionPicker,
    backdrop: Option<SolidColorBuffer>,
    /// While a display's picture is taken for it.
    hidden: bool,
}

/// The sheet laid out on `view`, `bottom` kept clear under it, `shown` of the way up.
struct Sheet {
    rect: Rectangle<i32, Logical>,
    title: Point<i32, Logical>,
    /// The photo and video buttons.
    kinds: [Rectangle<i32, Logical>; 2],
    heads: Vec<(Point<i32, Logical>, bool)>,
    cards: Vec<Rectangle<i32, Logical>>,
}

fn sheet(view: Rectangle<i32, Logical>, bottom: i32, displays: usize, windows: usize, shown: f64) -> Sheet {
    let w = (view.size.w - 2 * MARGIN).min(MAX_W);
    let inner = w - 2 * PAD;
    let mut y = PAD + TITLE_H;
    let (mut heads, mut cards) = (Vec::new(), Vec::new());
    for (count, card, display) in [(displays, DISPLAY_CARD, true), (windows, WINDOW_CARD, false)] {
        let card = Size::<i32, Logical>::from(card);
        if count == 0 {
            continue;
        }
        heads.push((Point::from((PAD, y)), display));
        y += HEAD_H;
        let per = ((inner + GAP) / (card.w + GAP)).max(1) as usize;
        for i in 0..count {
            let (row, col) = ((i / per) as i32, (i % per) as i32);
            cards.push(Rectangle::new((PAD + col * (card.w + GAP), y + row * (card.h + GAP)).into(), card));
        }
        y += count.div_ceil(per) as i32 * (card.h + GAP) - GAP + SECTION_GAP;
    }
    let h = (y - SECTION_GAP + PAD).min(view.size.h - 2 * MARGIN);
    let rest = view.loc.y + view.size.h - bottom - MARGIN - h;
    let away = (h + MARGIN + bottom) as f64;
    let origin = Point::<i32, Logical>::from((view.loc.x + (view.size.w - w) / 2, rest + ((1.0 - shown) * away).round() as i32));
    let kind = |i: i32| Rectangle::new(origin + Point::from((w - PAD - (2 - i) * KIND_W, PAD)), (KIND_W, KIND_H).into());
    Sheet {
        rect: Rectangle::new(origin, (w, h).into()),
        title: origin + Point::from((PAD, PAD)),
        kinds: [kind(0), kind(1)],
        heads: heads.into_iter().map(|(p, d)| (origin + p, d)).collect(),
        cards: cards.into_iter().map(|r| Rectangle::new(origin + r.loc, r.size)).collect(),
    }
}

/// What a key does while the sheet is up: false for a modifier, which the keyboard needs.
pub fn key_while_open(sym: Keysym) -> Option<Key> {
    match sym {
        Keysym::Escape => Some(Key::Cancel),
        Keysym::Return | Keysym::KP_Enter => Some(Key::Pick),
        Keysym::Left | Keysym::Up | Keysym::ISO_Left_Tab => Some(Key::Step(-1)),
        Keysym::Right | Keysym::Down | Keysym::Tab => Some(Key::Step(1)),
        Keysym::p | Keysym::P => Some(Key::Kind(CaptureKind::Photo)),
        Keysym::v | Keysym::V => Some(Key::Kind(CaptureKind::Video)),
        sym if (Keysym::Shift_L.raw()..=Keysym::Hyper_R.raw()).contains(&sym.raw()) || sym == Keysym::ISO_Level3_Shift => None,
        _ => Some(Key::Swallow),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Kind(CaptureKind),
    Step(isize),
    Pick,
    Cancel,
    Swallow,
}

impl Open {
    /// The cards shown, wide ones first: a video takes no window and not every display at once,
    /// and while one records stopping it is all there is.
    fn shown(&self) -> Vec<usize> {
        let video = self.capture == Some(CaptureKind::Video);
        let fits = |of: &Of| match (video, of) {
            (true, Of::Window(_) | Of::All) => false,
            (false, Of::Stop) => false,
            _ => true,
        };
        let stop = video && self.cards.iter().any(|c| c.of == Of::Stop);
        let mut shown: Vec<usize> = (0..self.cards.len()).filter(|&i| fits(&self.cards[i].of) && (!stop || self.cards[i].of == Of::Stop)).collect();
        shown.sort_by_key(|&i| !self.cards[i].of.wide());
        shown
    }

    fn sheet(&self, here: &Here, now: Instant) -> Sheet {
        let shown = self.shown();
        let wide = shown.iter().filter(|&&i| self.cards[i].of.wide()).count();
        sheet(here.viewport, here.insets.bottom, wide, shown.len() - wide, self.reveal.value(now))
    }

    /// Answers with the card shown at `at`, or none, and the sheet goes down.
    fn answer(&mut self, at: Option<usize>, velocity: f64, now: Instant, omega: f64) {
        let card = at.and_then(|at| self.shown().get(at).copied()).map(|i| &self.cards[i]);
        match self.asker.take() {
            Some(Asker::Share(answer, _)) => {
                let target = card.and_then(|c| c.share.clone());
                tracing::info!(?target, "screen share picked");
                answer(target);
            }
            Some(Asker::Capture) => {
                self.picked = card.map(|c| (c.of.clone(), self.capture.unwrap_or(CaptureKind::Photo)));
                tracing::info!(picked = ?self.picked, "capture picked");
            }
            None => {}
        }
        self.touch = None;
        self.reveal.go(false, velocity, now, omega);
    }

    fn kind(&mut self, kind: CaptureKind) {
        if self.capture.is_some() {
            self.capture = Some(kind);
            self.at = self.at.min(self.shown().len().saturating_sub(1));
        }
    }
}

impl Chooser {
    /// Up and not yet answered, or picking a region.
    pub fn is_open(&self) -> bool {
        self.open.as_ref().is_some_and(|o| o.asker.is_some()) || self.region.is_open()
    }

    /// Up, or not yet out of sight on its way down, on `output`; or picking a region there.
    pub fn over(&self, output: &Output, now: Instant) -> bool {
        self.open.as_ref().is_some_and(|o| &o.output == output && (o.asker.is_some() || o.reveal.value(now) > OUT_OF_SIGHT)) || self.region.over(output)
    }

    pub fn region_output(&self) -> Option<Output> {
        self.region.at().map(|(o, _)| o)
    }

    /// Left out of what is drawn, for a picture of what is under it.
    pub fn hide(&mut self, hidden: bool) {
        self.hidden = hidden;
        self.region.hide(hidden);
    }

    pub fn animating(&self) -> bool {
        self.open.as_ref().is_some_and(|o| o.reveal.is_moving())
    }

    pub fn tick(&mut self, now: Instant) {
        if let Some(open) = &mut self.open
            && open.reveal.settled(now, SETTLED)
            && open.asker.is_none()
            && open.reveal.target() == 0.0
        {
            self.open = None;
        }
    }

    pub fn claims(&self, output: &Output, event: TouchEvent) -> bool {
        if self.region.is_open() {
            return self.region.claims(output, event);
        }
        let Some(open) = self.open.as_ref().filter(|o| o.asker.is_some()) else { return false };
        match event {
            TouchEvent::Down { .. } => open.touch.is_none() && &open.output == output,
            TouchEvent::Motion { slot, .. } | TouchEvent::Up { slot } => open.touch.as_ref().is_some_and(|t| t.track.slot == slot),
            TouchEvent::Cancel => open.touch.is_some(),
            TouchEvent::Frame => false,
        }
    }

    pub fn touch(&mut self, cx: &mut Cx, t_us: u64, event: TouchEvent) {
        let now = Instant::now();
        let omega = cx.config.spring_omega;
        if self.region.is_open() {
            return self.region.touch(cx, event);
        }
        let Some(open) = &mut self.open else { return };
        tracing::trace!(?event, "screen share picker touch");
        match event {
            TouchEvent::Down { slot, x, y } => {
                let pos = cx.at(x, y);
                let sheet = open.sheet(cx, now);
                let card = sheet.cards.iter().position(|r| r.to_f64().contains(pos));
                let kind = open.capture.and(sheet.kinds.iter().position(|r| r.to_f64().contains(pos))).map(|i| [CaptureKind::Photo, CaptureKind::Video][i]);
                let from = open.reveal.value(now);
                open.reveal.hold(from);
                open.touch = Some(SheetTouch { track: TouchTrack::new(slot, pos, cx.config.velocity_window_us), from, card, kind });
                cx.redraw();
            }
            TouchEvent::Motion { x, y, .. } => {
                let pos = cx.at(x, y);
                let threshold = cx.mm(cx.config.move_threshold_mm);
                let away = (open.sheet(cx, now).rect.size.h + MARGIN + cx.insets.bottom) as f64;
                let Some(touch) = &mut open.touch else { return };
                touch.track.last = pos;
                touch.track.lock_axis(threshold, Axis::Vertical);
                if touch.track.axis.is_some() {
                    touch.card = None;
                    touch.kind = None;
                }
                if touch.track.axis == Some(Axis::Vertical) {
                    let raw = (touch.from - touch.track.moved().y / away).max(0.0);
                    touch.track.velocity.push(t_us, raw);
                    open.reveal.pull(raw, GIVE);
                    cx.redraw();
                }
            }
            TouchEvent::Up { .. } => {
                let Some(touch) = open.touch.take() else { return };
                cx.redraw();
                match touch.track.axis {
                    None => {
                        let sheet = open.sheet(cx, now);
                        let start = touch.track.start;
                        if let Some(card) = touch.card.filter(|&c| sheet.cards[c].to_f64().contains(start)) {
                            cx.fx.push(Fx::Cue(crate::feedback::Cue::Tap));
                            open.answer(Some(card), 0.0, now, omega);
                        } else if let Some(kind) = touch.kind {
                            cx.fx.push(Fx::Cue(crate::feedback::Cue::Tap));
                            open.kind(kind);
                            open.reveal.aim(true, now, omega);
                        } else if !sheet.rect.to_f64().contains(start) {
                            open.answer(None, 0.0, now, omega);
                        } else {
                            open.reveal.aim(true, now, omega);
                        }
                    }
                    Some(Axis::Vertical) => {
                        let velocity = touch.track.velocity.velocity();
                        if open.reveal.opens(now, velocity, cx.config.projection_decel_s, STAYS) {
                            open.reveal.go(true, velocity, now, omega);
                        } else {
                            open.answer(None, velocity, now, omega);
                        }
                    }
                    Some(Axis::Horizontal) => open.reveal.aim(true, now, omega),
                }
            }
            TouchEvent::Cancel => {
                open.touch = None;
                open.reveal.aim(true, now, omega);
                cx.redraw();
            }
            TouchEvent::Frame => {}
        }
    }

    pub fn render<R>(&mut self, cx: &Cx, draw: &mut Draw<R>, home: &mut Home) -> Vec<ShellElement<R>>
    where
        R: Renderer + ImportAll + ImportMem,
        R::TextureId: Clone + Send + 'static,
    {
        let region = self.region.render(cx, draw);
        let Some(open) = self.open.as_ref().filter(|o| o.output == cx.output && !self.hidden) else { return region };
        let Draw { renderer, paint, icons, scale } = draw;
        let (renderer, scale) = (&mut **renderer, *scale);
        let now = cx.frame;
        let shown = open.reveal.value(now).clamp(0.0, 1.0) as f32;
        let sheet = open.sheet(cx, now);
        let mut elements = region;
        let title = paint.label(&if open.capture.is_some() { tr!("capture-title") } else { tr!("share-title") }, FONT, pal().white, scale);
        elements.extend(title.shell(renderer, sheet.title, scale, 1.0));
        let mut pills = Vec::new();
        if let Some(kind) = open.capture {
            for (rect, (k, text)) in sheet.kinds.iter().zip([(CaptureKind::Photo, tr!("capture-photo")), (CaptureKind::Video, tr!("capture-video"))]) {
                let label = paint.label(&text, FONT_SMALL, if k == kind { pal().white } else { pal().faint }, scale);
                elements.extend(label.shell(renderer, label.centered_in(*rect), scale, 1.0));
                pills.push((*rect, if k == kind { pal().raised } else { pal().hole }));
            }
        }
        for (at, display) in &sheet.heads {
            let head = paint.label(&if *display { tr!("share-displays") } else { tr!("share-windows") }, FONT_LABEL, pal().faint, scale);
            elements.extend(head.shell(renderer, *at, scale, 1.0));
        }
        let bottom = sheet.rect.loc.y + sheet.rect.size.h;
        let mut backs = Vec::new();
        let cards = open.shown();
        for (i, (card, rect)) in cards.iter().map(|&c| &open.cards[c]).zip(&sheet.cards).enumerate() {
            if rect.loc.y + rect.size.h > bottom - PAD / 2 {
                continue;
            }
            let pressed = open.touch.as_ref().is_some_and(|t| t.card == Some(i));
            let label_w = rect.size.w - 12;
            let text = paint.fit(&card.label, FONT_SMALL, label_w);
            let label = paint.label(&text, FONT_SMALL, pal().white, scale);
            let below = |h: i32| Point::from((rect.loc.x + (rect.size.w - label.size.w) / 2, rect.loc.y + h));
            match &card.of {
                Of::Display(_) => {
                    let thumb_box = Size::<i32, Logical>::from(THUMB);
                    let frame = Rectangle::new(rect.loc + Point::from(((rect.size.w - thumb_box.w) / 2, 8)), thumb_box);
                    elements.extend(label.shell(renderer, below(8 + thumb_box.h + 12), scale, 1.0));
                    if let Some(thumb) = &card.thumb {
                        let k = (thumb_box.w as f64 / thumb.size.w as f64).min(thumb_box.h as f64 / thumb.size.h as f64);
                        let size = Size::from(((thumb.size.w as f64 * k).round() as i32, (thumb.size.h as f64 * k).round() as i32));
                        let at = frame.loc + Point::from(((thumb_box.w - size.w) / 2, (thumb_box.h - size.h) / 2));
                        elements.extend(thumb.shell_sized(renderer, at, size, scale, 1.0));
                    }
                    elements.extend(paint.rounded(thumb_box, RADIUS_SMALL / 2, pal().hole, scale).shell(renderer, frame.loc, scale, 1.0));
                }
                Of::Window(window) => {
                    let info = crate::ipc::ipc_window(window);
                    let app_id = info.app_id.unwrap_or_default();
                    let app = home.find(&app_id).and_then(|i| home.app(i));
                    let name = app.map(|a| a.name.clone()).unwrap_or_else(|| app_id.clone());
                    let icon = app.and_then(|a| a.icon.clone()).or_else(|| (!app_id.is_empty()).then(|| icons.name_of(&app_id)));
                    let px = (ICON as f64 * scale).round() as u32;
                    let ready = icon.as_deref().and_then(|i| icons.rounded(i, px, (RADIUS_SMALL as f64 * scale).round() as u32).ready());
                    let icon_rect = Rectangle::new(rect.loc + Point::from(((rect.size.w - ICON) / 2, 14)), (ICON, ICON).into());
                    let initial = Initial { name: &name, font: 26.0, tile: Some((app_tile_color(Some(&name)), RADIUS_SMALL)) };
                    elements.extend(label.shell(renderer, below(14 + ICON + 14), scale, 1.0));
                    elements.extend(app_mark(paint, renderer, ready, Some(initial), icon_rect, scale, 1.0));
                }
                Of::All | Of::Region(_) | Of::Stop => {
                    let name = match card.of {
                        Of::All => "video-display-symbolic",
                        Of::Region(_) => "edit-select-all-symbolic",
                        _ => "media-playback-stop-symbolic",
                    };
                    let thumb_box = Size::<i32, Logical>::from(THUMB);
                    let frame = Rectangle::new(rect.loc + Point::from(((rect.size.w - thumb_box.w) / 2, 8)), thumb_box);
                    elements.extend(label.shell(renderer, below(8 + thumb_box.h + 12), scale, 1.0));
                    let px = (ICON as f64 * scale).round() as u32;
                    if let Some(icon) = icons.named(name, px).ready() {
                        let at = Rectangle::new(frame.loc + Point::from(((thumb_box.w - ICON) / 2, (thumb_box.h - ICON) / 2)), (ICON, ICON).into());
                        elements.extend(icon.shell(renderer, at, scale, 1.0));
                    }
                    elements.extend(paint.rounded(thumb_box, RADIUS_SMALL / 2, pal().hole, scale).shell(renderer, frame.loc, scale, 1.0));
                }
            }
            let color = if pressed || (i == open.at && open.touch.is_none()) { pal().raised } else { pal().hole };
            backs.push((*rect, color));
        }
        for (rect, color) in pills {
            elements.extend(paint.rounded(rect.size, KIND_H / 2, color, scale).shell(renderer, rect.loc, scale, 1.0));
        }
        for (rect, color) in backs {
            elements.extend(paint.rounded(rect.size, RADIUS, color, scale).shell(renderer, rect.loc, scale, 1.0));
        }
        elements.extend(paint.rounded(sheet.rect.size, RADIUS_LARGE, pal().osd_bg, scale).shell(renderer, sheet.rect.loc, scale, 1.0));
        let backdrop = self.backdrop.get_or_insert_with(|| SolidColorBuffer::new((1, 1), [0.0; 4]));
        backdrop.update(cx.viewport.size, [0.0, 0.0, 0.0, BACKDROP * shown]);
        elements.push(ShellElement::Solid(SolidColorRenderElement::from_buffer(backdrop, cx.viewport.loc.to_physical_precise_round(scale), scale, 1.0, Kind::Unspecified)));
        elements
    }

    pub fn state(&self, here: &Here, now: Instant) -> Option<ChooserState> {
        let open = self.open.as_ref().filter(|o| matches!(o.asker, Some(Asker::Share(..))))?;
        let sheet = open.sheet(here, now);
        let rect = |r: &Rectangle<i32, Logical>| [r.loc.x - here.viewport.loc.x, r.loc.y - here.viewport.loc.y, r.size.w, r.size.h];
        let cards = open
            .shown()
            .into_iter()
            .zip(&sheet.cards)
            .filter_map(|(c, r)| Some(ChooserCard { target: open.cards[c].share.clone()?, label: open.cards[c].label.clone(), rect: rect(r) }))
            .collect();
        Some(ChooserState { output: open.output.name(), cards, at: open.at, shown: (open.reveal.value(now).max(0.0) * 1000.0).round() as u32 })
    }

    pub fn capture_state(&self, here: &Here, now: Instant) -> Option<CaptureState> {
        let open = self.open.as_ref().filter(|o| matches!(o.asker, Some(Asker::Capture)))?;
        let sheet = open.sheet(here, now);
        let rect = |r: &Rectangle<i32, Logical>| [r.loc.x - here.viewport.loc.x, r.loc.y - here.viewport.loc.y, r.size.w, r.size.h];
        let cards = open
            .shown()
            .into_iter()
            .zip(&sheet.cards)
            .map(|(c, r)| {
                let target = match &open.cards[c].of {
                    Of::Display(o) => CaptureTarget::Display(o.name()),
                    Of::Window(w) => CaptureTarget::Window(crate::state::window_id(w)),
                    Of::All => CaptureTarget::All,
                    Of::Region(_) => CaptureTarget::Region,
                    Of::Stop => CaptureTarget::Stop,
                };
                CaptureCard { target, label: open.cards[c].label.clone(), rect: rect(r) }
            })
            .collect();
        Some(CaptureState {
            output: open.output.name(),
            kind: open.capture?,
            kinds: [rect(&sheet.kinds[0]), rect(&sheet.kinds[1])],
            cards,
            at: open.at,
            shown: (open.reveal.value(now).max(0.0) * 1000.0).round() as u32,
        })
    }
}

impl Subline {
    /// Puts the sheet up for whoever `who` is (one asker at a time), with what was asked for.
    pub fn chooser_open(&mut self, displays: bool, windows: bool, answer: Answer, who: usize) -> Result<(), String> {
        if self.lock.locked {
            return Err("the session is locked".into());
        }
        if self.chooser.is_open() {
            return Err("the screen sharing picker is up already".into());
        }
        if !displays && !windows {
            return Err("nothing to pick from".into());
        }
        let mut cards = Vec::new();
        if displays {
            for d in &self.displays.list {
                let o = &d.output;
                cards.push(Card { share: Some(ShareTarget::Display(o.name())), of: Of::Display(o.clone()), label: o.name(), thumb: None });
            }
        }
        if windows {
            for (window, id) in self.foreign_toplevel_ids() {
                cards.push(Card { share: Some(ShareTarget::Window(id)), of: Of::Window(window.clone()), label: window_label(&window), thumb: None });
            }
        }
        self.chooser_up(cards, Asker::Share(answer, who), None)
    }

    /// The capture sheet: the display at hand first, every display when there are more, a region,
    /// then the windows; or stopping, while one records.
    pub fn capture_open(&mut self, kind: CaptureKind) -> Result<(), String> {
        if self.lock.locked {
            return Err("the session is locked".into());
        }
        if self.chooser.is_open() {
            return Err("a sheet is up already".into());
        }
        let hand = self.current_output().or(self.main_output()).cloned().ok_or("no display")?;
        let mut displays: Vec<Output> = self.displays.list.iter().map(|d| d.output.clone()).collect();
        displays.sort_by_key(|o| *o != hand);
        let mut cards = Vec::new();
        for o in &displays {
            cards.push(Card { share: None, of: Of::Display(o.clone()), label: o.name(), thumb: None });
        }
        if displays.len() > 1 {
            cards.insert(1, Card { share: None, of: Of::All, label: tr!("capture-all"), thumb: None });
        }
        cards.push(Card { share: None, of: Of::Region(hand.clone()), label: tr!("capture-region"), thumb: None });
        if self.screencast.since().is_some() {
            cards.push(Card { share: None, of: Of::Stop, label: tr!("capture-stop"), thumb: None });
        }
        for (window, _) in self.foreign_toplevel_ids() {
            cards.push(Card { share: None, of: Of::Window(window.clone()), label: window_label(&window), thumb: None });
        }
        self.chooser_up(cards, Asker::Capture, Some(kind))
    }

    fn chooser_up(&mut self, cards: Vec<Card>, asker: Asker, capture: Option<CaptureKind>) -> Result<(), String> {
        let output = self.current_output().or(self.main_output()).cloned().ok_or("no display")?;
        let thumbs: Vec<Output> = cards.iter().filter_map(|c| if let Of::Display(o) = &c.of { Some(o.clone()) } else { None }).collect();
        let mut reveal = Reveal::at(0.0);
        reveal.aim(true, Instant::now(), self.recognizer.config.spring_omega);
        self.switcher_cancel();
        self.chooser.open = Some(Open { output, cards, at: 0, reveal, asker: Some(asker), capture, picked: None, touch: None, thumbs: thumbs.clone() });
        for o in &thumbs {
            self.queue_redraw(o);
        }
        self.request_redraw();
        Ok(())
    }

    /// What the capture sheet was answered with; what it takes waits for the sheet to be gone.
    pub fn capture_picked(&mut self) -> Option<(Of, CaptureKind)> {
        self.chooser.open.as_mut()?.picked.take()
    }

    /// Whoever asked is gone: the sheet goes.
    pub fn chooser_gone(&mut self, who: usize) {
        if self.chooser.open.as_ref().is_some_and(|o| matches!(o.asker, Some(Asker::Share(_, w)) if w == who)) {
            self.chooser_cancel();
        }
    }

    pub fn chooser_cancel(&mut self) {
        let omega = self.recognizer.config.spring_omega;
        if let Some(open) = self.chooser.open.as_mut().filter(|o| o.asker.is_some()) {
            open.answer(None, 0.0, Instant::now(), omega);
            self.request_redraw();
        }
    }

    /// A key while the sheet is up; whether it is taken.
    pub fn chooser_key(&mut self, sym: Keysym) -> bool {
        if self.chooser.region.is_open() {
            let view = self.chooser.region_output().and_then(|o| self.space.output_geometry(&o)).unwrap_or_default();
            let taken = self.chooser.region.key(sym, view);
            self.request_redraw();
            return taken;
        }
        let omega = self.recognizer.config.spring_omega;
        let Some(key) = key_while_open(sym) else { return false };
        let Some(open) = self.chooser.open.as_mut() else { return false };
        let now = Instant::now();
        match key {
            Key::Kind(kind) => open.kind(kind),
            Key::Step(by) => open.at = crate::switcher::step(open.at, open.shown().len(), by),
            Key::Pick => open.answer(Some(open.at), 0.0, now, omega),
            Key::Cancel => open.answer(None, 0.0, now, omega),
            Key::Swallow => {}
        }
        self.request_redraw();
        true
    }

    /// Once a frame: the sheet goes when the lock comes, or when its display or the windows go.
    pub fn chooser_tick(&mut self, now: Instant) {
        let gone = self.chooser.open.as_ref().is_some_and(|o| {
            self.displays.index(&o.output).is_none()
                || o.cards.iter().any(|c| !self.card_there(&c.of))
        });
        if gone && let Some(open) = &mut self.chooser.open {
            let displays = &self.displays;
            open.cards.retain(|c| match &c.of {
                Of::Window(w) => w.alive(),
                Of::Display(d) | Of::Region(d) => displays.index(d).is_some(),
                Of::All => displays.list.len() > 1,
                Of::Stop => true,
            });
            open.at = open.at.min(open.shown().len().saturating_sub(1));
            if self.displays.index(&open.output).is_none() || open.shown().is_empty() {
                self.chooser_cancel();
            }
        }
        if self.lock.locked {
            self.chooser_cancel();
        }
        if let Some((output, turn)) = self.chooser.region.at()
            && (self.lock.locked || self.displays.index(&output).is_none() || output.current_transform() != turn)
        {
            self.chooser.region.cancel();
            self.request_redraw();
        }
        self.chooser.tick(now);
    }

    fn card_there(&self, of: &Of) -> bool {
        match of {
            Of::Window(w) => w.alive(),
            Of::Display(d) | Of::Region(d) => self.displays.index(d).is_some(),
            Of::All => self.displays.list.len() > 1,
            Of::Stop => true,
        }
    }

    pub fn chooser_state(&self) -> Option<ChooserState> {
        let open = self.chooser.open.as_ref()?;
        let here = self.displays.index(&open.output).and_then(|i| self.here(i))?;
        self.chooser.state(&here, Instant::now())
    }

    /// Picking a region of `output` for `kind`.
    pub fn region_open(&mut self, output: Output, kind: CaptureKind) {
        if self.lock.locked || self.chooser.is_open() {
            return;
        }
        let Some(view) = self.space.output_geometry(&output) else { return };
        self.switcher_cancel();
        self.chooser.region.open(output.clone(), view, kind);
        self.queue_redraw(&output);
    }

    pub fn region_state(&self) -> Option<subline_ipc::RegionState> {
        let output = self.chooser.region_output()?;
        let here = self.displays.index(&output).and_then(|i| self.here(i))?;
        self.chooser.region.state(&here)
    }

    pub fn capture_state(&self) -> Option<CaptureState> {
        let open = self.chooser.open.as_ref()?;
        let here = self.displays.index(&open.output).and_then(|i| self.here(i))?;
        self.chooser.capture_state(&here, Instant::now())
    }

    /// Whether `output`'s frame is to take its picture for the sheet first.
    pub fn chooser_thumb_due(&mut self, output: &Output) -> bool {
        let Some(open) = &mut self.chooser.open else { return false };
        let Some(i) = open.thumbs.iter().position(|o| o == output) else { return false };
        open.thumbs.swap_remove(i);
        true
    }

    /// `output` as it looks without the sheet, made small for its card.
    pub fn chooser_thumb_with<R: ReadBack>(&mut self, renderer: &mut R, output: &Output)
    where
        R::TextureId: Clone + Send + 'static,
    {
        let Some(view) = self.space.output_geometry(output) else { return };
        let scale = output.current_scale().fractional_scale();
        self.chooser.hidden = true;
        let elements = self.output_elements(renderer, output, scale);
        self.chooser.hidden = false;
        let k = THUMB_PX / (view.size.w as f64 * scale);
        let px = Size::from(((view.size.w as f64 * scale * k).round() as i32, (view.size.h as f64 * scale * k).round() as i32));
        let small: Vec<_> = elements.into_iter().map(|e| RescaleRenderElement::from_element(e, Point::default(), k)).collect();
        let rgba = match renderer.read_back(px, scale, Transform::Normal, &small) {
            Ok(rgba) => rgba,
            Err(err) => return tracing::warn!(%err, "screen share picker: no picture"),
        };
        let bgra: Vec<u8> = rgba.chunks_exact(4).flat_map(|p| [p[2], p[1], p[0], 0xff]).collect();
        let size = Size::from(((px.w as f64 / 2.0).round() as i32, (px.h as f64 / 2.0).round() as i32));
        let Some(open) = &mut self.chooser.open else { return };
        if let Some(card) = open.cards.iter_mut().find(|c| matches!(&c.of, Of::Display(o) if o == output)) {
            card.thumb = Some(Label::from_pixels(&bgra, (px.w, px.h), size));
        }
        let shown = open.output.clone();
        self.queue_redraw(&shown);
    }
}

fn window_label(window: &Window) -> String {
    let info = crate::ipc::ipc_window(window);
    info.title.filter(|t| !t.is_empty()).or(info.app_id).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sheet_rests_at_the_bottom_and_wraps_its_cards() {
        let view = Rectangle::new((0, 0).into(), (952, 1520).into());
        let up = sheet(view, 0, 2, 7, 1.0);
        assert_eq!(up.rect.loc.y + up.rect.size.h, 1520 - MARGIN, "on the bottom margin");
        assert_eq!(up.cards.len(), 9);
        assert_eq!(up.cards[0].loc.y, up.cards[1].loc.y, "displays in a row");
        assert!(up.cards[2].loc.y > up.cards[0].loc.y + DISPLAY_CARD.1, "windows below them");
        let per = up.cards.iter().skip(2).filter(|c| c.loc.y == up.cards[2].loc.y).count();
        assert_eq!(per, 5, "as many as fit across");
        assert!(up.cards.iter().all(|c| up.rect.contains_rect(*c)));
        let down = sheet(view, 0, 2, 7, 0.0);
        assert!(down.rect.loc.y >= 1520, "away under the bottom");
    }

    #[test]
    fn keys_while_up() {
        assert_eq!(key_while_open(Keysym::Escape), Some(Key::Cancel));
        assert_eq!(key_while_open(Keysym::Return), Some(Key::Pick));
        assert_eq!(key_while_open(Keysym::Tab), Some(Key::Step(1)));
        assert_eq!(key_while_open(Keysym::Shift_L), None);
        assert_eq!(key_while_open(Keysym::a), Some(Key::Swallow));
    }
}
