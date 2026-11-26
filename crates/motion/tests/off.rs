//! Motion turned off: process-wide, so a binary of its own.

use std::time::{Duration, Instant};

use subline_gesture::Config;
use subline_motion::{Ease, Reveal, Scroller, Slide, named_curve, off, reduced, set_off};

#[test]
fn off_puts_what_moves_by_itself_at_its_end_and_lets_a_thrown_scroll_glide() {
    set_off(true);
    assert!(off() && reduced(), "off is reduced too");
    let now = Instant::now();

    let mut aimed = Slide::at(0.0);
    aimed.aim(1.0, now, 20.0);
    assert_eq!(aimed.value(now), 1.0);
    assert!(!aimed.motion.is_moving());

    let mut let_go = Slide::at(0.0);
    let_go.hold(0.4);
    assert_eq!(let_go.value(now), 0.4, "what a finger holds is where it is");
    let_go.go(1.0, 3.0, now, 20.0);
    assert_eq!(let_go.value(now), 1.0, "let go, at once where it goes");

    let mut reveal = Reveal::at(0.0);
    reveal.aim(true, now, 20.0);
    assert_eq!(reveal.slide.value(now), 1.0);

    let ease = Ease {
        curve: named_curve("smooth", "").unwrap(),
        seconds: 0.3,
    };
    assert_eq!(ease.at(0.0), (1.0, 0.0));

    let config = Config::default();
    let mut scroll = Scroller::default();
    scroll.fit(-10_000.0, 0.0, 0.0);
    scroll.drag(-100.0);
    scroll.release(-2000.0, now, &config);
    let later = scroll.value(now + Duration::from_millis(50));
    assert!(
        later < -100.0 && later > scroll.slide.target,
        "a throw still glides: {later}"
    );
    set_off(false);
}
