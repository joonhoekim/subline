//! The notifications panel's second size: the handle, the keys and the action that widen it,
//! the pull from the top that goes on into widening, and where there is no room for it.

mod common;

use common::{Compositor, calendar, wait_for};
use subline_ipc::Action;

const CTRL: u32 = 29;
const UP: u32 = 103;
const DOWN: u32 = 108;

fn open(c: &Compositor) -> subline_ipc::PanelExpandState {
    c.action(Action::Notifications);
    c.wait_wide(0)
}

#[test]
fn a_tap_on_the_handle_widens_the_panel_and_another_narrows_it() {
    let c = Compositor::start("1920x1080");
    let collapsed = open(&c);
    let handle = collapsed.handle.expect("a handle where there is room");
    assert!(collapsed.today.is_none());
    c.tap_rect(handle);
    let wide = c.wait_wide(1000);
    let today = wide.today.expect("the today column");
    assert_eq!(
        wide.column[..2],
        collapsed.column[..2],
        "the tab column stays where it was"
    );
    assert!(today[0] > wide.column[0] + wide.column[2], "{wide:?}");
    assert!(
        wide.handle.unwrap()[2] > handle[2],
        "the handle spans the plate"
    );
    c.tap_rect(wide.handle.unwrap());
    let back = c.wait_wide(0);
    assert!(back.today.is_none() && c.state().notifications);
}

#[test]
fn short_of_room_on_the_right_the_panel_shifts_left_only_as_far_as_it_must() {
    let c = Compositor::start("1280x800");
    let collapsed = open(&c);
    c.keys(&[CTRL, DOWN]);
    let wide = c.wait_wide(1000);
    let today = wide.today.unwrap();
    assert!(wide.column[0] < collapsed.column[0]);
    assert_eq!(
        today[0] + today[2],
        1280 - 12,
        "against the right margin: {wide:?}"
    );
}

#[test]
fn dragging_the_handle_down_widens_and_up_narrows_leaving_the_panel_out() {
    let c = Compositor::start("1280x800");
    let handle = open(&c).handle.unwrap();
    let from = c.at_px((
        (handle[0] + handle[2] / 2) as f64,
        (handle[1] + handle[3] / 2) as f64,
    ));
    c.replay_finger(&common::drag(from, (from.0, from.1 + 0.2), 400));
    let wide = c.wait_wide(1000);
    let handle = wide.handle.unwrap();
    let from = c.at_px((
        (handle[0] + handle[2] / 2) as f64,
        (handle[1] + handle[3] / 2) as f64,
    ));
    c.replay_finger(&common::drag(from, (from.0, from.1 - 0.4), 64));
    c.wait_wide(0);
    assert!(c.state().notifications, "a fling up narrows it only");
}

#[test]
fn ctrl_down_and_ctrl_up_widen_and_narrow() {
    let c = Compositor::start("1280x800");
    open(&c);
    c.keys(&[CTRL, DOWN]);
    c.wait_wide(1000);
    c.keys(&[CTRL, UP]);
    c.wait_wide(0);
    assert!(c.state().notifications);
}

#[test]
fn the_action_widens_brings_it_out_widened_and_opening_again_is_collapsed() {
    let c = Compositor::start("1280x800");
    c.action(Action::TogglePanelExpand);
    c.wait_wide(1000);
    assert!(c.state().notifications);
    c.action(Action::TogglePanelExpand);
    c.wait_wide(0);
    c.action(Action::TogglePanelExpand);
    c.wait_wide(1000);
    c.action(Action::Notifications);
    wait_for("the panel away", || {
        let s = c.state();
        (!s.animating && s.panel_expand.is_none()).then_some(())
    });
    c.action(Action::Notifications);
    let again = c.wait_wide(0);
    assert!(again.today.is_none(), "opened again it is collapsed");
}

#[test]
fn a_display_too_narrow_offers_no_widening() {
    let c = Compositor::start("952x1520");
    let state = open(&c);
    assert_eq!(state.handle, None);
    c.keys(&[CTRL, DOWN]);
    c.action(Action::TogglePanelExpand);
    c.wait_still();
    let state = c.panel_expand();
    assert_eq!((state.wide, state.today), (0, None));
}

#[test]
fn a_pull_from_the_top_goes_on_into_widening() {
    let c = Compositor::start("1280x800");
    c.wait_still();
    c.replay_finger(&common::drag((0.5, 0.002), (0.5, 0.97), 700));
    let wide = c.wait_wide(1000);
    assert!(c.state().notifications && wide.today.is_some());
    c.action(Action::Notifications);
    c.wait_still();
    c.replay_finger(&common::drag((0.5, 0.002), (0.5, 0.25), 500));
    c.wait_wide(0);
    assert!(c.state().notifications, "a short pull opens it collapsed");
}

#[test]
fn backing_out_of_the_second_stage_leaves_nothing_moving() {
    let c = Compositor::start("1280x800");
    c.wait_still();
    let down = common::drag((0.5, 0.002), (0.5, 0.97), 500);
    let back = common::drag((0.5, 0.97), (0.5, 0.3), 500);
    let t0 = down.last().unwrap().0 + 16_000;
    let t1 = t0 + back.last().unwrap().0;
    let trace: Vec<_> = down
        .into_iter()
        .chain(back.into_iter().map(|(t, x, y)| (t0 + t, x, y)))
        .chain((1..=20).map(|i| (t1 + i * 16_000, 0.5, 0.3)))
        .collect();
    c.replay_finger(&trace);
    c.wait_still();
    let state = c.wait_wide(0);
    assert!(c.state().notifications && state.today.is_none());
}

#[test]
fn a_panel_already_as_tall_as_the_screen_is_not_widened_by_the_pull() {
    let c = Compositor::start("1600x420");
    open(&c);
    c.tap_tab("timer");
    c.wait_still();
    c.action(Action::Notifications);
    c.wait_still();
    c.replay_finger(&common::drag((0.5, 0.002), (0.5, 0.99), 700));
    let state = c.wait_wide(0);
    let handle = state.handle.expect("a handle");
    assert!(c.state().notifications);
    assert!(
        handle[1] + handle[3] > 420 - 20,
        "as tall as the screen: {state:?}"
    );
}

#[test]
fn the_today_column_lists_what_comes_and_a_tap_shows_its_day_in_the_calendar() {
    let c = Compositor::start("1280x800");
    calendar::sample(&c.dir().join("data"));
    open(&c);
    c.keys(&[CTRL, DOWN]);
    c.wait_wide(1000);
    let rows = wait_for("five events", || {
        let rows = c.state().panel_expand?.rows;
        (rows.iter().filter(|r| r.name.starts_with("event:")).count() == 5).then_some(rows)
    });
    c.keep_still("panel-widened");
    let trip = rows.iter().find(|r| r.name == "event:3").expect("the trip");
    assert!(
        rows[2].rect[1] + rows[2].rect[3] < trip.rect[1],
        "a day head over the trip: {rows:?}"
    );
    c.tap_rect(trip.rect);
    wait_for("the trip's day in the calendar tab", || {
        let s = c.state();
        (s.panel_tab == "calendar" && s.calendar_day == "2026-10-16").then_some(())
    });
    assert_eq!(c.state().calendar_month, "2026-10");
    c.wait_wide(1000);
}

#[test]
fn with_the_calendar_tab_off_a_tap_on_an_event_does_nothing() {
    let c = Compositor::new("1280x800")
        .config("version = 1\n[panel]\ncalendar_tab = false\n")
        .start();
    calendar::sample(&c.dir().join("data"));
    open(&c);
    c.keys(&[CTRL, DOWN]);
    c.wait_wide(1000);
    let rows = wait_for("events", || {
        let rows = c.state().panel_expand?.rows;
        (!rows.is_empty()).then_some(rows)
    });
    c.tap_rect(rows[0].rect);
    c.wait_still();
    assert_eq!(c.state().panel_tab, "notifications");
}

#[test]
fn world_clocks_tell_the_time_and_how_far_ahead() {
    let c = Compositor::new("1280x800")
        .config("version = 1\n[panel]\nclocks = [\"Asia/Seoul\", \"Mars/Olympus\", \"America/New_York\", \"Pacific/Kiritimati\"]\n")
        .start();
    c.action(Action::TogglePanelExpand);
    let state = c.wait_wide(1000);
    let clocks: Vec<(String, String, String)> = state
        .clocks
        .into_iter()
        .map(|w| (w.city, w.time, w.note))
        .collect();
    let row = |city: &str, time: &str, note: &str| (city.into(), time.into(), note.into());
    assert_eq!(
        clocks,
        [
            row("Seoul", "18:41", "+9시간"),
            row("New York", "05:41", "−4시간"),
            row("Kiritimati", "23:41", "+14시간"),
        ],
        "the unknown zone is left out"
    );
    assert!(state.rows.iter().any(|r| r.name == "clock:New York"));
    assert!(
        !state.rows.iter().any(|r| r.name.starts_with("event:")),
        "no calendars, no events"
    );
}
