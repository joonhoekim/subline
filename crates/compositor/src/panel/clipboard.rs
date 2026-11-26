//! The clipboard panel: the history in rows under a head with the filter typed and "Clear all".
//! The arrows pick, Enter or a tap puts the entry on the clipboard, Esc closes.

use std::time::{Duration, Instant};

use smithay::{
    input::keyboard::{Keysym, ModifiersState},
    utils::{Logical, Point, Rectangle, Size},
};
use subline_i18n::tr;

use super::{PageInput, PageKit, Panel};
use crate::clipboard::ClipFacts;
use crate::{
    look::pal,
    theme::{FONT, FONT_SMALL, GIVE, RADIUS},
};
use crate::{
    motion::Scroller,
    render::ShellElement,
    surfaces::{Cx, Draw, Fx},
    text::{Block, LINE, Paint},
    touch::TouchTrack,
};

pub(super) const W: i32 = 380;
const PAD: i32 = 12;
const HEAD_H: i32 = 48;
const ROW_H: i32 = 60;
const ICON: i32 = 24;
const MOST_ROWS: i32 = 8;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Hit {
    Row(usize),
    Clear,
    /// The head, where the filter is typed: it calls the keyboard.
    Filter,
}

#[derive(Debug, Clone)]
struct ClipTouch {
    track: TouchTrack,
    /// The scroll when it landed.
    from: f64,
    hit: Option<Hit>,
    scrolling: bool,
}

/// A display's clipboard panel as it is shown and touched there.
#[derive(Debug, Default)]
pub struct ClipView {
    /// The row picked, of those the filter shows.
    chosen: usize,
    /// Logical px the rows are scrolled by.
    scroll: Scroller,
    /// The pick moved by a key: the rows scroll to keep it in sight, once.
    follow: bool,
    /// The filter the rows were last shown for: a new one picks the first again.
    filter: String,
    touch: Option<ClipTouch>,
}

impl ClipView {
    pub fn animating(&self) -> bool {
        self.scroll.slide.motion.is_moving()
    }

    pub(super) fn tick(&mut self, now: Instant) {
        self.scroll.slide.settled(now, crate::motion::SETTLED_PX);
    }
}

fn facts<'a>(kit: &'a PageKit) -> &'a ClipFacts {
    static NONE: std::sync::OnceLock<ClipFacts> = std::sync::OnceLock::new();
    kit.clip
        .as_ref()
        .unwrap_or_else(|| NONE.get_or_init(ClipFacts::default))
}

fn rows_in_sight(cx: &Cx, count: usize) -> i32 {
    let room =
        (cx.viewport.size.h - cx.insets.top - 2 * crate::control_center::MARGIN - HEAD_H - PAD)
            / ROW_H;
    (count.max(1) as i32).min(MOST_ROWS).min(room.max(1))
}

fn ago(d: Duration) -> String {
    let minutes = d.as_secs() / 60;
    match minutes {
        0 => tr!("clipboard-now"),
        1..60 => tr!("clipboard-minutes", n = minutes),
        60..1440 => tr!("clipboard-hours", n = minutes / 60),
        1440..2880 => tr!("clipboard-yesterday"),
        _ => tr!("clipboard-days", n = minutes / 1440),
    }
}

impl Panel {
    pub(crate) fn clip_size(&mut self, cx: &Cx, kit: &PageKit) -> Size<i32, Logical> {
        let width = W.min(cx.viewport.size.w - 2 * crate::control_center::MARGIN);
        Size::from((
            width,
            HEAD_H + rows_in_sight(cx, facts(kit).rows.len()) * ROW_H + PAD / 2,
        ))
    }

    /// A new filter picks the first row and shows the top. The pick stays among the rows; a key
    /// that moved it brings it into sight, and a finger scrolls away from it freely. Rows that
    /// went leave no scroll past the end.
    fn clip_sync(&mut self, cx: &Cx, kit: &PageKit) {
        let facts = facts(kit);
        let (now, omega) = (Instant::now(), cx.config.spring_omega);
        let view = &mut self.clips;
        if view.filter != facts.filter {
            view.filter.clone_from(&facts.filter);
            view.chosen = 0;
            view.scroll = Scroller::default();
        }
        view.chosen = view.chosen.min(facts.rows.len().saturating_sub(1));
        let sight = rows_in_sight(cx, facts.rows.len()) as f64 * ROW_H as f64;
        let max = (facts.rows.len() as f64 * ROW_H as f64 - sight).max(0.0);
        let give = view.scroll.give;
        view.scroll.fit(0.0, max, give);
        let slide = &mut view.scroll.slide;
        if std::mem::take(&mut view.follow) {
            let top = view.chosen as f64 * ROW_H as f64;
            let target = slide
                .target
                .clamp((top + ROW_H as f64 - sight).max(0.0), top)
                .clamp(0.0, max);
            if target != slide.target {
                slide.aim(target, now, omega);
            }
        } else if view.touch.is_none() && slide.target > max {
            slide.aim(max, now, omega);
        }
    }

    fn clip_max_scroll(&self, cx: &Cx, kit: &PageKit) -> f64 {
        let n = facts(kit).rows.len();
        (n as f64 * ROW_H as f64 - rows_in_sight(cx, n) as f64 * ROW_H as f64).max(0.0)
    }

    fn clip_clear_rect(
        &self,
        paint: &mut Paint,
        rect: Rectangle<i32, Logical>,
        scale: f64,
    ) -> Rectangle<i32, Logical> {
        let label = paint.block(
            &tr!("clipboard-clear"),
            FONT_SMALL,
            pal().accent,
            scale,
            LINE,
        );
        let w = label.size.w + 2 * PAD;
        Rectangle::new(
            (
                rect.loc.x + rect.size.w - w - PAD / 2,
                rect.loc.y + (HEAD_H - 32) / 2,
            )
                .into(),
            (w, 32).into(),
        )
    }

    fn clip_hit(
        &self,
        kit: &PageKit,
        paint: &mut Paint,
        rect: Rectangle<i32, Logical>,
        pos: Point<f64, Logical>,
    ) -> Option<Hit> {
        let facts = facts(kit);
        if pos.y < (rect.loc.y + HEAD_H) as f64 {
            let clear = facts.total > 0
                && self
                    .clip_clear_rect(paint, rect, 1.0)
                    .to_f64()
                    .contains(pos);
            return Some(if clear { Hit::Clear } else { Hit::Filter });
        }
        let y = pos.y - (rect.loc.y + HEAD_H) as f64 + self.clips.scroll.value(Instant::now());
        let i = (y / ROW_H as f64).floor();
        (i >= 0.0 && (i as usize) < facts.rows.len()).then(|| Hit::Row(i as usize))
    }

    fn clip_act(&mut self, cx: &mut Cx, kit: &PageKit, hit: Hit) {
        match hit {
            Hit::Row(i) => {
                if let Some(row) = facts(kit).rows.get(i) {
                    cx.fx.push(Fx::ClipPick(row.entry));
                }
            }
            Hit::Clear => cx.fx.push(Fx::ClipClear),
            Hit::Filter => cx.fx.push(Fx::OskShow),
        }
        cx.redraw();
    }

    pub(crate) fn clip_input(
        &mut self,
        cx: &mut Cx,
        kit: &mut PageKit,
        paint: &mut Paint,
        input: PageInput,
    ) -> bool {
        let Some(rect) = self.page_rect(super::PageId::Clipboard, cx, kit, paint) else {
            return false;
        };
        self.clip_sync(cx, kit);
        match input {
            PageInput::Down { slot, pos } => {
                let max = self.clip_max_scroll(cx, kit);
                let sight = (rect.size.h - HEAD_H) as f64;
                let (from, gliding) = self
                    .clips
                    .scroll
                    .fit(0.0, max, sight * GIVE)
                    .grab(Instant::now(), cx.mm(10.0));
                let hit = if gliding {
                    None
                } else {
                    self.clip_hit(kit, paint, rect, pos)
                };
                self.clips.touch = Some(ClipTouch {
                    track: TouchTrack::new(slot, pos, cx.config.velocity_window_us),
                    from,
                    hit,
                    scrolling: false,
                });
                true
            }
            PageInput::Motion {
                t_us,
                pos,
                panel_moved,
            } => {
                let max = self.clip_max_scroll(cx, kit);
                let threshold = cx.mm(cx.config.move_threshold_mm);
                let Some(touch) = &mut self.clips.touch else {
                    return false;
                };
                touch.track.last = pos;
                let d = touch.track.moved();
                if !touch.scrolling
                    && !panel_moved
                    && max > 0.0
                    && d.y.abs() > threshold
                    && d.y.abs() >= d.x.abs()
                {
                    touch.scrolling = true;
                    touch.hit = None;
                }
                if !touch.scrolling {
                    if d.x.hypot(d.y) > threshold {
                        touch.hit = None;
                    }
                    return false;
                }
                let raw = touch.from - d.y;
                touch.track.velocity.push(t_us, raw);
                self.clips.scroll.drag(raw);
                cx.redraw();
                true
            }
            PageInput::Up { panel_moved, .. } => {
                let Some(touch) = self.clips.touch.take() else {
                    return false;
                };
                let (now, omega) = (Instant::now(), cx.config.spring_omega);
                if touch.scrolling {
                    self.clips
                        .scroll
                        .release(touch.track.velocity.velocity(), now, cx.config);
                    cx.redraw();
                    return true;
                }
                self.clips.scroll.settle(now, omega);
                match touch.hit.filter(|_| !panel_moved) {
                    Some(hit) => {
                        self.clip_act(cx, kit, hit);
                        true
                    }
                    None => false,
                }
            }
            PageInput::Cancel => {
                self.clips.touch = None;
                self.clips
                    .scroll
                    .settle(Instant::now(), cx.config.spring_omega);
                true
            }
            PageInput::Scroll { delta, .. } => {
                let max = self.clip_max_scroll(cx, kit);
                if max <= 0.0 || delta.y == 0.0 {
                    return false;
                }
                if self.clips.touch.is_some() {
                    return false;
                }
                let slide = &mut self.clips.scroll.slide;
                let target = (slide.target + delta.y).clamp(0.0, max);
                slide.aim(target, Instant::now(), cx.config.spring_omega);
                cx.redraw();
                true
            }
            PageInput::Key { sym, mods } => self.clip_key(cx, kit, sym, mods),
            PageInput::KeyUp { .. } | PageInput::Secondary { .. } => false,
        }
    }

    /// The arrows, Enter and Esc; what else is typed goes to the filter.
    fn clip_key(&mut self, cx: &mut Cx, kit: &PageKit, sym: Keysym, mods: ModifiersState) -> bool {
        if mods.ctrl || mods.alt || mods.logo {
            return false;
        }
        let count = facts(kit).rows.len();
        match sym {
            Keysym::Up => self.clips.chosen = self.clips.chosen.saturating_sub(1),
            Keysym::Down => {
                self.clips.chosen = (self.clips.chosen + 1).min(count.saturating_sub(1))
            }
            Keysym::Return | Keysym::KP_Enter => {
                if count > 0 {
                    self.clip_act(cx, kit, Hit::Row(self.clips.chosen));
                }
            }
            Keysym::Escape => cx.fx.push(Fx::ClipClose),
            _ => return false,
        }
        self.clips.follow = true;
        self.clip_sync(cx, kit);
        cx.redraw();
        true
    }

    pub(crate) fn clip_elements<R>(
        &mut self,
        cx: &mut Cx,
        kit: &mut PageKit,
        draw: &mut Draw<R>,
        rect: Rectangle<i32, Logical>,
    ) -> Vec<ShellElement<R>>
    where
        R: crate::bake::Bake,
    {
        self.clip_sync(cx, kit);
        let facts = facts(kit);
        let clear = self.clip_clear_rect(draw.paint, rect, draw.scale);
        let Draw {
            renderer,
            paint,
            icons,
            scale,
        } = draw;
        let (renderer, paint, icons, scale) = (&mut **renderer, &mut **paint, &mut **icons, *scale);
        let mut elements = Vec::new();
        let mut shapes: Vec<(Rectangle<i32, Logical>, i32, [u8; 4])> = Vec::new();

        let head_w = if facts.total > 0 {
            clear.loc.x - rect.loc.x - 2 * PAD
        } else {
            rect.size.w - 2 * PAD
        };
        let typing = !facts.filter.is_empty();
        let head = if typing {
            facts.filter.clone()
        } else {
            tr!("clipboard-title")
        };
        let l = paint.block(
            &head,
            FONT,
            pal().white,
            scale,
            Block {
                width: (head_w - 6).max(1),
                lines: 1,
                bold: !typing,
            },
        );
        let (w, h) = (l.size.w, l.size.h);
        elements.extend(l.shell(
            renderer,
            Point::from((rect.loc.x + PAD, rect.loc.y + (HEAD_H - h) / 2)),
            scale,
            1.0,
        ));
        if typing {
            shapes.push((
                Rectangle::new(
                    (rect.loc.x + PAD + w + 3, rect.loc.y + (HEAD_H - 20) / 2).into(),
                    (2, 20).into(),
                ),
                0,
                pal().accent,
            ));
        }
        if facts.total > 0 {
            let l = paint.block(
                &tr!("clipboard-clear"),
                FONT_SMALL,
                pal().accent,
                scale,
                LINE,
            );
            elements.extend(l.shell(
                renderer,
                Point::from((
                    clear.loc.x + (clear.size.w - l.size.w) / 2,
                    clear.loc.y + (clear.size.h - l.size.h) / 2,
                )),
                scale,
                1.0,
            ));
            shapes.push((clear, clear.size.h / 2, pal().raised));
        }
        shapes.push((
            Rectangle::new(
                (rect.loc.x + PAD, rect.loc.y + HEAD_H - 1).into(),
                (rect.size.w - 2 * PAD, 1).into(),
            ),
            0,
            pal().track,
        ));

        let list = Rectangle::new(
            (rect.loc.x, rect.loc.y + HEAD_H).into(),
            (rect.size.w, rect.size.h - HEAD_H).into(),
        );
        if facts.rows.is_empty() {
            let empty = if facts.total == 0 {
                tr!("clipboard-empty")
            } else {
                tr!("clipboard-no-match")
            };
            let l = paint.block(
                &empty,
                FONT,
                pal().dim,
                scale,
                Block {
                    width: rect.size.w - 2 * PAD,
                    lines: 1,
                    bold: false,
                },
            );
            elements.extend(l.shell(
                renderer,
                Point::from((
                    list.loc.x + (list.size.w - l.size.w) / 2,
                    list.loc.y + (ROW_H - l.size.h) / 2,
                )),
                scale,
                1.0,
            ));
        }
        let mut rows = Vec::new();
        let px = (ICON as f64 * scale).round() as u32;
        let scroll = self.clips.scroll.value(cx.frame).round() as i32;
        for (i, row) in facts.rows.iter().enumerate() {
            let r: Rectangle<i32, Logical> = Rectangle::new(
                (list.loc.x, list.loc.y + i as i32 * ROW_H - scroll).into(),
                (list.size.w, ROW_H).into(),
            );
            if r.loc.y + r.size.h <= list.loc.y || r.loc.y >= list.loc.y + list.size.h {
                continue;
            }
            let when = paint.block(&ago(row.ago), FONT_SMALL, pal().dim, scale, LINE);
            let when_w = when.size.w;
            rows.extend(when.shell(
                renderer,
                Point::from((r.loc.x + r.size.w - PAD - when_w, r.loc.y + 10)),
                scale,
                1.0,
            ));
            let text_x = r.loc.x + PAD + ICON + 12;
            let block = Block {
                width: (r.loc.x + r.size.w - PAD - when_w - 8 - text_x).max(1),
                lines: 2,
                bold: false,
            };
            let l = paint.block(&row.preview, FONT_SMALL, pal().white, scale, block);
            rows.extend(l.shell(
                renderer,
                Point::from((text_x, r.loc.y + (ROW_H - l.size.h) / 2)),
                scale,
                1.0,
            ));
            let at = Rectangle::new(
                (r.loc.x + PAD, r.loc.y + (ROW_H - ICON) / 2).into(),
                (ICON, ICON).into(),
            );
            if let Some(app) = &row.app {
                let icon = icons.get(app, px).ready();
                rows.extend(crate::draw::app_mark(
                    paint, renderer, icon, None, at, scale, 1.0,
                ));
            } else if let Some(icon) = icons.named("edit-paste-symbolic", px).ready() {
                rows.extend(icon.shell(renderer, at, scale, 0.7));
            }
            if i == self.clips.chosen {
                let back = Rectangle::new(
                    (r.loc.x + 4, r.loc.y + 2).into(),
                    (r.size.w - 8, r.size.h - 4).into(),
                );
                let shape = paint.rounded(back.size, RADIUS / 2, pal().raised, scale);
                rows.extend(shape.shell(renderer, back.loc, scale, 1.0));
            }
        }
        elements.extend(crate::draw::cropped(
            rows,
            list.to_physical_precise_round(scale),
            scale,
        ));
        for (r, radius, color) in shapes {
            elements.extend(
                paint
                    .rounded(r.size, radius, color, scale)
                    .shell(renderer, r.loc, scale, 1.0),
            );
        }
        elements
    }

    /// The panel's rows as shown, for IPC.
    pub(crate) fn clip_rows(
        &mut self,
        cx: &Cx,
        kit: &mut PageKit,
        paint: &mut Paint,
    ) -> (Vec<subline_ipc::ClipboardRow>, Option<[i32; 4]>) {
        let Some(rect) = self.page_rect(super::PageId::Clipboard, cx, kit, paint) else {
            return (Vec::new(), None);
        };
        self.clip_sync(cx, kit);
        let facts = facts(kit);
        let origin = cx.viewport.loc;
        let at = |r: Rectangle<i32, Logical>| {
            [r.loc.x - origin.x, r.loc.y - origin.y, r.size.w, r.size.h]
        };
        let scroll = self.clips.scroll.value(Instant::now()).round() as i32;
        let top = rect.loc.y + HEAD_H;
        let bottom = rect.loc.y + rect.size.h;
        let rows = facts
            .rows
            .iter()
            .enumerate()
            .filter_map(|(i, row)| {
                let r = Rectangle::new(
                    (rect.loc.x, top + i as i32 * ROW_H - scroll).into(),
                    (rect.size.w, ROW_H).into(),
                );
                (r.loc.y >= top && r.loc.y + r.size.h <= bottom).then(|| {
                    subline_ipc::ClipboardRow {
                        entry: row.entry,
                        text: row.preview.clone(),
                        chosen: i == self.clips.chosen,
                        rect: at(r),
                    }
                })
            })
            .collect();
        let clear = (facts.total > 0).then(|| at(self.clip_clear_rect(paint, rect, 1.0)));
        (rows, clear)
    }
}
