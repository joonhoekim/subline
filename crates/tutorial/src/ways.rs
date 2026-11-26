use subline_i18n::tr;

use crate::model::Step;

/// The ways `action` is done, as the person's settings bind them: its keys (`bindings` as
/// combo and action, `main` the Mod key's name) and its gestures. A gesture to the column beside
/// moves to the cell beside, not to the tile: not told there.
pub fn how(
    action: &str,
    bindings: &[(String, String)],
    main: &str,
    settings: &subline_config::Settings,
) -> Vec<String> {
    let mut ways: Vec<String> = Vec::new();
    if let Some(combo) = key(action, bindings, main) {
        ways.push(combo);
    }
    if settings.flag("shell.edges")
        && let Some(edge) = edge(action)
    {
        ways.push(edge);
    }
    let beside = matches!(action, "focus-left" | "focus-right");
    for knob in subline_config::KNOBS
        .iter()
        .filter(|k| k.key.starts_with("gestures."))
    {
        if !beside && settings.choice(knob.key) == action {
            ways.push(knob.title());
        }
    }
    ways
}

/// The first key bound to `action`, its Mod named `main`.
fn key(action: &str, bindings: &[(String, String)], main: &str) -> Option<String> {
    let (combo, _) = bindings.iter().find(|(_, a)| a == action)?;
    Some(
        combo
            .split('+')
            .map(|p| {
                if p.eq_ignore_ascii_case("mod") {
                    main
                } else {
                    p
                }
            })
            .collect::<Vec<_>>()
            .join("+"),
    )
}

/// The ways `step` is done, as the card tells them. A step teaching several actions names each
/// with its key. On a touch display (`touch`) the finger's way comes first.
pub fn ways(
    step: &Step,
    bindings: &[(String, String)],
    main: &str,
    settings: &subline_config::Settings,
    touch: bool,
) -> Vec<String> {
    let mut ways: Vec<String> = step
        .touch()
        .filter(|_| touch)
        .map(str::to_owned)
        .into_iter()
        .collect();
    let Some(action) = &step.action else {
        return ways;
    };
    if step.with.is_empty() {
        ways.extend(how(action, bindings, main, settings));
        return ways;
    }
    ways.extend(std::iter::once(action).chain(&step.with).filter_map(|a| {
        let key = key(a, bindings, main)?;
        Some(match subline_config::Action::named(a) {
            Some(named) => format!("{} {key}", subline_config::Label::label(&named)),
            None => key,
        })
    }));
    ways
}

/// The shell's own edge for `action`.
fn edge(action: &str) -> Option<String> {
    Some(match action {
        "home" => tr!("tutorial-edge-home"),
        "overview" => tr!("tutorial-edge-overview"),
        "control-center" => tr!("tutorial-edge-control-center"),
        "notifications" => tr!("tutorial-edge-notifications"),
        "toggle-keyboard" => tr!("tutorial-edge-keyboard"),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::chapters;

    #[test]
    fn how_reads_the_persons_keys_and_gestures() {
        let settings = subline_config::Settings::default();
        let bindings = vec![("Mod+O".to_owned(), "overview".to_owned())];
        let ways = how("overview", &bindings, "Super", &settings);
        assert_eq!(ways[0], "Super+O");
        assert!(
            ways.len() >= 2,
            "the edge and the four fingers too: {ways:?}"
        );
        let off = subline_config::Settings::parse("version = 1\n[shell]\nedges = false\n[gestures.four]\nup = \"none\"\npinch_in = \"none\"\n").0;
        assert_eq!(how("overview", &bindings, "Alt", &off), ["Alt+O"]);
        assert!(how("pick-color", &[], "Super", &settings).is_empty());
        let left = vec![("Mod+J".to_owned(), "focus-left".to_owned())];
        assert_eq!(
            how("focus-left", &left, "Super", &settings),
            ["Super+J"],
            "the fingers go to the cell beside"
        );
        let size = chapters()
            .iter()
            .flat_map(|c| &c.steps)
            .find(|s| s.id == "size")
            .unwrap();
        let keys: Vec<(String, String)> = [
            ("Mod+R", "cycle-split"),
            ("Mod+Equal", "grow-tile"),
            ("Mod+Minus", "shrink-tile"),
        ]
        .map(|(c, a)| (c.to_owned(), a.to_owned()))
        .into();
        let told = super::ways(size, &keys, "Super", &settings, false);
        assert_eq!(told.len(), 3);
        assert!(
            told[0].ends_with(" Super+R") && told[1].ends_with(" Super+Equal"),
            "each with its name: {told:?}"
        );
        let touched = super::ways(size, &keys, "Super", &settings, true);
        assert_eq!(
            (touched[0].as_str(), &touched[1..]),
            (size.touch().expect("the seam"), &told[..]),
            "the finger's way first on a touch display"
        );
        let close = chapters()
            .iter()
            .flat_map(|c| &c.steps)
            .find(|s| s.id == "close")
            .unwrap();
        assert_eq!(
            super::ways(close, &[], "Super", &settings, true),
            [close.touch().unwrap()],
            "with no key bound the finger's way is still told"
        );
        assert!(super::ways(close, &[], "Super", &settings, false).is_empty());
    }
}
