//! The real engines, through `Link`. They run where SUBLINE_IME_DATA names a directory with them
//! (docs/install.md), and say that they were skipped anywhere else.

mod common;

use common::*;
use std::time::{Duration, Instant};
use subline_ime::{Engine, Kind, Link, Lost, Probe, Request, Start};

macro_rules! needs_engines {
    () => {
        if std::env::var_os("SUBLINE_IME_DATA").is_none() {
            eprintln!("SKIPPED: SUBLINE_IME_DATA names no directory with the engines");
            return;
        }
    };
}

/// Debian has no Cantonese. SUBLINE_IME_ALL says that all are to be there.
fn has(engine: &Engine) -> bool {
    let Engine::Rime(schema) = engine else {
        return true;
    };
    let data = std::path::PathBuf::from(std::env::var_os("SUBLINE_IME_DATA").unwrap());
    let has = exists(&data.join(format!("rime/build/{schema}.schema.yaml")));
    assert!(has || std::env::var_os("SUBLINE_IME_ALL").is_none());
    if !has {
        eprintln!("SKIPPED: {engine} is not installed");
    }
    has
}

fn rime(schema: &str) -> Engine {
    Engine::Rime(schema.into())
}

fn select(typist: &mut Typist, text: &str) -> String {
    let id = typist.id_of(text);
    typist.ask(&Request::Select { id }).commit.clone()
}

#[test]
fn japanese_converts_on_space_and_picks_by_digit_once_there_is_a_list() {
    needs_engines!();
    let home = Home::new("ja");
    let mut typist = Typist::open(&home, Engine::Mozc, false);
    typist.keys("nihongo");
    assert_eq!(typist.kinds(), [("にほんご", Kind::Plain)]);
    assert!(typist.texts().contains(&"日本語"), "suggested");
    assert!(typist.items().iter().all(|item| item.label.is_empty()));

    typist.keys(" ");
    assert_eq!(typist.kinds(), [("日本語", Kind::Active)]);
    assert_eq!(typist.shown.preedit.cursor, "日本語".len());
    // A digit would be text now.
    assert!(typist.items().iter().all(|item| item.label.is_empty()));

    typist.keys(" ");
    assert_eq!(typist.items()[2].label, "3");
    let third = typist.items()[2].text.clone();
    assert_eq!(typist.keys("3"), "");
    assert_eq!(typist.text(), third);
    assert_eq!(typist.press(RETURN, false).commit, third);
    assert_eq!(typist.text(), "");
}

#[test]
fn japanese_segments_move_and_change_size() {
    needs_engines!();
    let home = Home::new("segments");
    let mut typist = Typist::open(&home, Engine::Mozc, false);
    typist.keys("watashinonamaehanakanodesu ");
    let kinds = |typist: &Typist| -> Vec<Kind> {
        typist.kinds().into_iter().map(|(_, kind)| kind).collect()
    };
    let first = typist.shown.preedit.segments[0].text.clone();
    assert_eq!(kinds(&typist)[..2], [Kind::Active, Kind::Converted]);
    typist.press(RIGHT, true);
    assert!(typist.shown.preedit.segments[0].text.len() > first.len());
    typist.press(LEFT, true);
    assert_eq!(typist.shown.preedit.segments[0].text, first);
    typist.press(RIGHT, false);
    assert_eq!(kinds(&typist)[..2], [Kind::Converted, Kind::Active]);

    // A tap inserts up to the part it is for.
    let second = typist.items()[1].text.clone();
    assert_eq!(select(&mut typist, &second), first + &second);
    assert!(!typist.text().is_empty());
}

#[test]
fn a_letter_after_a_conversion_inserts_it_and_begins_anew() {
    needs_engines!();
    let home = Home::new("anew");
    let mut typist = Typist::open(&home, Engine::Mozc, false);
    typist.keys("nihongo ");
    assert_eq!(typist.keys("a"), "日本語");
    assert_eq!(
        (typist.text().as_str(), typist.shown.rest.as_str()),
        ("あ", "あ")
    );
    assert_eq!(typist.press(RETURN, false).commit, "あ");
}

#[test]
fn more_candidates_do_not_move_the_focus() {
    needs_engines!();
    let home = Home::new("more");
    for (engine, keys) in [(Engine::Mozc, "kikan  "), (rime("luna_pinyin_simp"), "shi")] {
        let mut typist = Typist::open(&home, engine, false);
        typist.keys(keys);
        let before = typist.shown.candidates.clone().unwrap();
        assert!(before.more);
        assert_eq!(before.items.len(), before.page);
        typist.ask(&Request::More { count: 25 });
        let after = typist.shown.candidates.clone().unwrap();
        assert!(after.items.len() > before.page);
        assert_eq!(after.items[..before.page], before.items);
        assert_eq!(after.focus, before.focus);
        assert_eq!(after.items[before.page].label, "", "only a page has keys");
        typist.leave();
    }
}

#[test]
fn kana_go_in_as_they_are_and_change_their_form() {
    needs_engines!();
    let home = Home::new("flick");
    let mut typist = Typist::open(&home, Engine::Mozc, false);
    let text = |text: &str| Request::Text { text: text.into() };
    typist.ask(&text("か"));
    typist.ask(&Request::CycleKana);
    typist.ask(&text("つ"));
    typist.ask(&Request::CycleKana);
    typist.ask(&text("こう"));
    assert_eq!(typist.text(), "がっこう");
    assert!(typist.texts().contains(&"学校"));
    assert_eq!(select(&mut typist, "学校"), "学校");
    typist.ask(&Request::CycleKana);
    assert!(!typist.shown.handled, "there is no kana");
}

#[test]
fn mozc_stays_in_hiragana() {
    needs_engines!();
    let home = Home::new("mode");
    let mut typist = Typist::open(&home, Engine::Mozc, false);
    // Eisu, Zenkaku/Hankaku, Hiragana/Katakana, Katakana, Muhenkan, Henkan.
    for sym in [0xff30, 0xff2a, 0xff27, 0xff26, 0xff22, 0xff23] {
        assert!(!typist.press(sym, false).handled);
        typist.keys("a");
        assert_eq!(typist.text(), "あ", "after {sym:x}");
        if sym != 0xff22 && sym != 0xff23 {
            assert!(
                typist.press(sym, false).handled,
                "kept from the application"
            );
            assert_eq!(typist.text(), "あ");
        }
        typist.ask(&Request::Reset);
    }
    typist.keys("Go");
    assert_eq!(typist.press(RETURN, false).commit, "Go");
    typist.keys("a");
    assert_eq!(typist.text(), "あ");
}

#[test]
fn keys_with_nothing_composed_are_the_applications() {
    needs_engines!();
    let home = Home::new("none");
    for engine in [Engine::Mozc, rime("luna_pinyin_simp"), rime("bopomofo_tw")] {
        let mut typist = Typist::open(&home, engine, false);
        for sym in [RETURN, ESCAPE, BACKSPACE, LEFT, RIGHT, 0xffb1] {
            let shown = typist.press(sym, false);
            assert!(!shown.handled && shown.commit.is_empty(), "{sym:x}");
        }
        typist.leave();
    }
}

#[test]
fn simplified_pinyin_gives_simplified_characters() {
    needs_engines!();
    let home = Home::new("hans");
    let mut typist = Typist::open(&home, rime("luna_pinyin_simp"), false);
    typist.keys("zhongguo");
    assert_eq!(typist.text(), "zhong guo");
    assert_eq!(typist.shown.rest, "zhongguo");
    assert_eq!(typist.items()[0].text, "中国");
    assert_eq!(typist.items()[0].label, "1");
    assert!(!typist.texts().contains(&"中國"));
    assert_eq!(typist.keys(" "), "中国");
}

#[test]
fn a_choice_for_a_part_is_kept_when_interrupted() {
    needs_engines!();
    let home = Home::new("partial");
    let mut typist = Typist::open(&home, rime("luna_pinyin_simp"), false);
    typist.keys("zhongguoren");
    assert_eq!(select(&mut typist, "种过"), "");
    assert_eq!(
        typist.kinds(),
        [("种过", Kind::Converted), ("ren", Kind::Active)]
    );
    assert_eq!(typist.shown.rest, "种过ren");
    typist.ask(&Request::Reset);
    typist.keys("ni");
    assert_eq!(typist.shown.rest, "ni");
}

#[test]
fn bopomofo_is_kept_as_converted_when_interrupted() {
    needs_engines!();
    let home = Home::new("bopomofo");
    let mut typist = Typist::open(&home, rime("bopomofo_tw"), false);
    typist.keys("5j/ eji6");
    assert_eq!(typist.shown.rest, "ㄓㄨㄥˉㄍㄨㄛˊ");
    assert_eq!(typist.items()[0].text, "中國");
    assert_eq!(typist.keys(" "), "");
    assert_eq!(typist.kinds(), [("中國", Kind::Converted)]);
    assert_eq!(typist.shown.rest, "中國");
    assert_eq!(typist.press(RETURN, false).commit, "中國");
}

#[test]
fn the_label_of_a_bopomofo_candidate_is_the_key_that_picks_it() {
    needs_engines!();
    let home = Home::new("labels");
    let mut typist = Typist::open(&home, rime("bopomofo_tw"), false);
    typist.keys("5j/ ");
    let second = typist.items()[1].clone();
    // Letters in one release of the schema, Shift and digits in another.
    let key = match second.label.as_str() {
        "⇧2" => "@",
        letter => letter,
    };
    assert_eq!(typist.keys(key), "");
    assert_eq!(typist.text(), second.text);
}

#[test]
fn positions_are_read_where_the_schema_wants_them() {
    needs_engines!();
    let home = Home::new("position");
    let mut typist = Typist::open(&home, rime("cangjie5"), false);
    // The keys of a French keyboard at the places of a, q and z.
    for (sym, us) in [('q', 'a'), ('w', 'z')] {
        typist.ask(&Request::Key {
            sym: sym as u32,
            shift: false,
            us: Some(us),
        });
    }
    assert_eq!(typist.shown.rest, "az");
}

#[test]
fn traditional_schemas_give_the_characters_of_their_place() {
    needs_engines!();
    let home = Home::new("hant");
    for (schema, keys, first) in [
        ("luna_pinyin_tw", "limian", "裡面"),
        ("cangjie5", "onf", "你"),
        ("jyut6ping3", "neihou", "你好"),
    ] {
        if !has(&rime(schema)) {
            continue;
        }
        let mut typist = Typist::open(&home, rime(schema), false);
        typist.keys(keys);
        assert_eq!(typist.items()[0].text, first);
        assert_eq!(typist.keys(" "), first);
        typist.leave();
    }
}

#[test]
fn text_of_a_board_goes_in_after_the_words_that_were_converted() {
    needs_engines!();
    let home = Home::new("board");
    // Shift and the comma are the full comma in bopomofo, where the comma alone is a vowel.
    for (schema, keys, comma, words) in [
        ("luna_pinyin_simp", "nihao", ",", "你好"),
        ("luna_pinyin_simp", "v", ",", "v"),
        ("bopomofo_tw", "5j/ eji6", "<", "中國"),
        ("bopomofo_tw", "5j/ eji6 ", "<", "中國"),
        ("cangjie5", "onf", ",", "你"),
        ("jyut6ping3", "neihou", ",", "你好"),
    ] {
        if !has(&rime(schema)) {
            continue;
        }
        let mut typist = Typist::open(&home, rime(schema), false);
        typist.keys(keys);
        assert_eq!(typist.keys(comma), format!("{words}，"), "{schema} {keys}");
        typist.keys(keys);
        typist.ask(&Request::Text { text: "，".into() });
        assert_eq!(typist.shown.commit, words, "{schema} {keys}");
        assert!(!typist.shown.handled, "the text itself is still to go in");
        assert_eq!(typist.text(), "");
        typist.leave();
    }

    let mut typist = Typist::open(&home, rime("luna_pinyin_simp"), false);
    typist.keys("nihao");
    typist.press(DOWN, false);
    let second = typist.items()[1].text.clone();
    typist.ask(&Request::Text { text: "，".into() });
    assert_eq!(typist.shown.commit, second, "the one with the focus");
    typist.keys("zhongguoren");
    select(&mut typist, "种过");
    typist.ask(&Request::Text { text: "，".into() });
    assert_eq!(typist.shown.commit, "种过人");
}

#[test]
fn a_key_held_down_stops_making_the_composition_longer() {
    needs_engines!();
    let home = Home::new("held");
    for (schema, key, most) in [
        ("jyut6ping3", "s", 5),
        ("jyut6ping3", "a", 20),
        ("luna_pinyin_simp", "z", 20),
        ("bopomofo_tw", "5", 20),
        ("cangjie5", "a", 20),
    ] {
        if !has(&rime(schema)) {
            continue;
        }
        let mut typist = Typist::open(&home, rime(schema), false);
        typist.keys(&key.repeat(most));
        let longest = typist.shown.clone();
        for _ in 0..60 {
            assert_eq!(typist.keys(key), "");
            assert!(typist.shown.handled, "kept from the application");
        }
        assert_eq!(typist.shown.rest, longest.rest, "{schema}");
        typist.press(BACKSPACE, false);
        assert_ne!(typist.shown.rest, longest.rest);
        typist.leave();
    }

    if has(&rime("jyut6ping3")) {
        let mut typist = Typist::open(&home, rime("jyut6ping3"), false);
        for (keys, words) in [("aaaaaa", "啊啊啊"), ("hhhhh", "哈哈哈哈哈哈哈哈")] {
            typist.keys(keys);
            assert!(typist.texts().contains(&words), "{keys}");
            typist.ask(&Request::Reset);
        }
    }
}

#[test]
fn the_focus_is_on_a_candidate_that_is_told_however_far_it_goes() {
    needs_engines!();
    let home = Home::new("far");
    let mut typist = Typist::open(&home, rime("luna_pinyin_simp"), false);
    typist.keys("yi");
    for _ in 0..60 {
        typist.press(PAGE_DOWN, false);
    }
    let list = typist.shown.candidates.clone().unwrap();
    let focus = list.focus.unwrap();
    assert!(focus > 500, "{focus}");
    assert_eq!(list.items[focus].label, "1");
    assert_eq!(typist.keys(" "), list.items[focus].text);
}

/// Picks the fourth candidate `times` times, and says what is first after that and was before.
fn pick_fourth(typist: &mut Typist, keys: &str, times: usize) -> (String, String) {
    typist.keys(keys);
    let (first, fourth) = (
        typist.items()[0].text.clone(),
        typist.items()[3].text.clone(),
    );
    typist.ask(&Request::Reset);
    for _ in 0..times {
        typist.keys(keys);
        assert_eq!(select(typist, &fourth), fourth);
    }
    typist.keys(keys);
    let after = typist.items()[0].text.clone();
    typist.ask(&Request::Reset);
    (first, after)
}

#[test]
fn what_is_picked_is_learned_until_it_is_forgotten() {
    needs_engines!();
    let home = Home::new("learn");
    for (engine, keys) in [
        (Engine::Mozc, "kikan  "),
        (rime("luna_pinyin_simp"), "shiji"),
        (rime("jyut6ping3"), "si"),
    ] {
        if !has(&engine) {
            continue;
        }
        let name = engine.to_string();
        let mut quiet = Typist::open(&home, engine.clone(), false);
        quiet.keys(keys);
        let fourth = quiet.items()[3].text.clone();
        quiet.ask(&Request::Reset);
        let (first, after) = pick_fourth(&mut quiet, keys, 3);
        assert_eq!(after, first, "{name} learns with learning off");
        quiet.leave();

        let mut learning = Typist::open(&home, engine.clone(), true);
        let (before, after) = pick_fourth(&mut learning, keys, 3);
        assert_eq!(before, first, "{name} learned with learning off");
        assert_eq!(after, fourth, "{name} does not learn");
        learning.leave();

        let mut again = Typist::open(&home, engine.clone(), true);
        again.keys(keys);
        assert_eq!(again.items()[0].text, fourth, "{name} did not keep it");
        again.leave();

        assert!(home.command(&["--forget"]).status.success());
        let mut anew = Typist::open(&home, engine, true);
        anew.keys(keys);
        assert_eq!(anew.items()[0].text, first, "{name} did not forget");
        anew.leave();
    }
}

#[test]
fn what_was_picked_last_is_written_down_after_a_while() {
    needs_engines!();
    let home = Home::new("idle");
    let engine = rime("luna_pinyin_simp");
    let mut typist = Typist::open(&home, engine.clone(), true);
    typist.keys("gongzuo");
    let third = typist.items()[2].text.clone();
    assert_eq!(select(&mut typist, &third), third);
    // It is written down also when the language is another by then.
    typist.ask(&Request::Open {
        engine: Engine::Mozc,
        learn: true,
    });
    let learned = home.learned().join("rime/luna_pinyin.userdb");
    let size = || -> u64 {
        let files = std::fs::read_dir(&learned).unwrap().flatten();
        files
            .map(|file| file.metadata().map_or(0, |m| m.len()))
            .sum()
    };
    let (before, until) = (size(), Instant::now() + LONG);
    while size() == before {
        assert!(Instant::now() < until, "it was never written down");
        std::thread::sleep(Duration::from_millis(20));
    }
    let process = Process::open(typist.link.pid().unwrap());
    process.kill();
    process.wait_gone();

    let mut typist = Typist::open(&home, engine, true);
    typist.keys("gongzuo");
    assert_eq!(typist.items()[0].text, third);
}

#[test]
fn a_second_session_types_and_learns_nothing() {
    needs_engines!();
    let home = Home::new("second");
    let engine = rime("luna_pinyin_simp");
    let first = Typist::open(&home, engine.clone(), true);
    let mut second = Typist::open(&home, engine, true);
    let (before, after) = pick_fourth(&mut second, "shiji", 3);
    assert_eq!(before, after);
    assert_eq!(home.command(&["--forget"]).status.code(), Some(1));
    second.leave();
    first.leave();
    let left = std::fs::read_dir(home.temporary()).unwrap().count();
    assert_eq!(left, 0, "the second one's profile is gone");
}

#[test]
fn mozc_killed_in_the_middle_is_a_loss_and_the_next_one_starts_empty() {
    needs_engines!();
    let home = Home::new("killed");
    let mut typist = Typist::open(&home, Engine::Mozc, true);
    typist.keys("nihongo ");
    let shown = typist.shown.rest.clone();
    let processes = tree(typist.link.pid().unwrap());
    assert_eq!(processes[1].name(), "mozc_server");
    processes[1].kill();
    processes[1].wait_gone();
    let key = Request::Key {
        sym: 'a' as u32,
        shift: false,
        us: Some('a'),
    };
    let lost = typist.link.ask(&key, Instant::now() + LONG);
    assert_eq!(lost, Err(Lost::Gone));
    // The compositor has it, and nobody else tells it again.
    assert_eq!(shown, "日本語");
    processes[0].wait_gone();
    let mut typist = Typist::open(&home, Engine::Mozc, true);
    assert_eq!(typist.keys("nihon"), "");
    assert_eq!(typist.text(), "にほｎ");
}

/// Not a test but the server of the next one, which is this program under the name of
/// `mozc_server`: it says where it listens and dies of the first request.
#[test]
fn a_mozc_that_dies() {
    use std::io::Read;
    use std::os::linux::net::SocketAddrExt;
    use std::os::unix::net::{SocketAddr, UnixListener};
    if std::env::var_os("DYING_MOZC").is_none() {
        return;
    }
    let pid = std::process::id();
    let key = format!("dying-{pid}");
    let name = SocketAddr::from_abstract_name(format!("tmp/.mozc.{key}.session")).unwrap();
    let listener = UnixListener::bind_addr(&name).unwrap();
    // IpcPathInfo: 1 is the key, 2 the process.
    let mut info = vec![0x0a, key.len() as u8];
    info.extend(key.bytes());
    info.push(0x10);
    let mut left = pid;
    while left >= 0x80 {
        info.push(left as u8 | 0x80);
        left >>= 7;
    }
    info.push(left as u8);
    let dir = std::path::PathBuf::from(std::env::var_os("XDG_CONFIG_HOME").unwrap());
    std::fs::write(dir.join("mozc/.session.ipc"), info).unwrap();
    for asked in listener.incoming() {
        if asked.unwrap().read(&mut [0]).unwrap() > 0 {
            std::process::abort();
        }
    }
}

#[test]
fn a_mozc_that_dies_as_it_warms_up_leaves_chinese_working() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    needs_engines!();
    let home = Home::new("dying");
    let whole = std::path::PathBuf::from(std::env::var_os("SUBLINE_IME_DATA").unwrap());
    let data = home.run().join("engines");
    std::fs::create_dir(&data).unwrap();
    for name in ["rime", "librime.so.1"] {
        if exists(&whole.join(name)) {
            symlink(whole.join(name), data.join(name)).unwrap();
        }
    }
    let server = data.join("mozc_server");
    let this = std::env::current_exe().unwrap();
    let script = format!(
        "#!/bin/sh\nDYING_MOZC=1 exec '{}' --exact a_mozc_that_dies\n",
        this.display()
    );
    std::fs::write(&server, script).unwrap();
    std::fs::set_permissions(&server, PermissionsExt::from_mode(0o700)).unwrap();

    let pinyin = rime("luna_pinyin_simp");
    let mut env = home.env();
    env.push(("SUBLINE_IME_DATA".into(), data.into()));
    let mut link = Link::start(&Start {
        program: PROGRAM.into(),
        engines: vec![Engine::Mozc, pinyin.clone()],
        env,
        ..Start::default()
    })
    .unwrap();
    wait_ready(&mut link).unwrap();
    let mut typist = Typist {
        link,
        shown: Default::default(),
    };
    typist.ask(&Request::Open {
        engine: Engine::Mozc,
        learn: true,
    });
    let why = typist.link.trouble().unwrap();
    assert!(why.contains("does not answer"), "{why}");
    typist.ask(&Request::Open {
        engine: pinyin,
        learn: true,
    });
    assert_eq!(typist.link.trouble(), None);
    assert_eq!(typist.keys("nihao "), "你好");
}

#[test]
fn rime_killed_in_the_middle_opens_again() {
    needs_engines!();
    let home = Home::new("rimekill");
    let mut typist = Typist::open(&home, rime("luna_pinyin_simp"), true);
    typist.keys("zhongguo");
    let process = Process::open(typist.link.pid().unwrap());
    process.kill();
    process.wait_gone();
    assert_eq!(typist.link.ready(), Err(Lost::Gone));
    let mut typist = Typist::open(&home, rime("luna_pinyin_simp"), true);
    typist.keys("nihao");
    assert_eq!(typist.shown.rest, "nihao");
}

#[test]
fn a_killed_parent_takes_the_helper_and_mozc_with_it() {
    needs_engines!();
    let below = ["subline-ime", "mozc_server"];
    dies_with_its_parent(&Home::new("levels"), "mozc", &below);
}

#[test]
fn a_helper_that_was_let_go_leaves_no_process() {
    needs_engines!();
    let home = Home::new("leaves");
    let typist = Typist::open(&home, Engine::Mozc, true);
    assert_eq!(tree(typist.link.pid().unwrap()).len(), 2);
    typist.leave();
}

#[test]
fn nothing_is_said_beside_the_replies() {
    use std::io::Write;
    needs_engines!();
    let home = Home::new("quiet");
    let mut helper = std::process::Command::new(PROGRAM)
        .args(["mozc", "rime:luna_pinyin_simp"])
        .envs(home.env())
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut requests = helper.stdin.take().unwrap();
    writeln!(requests, "{{\"text\":{{\"text\":7}}}}").unwrap();
    for engine in [Engine::Mozc, rime("luna_pinyin_simp")] {
        let open = Request::Open {
            engine,
            learn: true,
        };
        writeln!(requests, "{}", serde_json::to_string(&open).unwrap()).unwrap();
        for c in "nihao ".chars() {
            let key = Request::Key {
                sym: c as u32,
                shift: false,
                us: Some(c),
            };
            writeln!(requests, "{}", serde_json::to_string(&key).unwrap()).unwrap();
        }
    }
    drop(requests);
    let done = helper.wait_with_output().unwrap();
    assert!(done.status.success());
    assert_eq!(String::from_utf8_lossy(&done.stderr), "");
    let lines = String::from_utf8(done.stdout).unwrap();
    assert_eq!(lines.lines().count(), 1 + 1 + 2 * 7);
}

#[test]
fn the_probe_converts_with_every_engine_and_says_what_is_wrong() {
    needs_engines!();
    let home = Home::new("probe");
    let probe = |data: Option<&std::path::Path>| -> Vec<Probe> {
        let mut command = std::process::Command::new(PROGRAM);
        command.arg("--probe").envs(home.env());
        if let Some(data) = data {
            command.env("SUBLINE_IME_DATA", data);
        }
        serde_json::from_slice(&command.output().unwrap().stdout).unwrap()
    };
    let all = probe(None);
    assert_eq!(all.len(), 6);
    assert!(all.iter().any(|probe| probe.why_not.is_none()));
    // Whoever tests an installation says what it has to have.
    if std::env::var_os("SUBLINE_IME_ALL").is_some() {
        for probe in &all {
            assert_eq!(probe.why_not, None, "{}", probe.engine);
        }
    }
    assert!(!exists(&home.learned()), "it uses a profile of its own");

    // With files OpenCC cannot read librime goes on, and gives traditional characters as simplified.
    let whole = std::path::PathBuf::from(std::env::var_os("SUBLINE_IME_DATA").unwrap());
    let broken = home.temporary().join("broken");
    std::fs::create_dir_all(broken.join("rime/opencc")).unwrap();
    let link = |name: &str| {
        if exists(&whole.join(name)) {
            std::os::unix::fs::symlink(whole.join(name), broken.join(name)).unwrap();
        }
    };
    std::fs::write(broken.join("rime/opencc/t2s.json"), "{}").unwrap();
    link("rime/build");
    link("librime.so.1");
    let found = probe(Some(&broken));
    let why = |engine: Engine| {
        let found = found.iter().find(|probe| probe.engine == engine).unwrap();
        found.why_not.clone().unwrap_or_default()
    };
    assert!(why(Engine::Mozc).contains("not installed"));
    assert!(why(rime("luna_pinyin_simp")).contains("characters"));
}

/// Times every key through `Link`, on an idle machine and with every core busy, and the memory.
///
///     cargo test --release -p subline-ime --test engines -- --ignored --nocapture times
#[test]
#[ignore = "a measurement"]
fn times() {
    use std::sync::atomic::{AtomicBool, Ordering};
    needs_engines!();
    let home = Home::new("times");
    let japanese = "nihongo  ,watashinonamaehanakanodesu ,kyouhaiitenkidesune ,gakkou  ,";
    let chinese = "zhongguoren nihao jintiantianqihenhao women pengyou ";
    let bopomofo = "5j/ eji6bp6 ,su3cl3 ,";
    let sets = [
        (Engine::Mozc, japanese),
        (rime("luna_pinyin_simp"), chinese),
        (rime("bopomofo_tw"), bopomofo),
    ];
    let measure = |typist: &mut Typist, keys: &str, busy: &str, span: Duration| {
        let mut times = Vec::new();
        let until = Instant::now() + span;
        while Instant::now() < until {
            for c in keys.chars() {
                let request = match c {
                    ',' => Request::Key {
                        sym: RETURN,
                        shift: false,
                        us: None,
                    },
                    c => Request::Key {
                        sym: c as u32,
                        shift: false,
                        us: Some(c),
                    },
                };
                let begun = Instant::now();
                typist.ask(&request);
                times.push(begun.elapsed().as_secs_f64() * 1e3);
                // About as fast as a machine repeats a key, so that the cores are let go between.
                std::thread::sleep(Duration::from_millis(5));
            }
        }
        times.sort_by(f64::total_cmp);
        let at = |part: f64| times[((times.len() - 1) as f64 * part) as usize];
        println!(
            "{busy}: {} keys, p50 {:.2} p99 {:.2} max {:.2} ms",
            times.len(),
            at(0.5),
            at(0.99),
            at(1.0)
        );
    };
    for (engine, keys) in sets {
        let begun = Instant::now();
        let mut link = Link::start(&Start {
            program: PROGRAM.into(),
            engines: vec![engine.clone()],
            env: home.env(),
            ..Start::default()
        })
        .unwrap();
        wait_ready(&mut link).unwrap();
        println!(
            "{engine}: ready in {:.0} ms",
            begun.elapsed().as_secs_f64() * 1e3
        );
        let mut typist = Typist {
            link,
            shown: Default::default(),
        };
        typist.ask(&Request::Open {
            engine,
            learn: true,
        });
        measure(&mut typist, keys, "  idle", Duration::from_secs(4));
        let stop = AtomicBool::new(false);
        let cores = std::thread::available_parallelism().unwrap().get();
        std::thread::scope(|scope| {
            for _ in 0..cores {
                scope.spawn(|| {
                    while !stop.load(Ordering::Relaxed) {
                        std::hint::spin_loop();
                    }
                });
            }
            measure(
                &mut typist,
                keys,
                "  every core busy",
                Duration::from_secs(4),
            );
            stop.store(true, Ordering::Relaxed);
        });
        for process in tree(typist.link.pid().unwrap()) {
            let (resident, anonymous) = process.memory();
            println!(
                "  {}: {resident} kB, {anonymous} of it anonymous",
                process.name()
            );
        }
        typist.leave();
    }
}
