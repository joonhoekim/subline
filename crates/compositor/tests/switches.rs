mod common;

use common::{Compositor, wait_for};
use subline_ipc::{Request, Response, SwitchKind};

fn lid(compositor: &Compositor, closed: bool) {
    compositor.send(Request::Switch {
        switch: SwitchKind::Lid,
        on: closed,
    });
}

/// Whether each display is on, by name.
fn shown(compositor: &Compositor) -> Vec<(String, bool)> {
    compositor
        .outputs()
        .outputs
        .into_iter()
        .map(|o| (o.name, o.enabled))
        .collect()
}

fn panel_on(compositor: &Compositor) -> bool {
    compositor
        .outputs()
        .outputs
        .iter()
        .find(|o| o.builtin)
        .is_some_and(|o| o.enabled)
}

#[test]
fn a_closed_lid_turns_the_panel_off_while_another_display_shows() {
    let compositor = Compositor::start("952x1520");
    lid(&compositor, true);
    compositor.state();
    assert!(
        panel_on(&compositor),
        "alone, the panel stays on: {:?}",
        shown(&compositor)
    );

    let Response::Outputs(_) = compositor.send(Request::OutputAdd {
        size: [1920, 1080],
        scale: Some(1.0),
    }) else {
        panic!()
    };
    wait_for("the panel off under the lid", || {
        (!panel_on(&compositor)).then_some(())
    });
    assert!(
        compositor
            .outputs()
            .outputs
            .iter()
            .any(|o| !o.builtin && o.enabled && o.primary),
        "the monitor is the main display: {:?}",
        shown(&compositor)
    );

    // A change made while the lid is closed is remembered, the panel's off is not.
    let monitor = compositor
        .outputs()
        .outputs
        .into_iter()
        .find(|o| !o.builtin)
        .unwrap()
        .name;
    let change = subline_ipc::OutputChange {
        name: monitor.clone(),
        scale: Some(1.5),
        ..Default::default()
    };
    let Response::Outputs(_) = compositor.send(Request::OutputSet(vec![change])) else {
        panic!()
    };
    let file = std::fs::read_to_string(compositor.dir().join("subline/displays.toml")).unwrap();
    assert!(
        file.contains("1.5") && !file.contains("enabled = false"),
        "{file}"
    );
    assert!(!panel_on(&compositor));

    lid(&compositor, false);
    wait_for("the panel back", || panel_on(&compositor).then_some(()));

    lid(&compositor, true);
    wait_for("off again", || (!panel_on(&compositor)).then_some(()));
    compositor.send(Request::OutputRemove { name: monitor });
    wait_for("the panel back when the monitor goes", || {
        panel_on(&compositor).then_some(())
    });
}

#[test]
fn tablet_mode_counts_as_no_keyboard() {
    let compositor = Compositor::new("1520x952")
        .args(&["--physical-keyboard"])
        .config("version = 1\n")
        .start();
    compositor.wait_still();
    assert_eq!(compositor.state().empty.as_deref(), Some("none"));
    compositor.send(Request::Switch {
        switch: SwitchKind::TabletMode,
        on: true,
    });
    assert_eq!(
        compositor.state().empty.as_deref(),
        Some("home"),
        "folded away, the keyboard is as good as none"
    );
    compositor.send(Request::Switch {
        switch: SwitchKind::TabletMode,
        on: false,
    });
    assert_eq!(compositor.state().empty.as_deref(), Some("none"));
}
