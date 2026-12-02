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
    if settings.flag("shell.edges") {
        ways.extend(edges(action, settings));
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

/// How far in a pull from a zone bound to `home` or the overview goes for `action`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Reach {
    Plain,
    Half,
    Far,
}

/// The pulls from the edge zones that do `action`: a whole edge when its three zones do, else
/// each zone by its name on the Edges page. A zone bound to `home` has the dock before it, and
/// the overview between when `gesture.bottom_overview` is on.
fn edges(action: &str, settings: &subline_config::Settings) -> Vec<String> {
    let stages = settings.flag("gesture.bottom_overview");
    let dock = settings.flag("shell.dock");
    let reach = |bound: &str| match (bound, action) {
        ("home", "home") if stages || dock => Some(Reach::Far),
        ("home", "overview") if stages => Some(Reach::Half),
        (bound, action) if bound == action => Some(Reach::Plain),
        _ => None,
    };
    let mut ways = Vec::new();
    for edge in subline_config::Edge::ALL {
        let knobs = subline_config::EdgeKnobs::of(edge);
        let reaches = knobs.zones.map(|key| reach(settings.text(key).trim()));
        let whole = reaches[0].is_some() && reaches.iter().all(|r| *r == reaches[0]);
        for (key, r) in knobs.zones.iter().zip(reaches) {
            let Some(r) = r else { continue };
            let place = if whole {
                edge_name(edge)
            } else {
                subline_config::Knob::get(key).map_or_else(|| (*key).to_owned(), |k| k.title())
            };
            ways.push(pull(edge, &place, r));
            if whole {
                break;
            }
        }
    }
    ways
}

fn edge_name(edge: subline_config::Edge) -> String {
    match edge {
        subline_config::Edge::Top => tr!("tutorial-edge-top"),
        subline_config::Edge::Bottom => tr!("tutorial-edge-bottom"),
        subline_config::Edge::Left => tr!("tutorial-edge-left"),
        subline_config::Edge::Right => tr!("tutorial-edge-right"),
    }
}

fn pull(edge: subline_config::Edge, place: &str, reach: Reach) -> String {
    let far = match reach {
        Reach::Plain => String::new(),
        Reach::Half => tr!("tutorial-edge-half") + " ",
        Reach::Far => tr!("tutorial-edge-far") + " ",
    };
    let far = far.as_str();
    match edge {
        subline_config::Edge::Top => tr!("tutorial-pull-down", place = place, far = far),
        subline_config::Edge::Bottom => tr!("tutorial-pull-up", place = place, far = far),
        subline_config::Edge::Left => tr!("tutorial-pull-right", place = place, far = far),
        subline_config::Edge::Right => tr!("tutorial-pull-left", place = place, far = far),
    }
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

    #[test]
    fn the_edges_are_told_as_the_zones_are_bound() {
        let told = |toml: &str, action: &str| {
            let settings = subline_config::Settings::parse(&format!("version = 1\n{toml}")).0;
            subline_i18n::with_lang(subline_i18n::Lang::En, || edges(action, &settings))
        };
        assert_eq!(
            told("", "home"),
            ["Swipe all the way up from the bottom edge"]
        );
        assert_eq!(
            told("", "overview"),
            ["Pull down from Top Edge, Left"],
            "the bottom has no overview unless asked"
        );
        assert_eq!(
            told("[gesture]\nbottom_overview = true\n", "overview"),
            [
                "Pull down from Top Edge, Left",
                "Swipe halfway up from the bottom edge"
            ]
        );
        assert_eq!(
            told("[shell]\ndock = false\n", "home"),
            ["Swipe up from the bottom edge"],
            "no dock to go past"
        );
        let moved = "[edges]\nbottom.center = \"overview\"\n";
        assert_eq!(
            told(moved, "home"),
            [
                "Swipe all the way up from Bottom Edge, Left",
                "Swipe all the way up from Bottom Edge, Right"
            ]
        );
        assert_eq!(
            told(moved, "overview"),
            [
                "Pull down from Top Edge, Left",
                "Swipe up from Bottom Edge, Center"
            ]
        );
        assert_eq!(
            told("", "toggle-keyboard"),
            ["Swipe in from Right Edge, Bottom"]
        );
    }
}
