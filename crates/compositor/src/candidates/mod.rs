//! Candidates to choose from: Hanja and special characters for what is typed, or what a
//! conversion engine offers. One model, shown as a list by the text cursor (`list`) or as a strip
//! over the on-screen keyboard's keys (`strip`). What choosing does to the text is the provider's.

mod list;
mod strip;

use std::time::Instant;

use smithay::utils::{Logical, Point, Rectangle};
use subline_gesture::TouchEvent;
use subline_ime::Item;
use subline_ipc::{CandidateRow, CandidatesHook, CandidatesState, CandidatesView};

use crate::{
    field::Purpose,
    protocols::input_method::TextCursor,
    state::Subline,
    surfaces::{Here, SurfaceId},
    text::{Face, Han},
    touch::TouchTrack,
};
pub use list::Shape;
use strip::Strip;

const TEXT: f32 = 22.0;
/// The most rows on a page: the keys that choose are nine digits, or A to J.
const MOST_ROWS: usize = 10;

/// One notch of the wheel.
const NOTCH: f64 = 15.0;
/// How many more are asked for at a time.
const MORE: usize = 27;

#[derive(Default)]
pub struct Candidates {
    open: Option<Open>,
    /// Counts the lists: a press on one does nothing to the next.
    generation: u64,
    held: Option<Held>,
    strip: Strip,
    /// Where the caret of the shell's own field was at the last tick.
    caret: Option<TextCursor>,
    /// A test has the strip's room kept.
    strip_kept: bool,
    /// The strip had its room when the keys were last laid out.
    strip_was: bool,
}

struct Open {
    provider: Provider,
    look: Look,
    items: Vec<Item>,
    focus: Option<usize>,
    /// The page with this one shows.
    at: usize,
    /// Rows on a page, where there is room for them.
    page: usize,
    more: bool,
    /// The next page was asked for, and is still to come.
    turning: bool,
    /// What the wheel or two fingers went since they last turned a page.
    wheeled: f64,
    /// How many there were when more were asked for.
    asked_at: Option<usize>,
    asked: Option<Asked>,
}

/// Whose they are.
pub enum Provider {
    Hanja(crate::hanja::Found),
    Engine,
}

/// How a provider's candidates are laid out.
#[derive(Debug, Clone, Copy)]
pub struct Look {
    /// One for rows with a note, more for a grid of characters.
    pub cols: usize,
    /// The label is the place on the page, not the item's own.
    pub numbered: bool,
    pub face: Face,
    pub notes: Face,
}

/// What the user did with an engine's candidates.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Asked {
    /// The one with this id.
    Pick(i32),
    /// At least so many, from the first.
    More(usize),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Hit {
    Item(usize),
    /// The foot's arrows: a page back or on.
    Page(isize),
}

/// The finger or the mouse on them.
struct Held {
    track: TouchTrack,
    generation: u64,
    hit: Option<Hit>,
    /// On the strip: its scroll when the finger landed, and whether it scrolls it.
    strip: Option<Drag>,
}

struct Drag {
    from: f64,
    scrolling: bool,
}

/// Whether `new` begins with all of `old`: an answer to a wish for more.
fn begins_with(new: &[Item], old: &[Item]) -> bool {
    let same = |(a, b): (&Item, &Item)| (a.id, &a.text, &a.note) == (b.id, &b.text, &b.note);
    new.len() >= old.len() && new.iter().zip(old).all(same)
}

impl Candidates {
    /// Shows `items` of `provider` anew, the page with `focus` first.
    pub fn open(&mut self, provider: Provider, look: Look, items: Vec<Item>, page: usize) {
        self.replace(Some(Open {
            provider,
            look,
            items,
            focus: Some(0),
            at: 0,
            page,
            more: false,
            turning: false,
            wheeled: 0.0,
            asked_at: None,
            asked: None,
        }));
    }

    fn replace(&mut self, open: Option<Open>) -> Option<Open> {
        self.generation += 1;
        std::mem::replace(&mut self.open, open)
    }

    /// An engine's, whole. More of the same leaves the page and the scroll where they are.
    fn give(&mut self, given: subline_ime::Candidates, face: Face) {
        let subline_ime::Candidates {
            items,
            focus,
            page,
            more,
        } = given;
        let focus = focus.filter(|f| *f < items.len());
        let old = self
            .open
            .as_mut()
            .filter(|o| matches!(o.provider, Provider::Engine) && o.look.face == face);
        let grown = old.filter(|o| begins_with(&items, &o.items));
        let same = grown.is_some();
        if let Some(open) = grown.filter(|o| o.focus == focus) {
            open.items = items;
            (open.more, open.asked) = (more, None);
            return;
        }
        if !same {
            self.strip.scroll = Default::default();
        }
        self.replace(Some(Open {
            provider: Provider::Engine,
            look: Look {
                cols: 1,
                numbered: false,
                face,
                notes: face,
            },
            items,
            focus,
            at: focus.unwrap_or(0),
            page: page.clamp(1, MOST_ROWS),
            more,
            turning: false,
            wheeled: 0.0,
            asked_at: None,
            asked: None,
        }));
    }

    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    /// Hanja are open, and which is chosen of how many.
    pub fn hanja(&self) -> Option<(usize, usize)> {
        let open = self.open.as_ref()?;
        match open.provider {
            Provider::Hanja(_) => Some((open.focus.unwrap_or(0), open.items.len())),
            Provider::Engine => None,
        }
    }

    pub fn hanja_close(&mut self) -> Option<crate::hanja::Found> {
        self.hanja()?;
        match self.replace(None)?.provider {
            Provider::Hanja(found) => Some(found),
            Provider::Engine => None,
        }
    }

    pub fn choose(&mut self, index: usize) {
        if let Some(open) = &mut self.open {
            (open.focus, open.at) = (Some(index), index);
        }
    }
}

impl Open {
    /// Pages on or back. An engine's focus stays: only its keys move it.
    fn turn(&mut self, shape: Shape, pages: isize) {
        let last = self.items.len() - 1;
        self.turning = pages > 0 && self.more && shape.page(self.at) == shape.page(last);
        self.at = shape.page_by(self.at, pages, last);
        match self.provider {
            Provider::Hanja(_) => self.focus = Some(self.at),
            Provider::Engine => {}
        }
    }

    /// The pages the wheel turns by `delta`: one a notch, however many events make it up.
    fn wheel(&mut self, delta: f64) -> isize {
        if delta * self.wheeled < 0.0 {
            self.wheeled = 0.0;
        }
        self.wheeled += delta;
        let pages = (self.wheeled / NOTCH).trunc();
        self.wheeled -= pages * NOTCH;
        pages as isize
    }

    /// The page wanted has come.
    fn turned(&mut self, shape: Shape) {
        let last = self.items.len() - 1;
        if self.turning && shape.page(self.at) < shape.page(last) {
            self.turning = false;
            self.at = shape.page_by(self.at, 1, last);
        }
    }

    /// Asks for more, once for as many as there are.
    fn wish(&mut self) -> Option<Asked> {
        let count = self.items.len();
        if !self.more || self.asked_at.replace(count) == Some(count) {
            return None;
        }
        Some(Asked::More(count + MORE))
    }
}

impl Subline {
    /// What an engine offers now, drawn in the shapes of `han`; none closes what it offered. What
    /// the user does with them goes to `candidates_asked`, never from in here.
    pub fn candidates_show(&mut self, given: Option<subline_ime::Candidates>, han: Han) {
        match given.filter(|g| !g.items.is_empty()) {
            Some(given) => self.candidates.give(given, Face::Han(han)),
            None if self.candidates.hanja().is_some() => return,
            None => {
                self.candidates.replace(None);
            }
        }
        self.candidates_caret();
        self.candidates_strip_lay();
        self.request_redraw();
    }

    /// Whoever's they are, they go: what they would be typed into did.
    pub fn candidates_drop(&mut self) {
        if self.candidates.replace(None).is_some() {
            self.request_redraw();
        }
    }

    /// The seam to the engine: what the user did with its candidates.
    fn candidates_asked(&mut self, asked: Asked) {
        if let Some(open) = &mut self.candidates.open {
            open.asked = Some(asked);
        }
        self.engine_asked(asked);
    }

    /// Whether the strip's room is kept over the keys: as long as the language now has an engine,
    /// candidates or not, so that an app is not resized at each word.
    pub fn candidates_strip_wanted(&self) -> bool {
        self.candidates.strip_kept || self.engine_converts()
    }

    /// The keys are laid out anew where the strip came or went.
    pub fn candidates_strip_settle(&mut self) {
        let wanted = self.candidates_strip_wanted();
        if std::mem::replace(&mut self.candidates.strip_was, wanted) != wanted {
            self.osk_rearranged();
        }
    }

    /// Headless only: candidates without an engine.
    pub fn candidates_hook(&mut self, hook: CandidatesHook) -> Result<(), String> {
        match hook {
            CandidatesHook::Strip(kept) => {
                self.candidates.strip_kept = kept;
                self.candidates_strip_settle();
            }
            CandidatesHook::Show { given, language } => {
                let han = Han::of(&language).ok_or("a language without Chinese characters")?;
                let given = serde_json::from_value(given).map_err(|e| e.to_string())?;
                self.candidates_show(given, han);
            }
        }
        Ok(())
    }

    fn candidates_view(&self) -> Option<CandidatesView> {
        match self.candidates.open.as_ref()?.provider {
            // Their meanings have no room on the strip.
            Provider::Hanja(_) => Some(CandidatesView::List),
            Provider::Engine if self.modal().is_some() => None,
            Provider::Engine if self.osk.is_up() && self.candidates_strip_wanted() => {
                Some(CandidatesView::Strip)
            }
            Provider::Engine => Some(CandidatesView::List),
        }
    }

    /// Whether `id` shows them now: the list of a field of the shell's lies over the panels, an
    /// app's under them, as the strip.
    fn candidates_on(&self, id: SurfaceId) -> bool {
        let field = self.field.is_some()
            && self.candidates.hanja().is_none()
            && self.candidates_view() == Some(CandidatesView::List);
        self.candidates.is_open() && field == (id == SurfaceId::FieldCandidates)
    }

    fn candidates_cursor(&self) -> Option<TextCursor> {
        if self.field.is_some() && self.candidates.hanja().is_none() {
            self.candidates.caret.clone()
        } else {
            self.text_cursor_place()
        }
    }

    /// Finds the caret of the shell's own field: it lies where that is drawn, which takes the
    /// tools it is drawn with.
    fn candidates_caret(&mut self) {
        self.candidates.caret = None;
        let engine = self.candidates_view() == Some(CandidatesView::List)
            && self.candidates.hanja().is_none();
        let purpose = self.field.as_ref().map(|f| f.purpose);
        let (true, Some(purpose), Some(here)) = (engine, purpose, self.here_at_hand()) else {
            return;
        };
        let at = match purpose {
            Purpose::Search => self.home_caret(),
            Purpose::Filter | Purpose::Symbols => self.panel_caret(&here, purpose),
            Purpose::WifiName => self.join_caret(&here),
            Purpose::Password | Purpose::WifiPassword => None,
        };
        let top = here.viewport.loc.y + here.insets.top;
        let mut bottom = here.viewport.loc.y + here.viewport.size.h;
        if here.osk
            && self.osk.is_up()
            && let Some(keys) = self.osk_top()
        {
            bottom = bottom.min(keys);
        }
        self.candidates.caret = at.map(|at| TextCursor {
            output: here.output,
            at,
            room: Rectangle::new(
                (here.viewport.loc.x, top).into(),
                (here.viewport.size.w, (bottom - top).max(0)).into(),
            ),
        });
    }

    /// They go where there is nothing left to choose for.
    pub fn candidates_tick(&mut self, now: Instant) {
        self.candidates_caret();
        let view = self.candidates_view();
        let nowhere = self.candidates.hanja().is_some() && self.candidates_placed().is_none();
        if self.candidates.is_open() && (!self.typing() || nowhere) {
            self.candidates.replace(None);
            self.request_redraw();
        }
        self.candidates_strip_lay();
        self.candidates.strip.tick(now);
        let near = view == Some(CandidatesView::Strip) && self.candidates.strip.near_end();
        let shape = self.candidates_shape();
        let Some(open) = &mut self.candidates.open else {
            return;
        };
        if let Some(shape) = shape {
            open.turned(shape);
        }
        if (near || open.turning)
            && let Some(asked) = open.wish()
        {
            self.candidates_asked(asked);
            // An engine has answered by now.
            let shape = self.candidates_shape();
            if let (Some(open), Some(shape)) = (&mut self.candidates.open, shape) {
                open.turned(shape);
            }
        }
    }

    pub fn candidates_animating(&self) -> bool {
        self.candidates.strip.scroll.slide.motion.is_moving()
    }

    fn candidates_hit(&self, here: &Here, pos: Point<f64, Logical>) -> Option<Hit> {
        match self.candidates_view()? {
            CandidatesView::List => self
                .candidates_placed()
                .filter(|p| p.output == here.output)
                .and_then(|p| p.hit(pos)),
            CandidatesView::Strip => self
                .candidates
                .strip
                .at(self.candidates_strip_rect()?, pos)
                .map(Hit::Item),
        }
    }

    pub fn candidates_covers(&self, here: &Here, id: SurfaceId, pos: Point<f64, Logical>) -> bool {
        self.candidates_on(id)
            && match self.candidates_view() {
                None => false,
                Some(CandidatesView::List) => self
                    .candidates_placed()
                    .is_some_and(|p| p.output == here.output && p.panel.to_f64().contains(pos)),
                Some(CandidatesView::Strip) => {
                    !self.osk.menu.is_open()
                        && self
                            .candidates_strip_rect()
                            .is_some_and(|r| r.to_f64().contains(pos))
                }
            }
    }

    pub fn candidates_claims(&self, here: &Here, id: SurfaceId, event: TouchEvent) -> bool {
        let held = self.candidates.held.as_ref();
        match event {
            TouchEvent::Down { x, y, .. } => self.candidates_covers(here, id, here.at(x, y)),
            TouchEvent::Motion { slot, .. } | TouchEvent::Up { slot } => {
                held.is_some_and(|h| h.track.slot == slot)
            }
            TouchEvent::Frame => false,
            TouchEvent::Cancel => held.is_some(),
        }
    }

    pub fn candidates_touch(&mut self, here: &Here, t_us: u64, event: TouchEvent) {
        let now = Instant::now();
        let config = self.recognizer.config.clone();
        match event {
            TouchEvent::Down { slot, x, y } => {
                let pos = here.at(x, y);
                let mut hit = self.candidates_hit(here, pos);
                let strip = (self.candidates_view() == Some(CandidatesView::Strip)).then(|| {
                    let (from, gliding) = self.candidates.strip.scroll.grab(now, here.mm(10.0));
                    hit = hit.filter(|_| !gliding);
                    Drag {
                        from,
                        scrolling: false,
                    }
                });
                self.candidates.held = Some(Held {
                    track: TouchTrack::new(slot, pos, config.velocity_window_us),
                    generation: self.candidates.generation,
                    hit,
                    strip,
                });
            }
            TouchEvent::Motion { x, y, .. } => {
                let pos = here.at(x, y);
                let over = self.candidates_hit(here, pos);
                let Candidates {
                    held,
                    strip,
                    generation,
                    ..
                } = &mut self.candidates;
                let Some(held) = held.as_mut().filter(|h| h.generation == *generation) else {
                    return;
                };
                held.track.last = pos;
                let past = held.track.past(here.mm(config.move_threshold_mm));
                match &mut held.strip {
                    // Off what it landed on, lifting there does nothing.
                    None => held.hit = held.hit.filter(|hit| Some(*hit) == over),
                    Some(drag) => {
                        let d = held.track.moved();
                        drag.scrolling |= past && d.x.abs() >= d.y.abs();
                        if past {
                            held.hit = None;
                        }
                        if drag.scrolling {
                            let raw = drag.from - d.x;
                            held.track.velocity.push(t_us, raw);
                            strip.scroll.drag(raw);
                        }
                    }
                }
            }
            TouchEvent::Up { .. } => {
                let Some(held) = self.candidates.held.take() else {
                    return;
                };
                let current = held.generation == self.candidates.generation;
                let scroll = &mut self.candidates.strip.scroll;
                match held.strip {
                    Some(Drag {
                        scrolling: true, ..
                    }) if current => scroll.release(held.track.velocity.velocity(), now, &config),
                    Some(_) => scroll.settle(now, config.spring_omega),
                    None => {}
                }
                match held.hit.filter(|_| current) {
                    Some(Hit::Item(index)) => self.candidates_pick(index),
                    Some(Hit::Page(pages)) => self.candidates_page(pages),
                    None => {}
                }
            }
            TouchEvent::Cancel => {
                self.candidates.held = None;
                let scroll = &mut self.candidates.strip.scroll;
                scroll.settle(now, config.spring_omega);
            }
            TouchEvent::Frame => return,
        }
        self.request_redraw();
    }

    /// What a finger is on, if lifting it there does something.
    fn candidates_pressed(&self) -> Option<Hit> {
        let held = self.candidates.held.as_ref()?;
        held.hit
            .filter(|_| held.generation == self.candidates.generation)
    }

    fn candidates_pick(&mut self, index: usize) {
        let Some(open) = &self.candidates.open else {
            return;
        };
        match open.provider {
            Provider::Hanja(_) => self.hanja_pick(index),
            Provider::Engine => {
                if let Some(id) = open.items.get(index).map(|item| item.id) {
                    self.candidates_asked(Asked::Pick(id));
                }
            }
        }
    }

    pub fn candidates_page(&mut self, pages: isize) {
        let shape = self.candidates_shape();
        if let (Some(shape), Some(open)) = (shape, &mut self.candidates.open) {
            open.turn(shape, pages);
            self.request_redraw();
        }
    }

    /// The wheel turns the list's pages, and scrolls the strip.
    pub fn candidates_wheel(&mut self, delta: Point<f64, Logical>) {
        match self.candidates_view() {
            Some(CandidatesView::List) => {
                let pages = self
                    .candidates
                    .open
                    .as_mut()
                    .map_or(0, |o| o.wheel(delta.y));
                if pages != 0 {
                    self.candidates_page(pages);
                }
            }
            Some(CandidatesView::Strip) if self.candidates.held.is_none() => {
                let omega = self.recognizer.config.spring_omega;
                let by = delta.x + delta.y;
                self.candidates
                    .strip
                    .scroll
                    .wheel(by, Instant::now(), omega);
                self.request_redraw();
            }
            Some(CandidatesView::Strip) | None => {}
        }
    }

    /// An engine's as they show, for IPC.
    pub fn candidates_state(&self) -> Option<CandidatesState> {
        self.candidates_shown()
            .filter(|_| self.candidates.hanja().is_none())
    }

    /// The rows in sight, and what was last asked of the engine.
    pub fn candidates_shown(&self) -> Option<CandidatesState> {
        let view = self.candidates_view()?;
        let open = self.candidates.open.as_ref()?;
        let (output, page, pages, places) = match view {
            CandidatesView::List => {
                let placed = self.candidates_placed()?;
                let places: Vec<_> = placed.places().collect();
                let page = placed.shape.page(open.at) + 1;
                (placed.output, page, placed.pages, places)
            }
            CandidatesView::Strip => {
                let output = self.displays.list.get(self.osk_shown()?)?.output.clone();
                let strip = self.candidates_strip_rect()?;
                (output, 1, 1, self.candidates.strip.places(strip).collect())
            }
        };
        let origin = self.space.output_geometry(&output)?.loc;
        let rows = places.into_iter().filter_map(|(index, rect)| {
            let item = open.items.get(index)?;
            Some(CandidateRow {
                id: item.id,
                text: item.text.clone(),
                note: item.note.clone(),
                label: item.label.clone(),
                focused: open.focus == Some(index),
                rect: [
                    rect.loc.x - origin.x,
                    rect.loc.y - origin.y,
                    rect.size.w,
                    rect.size.h,
                ],
            })
        });
        Some(CandidatesState {
            view,
            page,
            pages,
            more: open.more,
            rows: rows.collect(),
            asked: open.asked.map(|asked| match asked {
                Asked::Pick(id) => subline_ipc::CandidatesAsked::Pick(id),
                Asked::More(count) => subline_ipc::CandidatesAsked::More(count),
            }),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const JA: Face = Face::Han(Han::Japanese);

    fn given(count: i32, focus: Option<usize>) -> subline_ime::Candidates {
        let item = |id: i32| Item {
            id,
            text: format!("候補{id}"),
            note: String::new(),
            label: String::new(),
        };
        subline_ime::Candidates {
            items: (0..count).map(item).collect(),
            focus,
            page: 9,
            more: true,
        }
    }

    fn open(candidates: &mut Candidates) -> &mut Open {
        candidates.open.as_mut().expect("open")
    }

    #[test]
    fn more_of_the_same_is_the_same_list_and_anything_else_another() {
        let mut c = Candidates::default();
        c.give(given(9, Some(0)), JA);
        let first = c.generation;
        c.give(given(18, Some(0)), JA);
        assert_eq!((c.generation, open(&mut c).items.len()), (first, 18));
        c.give(given(18, Some(1)), JA);
        assert_eq!(c.generation, first + 1, "the focus moved");
        c.give(given(9, Some(1)), JA);
        assert_eq!(c.generation, first + 2, "some are gone");
        let mut other = given(9, Some(1));
        other.items[3].text = "別".into();
        c.give(other, JA);
        assert_eq!(c.generation, first + 3);
    }

    #[test]
    fn the_page_turns_once_what_was_asked_for_comes() {
        let shape = Shape { cols: 1, rows: 9 };
        let mut c = Candidates::default();
        c.give(given(9, Some(2)), JA);
        assert_eq!(open(&mut c).at, 2);
        open(&mut c).turn(shape, 1);
        assert_eq!(open(&mut c).at, 2, "no page there yet");
        assert_eq!(open(&mut c).wish(), Some(Asked::More(9 + MORE)));
        assert_eq!(open(&mut c).wish(), None, "asked already");
        c.give(given(18, Some(2)), JA);
        open(&mut c).turned(shape);
        assert_eq!((open(&mut c).at, open(&mut c).focus), (11, Some(2)));
        open(&mut c).turned(shape);
        assert_eq!(open(&mut c).at, 11);
        assert!(open(&mut c).wish().is_some(), "there are others now");
        c.give(given(18, Some(3)), JA);
        assert_eq!(open(&mut c).at, 3, "to the page of the focused one");
    }

    #[test]
    fn a_focus_out_of_what_is_there_is_none() {
        let mut c = Candidates::default();
        c.give(given(3, Some(3)), JA);
        assert_eq!((open(&mut c).focus, open(&mut c).at), (None, 0));
    }
}
