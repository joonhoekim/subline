//! The language chosen in the settings, over the session's, and back.

mod common;

use common::Compositor;
use subline_ipc::Action;

fn shot(compositor: &Compositor) -> common::Shot {
    compositor.wait_still();
    compositor.screenshot()
}

#[test]
fn a_language_chosen_redraws_the_shell_in_it_and_auto_goes_back() {
    let compositor = Compositor::new("1280x800").languages("en").start();
    compositor.action(Action::Home);
    let korean = shot(&compositor);
    compositor.configure("[appearance]\nlanguage = \"en\"\n");
    let english = shot(&compositor);
    assert!(
        !english.same(&korean),
        "the date and the search field in English"
    );
    compositor.configure("[appearance]\nlanguage = \"auto\"\n");
    assert!(
        shot(&compositor).same(&korean),
        "the session's Korean again"
    );

    compositor.action(Action::ControlCenter);
    let korean = shot(&compositor);
    compositor.configure("[appearance]\nlanguage = \"en\"\n");
    assert!(!shot(&compositor).same(&korean));
    compositor.configure("[appearance]\nlanguage = \"ko\"\n");
    assert!(shot(&compositor).same(&korean));
}
