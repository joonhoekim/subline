//! The tour's card (docs/design/tutorial.md): one card over the windows of the display it was
//! started on, at the bottom of its work area, telling the step at hand and how its action is done as the
//! person's settings bind it. The steps and their judging are `subline-tutorial`'s; this reads
//! the shell into its facts once a frame while a tour is under way.

use smithay::{
    backend::renderer::{ImportAll, ImportMem, Renderer},
    output::Output,
    utils::{Logical, Point, Rectangle},
};
use subline_gesture::TouchEvent;
use subline_ipc::{CaptureButton, TutorialState, View};
use subline_tutorial::{Facts, Progress, Stage, Walk, chapters};

use crate::{
    look::pal,
    panel::PanelKind,
    render::ShellElement,
    state::{Subline, window_id},
    surfaces::{Cx, Draw, Here},
    text::{Block, Label},
    theme::{FONT, FONT_SMALL, RADIUS_LARGE},
};

const WIDTH: i32 = 520;
const PAD: i32 = 16;
const GAP: i32 = 6;
const BUTTON: (i32, i32) = (96, 36);
const MARGIN: i32 = 12;
const ARROW: i32 = 12;

/// An arrow pointing `dir`, in `ink`.
fn arrow_svg(dir: subline_tutorial::Dir, ink: [u8; 4]) -> String {
    let turn = match dir {
        subline_tutorial::Dir::Up => 0,
        subline_tutorial::Dir::Right => 90,
        subline_tutorial::Dir::Down => 180,
        subline_tutorial::Dir::Left => 270,
    };
    let [r, g, b, _] = ink;
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="12" height="12"><g transform="rotate({turn} 6 6)" fill="none" stroke="rgb({r},{g},{b})" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"><path d="M6 10.5V1.8M2.6 5.2 6 1.8l3.4 3.4"/></g></svg>"#
    )
}

/// A step done: a green circled check where the buttons' row begins.
const CHECK: i32 = 28;
const CHECK_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="28" height="28"><circle cx="14" cy="14" r="13" fill="rgb(46,160,67)"/><path d="M8 14.5l4 4 8-9" fill="none" stroke="white" stroke-width="2.6" stroke-linecap="round" stroke-linejoin="round"/></svg>"#;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Button {
    Next,
    Skip,
    /// The settings app's Tour page: the chapters and their steps.
    Contents,
    Close,
}

impl Button {
    fn name(self) -> &'static str {
        match self {
            Button::Next => "next",
            Button::Skip => "skip",
            Button::Contents => "contents",
            Button::Close => "close",
        }
    }
}

/// What the card says, worked out at the frame's tick.
#[derive(Debug, Clone, PartialEq)]
struct Content {
    title: String,
    /// Steps behind and steps in the chapter.
    dots: (usize, usize),
    text: String,
    how: String,
    buttons: Vec<(Button, String)>,
    passed: bool,
    /// The direction keys beside the words, and their size.
    keys: Option<(Vec<subline_tutorial::Cap>, (i32, i32))>,
}

#[derive(Default)]
pub struct Tour {
    walk: Option<Walk>,
    output: Option<Output>,
    content: Option<Content>,
    /// A finger on a button.
    hold: Option<(u32, Option<Button>)>,
    /// Pressed, for the tick to do.
    pressed: Option<Button>,
    /// Where the card was last drawn, in the space.
    drawn: Option<Rectangle<i32, Logical>>,
    /// The chapter whose end was kept and gone on from.
    ended: Option<usize>,
}

/// Where the card and its buttons lie.
struct Card {
    rect: Rectangle<i32, Logical>,
    text_at: Point<i32, Logical>,
    how_at: Point<i32, Logical>,
    /// The words' width, less the keys'.
    inner: i32,
    keys_at: Point<i32, Logical>,
    buttons: Vec<(Button, Rectangle<i32, Logical>)>,
}

fn block(width: i32, lines: usize) -> Block {
    Block { width, lines, bold: false }
}

fn card(content: &Content, here: &Here, paint: &mut crate::text::Paint) -> Card {
    let area = here.work_area();
    let w = WIDTH.min(area.size.w - 2 * MARGIN);
    let figure = content.keys.as_ref().map_or((0, 0), |(_, size)| *size);
    let inner = w - 2 * PAD - if figure.0 > 0 { figure.0 + PAD } else { 0 };
    let title_h = (FONT_SMALL * 1.25).ceil() as i32;
    let text = paint.measure(&content.text, FONT, block(inner, 6));
    let how = if content.how.is_empty() { (0, 0).into() } else { paint.measure(&content.how, FONT_SMALL, block(inner, 2)) };
    let words = text.h + if how.h > 0 { GAP + how.h } else { 0 };
    let h = PAD + title_h + GAP + words.max(figure.1) + PAD + BUTTON.1 + PAD;
    let x = area.loc.x + (area.size.w - w) / 2;
    let y = area.loc.y + area.size.h - MARGIN - h;
    let rect = Rectangle::new((x, y).into(), (w, h).into());
    let text_at = Point::from((x + PAD, y + PAD + title_h + GAP));
    let how_at = Point::from((x + PAD, text_at.y + text.h + GAP));
    let n = content.buttons.len() as i32;
    let row = y + h - PAD - BUTTON.1;
    let buttons = content
        .buttons
        .iter()
        .enumerate()
        .map(|(i, (b, _))| (*b, Rectangle::new((x + w - PAD - (n - i as i32) * BUTTON.0 - (n - 1 - i as i32) * GAP, row).into(), BUTTON.into())))
        .collect();
    let keys_at = Point::from((x + w - PAD - figure.0, text_at.y));
    Card { rect, text_at, how_at, inner, keys_at, buttons }
}

impl Tour {
    pub fn is_on(&self) -> bool {
        self.walk.is_some()
    }

    fn here_is_mine(&self, output: &Output) -> bool {
        self.output.as_ref() == Some(output) && self.content.is_some()
    }

    pub fn claims(&self, here: &Here, event: TouchEvent) -> bool {
        match event {
            TouchEvent::Down { x, y, .. } => self.hold.is_none() && self.here_is_mine(&here.output) && self.drawn.is_some_and(|r| r.to_f64().contains(here.at(x, y))),
            TouchEvent::Motion { slot, .. } | TouchEvent::Up { slot } => self.hold.is_some_and(|(s, _)| s == slot),
            TouchEvent::Cancel => self.hold.is_some(),
            TouchEvent::Frame => false,
        }
    }

    pub fn touch(&mut self, cx: &mut Cx, paint: &mut crate::text::Paint, event: TouchEvent) {
        let Some(content) = self.content.clone() else { return };
        let card = card(&content, cx, paint);
        let on = |x: f64, y: f64| card.buttons.iter().find(|(_, r)| r.to_f64().contains(cx.at(x, y))).map(|(b, _)| *b);
        match event {
            TouchEvent::Down { slot, x, y } => self.hold = Some((slot, on(x, y))),
            TouchEvent::Motion { x, y, .. } => {
                if let Some((_, held)) = &mut self.hold
                    && *held != on(x, y)
                {
                    *held = None;
                }
            }
            TouchEvent::Up { .. } => {
                if let Some((_, Some(button))) = self.hold.take() {
                    cx.fx.push(crate::surfaces::Fx::Cue(crate::feedback::Cue::Tap));
                    self.pressed = Some(button);
                    cx.redraw();
                }
            }
            TouchEvent::Cancel => self.hold = None,
            TouchEvent::Frame => {}
        }
    }

    /// Whether `at` (in the space) is on the card.
    pub fn at(&self, at: Point<f64, Logical>) -> bool {
        self.content.is_some() && self.drawn.is_some_and(|r| r.to_f64().contains(at))
    }

    pub fn render<R>(&mut self, cx: &Cx, draw: &mut Draw<R>) -> Vec<ShellElement<R>>
    where
        R: Renderer + ImportAll + ImportMem,
        R::TextureId: Clone + Send + 'static,
    {
        if !self.here_is_mine(&cx.output) {
            return Vec::new();
        }
        let Some(content) = &self.content else { return Vec::new() };
        let Draw { renderer, paint, scale, .. } = draw;
        let (renderer, scale) = (&mut **renderer, *scale);
        let card = card(content, cx, paint);
        self.drawn = Some(card.rect);
        let inner = card.inner;
        let mut elements = Vec::new();
        if let Some((caps, _)) = &content.keys {
            for cap in caps {
                let rect = Rectangle::new(card.keys_at + Point::from(cap.at), cap.size.into());
                let ink = if cap.lit { pal().white } else { pal().dim };
                let label = paint.label(&cap.label, FONT_SMALL, ink, scale);
                elements.extend(label.shell(renderer, rect.loc + Point::from((6, 4)), scale, 1.0));
                if let Some(dir) = cap.arrow {
                    let arrow = paint.figure(0x6172_726f_7700 + dir as u64 * 2 + cap.lit as u64, scale, || Label::from_svg(&arrow_svg(dir, ink), (ARROW, ARROW).into(), scale));
                    elements.extend(arrow.shell(renderer, rect.loc + Point::from((rect.size.w - ARROW - 5, rect.size.h - ARROW - 5)), scale, 1.0));
                }
                elements.extend(paint.rounded(rect.size, 6, if cap.lit { pal().accent } else { pal().raised }, scale).shell(renderer, rect.loc, scale, 1.0));
            }
        }
        for ((_, label), (_, rect)) in content.buttons.iter().zip(&card.buttons) {
            let text = paint.label(label, FONT_SMALL, pal().white, scale);
            elements.extend(text.shell(renderer, text.centered_in(*rect), scale, 1.0));
            elements.extend(paint.rounded(rect.size, rect.size.h / 2, pal().raised, scale).shell(renderer, rect.loc, scale, 1.0));
        }
        if !content.how.is_empty() {
            let how = paint.block(&content.how, FONT_SMALL, pal().accent, scale, block(inner, 2));
            elements.extend(how.shell(renderer, card.how_at, scale, 1.0));
        }
        let text = paint.block(&content.text, FONT, pal().white, scale, block(inner, 5));
        elements.extend(text.shell(renderer, card.text_at, scale, 1.0));
        let (at, of) = content.dots;
        let dots: String = (0..of).map(|i| if i < at || (content.passed && i == at) { '●' } else { '○' }).collect();
        let title = format!("{}  {dots}", content.title);
        let title = paint.label(&title, FONT_SMALL, pal().faint, scale);
        elements.extend(title.shell(renderer, card.rect.loc + Point::from((PAD, PAD)), scale, 1.0));
        if content.passed
            && let Some((_, first)) = card.buttons.first()
        {
            let at = Point::from((card.rect.loc.x + PAD, first.loc.y + (first.size.h - CHECK) / 2));
            let check = paint.figure(0x7075_7273_6564, scale, || Label::from_svg(CHECK_SVG, (CHECK, CHECK).into(), scale));
            elements.extend(check.shell(renderer, at, scale, 1.0));
        }
        let [r, g, b, _] = pal().card_bg;
        elements.extend(paint.rounded(card.rect.size, RADIUS_LARGE, [r, g, b, 255], scale).shell(renderer, card.rect.loc, scale, 1.0));
        elements
    }
}

impl Subline {
    /// The shell as the tour reads it.
    pub fn tour_facts(&mut self) -> Facts {
        let recorder = self.screencast.available();
        let layout = self.layout();
        let active = layout.active_window();
        let workspaces = layout.workspaces();
        let at = layout.active_workspace();
        let ws = workspaces.get(at);
        let panel = &self.desk().shell.panel;
        let panel_open = [PanelKind::ControlCenter, PanelKind::Notifications, PanelKind::Clipboard].into_iter().find(|k| panel.is_open(*k));
        Facts {
            view: match self.desk().shell.view {
                View::Ribbon => "ribbon",
                View::Home => "home",
                View::Overview => "overview",
            }
            .into(),
            whole: self.desk().shell.whole,
            panel: panel_open.map(|k| match k {
                PanelKind::ControlCenter => "control-center".to_owned(),
                PanelKind::Notifications => "notifications".to_owned(),
                PanelKind::Clipboard => "clipboard".to_owned(),
            }),
            detail: panel.cc.detail_shown().is_some(),
            osk: self.osk.is_up(),
            hangul: self.osk_hangul(),
            capture: self.capture_mode.is_open(),
            picker: self.picker.is_open(),
            windows: self.space.elements().count(),
            focused: active.map(window_id),
            workspace: (self.grid_at_hand(), at),
            place: active.and_then(|w| workspaces.iter().position(|ws| ws.columns().iter().any(|c| &c.window == w))).map(|i| (self.grid_at_hand(), i)),
            width: ws.and_then(|ws| ws.columns().get(ws.active_column())).map(|c| format!("{:?}", c.width)),
            maximized: ws.is_some_and(|ws| ws.maximized()),
            grid: self.settings.choice("workspaces.mode") == "grid",
            touch: !self.touch_displays().is_empty(),
            keyboard: true,
            displays: self.displays.list.len(),
            recorder,
        }
    }

    /// The tour from `chapter`, or from the first chapter not done, on the display at hand.
    pub fn tour_start(&mut self, chapter: Option<usize>) {
        let chapter = chapter.unwrap_or_else(|| Progress::load(&Progress::path()).unwrap_or_default().next_chapter());
        self.tour_start_at(chapter, 0);
    }

    /// The tour at step `step` of `chapter`, to look at one step alone or go on from it.
    pub fn tour_start_at(&mut self, chapter: usize, step: usize) {
        let Some(output) = self.current_output().or(self.main_output()).cloned() else { return };
        tracing::info!(chapter = chapters()[chapter].id, "tour");
        // Taken now, the first login's offer has nothing more to offer.
        self.notes_withdraw_asking(&subline_tutorial::words().offer);
        let facts = self.tour_facts();
        self.tour.walk = Some(Walk::start_at(chapter, step, &facts, std::time::Instant::now()));
        self.tour.output = Some(output);
        self.tour.hold = None;
        self.tour.ended = None;
        self.tour_tick(std::time::Instant::now());
        self.request_redraw();
    }

    pub fn tour_stop(&mut self) {
        self.tour = Tour::default();
        self.request_redraw();
    }

    /// The action: up, or away again.
    pub fn tour_toggle(&mut self) {
        if self.tour.is_on() { self.tour_stop() } else { self.tour_start(None) }
    }

    /// Past the step at hand, as "Next" or "Skip".
    pub fn tour_next(&mut self) {
        let facts = self.tour_facts();
        if let Some(walk) = &mut self.tour.walk {
            walk.next(&facts, std::time::Instant::now());
        }
        self.tour_tick(std::time::Instant::now());
        self.request_redraw();
    }

    /// The first login (no progress file yet) is offered the tour once, in a notification.
    pub fn tour_offer(&mut self) {
        let path = Progress::path();
        if !self.settings.flag("tutorial.offer") || Progress::load(&path).is_some() {
            return;
        }
        if let Err(err) = (Progress { offered: true, ..Progress::default() }).save(&path) {
            tracing::warn!(%err, "tour progress");
        }
        let words = subline_tutorial::words();
        self.notes_post_asking(&words.offer_app, &words.offer, &words.offer_body, vec![("start".into(), words.offer_start)], |s, _| s.tour_start(None));
    }

    /// Once a frame while a tour is under way: the step is judged, a press done, the card's
    /// words worked out again.
    pub fn tour_tick(&mut self, now: std::time::Instant) {
        if self.tour.walk.is_none() {
            return;
        }
        if let Some(button) = self.tour.pressed.take() {
            match button {
                Button::Next | Button::Skip => {
                    let facts = self.tour_facts();
                    if let Some(walk) = &mut self.tour.walk {
                        walk.next(&facts, now);
                    }
                }
                Button::Contents => {
                    self.tour_stop();
                    return self.open_settings(Some("tour"));
                }
                Button::Close => return self.tour_stop(),
            }
        }
        if self.tour.output.as_ref().is_none_or(|o| self.displays.index(o).is_none()) {
            self.tour.output = self.current_output().or(self.main_output()).cloned();
        }
        let facts = self.tour_facts();
        let Some(walk) = &mut self.tour.walk else { return };
        let before = walk.stage.clone();
        if walk.tick(&facts, now) && matches!(walk.stage, Stage::Passed(..)) {
            self.cue(crate::feedback::Cue::Tap);
        }
        let Some(walk) = &self.tour.walk else { return };
        if walk.stage == Stage::End && self.tour.ended != Some(walk.chapter) {
            self.tour.ended = Some(walk.chapter);
            let path = Progress::path();
            let mut progress = Progress::load(&path).unwrap_or_default();
            progress.offered = true;
            progress.mark(&walk.chapter().id);
            if let Err(err) = progress.save(&path) {
                tracing::warn!(%err, "tour progress");
            }
            // On to the next chapter without asking; the last one ends on its card.
            let next = walk.chapter + 1;
            if next < chapters().len() {
                return self.tour_start_at(next, 0);
            }
        }
        let Some(walk) = &self.tour.walk else { return };
        if before != walk.stage {
            tracing::debug!(stage = ?walk.stage, "tour");
        }
        let words = subline_tutorial::words();
        let last = walk.chapter + 1 >= chapters().len();
        let content = match walk.step() {
            Some((_, step)) => {
                let bindings: Vec<(String, String)> = self.keys.bindings.iter().map(|b| (b.combo.clone(), b.action.clone())).collect();
                let how = match &step.action {
                    Some(action) => {
                        let main = match self.keys.mod_key {
                            crate::action::ModKey::Super => "Super",
                            crate::action::ModKey::Alt => "Alt",
                        };
                        let ways = subline_tutorial::how(action, &bindings, main, &self.settings);
                        if ways.is_empty() { words.unbound.clone() } else { ways.join(" · ") }
                    }
                    None => String::new(),
                };
                let go = if step.read { (Button::Next, words.next.clone()) } else { (Button::Skip, words.skip.clone()) };
                let buttons = vec![(Button::Contents, words.contents.clone()), (Button::Close, words.close.clone()), go];
                let keys = step.keys.then(|| subline_tutorial::keys(&bindings, step.action.as_deref())).flatten();
                Content { title: walk.chapter().title().to_owned(), dots: walk.dots(&facts), text: step.text().to_owned(), how, buttons, passed: matches!(walk.stage, Stage::Passed(..)), keys }
            }
            None => {
                let text = if last { words.all_done.clone() } else { words.chapter_done.clone() };
                let buttons = vec![(Button::Contents, words.contents.clone()), (Button::Close, words.close.clone())];
                Content { title: walk.chapter().title().to_owned(), dots: walk.dots(&facts), text, how: String::new(), buttons, passed: false, keys: None }
            }
        };
        if self.tour.content.as_ref() != Some(&content) {
            self.tour.content = Some(content);
            if let Some(output) = self.tour.output.clone() {
                self.queue_redraw(&output);
            }
        }
    }

    /// A step done shows so a moment, and a new one cannot be done for a moment: frames go on
    /// until the next, and until a step already done when it came is judged.
    pub fn tour_animating(&self) -> bool {
        self.tour.walk.as_ref().is_some_and(|w| match &w.stage {
            Stage::Passed(..) => true,
            Stage::Step(_, _, since) => since.elapsed() < subline_tutorial::SHOWN + std::time::Duration::from_millis(50),
            Stage::End => false,
        })
    }

    pub fn tour_state(&mut self) -> Option<TutorialState> {
        let walk = self.tour.walk.as_ref()?;
        let content = self.tour.content.clone()?;
        let output = self.tour.output.clone()?;
        let here = self.displays.index(&output).and_then(|i| self.here(i))?;
        let card = card(&content, &here, &mut self.paint);
        let corner = here.viewport.loc;
        let local = |r: Rectangle<i32, Logical>| [r.loc.x - corner.x, r.loc.y - corner.y, r.size.w, r.size.h];
        Some(TutorialState {
            chapter: walk.chapter().id.clone(),
            step: walk.step().map(|(_, s)| s.id.clone()),
            passed: content.passed,
            dots: [content.dots.0, content.dots.1],
            text: content.text,
            how: content.how,
            rect: local(card.rect),
            buttons: card.buttons.into_iter().map(|(b, r)| CaptureButton { name: b.name().into(), rect: local(r) }).collect(),
        })
    }
}
