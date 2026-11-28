//! The tour's card (docs/design/tutorial.md): one card over the windows of the display it was
//! started on, at the bottom of its work area, telling the step at hand, how its action is done
//! as the person's settings bind it, and the direction keys where the step moves. The steps,
//! their judging and the progress are `subline-tutorial`'s; this reads the shell into its facts
//! once a frame while a tour is under way.

use smithay::{
    output::Output,
    utils::{Logical, Point, Rectangle},
};
use subline_gesture::TouchEvent;
use subline_ipc::{ButtonRect, TutorialState, View};
use subline_tutorial::{Facts, Progress, Stage, Walk, chapters};

use crate::theme::{SPACE_L, SPACE_M, SPACE_S};
use crate::{
    look::pal,
    panel::PanelKind,
    render::ShellElement,
    state::{Subline, window_id},
    surfaces::{Cx, Draw, Here},
    text::{Block, Label},
    theme::{FONT, FONT_SMALL, RADIUS_LARGE},
};

const WIDTH: i32 = 640;
const BUTTON: (i32, i32) = (96, 36);
/// The lit button with its key beside its word.
const MAIN_W: i32 = 156;
/// What presses the right-hand button from the keyboard while the card is up, drawn on it as
/// small keycaps after its word.
const MAIN_KEYS: [&str; 2] = ["Alt", "Enter"];
const KEY_FONT: f32 = 10.5;
const KEY_H: i32 = 18;
const CLOSE: i32 = 30;
const ARROW: i32 = 14;
const DOT: i32 = 8;
/// The words' narrowest; on a display too narrow for them beside it, the figure is left out.
const MIN_WORDS: i32 = 240;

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
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14"><g transform="rotate({turn} 7 7)" fill="none" stroke="rgb({r},{g},{b})" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M7 12.4V2M3 6 7 2l4 4"/></g></svg>"#
    )
}

/// A step done: a green circled check after the contents button.
const CHECK: i32 = 28;
const CHECK_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="28" height="28"><circle cx="14" cy="14" r="13" fill="rgb(46,160,67)"/><path d="M8 14.5l4 4 8-9" fill="none" stroke="white" stroke-width="2.6" stroke-linecap="round" stroke-linejoin="round"/></svg>"#;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Button {
    /// The ✕ at the top right.
    Close,
    /// The settings app's Tour page: the chapters and their steps. Bottom left.
    Contents,
    /// The step before, across chapters. Bottom right, with the next.
    Back,
    /// On from a read step: it waits for this, so it is lit.
    Next,
    /// Past a step to do.
    Skip,
    /// Past the last step: the tour ends. Lit, where Next was.
    Done,
}

/// A finger on the card: the button it landed on, and whether it is over that button now. It
/// presses the button only lifted over it, as the colour picker's and capture's buttons do.
#[derive(Debug, Clone, Copy)]
struct Hold {
    button: Option<Button>,
    inside: bool,
}

impl Button {
    fn name(self) -> &'static str {
        match self {
            Button::Close => "close",
            Button::Contents => "contents",
            Button::Back => "back",
            Button::Next => "next",
            Button::Skip => "skip",
            Button::Done => "done",
        }
    }
}

/// What the card says, worked out at the frame's tick.
#[derive(Debug, Clone, PartialEq)]
struct Content {
    title: String,
    /// The chapter's steps: done, and the one shown.
    dots: Vec<(bool, bool)>,
    text: String,
    how: String,
    buttons: Vec<(Button, String)>,
    passed: bool,
    /// The picture beside the words, and its size.
    figure: Option<(Picture, (i32, i32))>,
    /// Alt+Enter presses the right-hand button (not when Alt is the Mod key).
    main_key: bool,
}

#[derive(Debug, Clone, PartialEq)]
enum Picture {
    Keys(Vec<subline_tutorial::Cap>),
    /// The space's or the grids' shapes, their labels, and the caption under them.
    Space(
        Vec<subline_tutorial::Shape>,
        subline_tutorial::Labels,
        String,
    ),
}

#[derive(Default)]
pub struct Tour {
    walk: Option<Walk>,
    progress: Progress,
    output: Option<Output>,
    content: Option<Content>,
    /// A finger on a button.
    hold: Option<(u32, Hold)>,
    /// Pressed, for the tick to do.
    pressed: Option<Button>,
    /// Where the card was last drawn, in the space.
    drawn: Option<Rectangle<i32, Logical>>,
    /// Out of the way while capture mode or the colour picker holds the screen.
    hidden: bool,
    /// What the content was last worked out from: the same again needs no new words.
    made_from: Option<(Walk, Facts, Option<Output>, usize, u64, bool)>,
}

/// Where the card and its buttons lie.
struct Card {
    rect: Rectangle<i32, Logical>,
    text_at: Point<i32, Logical>,
    how_at: Point<i32, Logical>,
    /// The words' width, less the figure's.
    inner: i32,
    /// The figure fits beside the words.
    keys: bool,
    keys_at: Point<i32, Logical>,
    caption_at: Point<i32, Logical>,
    check_at: Point<i32, Logical>,
    buttons: Vec<(Button, Rectangle<i32, Logical>)>,
}

fn block(width: i32, lines: usize) -> Block {
    Block {
        width,
        lines,
        bold: false,
    }
}

fn card(content: &Content, here: &Here, paint: &mut crate::text::Paint) -> Card {
    let area = here.work_area();
    let w = WIDTH
        .min(area.size.w - 2 * SPACE_M)
        .max(2 * SPACE_L + BUTTON.0 * 2 + MAIN_W);
    let picture = content.figure.as_ref().map_or((0, 0), |(_, size)| *size);
    let keys = picture.0 > 0 && w - 2 * SPACE_L - picture.0 - SPACE_L >= MIN_WORDS;
    let caption = match &content.figure {
        Some((Picture::Space(_, _, caption), (cw, _))) if keys => {
            paint
                .measure(caption, FONT_SMALL, block(*cw, CAPTION_LINES))
                .h
        }
        _ => 0,
    };
    let figure = if keys {
        (
            picture.0,
            picture.1 + if caption > 0 { SPACE_S + caption } else { 0 },
        )
    } else {
        (0, 0)
    };
    let inner = w - 2 * SPACE_L - if keys { figure.0 + SPACE_L } else { 0 };
    let title_h = CLOSE;
    let text = paint.measure(&content.text, FONT, block(inner, 8));
    let how = if content.how.is_empty() {
        (0, 0).into()
    } else {
        paint.measure(&content.how, FONT_SMALL, block(inner, HOW_LINES))
    };
    let words = text.h + if how.h > 0 { SPACE_S + how.h } else { 0 };
    let h = SPACE_L + title_h + SPACE_S + words.max(figure.1) + SPACE_L + BUTTON.1 + SPACE_L;
    let x = area.loc.x + (area.size.w - w) / 2;
    let y = area.loc.y + area.size.h - SPACE_M - h;
    let rect = Rectangle::new((x, y).into(), (w, h).into());
    let text_at = Point::from((x + SPACE_L, y + SPACE_L + title_h + SPACE_S));
    let how_at = Point::from((x + SPACE_L, text_at.y + text.h + SPACE_S));
    let row = y + h - SPACE_L - BUTTON.1;
    let right: Vec<Button> = content
        .buttons
        .iter()
        .map(|(b, _)| *b)
        .filter(|b| matches!(b, Button::Back | Button::Next | Button::Skip | Button::Done))
        .collect();
    let n = right.len() as i32;
    let mut buttons = Vec::new();
    for (b, _) in &content.buttons {
        let r = match b {
            Button::Close => Rectangle::new(
                (x + w - SPACE_L - CLOSE + 6, y + SPACE_L - 6).into(),
                (CLOSE, CLOSE).into(),
            ),
            Button::Contents => Rectangle::new((x + SPACE_L, row).into(), BUTTON.into()),
            _ => {
                let main = if content.main_key { MAIN_W } else { BUTTON.0 };
                let i = right.iter().position(|r| r == b).unwrap_or(0) as i32;
                let (bx, bw) = if i == n - 1 {
                    (x + w - SPACE_L - main, main)
                } else {
                    (
                        x + w - SPACE_L - main - (n - 1 - i) * (BUTTON.0 + SPACE_S),
                        BUTTON.0,
                    )
                };
                Rectangle::new((bx, row).into(), (bw, BUTTON.1).into())
            }
        };
        buttons.push((*b, r));
    }
    let keys_at = Point::from((x + w - SPACE_L - figure.0, text_at.y));
    let caption_at = Point::from((keys_at.x, keys_at.y + picture.1 + SPACE_S));
    let check_at = Point::from((
        x + SPACE_L + BUTTON.0 + SPACE_S + 4,
        row + (BUTTON.1 - CHECK) / 2,
    ));
    Card {
        rect,
        text_at,
        how_at,
        inner,
        keys,
        keys_at,
        caption_at,
        check_at,
        buttons,
    }
}

/// The space's caption's lines at most.
const CAPTION_LINES: usize = 3;

/// The "how" line's lines at most: a step teaching several actions names each.
const HOW_LINES: usize = 3;

impl Tour {
    pub fn is_on(&self) -> bool {
        self.walk.is_some()
    }

    /// The right-hand button (next, skip or done), for Alt+Enter, while the card is up.
    pub fn main_button(&self) -> Option<Button> {
        let content = self
            .content
            .as_ref()
            .filter(|c| !self.hidden && c.main_key)?;
        content
            .buttons
            .iter()
            .map(|(b, _)| *b)
            .rfind(|b| matches!(b, Button::Next | Button::Skip | Button::Done))
    }

    pub fn press(&mut self, button: Button) {
        self.pressed = Some(button);
    }

    fn here_is_mine(&self, output: &Output) -> bool {
        !self.hidden && self.output.as_ref() == Some(output) && self.content.is_some()
    }

    pub fn claims(&self, here: &Here, event: TouchEvent) -> bool {
        match event {
            TouchEvent::Down { x, y, .. } => {
                self.hold.is_none()
                    && self.here_is_mine(&here.output)
                    && self
                        .drawn
                        .is_some_and(|r| r.to_f64().contains(here.at(x, y)))
            }
            TouchEvent::Motion { slot, .. } | TouchEvent::Up { slot } => {
                self.hold.is_some_and(|(s, _)| s == slot)
            }
            TouchEvent::Cancel => self.hold.is_some(),
            TouchEvent::Frame => false,
        }
    }

    pub fn touch(&mut self, cx: &mut Cx, paint: &mut crate::text::Paint, event: TouchEvent) {
        let Some(content) = self.content.clone() else {
            return;
        };
        let card = card(&content, cx, paint);
        let on = |x: f64, y: f64| {
            card.buttons
                .iter()
                .find(|(_, r)| r.to_f64().contains(cx.at(x, y)))
                .map(|(b, _)| *b)
        };
        match event {
            TouchEvent::Down { slot, x, y } => {
                self.hold = Some((
                    slot,
                    Hold {
                        button: on(x, y),
                        inside: true,
                    },
                ))
            }
            TouchEvent::Motion { x, y, .. } => {
                if let Some((_, hold)) = &mut self.hold {
                    hold.inside = hold.button.is_some() && hold.button == on(x, y);
                }
            }
            TouchEvent::Up { .. } => {
                if let Some((
                    _,
                    Hold {
                        button: Some(button),
                        inside: true,
                    },
                )) = self.hold.take()
                {
                    cx.fx
                        .push(crate::surfaces::Fx::Cue(crate::feedback::Cue::Tap));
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
        !self.hidden
            && self.content.is_some()
            && self.drawn.is_some_and(|r| r.to_f64().contains(at))
    }

    pub fn render<R>(&mut self, cx: &Cx, draw: &mut Draw<R>) -> Vec<ShellElement<R>>
    where
        R: crate::bake::Bake,
    {
        if !self.here_is_mine(&cx.output) {
            return Vec::new();
        }
        let Some(content) = &self.content else {
            return Vec::new();
        };
        let Draw {
            renderer,
            paint,
            scale,
            ..
        } = draw;
        let (renderer, scale) = (&mut **renderer, *scale);
        let card = card(content, cx, paint);
        self.drawn = Some(card.rect);
        let inner = card.inner;
        let mut elements = Vec::new();
        if let Some((Picture::Space(shapes, labels, caption), (w, _))) =
            content.figure.as_ref().filter(|_| card.keys)
        {
            let words = paint.block(
                caption,
                FONT_SMALL,
                pal().dim,
                scale,
                block(*w, CAPTION_LINES),
            );
            elements.extend(words.shell(renderer, card.caption_at, scale, 1.0));
            for (at, text) in labels {
                let label = paint.label(text, KEY_FONT, pal().dim, scale);
                elements.extend(label.shell(renderer, card.keys_at + Point::from(*at), scale, 1.0));
            }
            // From the front: the frame over the tiles over the cells.
            for shape in shapes.iter().rev() {
                let at = card.keys_at + Point::from(shape.at);
                let (w, h) = shape.size;
                match shape.kind {
                    subline_tutorial::ShapeKind::Frame => {
                        elements.extend(
                            paint
                                .ring((w, h).into(), 4, 2, pal().white, scale)
                                .shell(renderer, at, scale, 1.0),
                        );
                    }
                    kind => {
                        let (fill, most) = match kind {
                            subline_tutorial::ShapeKind::Tile => (pal().accent, 3),
                            subline_tutorial::ShapeKind::Here => (pal().dim, 5),
                            _ => (pal().raised, 5),
                        };
                        // Small ones (the grids' cells) stay squares, not ovals.
                        let radius = (w.min(h) / 4).clamp(1, most);
                        elements.extend(
                            paint
                                .rounded((w, h).into(), radius, fill, scale)
                                .shell(renderer, at, scale, 1.0),
                        );
                    }
                }
            }
        }
        if let Some((Picture::Keys(caps), _)) = content.figure.as_ref().filter(|_| card.keys) {
            for cap in caps {
                let rect = Rectangle::new(card.keys_at + Point::from(cap.at), cap.size.into());
                let ink = if cap.lit { pal().white } else { pal().dim };
                let label = paint.label(&cap.label, FONT, ink, scale);
                elements.extend(label.shell(renderer, rect.loc + Point::from((7, 5)), scale, 1.0));
                if let Some(dir) = cap.arrow {
                    let arrow = paint.figure(
                        0x6172_726f_7710 + dir as u64 * 2 + cap.lit as u64,
                        scale,
                        || Label::from_svg(&arrow_svg(dir, ink), (ARROW, ARROW).into(), scale),
                    );
                    elements.extend(arrow.shell(
                        renderer,
                        rect.loc + Point::from((rect.size.w - ARROW - 6, rect.size.h - ARROW - 6)),
                        scale,
                        1.0,
                    ));
                }
                elements.extend(
                    paint
                        .rounded(
                            rect.size,
                            7,
                            if cap.lit { pal().accent } else { pal().raised },
                            scale,
                        )
                        .shell(renderer, rect.loc, scale, 1.0),
                );
            }
        }
        for ((button, label), (_, rect)) in content.buttons.iter().zip(&card.buttons) {
            let (font, back) = match button {
                Button::Close => (FONT, pal().raised),
                Button::Next | Button::Done => (FONT_SMALL, pal().accent),
                _ => (FONT_SMALL, pal().raised),
            };
            let main =
                content.main_key && matches!(button, Button::Next | Button::Skip | Button::Done);
            if main {
                // The word, then its keys as small caps a shade under the button.
                let lit = *button != Button::Skip;
                let (cap_back, cap_ink) = if lit {
                    ([0, 0, 0, 70], [225, 236, 255, 255])
                } else {
                    ([22, 22, 22, 22], pal().dim)
                };
                let caps: Vec<_> = MAIN_KEYS
                    .iter()
                    .map(|k| paint.label(k, KEY_FONT, cap_ink, scale).size)
                    .collect();
                let caps_w: i32 =
                    caps.iter().map(|s| s.w + 10).sum::<i32>() + 3 * (caps.len() as i32 - 1);
                let text = paint.label(label, font, pal().white, scale);
                let word_w = text.size.w;
                let total = word_w + 10 + caps_w;
                let mut cx = rect.loc.x + (rect.size.w - total) / 2;
                let ty = rect.loc.y + (rect.size.h - text.size.h) / 2;
                elements.extend(text.shell(renderer, Point::from((cx, ty)), scale, 1.0));
                cx += word_w + 10;
                let cy = rect.loc.y + (rect.size.h - KEY_H) / 2;
                for (k, size) in MAIN_KEYS.iter().zip(&caps) {
                    let cap = Rectangle::new((cx, cy).into(), (size.w + 10, KEY_H).into());
                    let key = paint.label(k, KEY_FONT, cap_ink, scale);
                    elements.extend(key.shell(renderer, key.centered_in(cap), scale, 1.0));
                    elements.extend(
                        paint
                            .rounded(cap.size, 4, cap_back, scale)
                            .shell(renderer, cap.loc, scale, 1.0),
                    );
                    cx += cap.size.w + 3;
                }
            } else {
                let text = paint.label(label, font, pal().white, scale);
                elements.extend(text.shell(renderer, text.centered_in(*rect), scale, 1.0));
            }
            elements.extend(
                paint
                    .rounded(rect.size, rect.size.h / 2, back, scale)
                    .shell(renderer, rect.loc, scale, 1.0),
            );
        }
        if content.passed {
            let check = paint.figure(0x7075_7273_6564, scale, || {
                Label::from_svg(CHECK_SVG, (CHECK, CHECK).into(), scale)
            });
            elements.extend(check.shell(renderer, card.check_at, scale, 1.0));
        }
        if !content.how.is_empty() {
            let how = paint.block(
                &content.how,
                FONT_SMALL,
                pal().accent,
                scale,
                block(inner, HOW_LINES),
            );
            elements.extend(how.shell(renderer, card.how_at, scale, 1.0));
        }
        let text = paint.block(&content.text, FONT, pal().white, scale, block(inner, 8));
        elements.extend(text.shell(renderer, card.text_at, scale, 1.0));
        let title = paint.label(&content.title, FONT_SMALL, pal().dim, scale);
        let title_y = card.rect.loc.y + SPACE_L + (CLOSE - title.size.h) / 2;
        let mut x = card.rect.loc.x + SPACE_L + title.size.w + SPACE_L;
        elements.extend(title.shell(
            renderer,
            Point::from((card.rect.loc.x + SPACE_L, title_y)),
            scale,
            1.0,
        ));
        let dot_y = card.rect.loc.y + SPACE_L + (CLOSE - DOT) / 2;
        for &(done, here) in &content.dots {
            let color = if here {
                pal().accent
            } else if done {
                pal().white
            } else {
                pal().faint
            };
            elements.extend(
                paint
                    .rounded((DOT, DOT).into(), DOT / 2, color, scale)
                    .shell(renderer, Point::from((x, dot_y)), scale, 1.0),
            );
            x += DOT + 5;
        }
        let [r, g, b, _] = pal().card_bg;
        elements.extend(
            paint
                .rounded(card.rect.size, RADIUS_LARGE, [r, g, b, 255], scale)
                .shell(renderer, card.rect.loc, scale, 1.0),
        );
        elements
    }
}

impl Subline {
    /// The shell as the tour reads it.
    pub fn tour_facts(&self) -> Facts {
        let layout = self.layout();
        let active = layout.active_window();
        let cells = layout.cells();
        let at = layout.current_cell();
        let ws = cells.get(at);
        let panel = &self.desk().shell.panel;
        let panel_open = [
            PanelKind::ControlCenter,
            PanelKind::Notifications,
            PanelKind::Clipboard,
        ]
        .into_iter()
        .find(|k| panel.is_open(*k));
        Facts {
            view: match self.desk().shell.view {
                View::Cell => "cell",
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
            panel_wide: panel.is_open(PanelKind::Notifications)
                && panel.widened(std::time::Instant::now()),
            detail: panel.cc.detail_shown().is_some(),
            osk: self.osk.is_up(),
            hangul: self.osk_hangul(),
            capture: self.capture_mode.is_open(),
            picker: self.picker.is_open(),
            windows: self.space.elements().count(),
            focused: active.map(window_id),
            display: self.current_index(),
            cell: (self.grid_at_hand(), at),
            default: at == self.start_cell(),
            homes: self
                .grids
                .numbers()
                .flat_map(|g| self.grids.get(g).windows().map(move |w| (window_id(w), g)))
                .collect(),
            arrangement: cells
                .iter()
                .enumerate()
                .flat_map(|(i, ws)| {
                    ws.windows()
                        .iter()
                        .enumerate()
                        .filter_map(move |(n, t)| Some((window_id(t.window()?), (i, n))))
                })
                .collect(),
            place: active
                .and_then(|w| {
                    cells
                        .iter()
                        .position(|ws| ws.windows().iter().any(|t| t.window() == Some(w)))
                })
                .map(|i| (self.grid_at_hand(), i)),
            width: ws
                .and_then(|ws| ws.tiles()?.share(ws.active_tile()))
                .map(|share| format!("{share:.3}")),
            maximized: ws.is_some_and(|ws| ws.maximized()),
        }
    }

    /// The grid at hand as the space's figure draws it.
    fn tour_space(&self) -> subline_tutorial::Space {
        let layout = self.layout();
        let at = layout.current_cell();
        let tiles = layout
            .cells()
            .get(at)
            .and_then(|ws| ws.tiles())
            .map_or_else(Vec::new, |tiles| {
                let (w, h) = (1600.0, 1000.0);
                tiles
                    .rects(subline_layout::bsp::Rect::new(0, 0, w as i32, h as i32))
                    .into_iter()
                    .map(|r| {
                        [
                            r.x as f64 / w,
                            r.y as f64 / h,
                            r.w as f64 / w,
                            r.h as f64 / h,
                        ]
                    })
                    .collect()
            });
        subline_tutorial::Space {
            grid: layout.grid(),
            at,
            tiles,
            zoom: (!self.settings.flag("overview.fit"))
                .then(|| self.settings.number("overview.zoom")),
        }
    }

    /// Each display's grids as the grids' figure draws them, the main display first.
    fn tour_shelves(&self) -> Vec<subline_tutorial::Shelf> {
        (0..self.displays.list.len())
            .map(|i| subline_tutorial::Shelf {
                name: self.displays.list[i].output.name(),
                grids: self
                    .grids
                    .numbers()
                    .filter(|&g| self.owner_of_grid(g) == Some(i))
                    .map(|g| {
                        let layout = self.grids.get(g);
                        subline_tutorial::GridBox {
                            number: g + 1,
                            shape: layout.grid(),
                            used: layout
                                .cells()
                                .iter()
                                .map(|ws| !ws.windows().is_empty())
                                .collect(),
                            shown: self.display_of_grid(g) == Some(i),
                        }
                    })
                    .collect(),
            })
            .collect()
    }

    /// The tour from the first step not done, on the display at hand.
    pub fn tour_start(&mut self) {
        let (chapter, step) = Progress::load(&Progress::path())
            .unwrap_or_default()
            .next_place();
        self.tour_start_at(chapter, step);
    }

    /// The tour at step `step` of `chapter`, to look at one step alone or go on from it.
    pub fn tour_start_at(&mut self, chapter: usize, step: usize) {
        let Some(output) = self.current_output().or(self.main_output()).cloned() else {
            return;
        };
        tracing::info!(chapter = chapters()[chapter].id, step, "tour");
        // Taken now, the first login's offer has nothing more to offer.
        self.notes_withdraw_asking(&subline_tutorial::words().offer);
        let facts = self.tour_facts();
        self.tour.walk = Some(Walk::start_at(
            chapter,
            step,
            &facts,
            std::time::Instant::now(),
        ));
        self.tour.progress = Progress::load(&Progress::path()).unwrap_or_default();
        self.tour.output = Some(output);
        self.tour.hold = None;
        self.tour.made_from = None;
        self.tour_tick(std::time::Instant::now());
        self.request_redraw();
    }

    /// Alt+Enter: the right-hand button, while the card is up on the display at hand, Alt is not
    /// the Mod key, and the keys are a window's that has not asked to keep the shell's shortcuts.
    pub fn tour_key(&mut self) -> bool {
        let Some(button) = self.tour.main_button() else {
            return false;
        };
        if self.modal().is_some() || self.tour.output.as_ref() != self.current_output() {
            return false;
        }
        match self.keyboard_owner() {
            crate::keyboard_focus::KeyboardOwner::Window(None) => {}
            crate::keyboard_focus::KeyboardOwner::Window(Some(s))
                if !self.shortcuts_inhibited(&s) => {}
            _ => return false,
        }
        self.tour.press(button);
        self.cue(crate::feedback::Cue::Tap);
        self.request_redraw();
        true
    }

    pub fn tour_stop(&mut self) {
        self.tour = Tour::default();
        self.request_redraw();
    }

    /// The action: up, or away again.
    pub fn tour_toggle(&mut self) {
        if self.tour.is_on() {
            self.tour_stop()
        } else {
            self.tour_start()
        }
    }

    /// Past the step at hand, as its right-hand button: "Next" on a read step, else "Skip".
    pub fn tour_next(&mut self) {
        let read = self
            .tour
            .walk
            .as_ref()
            .and_then(|w| w.step())
            .is_some_and(|s| s.read);
        self.tour.pressed = Some(if read { Button::Next } else { Button::Skip });
        self.tour_tick(std::time::Instant::now());
        self.request_redraw();
    }

    /// The first login (no progress file yet) is offered the tour once, in a notification.
    pub fn tour_offer(&mut self) {
        let path = Progress::path();
        if !self.settings.flag("tutorial.offer") || Progress::load(&path).is_some() {
            return;
        }
        if let Err(err) = (Progress {
            offered: true,
            ..Progress::default()
        })
        .save(&path)
        {
            tracing::warn!(%err, "tour progress");
        }
        let words = subline_tutorial::words();
        self.notes_post_asking(
            &words.offer_app,
            &words.offer,
            &words.offer_body,
            vec![("start".into(), words.offer_start)],
            |s, _| s.tour_start(),
        );
    }

    /// The step at hand kept as done.
    fn tour_mark(&mut self) {
        let Some(walk) = &self.tour.walk else { return };
        let Some(step) = walk.step() else { return };
        let progress = &mut self.tour.progress;
        progress.offered = true;
        progress.mark(&walk.chapter().id, &step.id);
        if let Err(err) = progress.save(&Progress::path()) {
            tracing::warn!(%err, "tour progress");
        }
    }

    /// Once a frame while a tour is under way: the step is judged, a press done, the card's
    /// words worked out again.
    pub fn tour_tick(&mut self, now: std::time::Instant) {
        if self.tour.walk.is_none() {
            return;
        }
        if let Some(button) = self.tour.pressed.take() {
            let facts = self.tour_facts();
            match button {
                Button::Next | Button::Skip => {
                    if button == Button::Next {
                        self.tour_mark();
                    }
                    if let Some(walk) = &mut self.tour.walk {
                        walk.next(&facts, now);
                    }
                }
                Button::Back => {
                    if let Some(walk) = &mut self.tour.walk {
                        walk.back(&facts, now);
                    }
                }
                Button::Contents => {
                    self.tour_stop();
                    return self.open_settings(Some("tour"));
                }
                Button::Close | Button::Done => return self.tour_stop(),
            }
        }
        let hidden = self.capture_mode.is_open() || self.picker.is_open();
        if hidden != self.tour.hidden {
            self.tour.hidden = hidden;
            self.tour.hold = None;
            self.request_redraw();
        }
        if self
            .tour
            .output
            .as_ref()
            .is_none_or(|o| self.displays.index(o).is_none())
        {
            self.tour.output = self.current_output().or(self.main_output()).cloned();
        }
        let facts = self.tour_facts();
        let Some(walk) = &mut self.tour.walk else {
            return;
        };
        if walk.tick(&facts, now)
            && let Stage::Passed(_, earned) = walk.stage
        {
            self.cue(crate::feedback::Cue::Tap);
            if earned {
                self.tour_mark();
            }
        }
        let space = self.tour_space();
        let touch = self
            .tour
            .output
            .as_ref()
            .and_then(|o| self.displays.index(o))
            .is_some_and(|i| self.touch_displays().contains(&i));
        let Some(walk) = &self.tour.walk else { return };
        let made_from = (
            walk.clone(),
            facts.clone(),
            self.tour.output.clone(),
            self.tour.progress.done.len(),
            self.settings_reads,
            touch,
        );
        if self.tour.made_from.as_ref() == Some(&made_from) {
            return;
        }
        let words = subline_tutorial::words();
        let back = walk
            .can_go_back()
            .then(|| (Button::Back, words.back.clone()));
        let dots = walk.dots(&self.tour.progress);
        let content = match walk.step() {
            Some(step) => {
                let bindings: Vec<(String, String)> = self
                    .input
                    .keys
                    .bindings
                    .iter()
                    .map(|b| (b.combo.clone(), b.action.clone()))
                    .collect();
                let main = match self.input.keys.mod_key {
                    subline_config::ModKey::Super => "Super",
                    subline_config::ModKey::Alt => "Alt",
                };
                let ways = subline_tutorial::ways(step, &bindings, main, &self.settings, touch);
                let how = match &step.action {
                    Some(_) if ways.is_empty() => words.unbound.clone(),
                    _ => ways.join(" · "),
                };
                let main_key = self.input.keys.mod_key != subline_config::ModKey::Alt;
                let go = if step.read {
                    (Button::Next, words.next.clone())
                } else {
                    (Button::Skip, words.skip.clone())
                };
                let buttons = [
                    Some((Button::Close, "✕".to_owned())),
                    Some((Button::Contents, words.contents.clone())),
                    back,
                    Some(go),
                ]
                .into_iter()
                .flatten()
                .collect();
                let figure = match step.figure {
                    Some(subline_tutorial::Figure::Keys) => {
                        subline_tutorial::keys(&bindings, step.action.as_deref(), main)
                            .map(|(caps, size)| (Picture::Keys(caps), size))
                    }
                    Some(
                        figure @ (subline_tutorial::Figure::Grids
                        | subline_tutorial::Figure::Displays),
                    ) => {
                        let (shapes, labels, size, caption) =
                            subline_tutorial::grids(&self.tour_shelves(), figure);
                        Some((Picture::Space(shapes, labels, caption), size))
                    }
                    Some(figure) => {
                        let (shapes, size, caption) = subline_tutorial::space(&space, figure);
                        Some((Picture::Space(shapes, Vec::new(), caption), size))
                    }
                    None => None,
                };
                Content {
                    title: walk.chapter().title().to_owned(),
                    dots,
                    text: step.text().to_owned(),
                    how,
                    buttons,
                    passed: matches!(walk.stage, Stage::Passed(..)),
                    figure,
                    main_key,
                }
            }
            None => {
                let main_key = self.input.keys.mod_key != subline_config::ModKey::Alt;
                let buttons = [
                    Some((Button::Close, "✕".to_owned())),
                    Some((Button::Contents, words.contents.clone())),
                    back,
                    Some((Button::Done, words.done.clone())),
                ]
                .into_iter()
                .flatten()
                .collect();
                Content {
                    title: walk.chapter().title().to_owned(),
                    dots,
                    text: words.all_done.clone(),
                    how: String::new(),
                    buttons,
                    passed: false,
                    figure: None,
                    main_key,
                }
            }
        };
        self.tour.made_from = Some(made_from);
        // Where it lies is known before it is drawn: a press may come first.
        self.tour.drawn = self
            .tour
            .output
            .clone()
            .and_then(|o| self.displays.index(&o))
            .and_then(|i| self.here(i))
            .map(|here| card(&content, &here, &mut self.paint).rect);
        if self.tour.content.as_ref() != Some(&content) {
            self.tour.content = Some(content);
            self.request_redraw();
        }
    }

    /// A step done shows so a moment, and a new one cannot be done for a moment: frames go on
    /// until the next, and until a step already done when it came is judged.
    pub fn tour_animating(&self) -> bool {
        self.tour.walk.as_ref().is_some_and(|w| match &w.stage {
            Stage::Passed(..) => true,
            Stage::Step(_, since) => {
                since.elapsed() < subline_tutorial::SHOWN + std::time::Duration::from_millis(50)
            }
            Stage::End => false,
        })
    }

    pub fn tour_state(&mut self) -> Option<TutorialState> {
        let facts = self.tour_facts();
        let walk = self.tour.walk.as_ref()?;
        let met = walk.met(&facts);
        let content = self.tour.content.clone()?;
        let bound = !content.how.is_empty() && content.how != subline_tutorial::words().unbound;
        let output = self.tour.output.clone()?;
        let here = self.displays.index(&output).and_then(|i| self.here(i))?;
        let card = card(&content, &here, &mut self.paint);
        let corner = here.viewport.loc;
        let local = |r: Rectangle<i32, Logical>| {
            [r.loc.x - corner.x, r.loc.y - corner.y, r.size.w, r.size.h]
        };
        Some(TutorialState {
            chapter: walk.chapter().id.clone(),
            step: walk.step().map(|s| s.id.clone()),
            passed: content.passed,
            hidden: self.tour.hidden,
            met,
            dots: [
                content.dots.iter().filter(|(done, _)| *done).count(),
                content.dots.len(),
            ],
            text: content.text,
            how: content.how,
            bound,
            rect: local(card.rect),
            buttons: card
                .buttons
                .into_iter()
                .map(|(b, r)| ButtonRect {
                    name: b.name().into(),
                    rect: local(r),
                })
                .collect(),
        })
    }
}
