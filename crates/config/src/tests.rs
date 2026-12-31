#[test]
fn every_key_the_code_reads_is_a_knob() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut unknown = Vec::new();
    let mut strays = Vec::new();
    let (mut seen, mut compared, mut chosen) = (0, 0, 0);
    let mut dirs = vec![root.join("compositor/src"), root.join("settings/src")];
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                dirs.push(path);
                continue;
            }
            if path.extension().is_none_or(|e| e != "rs") {
                continue;
            }
            let text = std::fs::read_to_string(&path).unwrap();
            for call in [
                ".number(\"",
                ".flag(\"",
                ".choice(\"",
                ".color(\"",
                ".text(\"",
                ".is_set(\"",
                ".value(\"",
                ".set(\"",
                ".chosen(\"",
                ".chosen::<",
            ] {
                for (at, _) in text.match_indices(call) {
                    let mut rest = &text[at + call.len()..];
                    let mut set = None;
                    if call == ".chosen::<" {
                        let Some((name, after)) = rest.split_once(">(\"") else {
                            continue;
                        };
                        set = Some(name.rsplit("::").next().unwrap_or(name));
                        rest = after;
                    }
                    let key = &rest[..rest.find('"').unwrap()];
                    // Desktop entries' keys ("NoDisplay") have no dot.
                    if !key.contains('.') {
                        continue;
                    }
                    seen += 1;
                    let Some(knob) = Knob::get(key) else {
                        unknown.push(format!("{}: {key}", path.display()));
                        continue;
                    };
                    let kind_fits = match call {
                        ".number(\"" => matches!(knob.kind, Kind::Number { .. }),
                        ".flag(\"" => matches!(knob.kind, Kind::Bool),
                        ".color(\"" => matches!(knob.kind, Kind::Color),
                        ".text(\"" => matches!(knob.kind, Kind::Text),
                        _ => true,
                    };
                    if !kind_fits {
                        unknown.push(format!("{}: {key} is not read {call}", path.display()));
                    }
                    if call.starts_with(".chosen") {
                        chosen += 1;
                        let Kind::Choice(values) = knob.kind else {
                            unknown.push(format!("{}: {key} is not a choice", path.display()));
                            continue;
                        };
                        let own = CHOICES.iter().find(|(_, names)| *names == values);
                        match (own, set) {
                            (None, _) => unknown.push(format!(
                                "{}: {key} is read as a set but lists words of no set",
                                path.display()
                            )),
                            (Some((name, _)), Some(set)) if *name != set => unknown.push(format!(
                                "{}: {key} is read as {set} but lists {name}'s words",
                                path.display()
                            )),
                            _ => {}
                        }
                        continue;
                    }
                    if call != ".choice(\"" {
                        continue;
                    }
                    let Kind::Choice(values) = knob.kind else {
                        unknown.push(format!("{}: {key} is not a choice", path.display()));
                        continue;
                    };
                    let mut check = |lit: &str| {
                        compared += 1;
                        if !values.contains(&lit) {
                            strays.push(format!("{}: {key} {lit:?}", path.display()));
                        }
                    };
                    let after = rest[key.len() + 2..].trim_start();
                    if let Some(cmp) = after
                        .strip_prefix("== \"")
                        .or_else(|| after.strip_prefix("!= \""))
                    {
                        check(&cmp[..cmp.find('"').unwrap()]);
                        continue;
                    }
                    // `match s.choice("k") {` or `match (s.choice("k"), x) {`: the string arms.
                    let line = &text[text[..at].rfind('\n').map_or(0, |n| n + 1)..at];
                    let Some(scrutinee) = line
                        .rfind("match ")
                        .map(|m| line[m + 6..].trim_start_matches('('))
                    else {
                        continue;
                    };
                    if !scrutinee
                        .chars()
                        .all(|c| c.is_alphanumeric() || "._".contains(c))
                    {
                        continue;
                    }
                    let open = after.find('{').unwrap();
                    let mut depth = 1;
                    for arm in after[open + 1..].lines().skip(1) {
                        if depth == 1 {
                            let mut pat = arm.trim_start().trim_start_matches('(');
                            while let Some(lit) = pat.strip_prefix('"') {
                                let end = lit.find('"').unwrap();
                                check(&lit[..end]);
                                pat = lit[end + 1..]
                                    .trim_start()
                                    .strip_prefix('|')
                                    .unwrap_or("")
                                    .trim_start();
                            }
                        }
                        depth += arm.matches('{').count() as i32 - arm.matches('}').count() as i32;
                        if depth <= 0 {
                            break;
                        }
                    }
                }
            }
        }
    }
    assert!(seen > 50, "the scan found the calls ({seen})");
    assert!(chosen > 20, "the scan found the sets read ({chosen})");
    assert!(
        compared > 20,
        "the scan found the compared values ({compared})"
    );
    assert!(unknown.is_empty(), "not in KNOBS: {unknown:?}");
    assert!(
        strays.is_empty(),
        "not among the knob's choices: {strays:?}"
    );
}

use super::*;

#[test]
fn combos_compare_by_keys() {
    assert!(same_combo("Mod+Shift+J", "shift+super+j"));
    assert!(same_combo("Mod+Comma", "Mod+comma"));
    assert!(!same_combo("Mod+J", "Mod+Shift+J"));
    assert!(!same_combo("Mod+J", "Mod+K"));
    assert!(
        same_combo("Hyper+J", "hyper+j"),
        "unknown modifiers compare as text"
    );
    assert_eq!(Combo::parse("shift+super+j").unwrap().text(), "Mod+Shift+j");
    assert_eq!(
        Combo::parse("Mod+Ctrl+Alt+Shift+Left").unwrap().text(),
        "Mod+Ctrl+Alt+Shift+Left"
    );
    assert!(Combo::parse("Mod+").is_none());
}

#[test]
fn binding_edits_keep_the_file() {
    let text = "version = 1\n\n[keys]\nmod = \"alt\"\n\n[keys.bind]\n# my terminal\n\"Mod+Return\" = \"spawn:foot\" # foot\n\"Mod+E\" = \"none\"\n";
    let out = edit_binding(text, "mod+return", Some("spawn:kitty")).unwrap();
    assert!(
        out.contains("# my terminal\n\"Mod+Return\" = \"spawn:kitty\" # foot\n"),
        "{out}"
    );
    let out = edit_binding(&out, "Mod+Shift+J", Some("move-tile-left")).unwrap();
    let (s, warnings) = Settings::parse(&out);
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(
        s.bindings,
        [
            ("Mod+Return".to_owned(), "spawn:kitty".to_owned()),
            ("Mod+E".to_owned(), "none".to_owned()),
            ("Mod+Shift+J".to_owned(), "move-tile-left".to_owned())
        ]
    );
    let out = edit_binding(&out, "Mod+E", None).unwrap();
    let out = edit_binding(&out, "Mod+Return", None).unwrap();
    let out = edit_binding(&out, "Mod+Shift+J", None).unwrap();
    assert_eq!(out, "version = 1\n\n[keys]\nmod = \"alt\"\n");
}

#[test]
fn binding_edits_from_nothing_and_duplicates() {
    let out = edit_binding("", "Mod+Return", Some("spawn:foot")).unwrap();
    assert_eq!(
        out,
        "version = 1\n\n[keys.bind]\n\"Mod+Return\" = \"spawn:foot\"\n"
    );
    let out = edit(&out, "keys.mod", Some(Value::Choice("alt"))).unwrap();
    let (s, warnings) = Settings::parse(&out);
    assert!(warnings.is_empty(), "{warnings:?}\n{out}");
    assert_eq!(s.choice("keys.mod"), "alt");
    assert_eq!(s.bindings.len(), 1);
    assert_eq!(
        edit_binding(&out, "Mod+Return", None).unwrap(),
        "version = 1\n\n[keys]\nmod = \"alt\"\n"
    );
    let twice = "[keys.bind]\n\"Mod+J\" = \"home\"\n\"mod+j\" = \"overview\"\n";
    let out = edit_binding(twice, "Mod+J", Some("toggle-dock")).unwrap();
    assert_eq!(
        Settings::parse(&out).0.bindings,
        [("Mod+J".to_owned(), "toggle-dock".to_owned())]
    );
    let inline = "[keys]\nbind = { \"Mod+J\" = \"home\" }\n";
    let out = edit_binding(inline, "Mod+K", Some("overview")).unwrap();
    assert_eq!(Settings::parse(&out).0.bindings.len(), 2, "{out}");
}

#[test]
fn reset_keeps_bindings() {
    let text = "version = 1\n[gesture]\nedge_mm = 5\n[keys]\nmod = \"alt\"\n[keys.bind]\n\"Mod+J\" = \"home\"\n";
    let out = reset_knobs(text).unwrap();
    let (s, _) = Settings::parse(&out);
    assert_eq!(s.number("gesture.edge_mm"), 3.5);
    assert_eq!(s.choice("keys.mod"), "super");
    assert_eq!(s.bindings.len(), 1);
    assert!(!out.contains("gesture"), "{out}");
}

#[test]
fn reads_values_and_falls_back_with_warnings() {
    let text = "version = 1\n[gesture]\nedge_mm = 5\nspring_omega = 99.0\nnope = 1\n[haptics]\nkeys = false\n[display]\nrotation_animation = \"spin\"\n";
    let (s, warnings) = Settings::parse(text);
    assert_eq!(s.number("gesture.edge_mm"), 5.0, "integers are numbers too");
    assert_eq!(
        s.number("gesture.spring_omega"),
        20.0,
        "out of range: default"
    );
    assert!(!s.flag("haptics.keys"));
    assert_eq!(s.choice("display.rotation_animation"), "none");
    assert_eq!(warnings.len(), 3, "{warnings:?}");
}

#[test]
fn broken_files_and_later_versions() {
    let (s, warnings) = Settings::parse("[gesture\n");
    assert_eq!(s, Settings::default());
    assert_eq!(warnings.len(), 1);
    let (s, warnings) = Settings::parse("version = 2\n[hints]\nhandle = false\n");
    assert!(!s.flag("hints.handle"));
    assert_eq!(warnings.len(), 1);
}

#[test]
fn key_bindings() {
    let (s, warnings) =
        Settings::parse("[keys.bind]\n\"Mod+Return\" = \"spawn:foot\"\n\"Mod+E\" = \"none\"\n");
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(
        s.bindings,
        [
            ("Mod+Return".to_owned(), "spawn:foot".to_owned()),
            ("Mod+E".to_owned(), "none".to_owned())
        ]
    );
}

#[test]
fn edits_keep_the_rest_of_the_file() {
    let text = "# mine\nversion = 1\n\n[gesture]\n# feels right\nedge_mm = 5\n\n[keys.bind]\n\"Mod+E\" = \"none\"\n";
    let out = edit(text, "gesture.commit_mm", Some(Value::Number(60.0))).unwrap();
    assert!(
        out.contains("# mine") && out.contains("# feels right") && out.contains("commit_mm = 60"),
        "{out}"
    );
    let (s, warnings) = Settings::parse(&out);
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(s.number("gesture.commit_mm"), 60.0);
    assert_eq!(s.bindings.len(), 1);
    let out = edit(&out, "gesture.commit_mm", Some(Value::Number(20.0))).unwrap();
    assert!(
        !out.contains("commit_mm"),
        "the default is taken out: {out}"
    );
    let out = edit("", "haptics.keys", Some(Value::Bool(false))).unwrap();
    assert_eq!(out, "version = 1\n\n[haptics]\nkeys = false\n");
    let out = edit(&out, "haptics.keys", None).unwrap();
    assert_eq!(out, "version = 1\n");
    assert!(schema_json().contains("\"gesture.edge_mm\""));
}

#[test]
fn edits_keep_inline_tables() {
    let text = "version = 1\ngesture = { edge_mm = 5 }\ngrid = { size_3 = \"5x3\" }\ndock = { pinned = [\"foot\"] }\nbackground = { image = \"/a.png\" }\nkeys = { bind = { \"Mod+E\" = \"none\" } }\n";
    let out = edit(text, "gesture.commit_mm", Some(Value::Number(60.0))).unwrap();
    let out = edit_grid_size(&out, 1, Some((3, 5))).unwrap();
    let out = edit_dock_pinned(&out, &["foot".into(), "org.gnome.Calculator".into()]).unwrap();
    let out = edit_background_image(&out, "/b.png").unwrap();
    let out = edit_binding(&out, "Mod+Return", Some("spawn:foot")).unwrap();
    let (s, warnings) = Settings::parse(&out);
    assert!(warnings.is_empty(), "{warnings:?}\n{out}");
    assert_eq!(
        (s.number("gesture.edge_mm"), s.number("gesture.commit_mm")),
        (5.0, 60.0),
        "{out}"
    );
    assert_eq!(s.grid_sizes.get(&3), Some(&(3, 5)), "{out}");
    assert_eq!(s.grid_sizes.get(&2), Some(&(3, 5)));
    assert_eq!(s.dock_pinned, ["foot", "org.gnome.Calculator"]);
    assert!(out.contains("image = \"/b.png\""), "{out}");
    assert_eq!(s.bindings.len(), 2, "{out}");
    assert!(
        edit(
            "version = 1\ngesture = 5\n",
            "gesture.commit_mm",
            Some(Value::Number(60.0))
        )
        .is_err(),
        "not a table"
    );
}

#[test]
fn look_tunes() {
    let (s, warnings) = Settings::parse(
        "[look.glass]\nopacity = 0.3\nblur = 10\nrim = \"bright\"\n[look]\nmine = 1\n",
    );
    assert_eq!(
        s.look_numbers("glass"),
        [("opacity".to_owned(), 0.3), ("blur".to_owned(), 10.0)]
    );
    assert_eq!(
        (
            s.look_number("glass", "blur"),
            s.look_tune("glass", "rim"),
            s.look_tunes("dots")
        ),
        (Some(10.0), Some(&Turned::Word("bright".into())), &[][..])
    );
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    let out = edit_look_tune(
        "version = 1\n",
        "glass",
        "opacity",
        Some(Turned::Number(0.30000001)),
    )
    .unwrap();
    assert_eq!(out, "version = 1\n\n[look.glass]\nopacity = 0.3\n");
    let out = edit_look_tune(&out, "glass", "blur", Some(Turned::Number(12.0))).unwrap();
    assert_eq!(
        Settings::parse(&out).0.look_numbers("glass"),
        [("opacity".to_owned(), 0.3), ("blur".to_owned(), 12.0)]
    );
    assert!(out.contains("blur = 12\n"));
    let out = edit_look_tune(
        &edit_look_tune(&out, "glass", "blur", None).unwrap(),
        "glass",
        "opacity",
        None,
    )
    .unwrap();
    assert_eq!(out, "version = 1\n", "the tables go with their last number");
}

#[test]
fn the_system_tab_and_the_lock_screen_are_each_looks_own() {
    let text = "[appearance]\nlook = \"glass\"\n[panel]\nsystem_style = \"dots\"\n[look.glass]\nsystem = \"cards\"\n[look.paper]\nlock = \"b\"\n";
    let (s, warnings) = Settings::parse(text);
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(
        (s.choice("panel.system_style"), s.text("lock.style")),
        ("cards", "e"),
        "the look's own, and the default where it has none"
    );
    let other = text.replace("look = \"glass\"", "look = \"paper\"");
    let (s, _) = Settings::parse(&other);
    assert_eq!(
        (s.choice("panel.system_style"), s.text("lock.style")),
        ("dots", "b"),
        "[panel] system_style is every look's without its own"
    );
    let out = edit(text, "panel.system_style", Some(Value::Choice("follow"))).unwrap();
    assert!(
        out.contains("[look.glass]\nsystem = \"follow\"\n")
            && out.contains("system_style = \"dots\""),
        "written for the look in use, the default too: {out}"
    );
    let out = edit(&out, "lock.style", Some(Value::Text("c"))).unwrap();
    assert_eq!(
        Settings::parse(&out).0.look_tune("glass", "lock"),
        Some(&Turned::Word("c".into()))
    );
    let out = edit(&out, "panel.system_style", None).unwrap();
    assert_eq!(
        Settings::parse(&out).0.choice("panel.system_style"),
        "dots",
        "taken back, the look follows the file's"
    );
    assert_eq!(
        edit("", "lock.style", Some(Value::Text("a")))
            .map(|t| Settings::parse(&t).0.look_tune("dots", "lock").cloned()),
        Ok(Some(Turned::Word("a".into()))),
        "the default look's when none is named"
    );
    let (s, warnings) =
        Settings::parse("[appearance]\nlook = \"glass\"\n[look.glass]\nsystem = \"pie\"\n");
    assert_eq!(
        (s.choice("panel.system_style"), warnings.len()),
        ("follow", 1)
    );
}

#[test]
fn control_center_tiles() {
    let names = |s: &[&str]| s.iter().map(|t| t.to_string()).collect::<Vec<_>>();
    assert_eq!(Settings::default().control_center_tiles, None);
    let hidden = Settings::parse(
        "version = 1\n[control_center]\nhidden = [\"wifi\"]\norder = [\"keep_awake\"]\n",
    )
    .0
    .control_center_tiles
    .unwrap();
    assert_eq!(
        hidden[..3],
        names(&["keep_awake", "bluetooth", "airplane"]),
        "the order first, then every tile not hidden"
    );
    assert!(
        hidden.contains(&"lock".to_owned()),
        "hidden given, the tiles off by default show"
    );

    let (_, warnings) = Settings::parse(
        "version = 1\n[control_center]\norder = [\"lock\", \"wifi\", \"lock\", \"toaster\"]\n",
    );
    assert_eq!(warnings.len(), 1, "an unknown tile: {warnings:?}");

    let out =
        edit_control_center_tiles("version = 1\n", Some(&names(&["airplane", "wifi"]))).unwrap();
    assert!(
        out.contains("hidden =") && out.contains("order = [\"airplane\", \"wifi\"]"),
        "{out}"
    );
    assert_eq!(
        Settings::parse(&out).0.control_center_tiles,
        Some(names(&["airplane", "wifi"]))
    );
    let mut fewer: Vec<String> = default_shown();
    fewer.retain(|t| t != "microphone");
    let out = edit_control_center_tiles("version = 1\n", Some(&fewer)).unwrap();
    assert!(
        !out.contains("order") && out.contains("\"microphone\""),
        "only what is hidden is written: {out}"
    );
    let out = edit_control_center_tiles(&out, None).unwrap();
    assert!(!out.contains("control_center"), "{out}");
    assert_eq!(
        Settings::parse(&edit_control_center_tiles("", Some(&[])).unwrap())
            .0
            .control_center_tiles
            .as_deref(),
        Some(&[][..]),
        "none shown is a list too"
    );
}

fn default_shown() -> Vec<String> {
    crate::control_center_tiles_default()
        .map(String::from)
        .collect()
}

#[test]
fn hidden_apps() {
    let (s, warnings) = Settings::parse(
        "[home]\nhidden = [\"org.gnome.Settings\", \"\", \"org.gnome.Settings\", 3]\n",
    );
    assert_eq!(s.home_hidden, ["org.gnome.Settings"]);
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert_eq!(Settings::parse("[home]\nhidden = \"x\"\n").1.len(), 1);
    let out = edit_home_hidden("# mine\nversion = 1\n", &["a".into(), "b".into()]).unwrap();
    assert_eq!(Settings::parse(&out).0.home_hidden, ["a", "b"]);
    assert!(out.starts_with("# mine\n"), "{out}");
    assert_eq!(
        Settings::parse(&reset_knobs(&out).unwrap()).0.home_hidden,
        ["a", "b"]
    );
    let out = edit_home_hidden(&out, &[]).unwrap();
    assert!(!out.contains("home"), "{out}");
}

#[test]
fn pinned_apps() {
    let text = "# mine\nversion = 1\n\n[dock]\n# left to right\npinned = [\"org.gnome.Nautilus\", \" \", \"foot\", \"foot\"] # mine\n\n[grid]\nsize_2 = \"5x3\"\n";
    let (s, warnings) = Settings::parse(text);
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(
        s.dock_pinned,
        ["org.gnome.Nautilus", "foot"],
        "blanks and repeats are dropped"
    );
    let out = edit_dock_pinned(text, &["foot".into(), "org.gnome.Calculator".into()]).unwrap();
    assert!(
        out.contains("# mine\n")
            && out.contains(
                "# left to right\npinned = [\"foot\", \"org.gnome.Calculator\"] # mine\n"
            ),
        "{out}"
    );
    let (s, _) = Settings::parse(&out);
    assert_eq!(s.dock_pinned, ["foot", "org.gnome.Calculator"]);
    assert_eq!(s.grid_sizes.get(&2), Some(&(3, 5)));
    let out = edit_dock_pinned(&out, &[]).unwrap();
    assert!(!out.contains("dock") && out.contains("[grid]"), "{out}");
    assert_eq!(
        edit_dock_pinned("", &["foot".into()]).unwrap(),
        "version = 1\n\n[dock]\npinned = [\"foot\"]\n"
    );
    assert_eq!(Settings::parse("[dock]\npinned = \"foot\"\n").1.len(), 1);
    assert_eq!(
        Settings::parse(&reset_knobs("[dock]\npinned = [\"foot\"]\n").unwrap())
            .0
            .dock_pinned,
        ["foot"]
    );
    assert!(
        edit_dock_pinned("[dock\n", &[]).is_err(),
        "a broken file is not written over"
    );
}

#[test]
fn screen_shaders_are_a_chain_with_values_and_marks() {
    let (s, warnings) = Settings::parse(
        "[shaders]\nchain = [\"crt/crt\", \"~/paper.frag\"]\n[shaders.values.\"crt/crt\"]\nCURVE = 0.1\nTAPS = 4\n",
    );
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(s.screen_shaders(), ["crt/crt", "~/paper.frag"]);
    assert_eq!(
        s.shader_values("crt/crt"),
        [("CURVE".to_owned(), 0.1), ("TAPS".to_owned(), 4.0)]
    );
    let (s, _) = Settings::parse("[shaders]\nmarks = [\"org.telegram*\", \"*youtube*\"]\n");
    assert_eq!(
        (
            s.shader_mark("org.telegram.desktop"),
            s.shader_mark("Brave-youtube-app"),
            s.shader_mark("foot")
        ),
        (1, 2, 0)
    );
}

#[test]
fn background_and_empty_cells() {
    let s = Settings::default();
    assert_eq!(
        (s.background_image.as_str(), s.choice("background.fit")),
        ("", "fill")
    );
    assert_eq!(s.choice("empty.content"), "none");
    assert!(!s.flag("empty.follow_physical"));
    let text = "version = 1\n\n[background]\n# mine\nimage = \"/a.png\" # here\nfit = \"center\"\n\n[empty]\ncontent = \"cover\"\n";
    let (s, warnings) = Settings::parse(text);
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(
        (
            s.background_image.as_str(),
            s.choice("background.fit"),
            s.choice("empty.content")
        ),
        ("/a.png", "center", "cover")
    );
    let out = edit_background_image(text, "/b.jpg").unwrap();
    assert!(out.contains("# mine\nimage = \"/b.jpg\" # here\n"), "{out}");
    assert_eq!(
        Settings::parse(&reset_knobs(&out).unwrap())
            .0
            .background_image,
        "/b.jpg"
    );
    let out = edit(&out, "background.fit", None).unwrap();
    let out = edit_background_image(&out, "").unwrap();
    assert!(!out.contains("background"), "{out}");
    assert_eq!(
        edit_background_image("", "/c.png").unwrap(),
        "version = 1\n\n[background]\nimage = \"/c.png\"\n"
    );
    assert_eq!(Settings::parse("[background]\nimage = 3\n").1.len(), 1);
}

#[test]
fn the_touchscreens_display_is_written_and_taken_out() {
    let out = edit_touch_output("", " DP-1 ").unwrap();
    assert_eq!(out, "version = 1\n\n[touch]\noutput = \"DP-1\"\n");
    assert_eq!(Settings::parse(&out).0.touch_output, "DP-1");
    let out = edit_touch_output(&out, "HDMI-A-1").unwrap();
    assert_eq!(Settings::parse(&out).0.touch_output, "HDMI-A-1");
    assert_eq!(
        Settings::parse(&reset_knobs(&out).unwrap()).0.touch_output,
        "HDMI-A-1"
    );
    let out = edit_touch_output(&out, "").unwrap();
    assert!(!out.contains("touch"), "{out}");
}

#[test]
fn the_system_tab_has_three_styles() {
    assert_eq!(
        Settings::default().choice("panel.system_style"),
        "follow",
        "the look says"
    );
    for style in ["follow", "list", "cards", "dots"] {
        let (s, warnings) = Settings::parse(&format!("[panel]\nsystem_style = \"{style}\"\n"));
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(s.choice("panel.system_style"), style);
    }
    for text in [
        "[panel]\nsystem_style = \"graphs\"\n",
        "[appearance]\nlook = \"glass\"\n[look.glass]\nsystem = \"graphs\"\n",
    ] {
        let (s, warnings) = Settings::parse(text);
        assert_eq!(
            (s.choice("panel.system_style"), warnings.len()),
            ("follow", 1),
            "anything else follows the look, with a warning: {text}"
        );
    }
}

#[test]
fn gesture_bindings() {
    let s = Settings::default();
    assert_eq!(s.choice("gestures.three.left"), "focus-right");
    assert_eq!(s.choice("gestures.four.pinch_in"), "overview");
    assert_eq!(s.choice("gestures.three.pinch_out"), "none");
    let text = "version = 1\n\n[gestures]\n# mine\nthree.up = \"overview\" # up\n\n[gestures.four]\nleft = \"spin\"\npinch_out = \"home\"\n";
    let (s, warnings) = Settings::parse(text);
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert_eq!(s.choice("gestures.three.up"), "overview");
    assert_eq!(
        s.choice("gestures.four.left"),
        "focus-right",
        "unknown actions fall back"
    );
    assert_eq!(s.choice("gestures.four.pinch_out"), "home");
    assert_eq!(
        Settings::parse("[gestures]\nfive.left = \"home\"\n")
            .1
            .len(),
        1
    );

    let out = edit(text, "gestures.three.up", Some(Value::Choice("home"))).unwrap();
    assert!(out.contains("# mine\nthree.up = \"home\" # up\n"), "{out}");
    let out = edit(
        &out,
        "gestures.three.pinch_in",
        Some(Value::Choice("toggle-keyboard")),
    )
    .unwrap();
    let out = edit(&out, "gestures.four.pinch_out", None).unwrap();
    let (s, _) = Settings::parse(&out);
    assert_eq!(s.choice("gestures.three.up"), "home");
    assert_eq!(s.choice("gestures.three.pinch_in"), "toggle-keyboard");
    assert_eq!(s.choice("gestures.four.pinch_out"), "maximize-tile");
    assert!(out.contains("[gestures.four]\nleft = \"spin\"\n"), "{out}");
    let out = edit(&out, "gestures.four.left", None).unwrap();
    assert!(!out.contains("four"), "an emptied table goes: {out}");

    let out = edit("", "gestures.four.up", Some(Value::Choice("home"))).unwrap();
    assert_eq!(out, "version = 1\n\n[gestures]\nfour.up = \"home\"\n");
    let out = edit(
        &out,
        "gestures.three.down",
        Some(Value::Choice("notifications")),
    )
    .unwrap();
    assert_eq!(
        out,
        "version = 1\n\n[gestures]\nfour.up = \"home\"\nthree.down = \"notifications\"\n"
    );
    let out = edit(&out, "gestures.four.up", Some(Value::Choice("overview"))).unwrap();
    assert_eq!(
        out, "version = 1\n\n[gestures]\nthree.down = \"notifications\"\n",
        "the default is taken out"
    );
    assert_eq!(
        edit(&out, "gestures.three.down", None).unwrap(),
        "version = 1\n"
    );
    assert!(schema_json().contains("\"gestures.four.pinch_in\""));
    assert!(schema_markdown().contains("`gestures.three.left`"));
}

#[test]
fn words_in_either_language() {
    use subline_i18n::{Lang, with_lang};
    let screenshot = Action::Screenshot;
    let edge = Knob::get("gesture.edge_mm").unwrap();
    let out_of_range = || Settings::parse("[gesture]\nedge_mm = 9.5\n").1;
    with_lang(Lang::Ko, || {
        assert_eq!(screenshot.label(), "화면 캡처");
        assert_eq!(
            (edge.title(), edge.unit.text()),
            ("엣지 폭".to_owned(), "mm".to_owned())
        );
        assert_eq!(
            out_of_range(),
            ["gesture.edge_mm: 9.5는 2~8 밖입니다, 기본값을 씁니다"]
        );
        assert_eq!(Unit::Count.text(), "개");
    });
    with_lang(Lang::En, || {
        assert_eq!(screenshot.label(), "Screen capture");
        assert_eq!(edge.title(), "Edge Width");
        assert_eq!(
            out_of_range(),
            ["gesture.edge_mm: 9.5 is outside 2–8, using the default"]
        );
        assert_eq!(Unit::Count.text(), "");
    });
}

#[test]
fn gestures_take_the_actions_marked_for_them() {
    assert_eq!(GESTURE_ACTIONS[0], "none");
    let marked: Vec<&str> = Action::ALL
        .iter()
        .filter(|a| a.gesture())
        .map(|a| a.name())
        .collect();
    assert_eq!(GESTURE_ACTIONS[1..], marked);
    assert!(!Action::Screenshot.gesture());
    for (i, a) in Action::ALL.iter().enumerate() {
        assert!(
            Action::ALL[i + 1..].iter().all(|b| b.name() != a.name()),
            "{} twice",
            a.name()
        );
    }
}

#[test]
fn the_overview_zoom_stays_in_its_range() {
    assert_eq!(Settings::default().number("overview.zoom"), 0.5);
    assert!(
        Settings::default().flag("overview.all_displays"),
        "the overview opens on every display unless told not to"
    );
    assert!(
        Settings::default().flag("overview.esc"),
        "Esc leaves the overview unless told not to"
    );
    assert!(
        !Settings::default().flag("overview.list"),
        "the list is off unless asked for"
    );
    assert!(
        Settings::default().flag("overview.labels"),
        "the labels show unless turned off"
    );
    assert_eq!(Settings::default().number("overview.label_size"), 1.0);
    assert!(
        !Settings::default().flag("overview.fit"),
        "two stages unless asked for one"
    );
    assert_eq!(Settings::default().number("overview.whole_zoom"), 0.25);
    assert_eq!(Settings::default().number("overview.gap"), 0.02);
    let (s, warnings) = Settings::parse("[overview]\ngap = 0\nfit = false\n");
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(
        (s.number("overview.gap"), s.flag("overview.fit")),
        (0.0, false)
    );
    let (s, warnings) = Settings::parse("[overview]\ngap = 0.2\n");
    assert_eq!((s.number("overview.gap"), warnings.len()), (0.02, 1));
    let (s, warnings) = Settings::parse("[overview]\nzoom = 0.3\n");
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(s.number("overview.zoom"), 0.3);
    let (s, warnings) = Settings::parse("[overview]\nzoom = 0.99\n");
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(s.number("overview.zoom"), 0.99);
    let (s, warnings) = Settings::parse("[overview]\nzoom = 0.1\n");
    assert_eq!((s.number("overview.zoom"), warnings.len()), (0.5, 1));
}

#[test]
fn grid_knobs_live_beside_the_sizes() {
    let s = Settings::default();
    assert_eq!(s.number("grid.rows"), 3.0);
    assert_eq!(s.number("grid.columns"), 3.0);
    assert_eq!(s.choice("grid.start"), "default");
    let text = "version = 1\n\n[grid]\nsize_2 = \"5x3\"\nrows = 12\n";
    let (s, warnings) = Settings::parse(text);
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert_eq!(s.number("grid.rows"), 3.0);
    assert_eq!(s.grid_sizes.get(&2), Some(&(3, 5)));
    let out = edit(text, "grid.rows", Some(Value::Number(5.0))).unwrap();
    assert!(out.contains("size_2 = \"5x3\"\nrows = 5\n"), "{out}");
    let out = edit_grid_size(&out, 1, None).unwrap();
    assert_eq!(
        out, "version = 1\n\n[grid]\nrows = 5\n",
        "the knobs stay without a size"
    );
    let out = edit(&out, "grid.rows", None).unwrap();
    assert_eq!(out, "version = 1\n");
    let (s, warnings) = Settings::parse("[grid]\nrows = 4\ncolumns = 8\n");
    assert_eq!(
        (
            s.number("grid.rows"),
            s.number("grid.columns"),
            warnings.len()
        ),
        (5.0, 9.0, 2),
        "a grid is odd: even rounds up"
    );
    let out = reset_knobs("[grid]\nsize_2 = \"5x3\"\nstart = \"last\"\n").unwrap();
    assert_eq!(Settings::parse(&out).0.grid_sizes.get(&2), Some(&(3, 5)));
    assert!(!out.contains("start"), "{out}");
}

#[test]
fn grids_have_their_own_sizes() {
    let text = "[grid]\nrows = 3\ncolumns = 5\nsize_2 = \"5x3\"\nsize_3 = \"4X1\"\nsize_4 = \"big\"\nsize_5 = \"11x3\"\nsize_6 = 3\n";
    let (s, warnings) = Settings::parse(text);
    assert_eq!(warnings.len(), 4, "{warnings:?}");
    assert_eq!(s.grid_size(0), (3, 5), "grid 1 has the global size");
    assert_eq!(s.grid_size(1), (3, 5));
    assert_eq!(s.grid_size(2), (1, 5), "an even count rounds up");
    assert_eq!(
        s.grid_size(3),
        (3, 5),
        "what cannot be read is the global size"
    );
    assert_eq!(s.grid_size(4), (3, 5));
    assert_eq!(s.grid_size(5), (3, 5));
    assert_eq!(parse_grid_size(" 7 × 9 "), Some((9, 7)));
    assert_eq!(parse_grid_size("0x3"), None);

    let out = edit_grid_size("[grid]\nsize_2 = \"5x3\"\n", 0, Some((5, 3))).unwrap();
    assert_eq!(
        out,
        "version = 1\n[grid]\nsize_2 = \"5x3\"\nsize_1 = \"3x5\"\n"
    );
    let (s, warnings) = Settings::parse(&out);
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!((s.grid_size(0), s.grid_size(1)), ((5, 3), (3, 5)));
    let out = edit_grid_size(&out, 0, None).unwrap();
    assert_eq!(out, "version = 1\n[grid]\nsize_2 = \"5x3\"\n");
    assert_eq!(
        edit_grid_size(&edit_grid_size("", 8, Some((1, 1))).unwrap(), 8, None).unwrap(),
        "version = 1\n"
    );
    assert!(edit_grid_size("", 9, None).is_err());
}

#[test]
fn set_takes_only_values_of_the_knobs_kind() {
    let mut s = Settings::default();
    s.set("keyboard.preview", Value::Bool(true));
    s.set("keyboard.long_press", Value::Number(1.0));
    s.set("no.such", Value::Bool(true));
    assert!(s.flag("keyboard.preview"));
    assert!(s.flag("keyboard.long_press"));
    assert!(s.is_set("keyboard.preview") && !s.is_set("keyboard.long_press"));
}

#[test]
fn a_knob_is_set_only_by_a_usable_value() {
    let (s, _) = Settings::parse("[display]\nscale = 2.0\n");
    assert!(s.is_set("display.scale"), "even at the default");
    let (s, _) = Settings::parse("[display]\nscale = 9.0\n");
    assert!(!s.is_set("display.scale"));
    let (s, _) = Settings::parse("[display]\nscale = 0.5\n");
    assert_eq!(
        (s.is_set("display.scale"), s.number("display.scale")),
        (true, 0.5),
        "below 1 holds more"
    );
    let (s, _) = Settings::parse("[display]\nscale = 0.4\n");
    assert!(!s.is_set("display.scale"));
    assert_ne!(
        Settings::parse("[display]\nscale = 2.0\n").0,
        Settings::default(),
        "a removed value is a change"
    );
    assert!(!Settings::default().is_set("display.scale"));
}

#[test]
fn every_default_is_in_range() {
    let (s, warnings) = Settings::parse("");
    assert!(warnings.is_empty());
    for knob in KNOBS {
        if let (Kind::Number { min, max }, Value::Number(v)) = (knob.kind, knob.default) {
            assert!((min..=max).contains(&v), "{}", knob.key);
        }
    }
    assert!(schema_markdown().contains("`gesture.edge_mm`"));
    let _ = s;
}

#[test]
fn accent_and_focus_colours() {
    let s = Settings::default();
    assert_eq!(s.accent(), [0x35, 0x84, 0xe4]);
    assert_eq!(s.focus_border_color(), s.accent());
    assert!(s.flag("focus.highlight") && s.flag("focus.border") && !s.flag("focus.dim"));
    assert_eq!(s.number("focus.dim_strength"), 0.15);

    let (s, warnings) = Settings::parse("[appearance]\naccent = \"green\"\n");
    assert!(warnings.is_empty());
    assert_eq!((s.accent(), s.accent_name()), ([0x3a, 0x94, 0x4a], "green"));
    assert_eq!(
        s.focus_border_color(),
        [0x3a, 0x94, 0x4a],
        "the border follows the accent"
    );

    let (s, warnings) = Settings::parse(
        "[appearance]\naccent = \"custom\"\naccent_color = \"#E01B24\"\n[focus]\nborder_color = \"custom\"\nborder_custom = \"#00ff00\"\n",
    );
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(
        (s.accent(), s.accent_name()),
        ([0xe0, 0x1b, 0x24], "red"),
        "a custom accent is told as the nearest named one"
    );
    assert_eq!(s.focus_border_color(), [0, 0xff, 0]);

    let (s, warnings) = Settings::parse("[focus]\nborder_custom = \"green\"\ndim_strength = 2\n");
    assert_eq!(warnings.len(), 2);
    assert_eq!(s.color("focus.border_custom"), [0x35, 0x84, 0xe4]);

    let out = edit(
        "",
        "focus.border_custom",
        Some(Value::Color([0x12, 0xab, 0xff])),
    )
    .unwrap();
    assert_eq!(out, "version = 1\n\n[focus]\nborder_custom = \"#12abff\"\n");
    assert_eq!(
        Settings::parse(&out).0.color("focus.border_custom"),
        [0x12, 0xab, 0xff]
    );
    assert!(schema_json().contains("\"color\""));
}

#[test]
fn the_saver_only_reduces_motion() {
    let read = |text: &str| Settings::parse(text);
    assert_eq!(read("").0.choice("appearance.motion"), "full");

    let saving = |text: &str| {
        let mut s = read(text).0;
        s.set_saving(true);
        s.choice("appearance.motion")
    };
    assert_eq!(saving(""), "reduced", "the saver reduces motion");
    assert_eq!(
        saving("[appearance]\nmotion = \"off\"\n"),
        "off",
        "and leaves it off"
    );
    assert_eq!(saving("[power]\nsaver_motion = false\n"), "full");
}

#[test]
fn the_scale_is_written_even_at_its_default() {
    let text = edit("version = 1\n", "display.scale", Some(Value::Number(2.0))).unwrap();
    assert!(
        text.contains("scale = 2"),
        "unset, it is worked out from the panel: {text}"
    );
    assert!(
        !edit(&text, "display.scale", None)
            .unwrap()
            .contains("scale"),
        "taken out when asked"
    );
}

/// Writes `values` one after another from an empty file, reading each back; the last is the
/// empty one, which leaves the file as bare as it began.
fn reads_back<T: PartialEq + std::fmt::Debug>(
    key: &str,
    values: &[T],
    write: impl Fn(&str, &T) -> Result<String, String>,
    read: impl Fn(&Settings) -> T,
) {
    let mut text = String::new();
    for value in values {
        text = write(&text, value).unwrap();
        let (s, warnings) = Settings::parse(&text);
        assert!(warnings.is_empty(), "{key}: {warnings:?}\n{text}");
        assert_eq!(read(&s), *value, "{key}:\n{text}");
    }
    assert_eq!(text, "version = 1\n", "{key}: the empty value takes it out");
}

#[test]
fn every_list_the_file_holds_reads_back_as_written() {
    use std::collections::BTreeMap;
    let strings = |s: &[&str]| s.iter().map(|t| t.to_string()).collect::<Vec<_>>();
    reads_back(
        "dock.pinned",
        &[
            strings(&["foot", "org.gnome.Nautilus"]),
            strings(&["org.gnome.Calculator"]),
            vec![],
        ],
        |t, v| edit_dock_pinned(t, v),
        |s| s.dock_pinned.clone(),
    );
    reads_back(
        "home.hidden",
        &[
            strings(&["a.desktop", "b.desktop"]),
            strings(&["c.desktop"]),
            vec![],
        ],
        |t, v| edit_home_hidden(t, v),
        |s| s.home_hidden.clone(),
    );
    reads_back(
        "control_center.order and hidden",
        &[
            Some(strings(&["keep_awake", "wifi", "lock"])),
            Some(strings(&["torch"])),
            Some(vec![]),
            None,
        ],
        |t, v| edit_control_center_tiles(t, v.as_deref()),
        |s| s.control_center_tiles.clone(),
    );
    for grid in 0..9 {
        reads_back(
            &format!("grid.size of grid {grid}"),
            &[Some((3, 5)), Some((1, 9)), None],
            |t, v| edit_grid_size(t, grid, *v),
            |s| s.grid_sizes.get(&(grid + 1)).copied(),
        );
    }
    reads_back(
        "keys.bind",
        &[Some("home"), Some("spawn:foot"), None],
        |t, v| edit_binding(t, "Mod+J", *v),
        |s| match s.bindings.as_slice() {
            [] => None,
            [(combo, action)] if combo == "Mod+J" => Some(intern(action)),
            more => panic!("one binding written, read {more:?}"),
        },
    );
    reads_back(
        "shaders.chain",
        &[
            strings(&["crt/crt", "~/paper.frag"]),
            strings(&["mono"]),
            vec![],
        ],
        |t, v| shaders::edit_chain(t, v),
        |s| s.screen_shaders(),
    );
    reads_back(
        "shaders.values",
        &[Some(0.25), Some(4.0), None],
        |t, v| shaders::edit_value(t, "crt/crt", "CURVE", *v),
        |s| match s.shader_values("crt/crt") {
            [] => None,
            [(knob, v)] if knob == "CURVE" => Some(*v),
            more => panic!("one value written, read {more:?}"),
        },
    );
    let preset = |chain: &[&str], values: &[(&str, &str, f64)]| shaders::Preset {
        chain: strings(chain),
        values: values
            .iter()
            .fold(BTreeMap::new(), |mut all, (shader, knob, v)| {
                all.entry(shader.to_string())
                    .or_insert_with(Vec::new)
                    .push((knob.to_string(), *v));
                all
            }),
    };
    reads_back(
        "shaders.presets",
        &[
            Some(preset(
                &["crt/crt", "mono"],
                &[("crt/crt", "CURVE", 0.25), ("mono", "LEVEL", 2.0)],
            )),
            Some(preset(&["mono"], &[])),
            None,
        ],
        |t, v: &Option<shaders::Preset>| {
            let Some(p) = v else {
                return shaders::delete_preset(t, "mine");
            };
            let mut t = shaders::edit_chain(t, &p.chain)?;
            for (shader, values) in &p.values {
                for (knob, v) in values {
                    t = shaders::edit_value(&t, shader, knob, Some(*v))?;
                }
            }
            t = shaders::save_preset(&t, "mine")?;
            for (shader, values) in &p.values {
                for (knob, _) in values {
                    t = shaders::edit_value(&t, shader, knob, None)?;
                }
            }
            shaders::edit_chain(&t, &[])
        },
        |s| s.shader_presets.get("mine").cloned(),
    );
    let saved = shaders::save_preset(
        &shaders::edit_value(
            &shaders::edit_chain("", &strings(&["crt/crt"])).unwrap(),
            "crt/crt",
            "CURVE",
            Some(0.25),
        )
        .unwrap(),
        "mine",
    )
    .unwrap();
    let cleared = shaders::edit_value(
        &shaders::edit_chain(&saved, &[]).unwrap(),
        "crt/crt",
        "CURVE",
        None,
    )
    .unwrap();
    let (s, _) = Settings::parse(&shaders::apply_preset(&cleared, "mine").unwrap());
    assert_eq!(
        (s.screen_shaders(), s.shader_values("crt/crt")),
        (strings(&["crt/crt"]), &[("CURVE".to_owned(), 0.25)][..]),
        "a preset applied is the chain and values it was saved from"
    );
    reads_back(
        "look.<name>",
        &[Some(0.5), Some(12.0), None],
        |t, v| edit_look_tune(t, "glass", "blur", v.map(Turned::Number)),
        |s| s.look_number("glass", "blur"),
    );
    reads_back(
        "pip.rules",
        &[
            vec![
                pip::Rule::new(Some("mpv"), None),
                pip::Rule::new(None, Some("Video*")),
            ],
            vec![pip::Rule::new(Some("*vlc*"), Some(""))],
            vec![],
        ],
        |t, v| pip::edit(t, v),
        |s| s.pip_rules.clone(),
    );
    let command = |name: &str, run: &str, terminal| commands::Command {
        name: name.into(),
        run: run.into(),
        terminal,
    };
    reads_back(
        "home.commands",
        &[
            vec![
                command("NAS", "ssh nas", true),
                command("Edit", "gnome-text-editor", false),
            ],
            vec![command("Top", "htop", true)],
            vec![],
        ],
        |t, v| commands::edit(t, v),
        |s| s.commands.clone(),
    );
    let category = |name: &str, apps: &[&str]| categories::Category {
        name: name.into(),
        apps: strings(apps),
    };
    reads_back(
        "home.categories",
        &[
            vec![
                category("일", &["a.desktop", "b.desktop"]),
                category("Empty", &[]),
            ],
            vec![category("Games", &["c.desktop"])],
            vec![],
        ],
        |t, v| categories::edit(t, v),
        |s| s.home_categories.clone(),
    );
    let mouse = |name: &str,
                 speed: Option<f64>,
                 cursor: Option<&str>,
                 buttons: &[(mice::MouseButton, &str)]| mice::Mouse {
        values: speed
            .map(|v| ("mouse.speed", Value::Number(v)))
            .into_iter()
            .collect(),
        cursor: cursor.map(str::to_owned),
        buttons: buttons
            .iter()
            .map(|(b, press)| (*b, mice::Press::parse(press).unwrap()))
            .collect(),
        ..mice::Mouse::new(name)
    };
    reads_back(
        "mouse.devices",
        &[
            vec![
                mouse("G \"Pro\"", Some(-0.25), None, &[]),
                mouse(
                    "작은 마우스",
                    None,
                    Some("cat"),
                    &[
                        (mice::MouseButton::Side, "spawn:foot"),
                        (mice::MouseButton::Extra, "click:middle"),
                    ],
                ),
            ],
            vec![mouse("b", Some(1.0), None, &[])],
            vec![],
        ],
        |t, v| mice::edit(t, v),
        |s| s.mice.clone(),
    );
    reads_back(
        "background.image",
        &["/a.png".to_owned(), "~/b c.jpg".to_owned(), String::new()],
        |t, v| edit_background_image(t, v),
        |s| s.background_image.clone(),
    );
    reads_back(
        "touch.output",
        &["DP-1".to_owned(), "Wacom|ABC|123".to_owned(), String::new()],
        |t, v| edit_touch_output(t, v),
        |s| s.touch_output.clone(),
    );
}

#[test]
fn every_key_the_code_builds_is_a_knob() {
    type FitsKind = fn(&Kind) -> bool;
    let mut built: Vec<(String, FitsKind)> = Vec::new();
    for edge in subline_gesture::Edge::ALL {
        let knobs = EdgeKnobs::of(edge);
        for key in knobs.zones {
            built.push((key.to_owned(), |k| matches!(k, Kind::Text)));
        }
        for key in knobs.bounds {
            built.push((key.to_owned(), |k| matches!(k, Kind::Number { .. })));
        }
    }
    for count in ["three", "four"] {
        for gesture in subline_gesture::Gesture::ALL {
            built.push((format!("gestures.{count}.{}", gesture.name()), |k| {
                matches!(k, Kind::Choice(_))
            }));
        }
    }
    for class in sound_pack::Class::ALL {
        built.push((format!("keyboard.sound_{}", class.name()), |k| {
            matches!(k, Kind::Choice(_))
        }));
        built.push((format!("keyboard.sound_{}_volume", class.name()), |k| {
            matches!(k, Kind::Number { .. })
        }));
    }
    assert_eq!(built.len(), 12 + 8 + 12 + 14);
    let wrong: Vec<&str> = built
        .iter()
        .filter(|(key, fits)| !Knob::get(key).is_some_and(|k| fits(&k.kind)))
        .map(|(key, _)| key.as_str())
        .collect();
    assert!(
        wrong.is_empty(),
        "built, but no knob of that kind: {wrong:?}"
    );
}

#[test]
fn every_literal_shaped_like_a_key_is_a_knob() {
    let sections: std::collections::BTreeSet<&str> = KNOBS
        .iter()
        .filter_map(|k| k.key.split_once('.'))
        .map(|(s, _)| s)
        .collect();
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let (mut seen, mut unknown) = (0, Vec::new());
    let mut dirs = vec![root.join("compositor/src"), root.join("settings/src")];
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                dirs.push(path);
                continue;
            }
            if path.extension().is_none_or(|e| e != "rs") {
                continue;
            }
            let text = std::fs::read_to_string(&path).unwrap();
            for section in &sections {
                let open = format!("\"{section}.");
                for (at, _) in text.match_indices(&open) {
                    let rest = &text[at + 1..];
                    let Some(end) = rest.find(|c: char| {
                        !(c.is_ascii_lowercase() || c.is_ascii_digit() || "._".contains(c))
                    }) else {
                        continue;
                    };
                    if !rest[end..].starts_with('"') {
                        continue;
                    }
                    let key = &rest[..end];
                    let before = text[..at].trim_end();
                    // A prefix asked of a key, a section's prefix, or a file's name.
                    if key.ends_with('.')
                        || before.ends_with("starts_with(")
                        || before.ends_with("join(")
                    {
                        continue;
                    }
                    seen += 1;
                    if Knob::get(key).is_none() {
                        unknown.push(format!("{}: {key}", path.display()));
                    }
                }
            }
        }
    }
    assert!(seen > 300, "the scan found the keys ({seen})");
    assert!(unknown.is_empty(), "not in KNOBS: {unknown:?}");
}

#[test]
fn keyboard_styles_match_the_built_in_boards() {
    use subline_osk_layout::Style;

    let mut expected = Style::ALL.map(Style::name);
    expected.sort_unstable();
    for key in ["keyboard.style_landscape", "keyboard.style_portrait"] {
        let knob = Knob::get(key).unwrap();
        let Kind::Choice(choices) = knob.kind else {
            panic!("{key} is not a choice");
        };
        let mut actual = choices.to_vec();
        actual.sort_unstable();
        assert_eq!(actual, expected, "{key}");
        assert_eq!(knob.default, Value::Choice(Style::Wide.name()), "{key}");
    }
}

#[test]
fn explicit_keyboard_styles_override_the_default_independently() {
    let (s, warnings) =
        Settings::parse("[keyboard]\nstyle_portrait = 'mobile'\nstyle_landscape = 'full'\n");
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(s.choice("keyboard.style_portrait"), "mobile");
    assert_eq!(s.choice("keyboard.style_landscape"), "full");
}

#[test]
fn every_set_of_words_is_a_knobs_list() {
    for (set, names) in CHOICES {
        assert!(
            KNOBS
                .iter()
                .any(|k| matches!(k.kind, Kind::Choice(list) if list == *names)),
            "{set}"
        );
    }
    assert_eq!(LiftedStyle::NAMES[1..], *EmptyStyle::NAMES);
    for &lifted in &LiftedStyle::ALL[1..] {
        assert_eq!(lifted.style(EmptyStyle::Hole).name(), lifted.name());
    }
}
