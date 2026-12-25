//! The symbols panel: a symbol is looked for by its name or by its group and typed into the app,
//! or put on the clipboard where the app takes no text.

mod common;

use std::sync::atomic::Ordering;

use common::{
    Compositor,
    client::{TestWindow, Typing},
    wait_for,
};
use subline_ipc::{Action, SymbolsState};

const ESC: u32 = 1;
const TAB: u32 = 15;
const ENTER: u32 = 28;
const CTRL: u32 = 29;
const DOT: u32 = 52;
const RIGHT: u32 = 106;
const DOWN: u32 = 108;
const SUPER: u32 = 125;
/// 당구장, another name of ※, typed in 2-bul.
const BILLIARDS: [u32; 8] = [18, 37, 32, 19, 49, 17, 37, 32];

fn typing(typing: Typing) -> (Compositor, TestWindow) {
    let c = Compositor::korean("1280x800").start();
    let w = TestWindow::open_typing_as(&c.wayland, "test.typing", 0xff202020, typing);
    wait_for("text input entered", || {
        w.text.entered.load(Ordering::Relaxed).then_some(())
    });
    c.wait_still();
    (c, w)
}

fn open(c: &Compositor) -> SymbolsState {
    c.keys(&[SUPER, DOT]);
    wait_for("the symbols out", || c.state().symbols)
}

fn found(c: &Compositor, filter: &str) -> SymbolsState {
    wait_for(filter, || c.state().symbols.filter(|s| s.filter == filter))
}

fn closed(c: &Compositor) {
    c.wait_still();
    assert!(c.state().symbols.is_none(), "the panel closed");
}

fn committed(w: &TestWindow, text: &str) {
    wait_for(text, || {
        (*w.text.committed.lock().unwrap() == text).then_some(())
    });
}

fn chosen(s: &SymbolsState) -> &str {
    &s.cells.iter().find(|c| c.chosen).expect("one chosen").text
}

fn cell(s: &SymbolsState, text: &str) -> [i32; 4] {
    s.cells.iter().find(|c| c.text == text).expect(text).rect
}

fn kept(c: &Compositor) -> Option<Vec<String>> {
    let text = std::fs::read_to_string(c.dir().join("subline/symbols.json")).ok()?;
    Some(serde_json::from_str(&text).unwrap())
}

#[test]
fn a_symbol_is_looked_for_in_korean_and_typed_into_the_app() {
    let (c, w) = typing(Typing::Silent);
    let all = open(&c);
    assert!(all.count > 1000, "{} symbols", all.count);
    assert!(all.groups.iter().any(|g| g.name == "arrows"));
    c.keep_still("symbols");
    for code in BILLIARDS {
        c.key(code);
    }
    let s = found(&c, "당구장");
    assert_eq!((chosen(&s), s.name.as_str()), ("※", "참고표"));
    c.keep_still("symbols-found");
    c.key(ENTER);
    committed(&w, "※");
    closed(&c);
    assert!(
        w.text.keys.lock().unwrap().iter().all(|(k, _)| *k == SUPER),
        "what is typed to look for one is not the app's"
    );
    assert_eq!(kept(&c), Some(vec!["※".to_owned()]));

    let s = open(&c);
    assert_eq!(s.filter, "", "it opens empty");
    assert_eq!(s.groups[0].name, "recent");
    assert_eq!(chosen(&s), "※", "the one used last is chosen first");
    c.key(ESC);
    closed(&c);
}

#[test]
fn ctrl_enter_leaves_the_panel_for_another() {
    let (c, w) = typing(Typing::Silent);
    open(&c);
    // 별: ㅂ ㅕ ㄹ.
    for code in [16, 22, 33] {
        c.key(code);
    }
    let first = chosen(&found(&c, "별")).to_owned();
    c.keys(&[CTRL, ENTER]);
    committed(&w, &first);
    let s = c.state().symbols.expect("it stays");
    assert_eq!(chosen(&s), first, "nothing moved");
    c.key(RIGHT);
    let next = wait_for("the next chosen", || {
        let s = c.state().symbols?;
        (chosen(&s) != first).then(|| chosen(&s).to_owned())
    });
    c.key(ENTER);
    committed(&w, &format!("{first}{next}"));
    closed(&c);
}

#[test]
fn a_finger_types_several_and_the_pointer_one() {
    let (c, w) = typing(Typing::Silent);
    let s = open(&c);
    let arrows = s.groups.iter().find(|g| g.name == "arrows").unwrap().rect;
    c.tap_rect(arrows);
    c.wait_still();
    let s = c.state().symbols.unwrap();
    c.tap_rect(cell(&s, "→"));
    committed(&w, "→");
    c.tap_rect(cell(&s, "←"));
    committed(&w, "→←");
    let [x, y, width, height] = cell(&s, "↑");
    assert!(c.state().symbols.is_some(), "a finger leaves it out");
    c.pointer_to(c.at_px(((x + width / 2) as f64, (y + height / 2) as f64)));
    c.click();
    committed(&w, "→←↑");
    closed(&c);
}

#[test]
fn the_keys_go_by_symbol_row_and_group() {
    let (c, _w) = typing(Typing::Silent);
    let s = open(&c);
    let first = chosen(&s).to_owned();
    let columns = s.cells.iter().filter(|c| c.rect[1] == s.cells[0].rect[1]);
    let below = s.cells[columns.count()].text.clone();
    c.key(DOWN);
    c.wait_still();
    assert_eq!(chosen(&c.state().symbols.unwrap()), below);
    c.key(TAB);
    c.wait_still();
    let s = c.state().symbols.unwrap();
    assert_eq!(
        chosen(&s),
        s.cells[0].text,
        "the next group's first, on top"
    );
    assert_ne!(chosen(&s), first);
    c.keys(&[42, TAB]);
    c.wait_still();
    assert_eq!(chosen(&c.state().symbols.unwrap()), first);
}

#[test]
fn an_app_that_takes_no_text_gets_the_symbol_on_the_clipboard() {
    let c = Compositor::korean("1280x800").start();
    let _w = c.open("test.keys", 0xff202020);
    open(&c);
    for code in BILLIARDS {
        c.key(code);
    }
    found(&c, "당구장");
    c.key(ENTER);
    closed(&c);
    let copied = match c.send(subline_ipc::Request::ClipboardList) {
        subline_ipc::Response::Clipboard(entries) => entries[0].text.clone(),
        other => panic!("unexpected {other:?}"),
    };
    assert_eq!(copied, "※");
    c.keep_still("symbols-copied");
}

#[test]
fn a_symbol_of_a_password_is_not_remembered() {
    let (c, w) = typing(Typing::Password);
    open(&c);
    c.key(ENTER);
    wait_for("typed", || {
        (!w.text.committed.lock().unwrap().is_empty()).then_some(())
    });
    closed(&c);
    assert_eq!(kept(&c), None);
    assert_ne!(open(&c).groups[0].name, "recent");
}

#[test]
fn it_opens_from_the_action_and_closes_with_it() {
    let (c, _w) = typing(Typing::Silent);
    c.action(Action::Symbols);
    wait_for("the symbols out", || c.state().symbols);
    c.action(Action::Symbols);
    closed(&c);
}
