//! Control center's model: the tiles, sliders and power items a finger can hit, what it shows
//! of the rest of the shell, and a display's control center as it is shown and touched there.

use std::time::Instant;

use subline_motion::{Reveal, SETTLED};

use crate::touch::LongPress;

pub const TOGGLES: usize = 6;
pub const KEYBOARD: usize = 3;
pub const SLIDERS: usize = 2;
pub const VOLUME: usize = 1;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Hit {
    Screenshot,
    Settings,
    Power,
    Toggle(usize),
    /// The keyboard tile's menu, opened and closed.
    Expand,
    Follow,
    Slider(usize),
    Media(&'static str),
    Logout,
    Reboot,
    PowerOff,
    Cancel,
}

/// What the control center shows of the rest of the shell, made for drawing it.
#[derive(Debug, Clone, Default)]
pub struct CcFacts {
    pub battery: String,
    pub toggles: [(Option<bool>, String); TOGGLES],
    /// The keyboard follows the physical one.
    pub follow: bool,
}

/// A display's control center as it is shown and touched there.
#[derive(Default)]
pub struct CcView {
    pub power_menu: bool,
    pub slider: Option<(usize, f64)>,
    pub hold: Option<(Hit, LongPress)>,
    /// The keyboard tile's menu.
    pub expand: Reveal,
    /// The sliders' names' column, as wide as the language's names want, and that language.
    pub label_w: Option<(subline_i18n::Lang, i32)>,
}

impl CcView {
    /// Away, it forgets the power menu, the slider held and the keyboard menu.
    pub fn tick(&mut self, shown: bool, now: Instant) {
        if !shown {
            self.power_menu = false;
            self.slider = None;
            self.expand = Reveal::at(0.0);
        }
        self.expand.settled(now, SETTLED);
    }

    /// Long press `press` held long enough: the item it holds, if the press is still the one
    /// holding it.
    pub fn held(&mut self, press: LongPress) -> Option<Hit> {
        let (hit, since) = self.hold?;
        if since != press {
            return None;
        }
        self.hold = None;
        Some(hit)
    }

    pub fn animating(&self) -> bool {
        self.hold.is_some() || self.expand.is_moving()
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn only_the_press_holding_an_item_lets_it_go() {
        let mut cc = CcView::default();
        let press = LongPress::new(Duration::from_millis(500));
        let other = LongPress { at: press.at + Duration::from_millis(1), ..press };
        cc.hold = Some((Hit::Reboot, press));
        assert_eq!(cc.held(other), None, "an older press");
        assert_eq!(cc.held(press), Some(Hit::Reboot));
        assert_eq!(cc.held(press), None, "once");
    }

    #[test]
    fn away_it_forgets_the_menus() {
        let mut cc = CcView { power_menu: true, slider: Some((VOLUME, 0.5)), ..CcView::default() };
        cc.tick(true, Instant::now());
        assert!(cc.power_menu);
        cc.tick(false, Instant::now());
        assert!(!cc.power_menu && cc.slider.is_none());
    }
}
