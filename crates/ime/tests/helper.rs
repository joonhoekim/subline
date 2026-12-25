//! `subline-ime` with its made-up engine, through `Link`.

mod common;

use common::*;
use std::time::{Duration, Instant};
use subline_ime::{Engine, Kind, Link, Lost, Request, Start};

fn fake(home: &Home) -> Typist {
    let mut typist = Typist::start(home, &[], true);
    typist.ask(&Request::Open {
        engine: Engine::Mozc,
        learn: true,
    });
    typist
}

#[test]
fn typing_gives_a_preedit_and_candidates() {
    let home = Home::new("typing");
    let mut typist = fake(&home);
    typist.keys("ab");
    assert_eq!(typist.kinds(), [("AB", Kind::Plain)]);
    assert_eq!(typist.texts(), ["AB1", "AB2", "A*"]);
    assert_eq!(
        (typist.shown.rest.as_str(), typist.shown.handled),
        ("AB", true)
    );
}

#[test]
fn a_reply_can_insert_and_begin_anew_at_once() {
    let home = Home::new("both");
    let mut typist = fake(&home);
    typist.keys("a ");
    assert_eq!(typist.kinds(), [("A1", Kind::Active)]);
    assert_eq!(typist.keys("b"), "A1");
    assert_eq!(typist.text(), "B");
}

#[test]
fn a_candidate_may_be_for_a_part() {
    let home = Home::new("part");
    let mut typist = fake(&home);
    typist.keys("ab");
    let id = typist.id_of("A*");
    typist.ask(&Request::Select { id });
    assert_eq!(typist.shown.commit, "");
    assert_eq!(
        typist.kinds(),
        [("A*", Kind::Converted), ("B", Kind::Plain)]
    );
    assert_eq!(typist.keys("1"), "A*B1");
    assert_eq!(typist.text(), "");
}

#[test]
fn a_key_that_ends_the_composition_is_the_applications() {
    let home = Home::new("ends");
    let mut typist = fake(&home);
    assert_eq!(typist.keys("a."), "A");
    assert!(!typist.shown.handled);
    typist.press(RETURN, false);
    assert!(!typist.shown.handled);
}

#[test]
fn kana_go_round() {
    let home = Home::new("kana");
    let mut typist = fake(&home);
    typist.ask(&Request::Text { text: "か".into() });
    typist.ask(&Request::CycleKana);
    assert_eq!(typist.text(), "が");
}

#[test]
fn a_refused_schema_leaves_the_helper_alive_and_empty() {
    let home = Home::new("refused");
    let mut typist = fake(&home);
    typist.keys("ab");
    typist.ask(&Request::Open {
        engine: Engine::Rime("none".into()),
        learn: true,
    });
    assert!(typist.link.trouble().is_some());
    assert_eq!(typist.text(), "");
    typist.press('a' as u32, false);
    assert!(typist.link.trouble().is_some(), "no engine is open");
    typist.ask(&Request::Open {
        engine: Engine::Mozc,
        learn: true,
    });
    assert_eq!(typist.link.trouble(), None);
    typist.keys("a");
    assert_eq!(typist.text(), "A");
}

#[test]
fn a_crash_is_a_loss_and_the_next_helper_starts_empty() {
    let home = Home::new("crash");
    let mut typist = fake(&home);
    typist.keys("ab");
    let crash = Request::Key {
        sym: '!' as u32,
        shift: true,
        us: Some('1'),
    };
    let deadline = Instant::now() + LONG;
    assert_eq!(typist.link.ask(&crash, deadline), Err(Lost::Gone));
    assert!(typist.link.fd().is_none());
    assert_eq!(typist.link.ready(), Err(Lost::Gone));
    let mut typist = fake(&home);
    typist.keys("c");
    assert_eq!(typist.text(), "C");
}

#[test]
fn a_helper_that_hangs_costs_the_deadline_and_is_killed() {
    let home = Home::new("hang");
    let mut typist = fake(&home);
    let process = Process::open(typist.link.pid().unwrap());
    let hang = Request::Key {
        sym: '?' as u32,
        shift: true,
        us: Some('/'),
    };
    let deadline = Instant::now() + Duration::from_millis(200);
    assert_eq!(typist.link.ask(&hang, deadline), Err(Lost::Late));
    assert!(Instant::now() >= deadline);
    process.wait_gone();
}

#[test]
fn a_helper_killed_while_idle_wakes_the_descriptor() {
    let home = Home::new("idle");
    let mut typist = fake(&home);
    Process::open(typist.link.pid().unwrap()).kill();
    poll(std::os::fd::AsRawFd::as_raw_fd(&typist.link.fd().unwrap()));
    assert_eq!(typist.link.ready(), Err(Lost::Gone));
}

#[test]
fn a_program_that_is_not_there_does_not_start() {
    let start = Start {
        program: "/nonexistent/subline-ime".into(),
        ..Start::default()
    };
    assert!(Link::start(&start).is_err());
}

#[test]
fn a_dropped_link_ends_the_helper_and_its_temporary_profile() {
    let home = Home::new("dropped");
    let typist = fake(&home);
    let left = || std::fs::read_dir(home.temporary()).unwrap().count();
    assert_eq!(left(), 1);
    typist.leave();
    assert_eq!(left(), 0);
}

#[test]
fn what_others_keep_beside_a_temporary_profile_stays() {
    let home = Home::new("beside");
    let backup = home.run().join("subline-ime-backup");
    std::fs::create_dir(&backup).unwrap();
    std::fs::write(backup.join("lock"), "").unwrap();
    fake(&home).leave();
    assert!(exists(&backup.join("lock")));
}

#[test]
fn a_killed_parent_takes_the_helper_with_it() {
    dies_with_its_parent(&Home::new("parent"), "--fake", &["subline-ime"]);
}

#[test]
fn forgetting_deletes_all_that_was_learned_but_waits_for_no_other_session() {
    use std::os::unix::fs::PermissionsExt;
    let home = Home::new("forget");
    assert!(home.command(&["--forget"]).status.success(), "nothing yet");
    let learned = home.learned();
    std::fs::create_dir_all(learned.join("rime/x.userdb")).unwrap();
    std::fs::write(learned.join("rime/x.userdb/log"), "x").unwrap();
    std::fs::write(learned.join("not-ours"), "x").unwrap();

    let lock = std::fs::File::create(learned.join("lock")).unwrap();
    lock.lock().unwrap();
    let busy = home.command(&["--forget"]);
    assert_eq!(busy.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&busy.stderr).contains("busy"));
    assert!(exists(&learned.join("rime/x.userdb/log")));

    drop(lock);
    assert!(home.command(&["--forget"]).status.success());
    assert!(!exists(&learned.join("rime")));
    assert!(exists(&learned.join("not-ours")));
    let mode = std::fs::metadata(&learned).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o700);
}

#[test]
fn what_an_engine_prints_as_it_dies_goes_nowhere() {
    let home = Home::new("stderr");
    let typist = fake(&home);
    let pid = typist.link.pid().unwrap();
    let stderr = std::fs::read_link(format!("/proc/{pid}/fd/2")).unwrap();
    assert_eq!(stderr, std::path::Path::new("/dev/null"));
}

#[test]
fn more_candidates_are_told_when_asked_for() {
    let home = Home::new("more");
    let mut typist = fake(&home);
    typist.keys("z");
    assert_eq!(typist.texts().len(), 9);
    assert!(typist.shown.candidates.as_ref().unwrap().more);
    typist.ask(&Request::More { count: 40 });
    assert_eq!(typist.texts().len(), 40);
    assert!(!typist.shown.candidates.as_ref().unwrap().more);
}
