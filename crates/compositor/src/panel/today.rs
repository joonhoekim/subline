//! The today column of the widened notifications panel: the date.

use smithay::utils::{Logical, Point, Rectangle};

use super::{PageKit, Panel};
use crate::look::pal;
use crate::theme::{FONT_CLOCK, FONT_SMALL, SPACE_L, SPACE_M, SPACE_S};
use crate::{
    render::ShellElement,
    surfaces::{Cx, Draw},
    time,
};

/// The date's big line.
const DATE_FONT: f32 = FONT_CLOCK * 0.6;
const DATE_H: i32 = 40;
const WEEKDAY_H: i32 = 20;

/// Where the column's parts lie, from its top.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct TodayLayout {
    pub date: Rectangle<i32, Logical>,
    pub weekday: Rectangle<i32, Logical>,
    pub h: i32,
}

pub(super) fn layout(loc: Point<i32, Logical>, width: i32) -> TodayLayout {
    let inner = width - 2 * SPACE_L;
    let x = loc.x + SPACE_L;
    let date = Rectangle::new((x, loc.y + SPACE_M).into(), (inner, DATE_H).into());
    let weekday = Rectangle::new((x, date.loc.y + DATE_H).into(), (inner, WEEKDAY_H).into());
    TodayLayout {
        date,
        weekday,
        h: weekday.loc.y + WEEKDAY_H + SPACE_M - loc.y,
    }
}

impl Panel {
    /// How tall the today column is, at most `max_h`.
    pub(super) fn today_h(&mut self, cx: &Cx, _kit: &mut PageKit, max_h: i32) -> i32 {
        let width = crate::notify::notes_width(cx.viewport);
        layout(Point::from((0, 0)), width).h.min(max_h)
    }

    /// A finger or the wheel on the today column: true if it keeps it.
    pub(super) fn today_input(
        &mut self,
        _cx: &mut Cx,
        _kit: &mut PageKit,
        _paint: &mut crate::text::Paint,
        _input: super::PageInput,
    ) -> bool {
        false
    }

    pub(super) fn today_elements<R>(
        &mut self,
        _cx: &mut Cx,
        _kit: &mut PageKit,
        draw: &mut Draw<R>,
        rect: Rectangle<i32, Logical>,
    ) -> Vec<ShellElement<R>>
    where
        R: crate::bake::Bake,
    {
        let l = layout(rect.loc, rect.size.w);
        let now = time::now();
        let (paint, renderer, scale) = (&mut *draw.paint, &mut *draw.renderer, draw.scale);
        let mut elements = Vec::new();
        let date = paint.label(
            &time::month_day(now.month, now.day),
            DATE_FONT,
            pal().white,
            scale,
        );
        let at = Point::from((l.date.loc.x, l.date.loc.y + (DATE_H - date.size.h) / 2));
        elements.extend(date.shell(renderer, at, scale, 1.0));
        let day = paint.label(
            &time::weekday_name(now.weekday),
            FONT_SMALL,
            pal().muted,
            scale,
        );
        let at = Point::from((
            l.weekday.loc.x,
            l.weekday.loc.y + (WEEKDAY_H - day.size.h) / 2 - SPACE_S / 4,
        ));
        elements.extend(day.shell(renderer, at, scale, 1.0));
        elements
    }
}
