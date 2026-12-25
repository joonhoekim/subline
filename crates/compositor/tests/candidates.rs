//! Candidates as a conversion engine gives them, made up here: the list by a cursor, the strip
//! over the on-screen keyboard's keys, and what is asked of the engine. With
//! SUBLINE_CHECK_SHOTS=<dir> each picture is kept there.

mod common;

use std::sync::atomic::Ordering;

use common::{
    Compositor,
    client::{Ask, TestWindow, Typing},
    drag, keys, wait_for,
};
use subline_ime::{Candidates, Item};
use subline_ipc::{
    Action, CandidateRow, CandidatesAsked, CandidatesHook, CandidatesState, CandidatesView, Request,
};
use subline_osk_layout::Style;

const PORTRAIT: &str = "952x1520";
const LANDSCAPE: &str = "1520x952";
const MANUAL: &str = "version = 1\n[keyboard]\nshow = \"manual\"\n";
const HANJA: u32 = 123;
/// The strip's height.
const STRIP: f64 = 44.0;

fn typing(size: &str, config: &str) -> (Compositor, TestWindow) {
    let c = Compositor::korean(size).config(config).start();
    let w = TestWindow::open_typing_as(&c.wayland, "test.typing", 0xff202020, Typing::Silent);
    wait_for("text input entered", || {
        w.text.entered.load(Ordering::Relaxed).then_some(())
    });
    c.wait_still();
    (c, w)
}

/// A cursor at `x`, `y` of the window.
fn cursor(c: &Compositor, w: &TestWindow, x: i32, y: i32) {
    w.ask_now(Ask::Cursor(x, y, 1, 20));
    c.wait_still();
}

fn scale_to(c: &Compositor, scale: f64) {
    let change = subline_ipc::OutputChange {
        name: "headless".into(),
        scale: Some(scale),
        ..Default::default()
    };
    c.output_set(vec![change]).unwrap();
    c.wait_still();
}

fn item(id: i32, text: &str, note: &str, label: &str) -> Item {
    Item {
        id,
        text: text.into(),
        note: note.into(),
        label: label.into(),
    }
}

/// Of ids from 100: not their places.
fn japanese(count: usize) -> Candidates {
    const WORDS: [(&str, &str); 9] = [
        ("橋", "川にかける"),
        ("箸", "食事に使う"),
        ("端", "物のふち"),
        ("はし", "ひらがな"),
        ("ハシ", "[全]カタカナ"),
        ("ﾊｼ", "[半]カタカナ"),
        ("嘴", "鳥のくちばし"),
        ("波子", ""),
        ("土師", "名字 · 人名"),
    ];
    let items = (0..count).map(|i| {
        let (text, note) = WORDS[i % WORDS.len()];
        let label = if i < 9 {
            (i + 1).to_string()
        } else {
            String::new()
        };
        item(100 + i as i32, text, note, &label)
    });
    Candidates {
        items: items.collect(),
        focus: Some(1),
        page: 9,
        more: false,
    }
}

fn bopomofo() -> Candidates {
    let words = ["骨", "直", "角", "海", "返", "刃", "中國", "鍾", "忠", "終"];
    let items = words.iter().zip('A'..='J').enumerate();
    Candidates {
        items: items
            .map(|(i, (text, label))| item(i as i32, text, "", &label.to_string()))
            .collect(),
        focus: Some(0),
        page: 10,
        more: true,
    }
}

/// Short and long by turns, the one in the middle focused.
fn mixed(count: usize) -> Candidates {
    const WORDS: [&str; 6] = [
        "日",
        "日本",
        "日本語の入力",
        "にほん",
        "日本国憲法の前文を読みました",
        "二本",
    ];
    let items = (0..count).map(|i| item(i as i32, WORDS[i % WORDS.len()], "", ""));
    Candidates {
        items: items.collect(),
        focus: Some(count / 2),
        page: 9,
        more: false,
    }
}

fn show(c: &Compositor, given: Option<&Candidates>, language: &str) {
    c.send(Request::Candidates(CandidatesHook::Show {
        given: serde_json::to_value(given).unwrap(),
        language: language.into(),
    }));
}

fn shown(c: &Compositor) -> CandidatesState {
    wait_for("candidates", || c.state().candidates)
}

fn asked(c: &Compositor, what: CandidatesAsked) {
    wait_for(&format!("{what:?}"), || {
        (shown(c).asked == Some(what)).then_some(())
    });
}

fn strip_on(c: &Compositor) {
    c.send(Request::Candidates(CandidatesHook::Strip(true)));
}

fn middle(row: &CandidateRow) -> (f64, f64) {
    let [x, y, w, h] = row.rect;
    (f64::from(x + w / 2), f64::from(y + h / 2))
}

fn focused(s: &CandidatesState) -> &CandidateRow {
    s.rows.iter().find(|r| r.focused).expect("one focused")
}

#[test]
fn a_row_tapped_is_asked_for_by_its_id_and_the_list_waits_for_the_engine() {
    let (c, w) = typing("1280x800", MANUAL);
    cursor(&c, &w, 200, 100);
    show(&c, Some(&japanese(9)), "ja");
    let s = shown(&c);
    assert_eq!((s.view, s.page, s.pages), (CandidatesView::List, 1, 1));
    assert_eq!(focused(&s).text, "箸");
    assert_eq!((&*s.rows[2].note, &*s.rows[2].label), ("物のふち", "3"));
    c.tap_rect(s.rows[2].rect);
    asked(&c, CandidatesAsked::Pick(102));
    assert_eq!(focused(&shown(&c)).id, 101, "the engine moves the focus");
    assert_eq!(c.focused_app().as_deref(), Some("test.typing"));
    show(&c, None, "ja");
    assert_eq!(c.state().candidates, None);
}

#[test]
fn a_press_whose_list_changed_under_it_is_dropped() {
    let (c, w) = typing("1280x800", MANUAL);
    cursor(&c, &w, 200, 100);
    let mut given = japanese(9);
    show(&c, Some(&given), "ja");
    let at = c.at_px(middle(&shown(&c).rows[2]));
    c.replay_events(&[(1_000, 0, "down", at)]);
    given.items[2] = item(7, "梯", "", "3");
    show(&c, Some(&given), "ja");
    c.replay_events(&[(50_000, 0, "up", at)]);
    c.wait_still();
    assert_eq!(shown(&c).asked, None);
    assert!(w.text.keys.lock().unwrap().is_empty());
    // More of the same leaves the press be.
    let at = c.at_px(middle(&shown(&c).rows[2]));
    c.replay_events(&[(100_000, 0, "down", at)]);
    given.items.push(item(8, "愛", "", ""));
    show(&c, Some(&given), "ja");
    c.replay_events(&[(150_000, 0, "up", at)]);
    asked(&c, CandidatesAsked::Pick(7));
}

#[test]
fn the_foot_and_the_wheel_turn_pages_and_ask_for_more_at_the_last() {
    let (c, w) = typing("1280x800", MANUAL);
    cursor(&c, &w, 200, 100);
    let mut given = japanese(18);
    given.more = true;
    show(&c, Some(&given), "ja");
    let s = shown(&c);
    assert_eq!((s.page, s.pages, s.more, s.asked), (1, 2, true, None));
    let first = s.rows[0].rect;
    c.pointer_to(c.at_px(middle(&s.rows[4])));
    // A notch, as two fingers send it.
    let wheel = || {
        for _ in 0..3 {
            c.send(Request::PointerAxis { dx: 0.0, dy: 5.0 });
        }
    };
    wheel();
    wait_for("the second page", || (shown(&c).page == 2).then_some(()));
    assert_eq!(shown(&c).asked, None, "there was one yet");
    wheel();
    asked(&c, CandidatesAsked::More(18 + 27));
    assert_eq!(shown(&c).page, 2, "until it comes");
    let mut more = japanese(20);
    more.items[19].text = "最後".into();
    show(&c, Some(&more), "ja");
    let s = wait_for("the third page", || Some(shown(&c)).filter(|s| s.page == 3));
    assert_eq!((s.pages, s.rows.len()), (3, 2));
    assert_eq!(s.rows[1].text, "最後");
    // The arrow back, at the foot's left end.
    let [x, y, _, h] = first;
    c.tap(c.at_px((f64::from(x + 22), f64::from(y + 9 * h + 26))));
    wait_for("back", || (shown(&c).page == 2).then_some(()));
}

/// Every place a list is put: under the cursor, over it, and never out of the display.
fn near_each_edge(c: &Compositor, w: &TestWindow, name: &str, given: &Candidates, language: &str) {
    let o = c.outputs().outputs[0].clone();
    let size = [o.mode[0], o.mode[1]].map(|px| (f64::from(px) / o.scale) as i32);
    for (edge, x, y) in [
        ("top-left", 2, 4),
        ("top-right", size[0] - 6, 4),
        ("bottom-left", 2, size[1] - 80),
        ("bottom-right", size[0] - 6, size[1] - 80),
        ("middle", size[0] / 2, size[1] / 2 - 60),
    ] {
        cursor(c, w, x, y);
        show(c, Some(given), language);
        let s = shown(c);
        for row in &s.rows {
            let [x, y, w, h] = row.rect;
            assert!(
                x >= 0 && y >= 0 && x + w <= size[0] && y + h <= size[1],
                "{edge}: {row:?}"
            );
        }
        c.keep_still(&format!("list-{name}-{edge}"));
    }
}

#[test]
fn the_list_stays_on_the_display_near_each_edge() {
    let (c, w) = typing("1280x800", MANUAL);
    near_each_edge(&c, &w, "ja", &japanese(9), "ja");
    near_each_edge(&c, &w, "zh-hant", &bopomofo(), "zh-Hant");
}

#[test]
fn the_list_at_scale_two() {
    let (c, w) = typing("2560x1600", MANUAL);
    scale_to(&c, 2.0);
    c.wait_still();
    near_each_edge(&c, &w, "ja-2x", &japanese(9), "ja");
    near_each_edge(&c, &w, "zh-hant-2x", &bopomofo(), "zh-Hant");
}

#[test]
fn a_shells_field_has_its_list_by_its_caret_over_the_panel_it_is_in() {
    let c = Compositor::new("1280x800").config(MANUAL).start();
    // a, n on home.
    for code in [30, 49] {
        c.key(code);
    }
    c.wait_still();
    show(&c, Some(&japanese(9)), "ja");
    let s = shown(&c);
    let [x, ..] = s.rows[0].rect;
    assert!((600..700).contains(&x), "by the words in the middle: {x}");
    c.keep_still("list-home-search");
    show(&c, None, "ja");
    c.action(Action::Symbols);
    wait_for("symbols", || c.state().symbols);
    c.wait_still();
    show(&c, Some(&japanese(9)), "ja");
    c.keep_still("list-symbols-panel");
    let s = shown(&c);
    c.tap_rect(s.rows[4].rect);
    asked(&c, CandidatesAsked::Pick(104));
    assert!(c.state().symbols.is_some(), "not the panel's finger");
}

#[test]
fn the_strips_room_is_kept_with_nothing_in_it_and_the_keys_are_under_it() {
    let (c, w) = typing(PORTRAIT, "version = 1\n");
    wait_for("the keyboard", || c.state().osk.then_some(()));
    strip_on(&c);
    c.wait_still();
    c.keep_still("strip-empty");
    let q = keys::key_sized(Style::Full, keys::Layer::Latin, 250.0 - STRIP, |_, a| {
        keys::types(a, 'q')
    });
    c.tap(q);
    wait_for("ㅂ", || {
        (*w.text.preedit.lock().unwrap() == "ㅂ").then_some(())
    });
}

#[test]
fn a_candidate_on_the_strip_is_tapped_and_the_strip_scrolled() {
    let (c, _w) = typing(PORTRAIT, "version = 1\n");
    wait_for("the keyboard", || c.state().osk.then_some(()));
    strip_on(&c);
    let mut given = mixed(30);
    given.focus = Some(0);
    show(&c, Some(&given), "ja");
    c.wait_still();
    let s = shown(&c);
    assert_eq!((s.view, s.asked), (CandidatesView::Strip, None));
    assert_eq!(s.rows[0].id, 0);
    c.tap_rect(s.rows[1].rect);
    asked(&c, CandidatesAsked::Pick(1));

    show(&c, Some(&given), "ja");
    let y = f64::from(s.rows[0].rect[1]) + STRIP / 2.0;
    let (from, to) = (c.at_px((800.0, y)), c.at_px((400.0, y)));
    c.replay_finger(&drag(from, to, 160));
    c.wait_still();
    let s = shown(&c);
    assert!(s.rows[0].id > 0, "{:?}", s.rows[0]);
    assert_eq!(s.asked, None, "a scroll is no tap");
    let scrolled = s.rows[0].clone();
    // The same with more behind stays where it is.
    let mut more = mixed(60);
    more.focus = Some(0);
    show(&c, Some(&more), "ja");
    c.wait_still();
    assert_eq!(shown(&c).rows[0], scrolled);
    // The next focus comes in sight.
    more.focus = Some(40);
    show(&c, Some(&more), "ja");
    c.wait_still();
    let s = shown(&c);
    let [x, _, w, _] = focused(&s).rect;
    assert!(x >= 0 && x + w <= 952, "{:?}", focused(&s));
}

#[test]
fn the_strip_asks_for_more_once_when_its_end_is_near() {
    let (c, _w) = typing(PORTRAIT, "version = 1\n");
    wait_for("the keyboard", || c.state().osk.then_some(()));
    strip_on(&c);
    let mut given = mixed(30);
    (given.focus, given.more) = (Some(0), true);
    show(&c, Some(&given), "ja");
    c.wait_still();
    assert_eq!(shown(&c).asked, None, "far from it");
    given.focus = Some(29);
    show(&c, Some(&given), "ja");
    asked(&c, CandidatesAsked::More(30 + 27));
    // An answer with nothing new is not asked again.
    show(&c, Some(&given), "ja");
    c.wait_still();
    assert_eq!(shown(&c).asked, None);
    let mut all = mixed(40);
    (all.focus, all.more) = (Some(29), true);
    show(&c, Some(&all), "ja");
    c.wait_still();
    let y = f64::from(shown(&c).rows[0].rect[1]) + STRIP / 2.0;
    c.replay_finger(&drag(c.at_px((900.0, y)), c.at_px((50.0, y)), 160));
    asked(&c, CandidatesAsked::More(40 + 27));
}

#[test]
fn the_strip_in_portrait_and_landscape() {
    for (size, name) in [(PORTRAIT, "portrait"), (LANDSCAPE, "landscape")] {
        let (c, w) = typing(size, "version = 1\n");
        cursor(&c, &w, 100, 100);
        wait_for("the keyboard", || c.state().osk.then_some(()));
        strip_on(&c);
        show(&c, Some(&mixed(24)), "ja");
        c.wait_still();
        let s = shown(&c);
        assert_eq!((s.view, focused(&s).id), (CandidatesView::Strip, 12));
        c.keep_still(&format!("strip-{name}-mixed"));
        let mut short = bopomofo();
        (short.focus, short.more) = (Some(5), false);
        show(&c, Some(&short), "zh-Hant");
        c.keep_still(&format!("strip-{name}-short"));
        let mut long = mixed(3);
        for (item, times) in long.items.iter_mut().zip([4, 9, 2]) {
            item.text = "日本国憲法の前文".repeat(times);
        }
        show(&c, Some(&long), "ja");
        c.wait_still();
        c.keep_still(&format!("strip-{name}-long"));
        assert!(shown(&c).rows.iter().any(|r| r.focused));
    }
}

/// Hanja look as they did: SUBLINE_BIN draws the same with a compositor of before.
#[test]
fn hanja_pictures() {
    for (size, scale) in [("1280x800", 1.0), ("2560x1600", 2.0)] {
        let (c, w) = typing(size, MANUAL);
        scale_to(&c, scale);
        cursor(&c, &w, 200, 100);
        // 한, then ㅁ alone.
        for (codes, name) in [(&[34, 37, 31][..], "han"), (&[57, 30][..], "symbols")] {
            for &code in codes {
                c.key(code);
            }
            c.key(HANJA);
            wait_for("the list", || c.state().hanja);
            c.keep_still(&format!("hanja-{name}-{scale}x"));
            c.key(1);
        }
    }
}

#[test]
fn the_strip_on_the_input_pad_is_tapped_and_scrolled_there() {
    let c = Compositor::new("1280x800").config("version = 1\n").start();
    c.send(Request::OutputAdd {
        size: [1920, 1080],
        scale: None,
    });
    wait_for("the monitor", || {
        (c.outputs().outputs.len() == 2).then_some(())
    });
    c.send(Request::InputPad(true));
    wait_for("the keyboard up on the pad", || c.state().osk.then_some(()));
    let w = TestWindow::open_typing_as(&c.wayland, "test.typing", 0xff202020, Typing::Silent);
    wait_for("text input entered", || {
        w.text.entered.load(Ordering::Relaxed).then_some(())
    });
    strip_on(&c);
    let mut given = mixed(30);
    given.focus = Some(0);
    show(&c, Some(&given), "ja");
    c.wait_still();
    let s = shown(&c);
    assert_eq!(s.view, CandidatesView::Strip);
    c.keep_still("strip-input-pad");
    c.tap_rect(s.rows[2].rect);
    asked(&c, CandidatesAsked::Pick(2));
    let y = f64::from(s.rows[0].rect[1]) + STRIP / 2.0;
    c.replay_finger(&drag(c.at_px((900.0, y)), c.at_px((300.0, y)), 160));
    c.wait_still();
    assert!(shown(&c).rows[0].id > 0);
}
