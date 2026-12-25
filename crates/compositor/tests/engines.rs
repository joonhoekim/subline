//! Japanese and Chinese through `subline-ime`: its life, what its engine composes, its candidates,
//! its boards, and what it is never asked. The engine is the made-up one of `crates/ime`, which
//! writes down what it is asked; the last tests are for the real ones, where SUBLINE_IME_DATA has
//! them. With SUBLINE_CHECK_SHOTS=<dir> each picture is kept there.

mod common;

use std::{
    path::{Path, PathBuf},
    sync::{Arc, atomic::Ordering},
    time::{Duration, Instant},
};

use common::{
    Compositor,
    client::{Ask, ContentHint, ContentPurpose, Heard, Moment, TestWindow},
    keys, skipped, wait_for,
};
use subline_ime::{Engine, Request as Asked};
use subline_ipc::{
    Action, CandidatesState, CandidatesView, ControlHit, EngineStage, Request, Response, View,
};
use subline_osk_layout::{
    Action as OskAction, Arrangement, BUILT_IN, BoardId, Form, Key, Keymap, Language, Layer,
    Letters, Style, View as Laid,
};

const ESC: u32 = 1;
const BACKSPACE: u32 = 14;
const ENTER: u32 = 28;
const SPACE: u32 = 57;
const SHIFT: u32 = 42;
const ONE: u32 = 2;
const SLASH: u32 = 53;
const A: u32 = 30;
const B: u32 = 48;
const C: u32 = 46;
const Z: u32 = 44;

const PLAIN: (ContentHint, ContentPurpose) = (ContentHint::None, ContentPurpose::Normal);
const PASSWORD: (ContentHint, ContentPurpose) = (ContentHint::None, ContentPurpose::Password);
const TERMINAL: (ContentHint, ContentPurpose) = (ContentHint::None, ContentPurpose::Terminal);

/// Where the made-up engine of one test writes what it is asked.
struct Record(PathBuf);

impl Record {
    fn new() -> Self {
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let name = format!(
            "subline-asked-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        );
        let path = std::env::temp_dir().join(name);
        let _ = std::fs::remove_file(&path);
        Self(path)
    }

    fn lines(&self) -> Vec<String> {
        let text = std::fs::read_to_string(&self.0).unwrap_or_default();
        text.lines().map(str::to_owned).collect()
    }

    /// How many helpers there were.
    fn begun(&self) -> usize {
        self.lines().iter().filter(|l| *l == "\"began\"").count()
    }

    fn asked(&self) -> Vec<Asked> {
        let lines = self.lines();
        let asked = lines.iter().filter(|l| *l != "\"began\"");
        asked.map(|l| serde_json::from_str(l).unwrap()).collect()
    }

    fn opened(&self) -> Vec<(String, bool)> {
        let asked = self.asked().into_iter();
        let opened = asked.filter_map(|a| match a {
            Asked::Open { engine, learn } => Some((engine.to_string(), learn)),
            _ => None,
        });
        opened.collect()
    }
}

impl Drop for Record {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

struct Desk {
    w: TestWindow,
    c: Compositor,
    record: Record,
}

fn desk(size: &str, config: &str, languages: &'static str, args: &[&str]) -> Desk {
    common::with_ime();
    let record = Record::new();
    let c = Compositor::new(size)
        .args(args)
        .envs(&[("SUBLINE_IME_FAKE", &record.0)])
        .config(config)
        .languages(languages)
        .start();
    let w = TestWindow::open_typing(&c.wayland, "test.typing", 0xff202020);
    wait_for("text input entered", || {
        w.text.entered.load(Ordering::Relaxed).then_some(())
    });
    c.wait_still();
    Desk { w, c, record }
}

/// With a hardware keyboard, and the first language ready.
fn typing(languages: &'static str) -> Desk {
    typing_with("version = 1\n", languages)
}

fn typing_with(config: &str, languages: &'static str) -> Desk {
    let d = desk("1280x800", config, languages, &["--physical-keyboard"]);
    ready(&d.c);
    d
}

fn stage(c: &Compositor, want: EngineStage) {
    wait_for(&format!("the engine {want:?}"), || {
        (c.state().engine == Some(want)).then_some(())
    });
}

fn ready(c: &Compositor) {
    stage(c, EngineStage::Ready);
}

fn types(c: &Compositor, codes: &[u32]) {
    for &code in codes {
        c.key(code);
    }
}

fn shifted(c: &Compositor, code: u32) {
    c.key_set(SHIFT, true);
    c.key(code);
    c.key_set(SHIFT, false);
}

/// Waits until `now` gives `want`, and tells what it gave if it never does.
fn comes_to(what: &str, want: &str, now: impl Fn() -> String) {
    let until = Instant::now() + Duration::from_secs(10);
    while now() != want {
        assert!(Instant::now() < until, "{what}: {:?}, not {want:?}", now());
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn preedit(w: &TestWindow, want: &str) {
    comes_to("composed", want, || w.text.preedit.lock().unwrap().clone());
}

fn committed(w: &TestWindow, want: &str) {
    comes_to("typed", want, || w.text.committed.lock().unwrap().clone());
}

/// What the app read from the keys themselves.
fn keyed(w: &TestWindow, want: &str) {
    comes_to("by keys", want, || w.text.typed.lock().unwrap().clone());
}

fn candidates(c: &Compositor, first: &str) -> CandidatesState {
    let until = Instant::now() + Duration::from_secs(10);
    loop {
        let now = c.state().candidates;
        if let Some(s) = &now
            && s.rows.iter().any(|r| r.text == first)
        {
            return s.clone();
        }
        assert!(Instant::now() < until, "no candidate {first}: {now:?}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn no_candidates(c: &Compositor) {
    wait_for("no candidates", || {
        c.state().candidates.is_none().then_some(())
    });
}

fn tap_candidate(c: &Compositor, text: &str) {
    let s = candidates(c, text);
    let row = s.rows.iter().find(|r| r.text == text).unwrap();
    c.tap_rect(row.rect);
}

/// The processes `subline-ime` of this compositor.
fn helpers(c: &Compositor) -> Vec<i32> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir("/proc").unwrap().flatten() {
        let Some(pid) = entry.file_name().to_str().and_then(|n| n.parse().ok()) else {
            continue;
        };
        let stat = std::fs::read_to_string(entry.path().join("stat")).unwrap_or_default();
        let Some((name, rest)) = stat.rsplit_once(") ") else {
            continue;
        };
        let mut rest = rest.split(' ');
        let alive = rest.next() != Some("Z");
        let parent = rest.next().and_then(|p| p.parse::<u32>().ok());
        if alive && name.ends_with("(subline-ime") && parent == Some(c.pid()) {
            found.push(pid);
        }
    }
    found
}

/// The one helper stops answering without ending.
fn freeze(c: &Compositor) {
    let pids = helpers(c);
    let [pid] = pids[..] else {
        panic!("one helper: {pids:?}");
    };
    let status = std::process::Command::new("kill")
        .args(["-STOP", &pid.to_string()])
        .status();
    assert!(status.unwrap().success());
}

/// It is lost by the next key, a printable one.
fn crash(c: &Compositor) {
    shifted(c, ONE);
}

fn notes(c: &Compositor) -> Vec<(String, String)> {
    let list = c.state().notification_list.into_iter();
    list.map(|n| (n.summary, n.body)).collect()
}

fn language(c: &Compositor, id: &str) {
    c.send(Request::Language(id.into()));
}

#[test]
fn an_engine_composes_converts_and_picks() {
    let d = typing("ja@us");
    let (c, w) = (&d.c, &d.w);
    assert_eq!(d.record.opened(), [("mozc".to_owned(), true)]);
    types(c, &[A, B]);
    preedit(w, "AB");
    let s = candidates(c, "AB1");
    assert_eq!((s.view, s.rows.len()), (CandidatesView::List, 3));
    c.key(SPACE);
    preedit(w, "AB1");
    c.key(SPACE);
    preedit(w, "AB2");
    c.key(ENTER);
    committed(w, "AB2");
    preedit(w, "");
    no_candidates(c);
    // Inserts the one before and begins the next.
    types(c, &[A, SPACE, B]);
    committed(w, "AB2A1");
    preedit(w, "B");
    // By its number.
    c.key(ONE + 1);
    committed(w, "AB2A1B2");
    assert!(w.text.typed.lock().unwrap().is_empty());
}

#[test]
fn with_nothing_composed_the_engine_is_asked_about_letters_and_space_alone() {
    let d = typing("ja@us");
    let (c, w) = (&d.c, &d.w);
    let before = d.record.asked().len();
    types(c, &[ENTER, BACKSPACE, ESC, 105]);
    keyed(w, "\r\u{8}\u{1b}");
    assert_eq!(d.record.asked().len(), before);
    c.key(SPACE);
    wait_for("Space asked", || {
        (d.record.asked().len() == before + 1).then_some(())
    });
    keyed(w, "\r\u{8}\u{1b} ");
}

#[test]
fn a_click_on_a_candidate_picks_it_and_a_part_leaves_the_rest() {
    let d = typing("ja@us");
    let (c, w) = (&d.c, &d.w);
    types(c, &[A, B]);
    let s = candidates(c, "A*");
    let [x, y, width, height] = s.rows[2].rect;
    c.pointer_to(c.at_px((f64::from(x + width / 2), f64::from(y + height / 2))));
    c.click();
    preedit(w, "A*B");
    assert!(w.text.committed.lock().unwrap().is_empty());
    tap_candidate(c, "B2");
    committed(w, "A*B2");
    no_candidates(c);
    let heard = w.text.heard.lock().unwrap();
    assert!(!heard.contains(&Heard::Press), "neither press is the app's");
}

#[test]
fn more_candidates_come_as_the_list_turns_past_them() {
    let d = typing("ja@us");
    let c = &d.c;
    c.key(Z);
    let s = candidates(c, "Z1");
    assert_eq!((s.rows.len(), s.pages, s.more), (9, 1, true));
    let [x, y, width, height] = s.rows[4].rect;
    c.pointer_to(c.at_px((f64::from(x + width / 2), f64::from(y + height / 2))));
    c.send(Request::PointerAxis { dx: 0.0, dy: 40.0 });
    let s = candidates(c, "Z10");
    assert_eq!(s.page, 2);
    let more = |a: &Asked| matches!(a, Asked::More { count } if *count > 9);
    assert!(d.record.asked().iter().any(more));
    tap_candidate(c, "Z11");
    committed(&d.w, "Z11");
}

#[test]
fn the_helper_runs_from_the_first_use_until_no_language_has_an_engine() {
    let d = desk(
        "1280x800",
        "version = 1\n",
        "en, ja@us, zh-Hans",
        &["--physical-keyboard"],
    );
    let c = &d.c;
    types(c, &[A]);
    keyed(&d.w, "a");
    assert_eq!((c.state().engine, d.record.begun()), (None, 0));
    assert!(helpers(c).is_empty());
    language(c, "ja@us");
    ready(c);
    let first = helpers(c);
    assert_eq!(first.len(), 1);
    // Another engine of the list is of the same helper, and so is Latin between them.
    language(c, "zh-Hans");
    ready(c);
    types(c, &[A]);
    preedit(&d.w, "A");
    language(c, "en");
    committed(&d.w, "A");
    assert_eq!(helpers(c), first);
    let opened = d.record.opened();
    assert_eq!(opened.last().unwrap().0, "rime:luna_pinyin_simp");
    c.settings_write_bare("version = 1\n[keyboard]\nlanguages = \"en\"\n");
    wait_for("no helper", || helpers(c).is_empty().then_some(()));
    assert_eq!(d.record.begun(), 1);
}

#[test]
fn until_the_helper_is_ready_the_layout_types_and_nothing_waits() {
    common::with_ime();
    let record = Record::new();
    // Opening it to write waits for a reader, so the helper is not ready before there is one.
    let made = std::process::Command::new("mkfifo").arg(&record.0).status();
    assert!(made.unwrap().success());
    let c = Compositor::new("1280x800")
        .args(&["--physical-keyboard"])
        .envs(&[("SUBLINE_IME_FAKE", &record.0)])
        .languages("ja@us")
        .start();
    let w = TestWindow::open_typing(&c.wayland, "test.typing", 0xff202020);
    wait_for("text input entered", || {
        w.text.entered.load(Ordering::Relaxed).then_some(())
    });
    c.wait_still();
    types(&c, &[A, B]);
    keyed(&w, "ab");
    assert_eq!(c.state().engine, Some(EngineStage::Starting));
    let _reader = std::fs::File::open(&record.0).unwrap();
    ready(&c);
    c.key(C);
    preedit(&w, "C");
}

#[test]
fn a_crash_types_what_was_shown_then_the_letter_and_starts_anew() {
    let d = typing("ja@us");
    let (c, w) = (&d.c, &d.w);
    types(c, &[A, B]);
    preedit(w, "AB");
    crash(c);
    committed(w, "AB");
    preedit(w, "");
    keyed(w, "!");
    no_candidates(c);
    wait_for("another helper", || (d.record.begun() == 2).then_some(()));
    ready(c);
    c.key(C);
    preedit(w, "C");
    assert!(notes(c).is_empty());
}

#[test]
fn a_helper_that_does_not_answer_costs_one_deadline_and_not_the_letter() {
    let d = typing("ja@us");
    let (c, w) = (&d.c, &d.w);
    types(c, &[A, B]);
    preedit(w, "AB");
    let from = Instant::now();
    shifted(c, SLASH);
    keyed(w, "?");
    let took = from.elapsed();
    committed(w, "AB");
    assert!(took >= Duration::from_millis(200), "{took:?}");
    ready(c);
    assert_eq!(d.record.begun(), 2);
}

#[test]
fn a_space_or_enter_that_finds_the_engine_dead_is_dropped() {
    let d = typing("ja@us");
    let (c, w) = (&d.c, &d.w);
    for (key, want) in [(SPACE, "A"), (ENTER, "AA")] {
        c.key(A);
        preedit(w, "A");
        freeze(c);
        c.key(key);
        committed(w, want);
        ready(c);
    }
    c.key(A);
    preedit(w, "A");
    assert!(w.text.typed.lock().unwrap().is_empty());
}

#[test]
fn a_helper_killed_between_keys_leaves_what_it_had_shown() {
    let d = typing("ja@us");
    types(&d.c, &[A, B]);
    preedit(&d.w, "AB");
    let pid = helpers(&d.c)[0].to_string();
    let killed = std::process::Command::new("kill")
        .args(["-9", &pid])
        .status();
    assert!(killed.unwrap().success());
    committed(&d.w, "AB");
    preedit(&d.w, "");
    ready(&d.c);
}

#[test]
fn three_losses_in_a_minute_stop_it_until_the_language_is_chosen_again() {
    let d = typing("ja@us, en");
    let (c, w) = (&d.c, &d.w);
    for i in 1..=3 {
        c.key(A);
        preedit(w, "A");
        crash(c);
        committed(w, &"A".repeat(i));
        if i < 3 {
            ready(c);
        }
    }
    stage(c, EngineStage::Missing);
    assert_eq!(notes(c).len(), 1);
    c.key(B);
    keyed(w, "!!!b");
    assert_eq!((d.record.begun(), helpers(c).len()), (3, 0));
    language(c, "ja@us");
    ready(c);
    c.key(B);
    preedit(w, "B");
    assert_eq!(notes(c).len(), 1);
}

/// `end` interrupts a word half converted: it is typed as it shows, and the engine lets it go.
fn interrupted(languages: &'static str, end: impl FnOnce(&Compositor)) {
    let d = typing(languages);
    let (c, w) = (&d.c, &d.w);
    c.pointer_to((0.5, 0.8));
    types(c, &[A, B, SPACE]);
    preedit(w, "AB1");
    end(c);
    committed(w, "AB1");
    no_candidates(c);
    wait_for("a reset", || {
        (d.record.asked().last() == Some(&Asked::Reset)).then_some(())
    });
}

#[test]
fn a_click_ends_the_word() {
    interrupted("ja@us", Compositor::click);
}

#[test]
fn a_language_switch_ends_the_word() {
    interrupted("ja@us, en", |c| language(c, "en"));
}

#[test]
fn the_lock_ends_the_word() {
    interrupted("ja@us", |c| c.action(Action::Lock));
}

#[test]
fn going_home_ends_the_word() {
    interrupted("ja@us", |c| c.action(Action::Home));
}

#[test]
fn a_shortcut_ends_the_word_and_is_the_apps() {
    let d = typing("ja@us");
    types(&d.c, &[A, B]);
    preedit(&d.w, "AB");
    d.c.key_set(29, true);
    d.c.key(C);
    d.c.key_set(29, false);
    committed(&d.w, "AB");
    wait_for("Ctrl+C", || {
        d.w.text
            .keys
            .lock()
            .unwrap()
            .contains(&(C, true))
            .then_some(())
    });
    assert!(
        !d.record
            .asked()
            .iter()
            .any(|a| matches!(a, Asked::Key { sym, .. } if *sym == 'c' as u32))
    );
}

#[test]
fn another_field_of_the_app_gets_neither_the_word_nor_its_candidates() {
    let d = typing("ja@us");
    let (c, w) = (&d.c, &d.w);
    types(c, &[A, B]);
    let old = candidates(c, "AB1");
    w.ask_now(Ask::Field(Moment::Now, PLAIN));
    no_candidates(c);
    c.wait_still();
    c.tap_rect(old.rows[0].rect);
    c.wait_still();
    let asked = d.record.asked();
    assert!(!asked.iter().any(|a| matches!(a, Asked::Select { .. })));
    assert_eq!(asked.last(), Some(&Asked::Reset));
    // The app answers the press.
    w.ask_now(Ask::Field(Moment::Now, PLAIN));
    c.wait_still();
    c.key(C);
    preedit(w, "C");
    c.key(ENTER);
    committed(w, "C");
}

#[test]
fn nothing_typed_in_secret_reaches_the_helper() {
    let d = typing("ja@us");
    let (c, w) = (&d.c, &d.w);
    types(c, &[A]);
    preedit(w, "A");
    w.ask_now(Ask::Field(Moment::Now, PASSWORD));
    c.wait_still();
    let before = d.record.asked();
    types(c, &[B, C, SPACE, ENTER]);
    keyed(w, "bc \r");
    language(c, "ja@us");
    c.action(Action::Lock);
    wait_for("locked", || c.state().locked.then_some(()));
    types(c, &[B, C]);
    c.wait_still();
    assert_eq!(d.record.asked(), before);
    assert_eq!(c.state().candidates, None);
}

#[test]
fn a_field_that_turns_secret_as_a_button_lands_gets_no_key_into_the_engine() {
    let d = typing("ja@us");
    let (c, w) = (&d.c, &d.w);
    w.ask_now(Ask::Field(Moment::Pressed, PASSWORD));
    c.pointer_to((0.5, 0.4));
    let before = d.record.asked();
    c.click();
    types(c, &[B, C]);
    keyed(w, "bc");
    let keys = |asked: &[Asked]| {
        let keys = asked.iter().filter(|a| matches!(a, Asked::Key { .. }));
        keys.count()
    };
    assert_eq!(keys(&d.record.asked()), keys(&before));
}

#[test]
fn a_terminal_teaches_the_engine_nothing_and_neither_does_anything_with_learning_off() {
    let d = typing("ja@us");
    let (c, w) = (&d.c, &d.w);
    let learns = || d.record.opened().last().unwrap().1;
    assert!(learns());
    w.ask_now(Ask::Field(Moment::Now, TERMINAL));
    c.wait_still();
    c.key(A);
    preedit(w, "A");
    assert!(!learns());
    c.key(ENTER);
    committed(w, "A");
    w.ask_now(Ask::Field(Moment::Now, PLAIN));
    c.wait_still();
    c.key(A);
    preedit(w, "A");
    assert!(learns());
    c.key(ENTER);
    committed(w, "AA");
    c.configure("version = 1\n[keyboard]\nlearn = false\n");
    c.key(A);
    preedit(w, "A");
    assert!(!learns());
}

fn learned(c: &Compositor) -> PathBuf {
    c.data_home().join("subline/ime")
}

#[test]
fn forgetting_deletes_what_was_learned_and_the_engine_comes_back() {
    let d = typing("ja@us");
    let (c, w) = (&d.c, &d.w);
    let store = learned(c).join("mozc");
    std::fs::create_dir_all(&store).unwrap();
    std::fs::write(store.join("segment.db"), "x").unwrap();
    types(c, &[A, B]);
    preedit(w, "AB");
    assert_eq!(c.reply(Request::ForgetTyping), Ok(Response::Handled));
    assert!(!store.exists());
    committed(w, "AB");
    ready(c);
    assert_eq!(d.record.begun(), 2);
    c.key(C);
    preedit(w, "C");
}

#[test]
fn what_another_session_uses_is_not_deleted_and_it_says_so() {
    let d = typing("ja@us");
    let c = &d.c;
    // Until the helper of this session, which has the lock, is gone.
    c.settings_write_bare("version = 1\n[keyboard]\nlanguages = \"en\"\n");
    wait_for("no helper", || helpers(c).is_empty().then_some(()));
    let store = learned(c).join("mozc");
    std::fs::create_dir_all(&store).unwrap();
    let lock = std::fs::File::create(learned(c).join("lock")).unwrap();
    lock.lock().unwrap();
    let why = c.reply(Request::ForgetTyping).unwrap_err();
    assert!(why.starts_with("busy"), "{why}");
    assert!(store.exists());
}

#[test]
fn a_language_whose_engine_is_not_installed_types_its_layout_and_says_so_once() {
    common::with_ime();
    let nowhere = Path::new("/nonexistent");
    let c = Compositor::new("1280x800")
        .args(&["--physical-keyboard"])
        .envs(&[("SUBLINE_IME_DATA", nowhere)])
        .languages("ja@us, en")
        .start();
    let w = TestWindow::open_typing(&c.wayland, "test.typing", 0xff202020);
    stage(&c, EngineStage::Missing);
    c.wait_still();
    types(&c, &[A, B]);
    keyed(&w, "ab");
    let said = notes(&c);
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(said[0].1.contains("mozc-server"), "{said:?}");
    language(&c, "en");
    language(&c, "ja@us");
    stage(&c, EngineStage::Missing);
    assert_eq!(notes(&c).len(), 1);
}

fn found(c: &Compositor) -> Vec<String> {
    let Response::HomeFound(rows) = c.send(Request::HomeFound) else {
        panic!("home's rows");
    };
    rows.into_iter().map(|r| r.title).collect()
}

fn home(c: &Compositor) {
    wait_for("the cell view", || {
        (c.state().view == View::Cell).then_some(())
    });
    c.action(Action::Home);
    wait_for("home", || (c.state().view == View::Home).then_some(()));
    c.wait_still();
}

fn titled(c: &Compositor, title: &str) -> TestWindow {
    let spec = common::client::Spec {
        title: Some(title.to_owned()),
        ..Default::default()
    };
    let w = TestWindow::open_spec(&c.wayland, "test.titled", 0xff808080, spec);
    c.wait_still();
    w
}

#[test]
fn in_homes_search_the_first_enter_inserts_and_the_next_opens() {
    let d = typing("ja@us");
    let c = &d.c;
    let _window = titled(c, "AB1 there");
    home(c);
    types(c, &[A, B, SPACE]);
    let s = candidates(c, "AB1");
    assert_eq!(s.view, CandidatesView::List);
    c.keep_still("engine-home-search");
    c.key(ENTER);
    no_candidates(c);
    assert_eq!(c.state().view, View::Home, "inserted, not opened");
    wait_for("the window found", || {
        found(c).iter().any(|t| t == "AB1 there").then_some(())
    });
    c.key(ENTER);
    wait_for("the window", || {
        (c.state().view == View::Cell).then_some(())
    });
    assert!(d.w.text.committed.lock().unwrap().is_empty());
}

const MOBILE: &str = "version = 1\n[keyboard]\nstyle_portrait = \"mobile\"\n";
/// The strip's height.
const STRIP: f64 = 44.0;

/// The key showing `label` on the mobile keyboard, under the strip where there is one.
fn key(board: &str, label: &str, strip: f64) -> (f64, f64) {
    key_where(board, strip, |k| k.label == label)
}

fn key_of(board: &str, action: OskAction) -> (f64, f64) {
    key_where(board, STRIP, |k| k.action == action)
}

fn key_where(board: &str, strip: f64, pick: impl Fn(&Key) -> bool) -> (f64, f64) {
    let us = Arc::new(Keymap::us());
    let letters = match BUILT_IN.iter().find(|(id, _)| *id == board) {
        Some((id, text)) => {
            let id = BoardId::Language((*id).into());
            Letters::new(id, Language::parse(text).unwrap(), us)
        }
        None => Letters::of_keymap(us),
    };
    let arrangement = Arrangement {
        style: Style::Mobile,
        ..Arrangement::FULL
    };
    let laid = Laid {
        arrangement: &arrangement,
        letters: &letters,
        keys_only: false,
        form: Form::Full,
        size: (952.0, 250.0 - strip),
    };
    let keys = laid.keys(Layer::Letters);
    let key = keys.iter().find(|k| pick(k));
    let (x, y, w, h) = key.unwrap_or_else(|| panic!("no such key on {board}")).rect;
    (
        (x + w / 2.0) / 952.0,
        (keys::TOP + strip + y + h / 2.0) / 1520.0,
    )
}

fn board(languages: &'static str) -> Desk {
    let d = desk("952x1520", MOBILE, languages, &[]);
    wait_for("the keyboard", || d.c.state().osk.then_some(()));
    ready(&d.c);
    d.c.wait_still();
    d
}

#[test]
fn kana_flicked_are_the_engines_and_go_round() {
    let d = board("ja@us");
    let (c, w) = (&d.c, &d.w);
    c.keep_still("engine-flick");
    c.tap(key("ja-flick", "か", STRIP));
    preedit(w, "か");
    let (x, y) = key("ja-flick", "゛゜小", STRIP);
    c.tap((x, y));
    preedit(w, "が");
    let asked = d.record.asked();
    let end = &asked[asked.len() - 2..];
    assert_eq!(end, [Asked::Text { text: "か".into() }, Asked::CycleKana]);
    let s = wait_for("the strip", || c.state().candidates);
    assert_eq!(s.view, CandidatesView::Strip);
    c.keep_still("engine-strip");
    c.tap_rect(s.rows[0].rect);
    committed(w, "が1");
    // Nothing to turn round.
    c.tap((x, y));
    c.wait_still();
    assert!(!matches!(d.record.asked().last(), Some(Asked::CycleKana)));
}

fn menu(c: &Compositor, at: (f64, f64)) -> Vec<ControlHit> {
    c.replay_events(&[(0, 0, "down", at)]);
    c.wait_held();
    c.replay_events(&[(700_000, 0, "up", at)]);
    wait_for("the menu", || {
        Some(c.state().osk_menu).filter(|m| !m.is_empty())
    })
}

#[test]
fn the_language_keys_menu_changes_the_board_at_once_and_keeps_it() {
    let d = board("ja@us, en");
    let (c, w) = (&d.c, &d.w);
    let rows = menu(c, key_of("ja-flick", OskAction::Language));
    let names: Vec<&str> = rows.iter().map(|r| r.name.as_str()).collect();
    let want = ["language:ja", "language:en", "board:ja"];
    assert_eq!(names[..3], want);
    c.keep_still("engine-board-menu");
    c.tap_rect(rows[2].rect);
    wait_for("the choice kept", || {
        c.config_text().contains("ja=ja").then_some(())
    });
    c.wait_still();
    c.keep_still("engine-romaji");
    c.tap(key("ja", "q", STRIP));
    preedit(w, "Q");
    let rows = menu(c, key_of("ja", OskAction::Language));
    let back = rows.iter().find(|r| r.name == "board:ja-flick").unwrap();
    c.tap_rect(back.rect);
    wait_for("nothing kept", || {
        (!c.config_text().contains("ja=ja")).then_some(())
    });
    committed(w, "Q");
    c.wait_still();
    c.tap(key("ja-flick", "か", STRIP));
    preedit(w, "か");
}

#[test]
fn the_setting_chooses_a_board_and_one_it_does_not_know_leaves_the_first() {
    let d = board("ja@us");
    let (c, w) = (&d.c, &d.w);
    let boards = |text: &str| c.configure(&format!("{MOBILE}boards = \"{text}\"\n"));
    boards("ja@us = ja, ko=x");
    c.wait_still();
    c.keep_still("engine-romaji-set");
    c.tap(key("ja", "q", STRIP));
    preedit(w, "Q");
    boards("ja@us=none");
    c.wait_still();
    c.tap(key("ja-flick", "か", STRIP));
    preedit(w, "Qか");
}

#[test]
fn a_board_for_an_engine_that_is_gone_types_the_layouts_letters() {
    common::with_ime();
    let c = Compositor::new("952x1520")
        .envs(&[("SUBLINE_IME_DATA", Path::new("/nonexistent"))])
        .config(MOBILE)
        .languages("ja@us")
        .start();
    let w = TestWindow::open_typing(&c.wayland, "test.typing", 0xff202020);
    stage(&c, EngineStage::Missing);
    wait_for("the keyboard", || c.state().osk.then_some(()));
    c.wait_still();
    c.keep_still("engine-missing-board");
    c.tap(key("", "q", 0.0));
    wait_for("q", || {
        let typed = w.text.typed.lock().unwrap().clone();
        (typed + &w.text.committed.lock().unwrap() == "q").then_some(())
    });
}

/// The engines themselves, or nothing where there are none.
fn real(size: &str, languages: &'static str, args: &[&str]) -> Option<(Compositor, TestWindow)> {
    if std::env::var_os("SUBLINE_IME_DATA").is_none() {
        skipped("no SUBLINE_IME_DATA");
        return None;
    }
    common::with_ime();
    let c = Compositor::new(size)
        .args(args)
        .config(MOBILE)
        .languages(languages)
        .start();
    let w = TestWindow::open_typing(&c.wayland, "test.typing", 0xff202020);
    wait_for("text input entered", || {
        w.text.entered.load(Ordering::Relaxed).then_some(())
    });
    ready(&c);
    c.wait_still();
    Some((c, w))
}

const KEYS: &str = "qwertyuiop[]\nasdfghjkl;'\nzxcvbnm,./";

fn spelled(c: &Compositor, text: &str) {
    for ch in text.chars() {
        if ch == ' ' {
            c.key(SPACE);
            continue;
        }
        let digits = "1234567890-";
        let row = KEYS.lines().zip([16, 30, 44]);
        let mut rows = row.chain([(digits, 2)]);
        let code = rows.find_map(|(row, first)| Some(row.find(ch)? as u32 + first));
        c.key(code.unwrap_or_else(|| panic!("no key for {ch}")));
    }
}

#[test]
fn real_japanese_by_keys_in_an_app_and_in_homes_search() {
    let Some((c, w)) = real("1280x800", "ja@us", &["--physical-keyboard"]) else {
        return;
    };
    spelled(&c, "nihongo");
    preedit(&w, "にほんご");
    c.key(SPACE);
    preedit(&w, "日本語");
    c.key(SPACE);
    wait_for("the list", || c.state().candidates);
    c.keep_still("real-ja-list");
    c.key(ESC);
    c.key(ESC);
    c.key(ESC);
    preedit(&w, "");
    spelled(&c, "nihongo");
    c.key(SPACE);
    preedit(&w, "日本語");
    c.key(ENTER);
    committed(&w, "日本語");
    // The wide one, with nothing composed.
    c.key(SPACE);
    committed(&w, "日本語\u{3000}");
    let _window = titled(&c, "日本語の本");
    home(&c);
    spelled(&c, "nihongo");
    c.key(SPACE);
    c.keep_still("real-ja-home");
    c.key(ENTER);
    wait_for("the window found", || {
        found(&c).iter().any(|t| t == "日本語の本").then_some(())
    });
}

#[test]
fn real_japanese_by_the_twelve_keys() {
    let Some((c, w)) = real("952x1520", "ja@us", &[]) else {
        return;
    };
    wait_for("the keyboard", || c.state().osk.then_some(()));
    c.wait_still();
    // さくら: the first of its key, then two flicked up.
    c.tap(key("ja-flick", "さ", STRIP));
    preedit(&w, "さ");
    for (from, want) in [("か", "さく"), ("ら", "さくる")] {
        let (x, y) = key("ja-flick", from, STRIP);
        let up = (x, y - 0.05);
        c.replay_events(&[
            (0, 0, "down", (x, y)),
            (40_000, 0, "motion", (x, y - 0.03)),
            (80_000, 0, "motion", up),
            (120_000, 0, "up", up),
        ]);
        preedit(&w, want);
    }
    c.tap(key_of("ja-flick", OskAction::Backspace));
    preedit(&w, "さく");
    c.tap(key("ja-flick", "ら", STRIP));
    preedit(&w, "さくら");
    let s = wait_for("桜", || {
        let s = c.state().candidates?;
        s.rows.iter().any(|r| r.text == "桜").then_some(s)
    });
    assert_eq!(s.view, CandidatesView::Strip);
    c.keep_still("real-ja-strip");
    tap_candidate(&c, "桜");
    committed(&w, "桜");
}

/// `keys` typed, `want` among the candidates, picked with a tap.
fn chinese(languages: &'static str, keys: &str, want: &str) {
    let Some((c, w)) = real("1280x800", languages, &["--physical-keyboard"]) else {
        return;
    };
    spelled(&c, keys);
    candidates(&c, want);
    c.keep_still(&format!("real-{languages}"));
    tap_candidate(&c, want);
    // Some schemas keep what was picked open until Enter.
    if !w.text.preedit.lock().unwrap().is_empty() {
        c.key(ENTER);
    }
    committed(&w, want);
}

#[test]
fn real_pinyin() {
    chinese("zh-Hans", "zhongguo", "中国");
}

#[test]
fn real_bopomofo() {
    // ㄓㄨㄥ ㄍㄨㄛˊ
    chinese("zh-Hant", "5j/ eji6", "中國");
}

#[test]
fn real_jyutping() {
    chinese("yue", "hoenggong", "香港");
}

/// One key's way through the compositor with the engine of `language`, from the request to its
/// answer. Prints, asserts nothing about the machine: `--ignored --no-capture`.
#[test]
#[ignore = "measures"]
fn the_time_of_a_key() {
    for (language, text) in [
        ("en", "watashihanihongowobenkyoushiteimasu"),
        ("ja@us", "watashihanihongowobenkyoushiteimasu"),
        ("zh-Hans", "womenxianzaizaixuexizhongwen"),
        ("yue", "ngodeijigaahoksapgwongdungwaa"),
    ] {
        let Some((c, w)) = real_any(language) else {
            return;
        };
        let mut took = Vec::new();
        for _ in 0..12 {
            for ch in text.chars() {
                let from = Instant::now();
                spelled(&c, &ch.to_string());
                took.push(from.elapsed());
            }
            // They did go through the engine.
            if language != "en" {
                wait_for("a preedit", || {
                    (!w.text.preedit.lock().unwrap().is_empty()).then_some(())
                });
                assert_eq!(c.state().engine, Some(EngineStage::Ready));
                let typed = w.text.typed.lock().unwrap();
                let letters = typed.chars().filter(|c| !c.is_control()).count();
                assert_eq!(letters, 0, "{language}: typed past the engine");
            }
            c.key(ESC);
            c.key(ESC);
            c.key(ESC);
        }
        took.sort_unstable();
        let at = |p: usize| took[(took.len() - 1) * p / 100].as_secs_f64() * 1e3;
        println!(
            "{language}: {} keys, press and release: p50 {:.2} ms, p99 {:.2} ms, most {:.2} ms",
            took.len(),
            at(50),
            at(99),
            at(100)
        );
    }
}

fn real_any(language: &'static str) -> Option<(Compositor, TestWindow)> {
    if language != "en" {
        return real("1280x800", language, &["--physical-keyboard"]);
    }
    let c = Compositor::new("1280x800")
        .args(&["--physical-keyboard"])
        .languages(language)
        .start();
    let w = TestWindow::open_typing(&c.wayland, "test.typing", 0xff202020);
    c.wait_still();
    Some((c, w))
}

#[test]
fn every_engine_of_the_languages_is_one_the_helper_knows() {
    use subline_languages::{EngineMode, MethodId};
    for method in subline_languages::languages()
        .iter()
        .flat_map(|l| &l.methods)
    {
        if let MethodId::Engine(EngineMode::Rime(schema)) = method {
            let engine = Engine::Rime((*schema).into());
            assert_eq!(engine.to_string().parse().as_ref(), Ok(&engine));
        }
    }
}

#[test]
fn learning_turned_off_in_a_word_types_it_and_the_rest_is_not_learned() {
    let d = typing("ja@us");
    let (c, w) = (&d.c, &d.w);
    types(c, &[A, B]);
    preedit(w, "AB");
    c.configure("version = 1\n[keyboard]\nlanguages = \"ja@us\"\nlearn = false\n");
    c.key(C);
    preedit(w, "C");
    committed(w, "AB");
    let asked = d.record.asked();
    let last = |what: fn(&Asked) -> bool| asked.iter().rposition(what);
    let private = last(|a| matches!(a, Asked::Open { learn: false, .. }));
    assert!(private.is_some() && private < last(|a| matches!(a, Asked::Key { .. })));
}

/// Beside a compositor of its own a helper whose every answer comes late once `slow` is there.
struct SlowHelper(PathBuf);

impl SlowHelper {
    fn new() -> Self {
        common::with_ime();
        let binary = common::binary();
        let name = format!("slow-helper-{}", std::process::id());
        let dir = binary.with_file_name(name);
        std::fs::create_dir_all(&dir).unwrap();
        let slow = Self(dir);
        // The helper is looked for beside what runs: a link of its own, not a symbolic one.
        std::fs::hard_link(&binary, slow.compositor()).unwrap();
        let helper = slow.0.join("subline-ime");
        let script = format!(
            "#!/bin/sh\nPATH='{}'\n'{}' \"$@\" | while IFS= read -r line; do\n\
             [ -e '{}' ] && sleep 0.15\nprintf '%s\\n' \"$line\"\ndone\n",
            std::env::var("PATH").unwrap(),
            binary.with_file_name("subline-ime").display(),
            slow.flag().display(),
        );
        std::fs::write(&helper, script).unwrap();
        let mode = std::os::unix::fs::PermissionsExt::from_mode(0o755);
        std::fs::set_permissions(&helper, mode).unwrap();
        slow
    }

    fn compositor(&self) -> PathBuf {
        self.0.join("subline")
    }

    fn flag(&self) -> PathBuf {
        self.0.join("slow")
    }
}

impl Drop for SlowHelper {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Ending the word and opening the next engine: each answer alone is in time, both are not.
#[test]
fn a_language_switch_waits_for_one_deadline_alone() {
    let slow = SlowHelper::new();
    let record = Record::new();
    let bin = slow.compositor();
    let c = Compositor::new("1280x800")
        .args(&["--physical-keyboard"])
        .envs(&[("SUBLINE_IME_FAKE", &record.0)])
        .bin(&bin)
        .languages("ja@us, zh-Hans")
        .start();
    let w = TestWindow::open_typing(&c.wayland, "test.typing", 0xff202020);
    wait_for("text input entered", || {
        w.text.entered.load(Ordering::Relaxed).then_some(())
    });
    ready(&c);
    c.wait_still();
    types(&c, &[A, B]);
    preedit(&w, "AB");
    std::fs::write(slow.flag(), "").unwrap();
    c.action(Action::NextLanguage);
    committed(&w, "AB");
    wait_for("the helper given up and begun anew", || {
        (record.begun() == 2).then_some(())
    });
}
