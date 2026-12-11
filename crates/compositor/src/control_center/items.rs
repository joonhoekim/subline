//! The control center's rows besides the tiles: the header's buttons, the sliders, the power
//! menu's items, each a table.

use subline_i18n::tr;

use crate::look::{Role, role};
use crate::{
    look::pal,
    panel::{PageKit, PanelKind},
    providers::{Providers, SystemCommand},
    state::Subline,
    surfaces::{Cx, Fx},
};

/// A button at the header's right end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeaderButton {
    Power,
    Settings,
    Screenshot,
    Clipboard,
}

pub(super) struct ButtonRow {
    pub button: HeaderButton,
    pub icon: &'static str,
    pub tap: fn(&mut crate::panel::Panel, &mut Cx),
}

/// Right to left.
pub(super) static BUTTONS: [ButtonRow; 4] = [
    ButtonRow {
        button: HeaderButton::Power,
        icon: "system-shutdown-symbolic",
        tap: |panel, cx| {
            panel.cc.power_menu = !panel.cc.power_menu;
            panel
                .cc
                .back(None, std::time::Instant::now(), cx.config.spring_omega);
        },
    },
    ButtonRow {
        button: HeaderButton::Settings,
        icon: "preferences-system-symbolic",
        tap: |panel, cx| {
            panel.cc_close(cx);
            cx.fx.push(Fx::OpenSettings(None));
        },
    },
    ButtonRow {
        button: HeaderButton::Screenshot,
        icon: "camera-photo-symbolic",
        tap: |panel, cx| {
            panel.cc_close(cx);
            cx.fx.push(Fx::Screenshot);
        },
    },
    ButtonRow {
        button: HeaderButton::Clipboard,
        icon: "edit-paste-symbolic",
        tap: |panel, cx| {
            panel.cc_close(cx);
            cx.fx.push(Fx::ClipOpen);
        },
    },
];

impl HeaderButton {
    pub(super) fn row(self) -> &'static ButtonRow {
        BUTTONS
            .iter()
            .find(|r| r.button == self)
            .expect("every button has a row")
    }

    /// The clipboard's only while the history keeps something.
    pub(super) fn shown(self, settings: &subline_config::Settings) -> bool {
        self != HeaderButton::Clipboard || settings.number("clipboard.history") >= 1.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Slider {
    Brightness,
    Volume,
    KeyboardBacklight,
}

pub(super) struct SliderRow {
    pub slider: Slider,
    pub name: fn(&Providers) -> String,
    /// Every name it may show, for the names' column.
    pub names: fn() -> Vec<String>,
    /// Whether the machine has what it sets, where it may come and go.
    pub shown: fn(&Providers) -> bool,
    /// 0..1; None while it cannot be set.
    pub value: fn(&Providers) -> Option<f64>,
    pub set: fn(&mut PageKit, f64),
    /// How many steps it goes by, for one that has only some.
    pub steps: fn(&Providers) -> Option<u32>,
    /// Its sound once let go of.
    pub feedback: bool,
    /// Over the tiles, not in its detail alone.
    pub over_tiles: bool,
    /// What the › at its right end opens.
    pub detail: Option<super::Detail>,
}

pub(super) static SLIDERS: [SliderRow; 3] = [
    SliderRow {
        slider: Slider::Brightness,
        name: |_| tr!("control-brightness"),
        names: || vec![tr!("control-brightness")],
        shown: |_| true,
        value: |p| Some(p.brightness().unwrap_or(0.5)),
        set: |kit, v| kit.providers.set_brightness(v.max(subline_power::DIMMEST)),
        steps: |_| None,
        feedback: false,
        over_tiles: true,
        detail: Some(super::Detail::Display),
    },
    SliderRow {
        slider: Slider::Volume,
        name: |p| {
            if p.audio.muted {
                tr!("control-muted")
            } else {
                tr!("control-volume")
            }
        },
        names: || vec![tr!("control-volume"), tr!("control-muted")],
        shown: |_| true,
        value: |p| p.audio.volume,
        set: |kit, v| {
            if v > 0.0 {
                kit.providers.audio.muted = false;
            }
            kit.providers.audio.volume = Some(v);
            kit.providers.send(SystemCommand::Volume(v));
        },
        steps: |_| None,
        feedback: true,
        over_tiles: true,
        detail: Some(super::Detail::Sound),
    },
    SliderRow {
        slider: Slider::KeyboardBacklight,
        name: |_| tr!("control-keyboard-backlight"),
        names: || vec![tr!("control-keyboard-backlight")],
        shown: |p| p.keyboard_backlight().is_some(),
        value: |p| {
            p.keyboard_backlight()
                .map(|l| l.level as f64 / l.max as f64)
        },
        set: |kit, v| {
            if let Some(max) = kit.providers.keyboard_backlight().map(|l| l.max) {
                kit.providers
                    .set_keyboard_backlight((v * max as f64).round() as u32);
            }
        },
        steps: |p| p.keyboard_backlight().map(|l| l.max),
        feedback: false,
        over_tiles: false,
        detail: None,
    },
];

impl Slider {
    pub(super) fn row(self) -> &'static SliderRow {
        &SLIDERS[self as usize]
    }
}

/// An item of the power menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PowerItem {
    Lock,
    Suspend,
    Logout,
    Reboot,
    PowerOff,
    Cancel,
}

#[derive(Clone, Copy)]
pub(super) enum PowerAct {
    /// At once, the panel going away.
    Now(subline_power::Event),
    /// Once held long enough.
    Held(fn(&mut Subline)),
    Close,
}

pub(super) struct ItemRow {
    pub item: PowerItem,
    pub name: fn() -> String,
    pub icon: Option<&'static str>,
    /// The letter that does it from the keyboard, as DankMaterialShell's.
    pub key: Option<char>,
    /// As its key cap shows it.
    pub cap: &'static str,
    pub color: fn() -> [u8; 4],
    pub act: PowerAct,
}

/// Top to bottom.
#[rustfmt::skip]
pub(super) static ITEMS: [ItemRow; 6] = [
    ItemRow { item: PowerItem::Lock, name: || tr!("control-lock"), icon: Some("system-lock-screen-symbolic"), key: Some('l'), cap: "L", color: || pal().raised, act: PowerAct::Now(subline_power::Event::Lock) },
    ItemRow { item: PowerItem::Suspend, name: || tr!("control-suspend"), icon: Some("weather-clear-night-symbolic"), key: Some('s'), cap: "S", color: || pal().raised, act: PowerAct::Now(subline_power::Event::Suspend) },
    ItemRow { item: PowerItem::Logout, name: || tr!("control-log-out"), icon: Some("system-log-out-symbolic"), key: Some('x'), cap: "X", color: || pal().raised, act: PowerAct::Held(|s| {
        s.power_undim();
        s.loop_signal.stop();
    }) },
    ItemRow { item: PowerItem::Reboot, name: || tr!("control-restart"), icon: Some("system-reboot-symbolic"), key: Some('r'), cap: "R", color: || pal().raised, act: PowerAct::Held(|s| s.cc_system(SystemCommand::Reboot)) },
    ItemRow { item: PowerItem::PowerOff, name: || tr!("control-power-off"), icon: Some("system-shutdown-symbolic"), key: Some('p'), cap: "P", color: || role(Role::CcDanger), act: PowerAct::Held(|s| s.cc_system(SystemCommand::PowerOff)) },
    ItemRow { item: PowerItem::Cancel, name: || tr!("control-cancel"), icon: None, key: None, cap: "Esc", color: || role(Role::CcCard), act: PowerAct::Close },
];

impl PowerItem {
    pub(super) fn row(self) -> &'static ItemRow {
        &ITEMS[self as usize]
    }

    pub(super) fn held(self) -> bool {
        matches!(self.row().act, PowerAct::Held(_))
    }

    pub(super) fn by_key(sym: smithay::input::keyboard::Keysym) -> Option<PowerItem> {
        let key = sym.key_char()?.to_ascii_lowercase();
        ITEMS.iter().find(|r| r.key == Some(key)).map(|r| r.item)
    }
}

impl crate::panel::Panel {
    /// The panel goes in, as after a button that leads elsewhere.
    pub(super) fn cc_close(&mut self, cx: &mut Cx) {
        self.settle(
            PanelKind::ControlCenter,
            false,
            std::time::Instant::now(),
            cx.config.spring_omega,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_table_is_in_its_order() {
        for (i, row) in SLIDERS.iter().enumerate() {
            assert_eq!(row.slider as usize, i);
        }
        for (i, row) in ITEMS.iter().enumerate() {
            assert_eq!(row.item as usize, i);
        }
    }

    #[test]
    fn the_power_menu_letters_are_dms_and_shown_on_their_buttons() {
        use smithay::input::keyboard::Keysym;
        for (sym, item) in [
            (Keysym::l, PowerItem::Lock),
            (Keysym::S, PowerItem::Suspend),
            (Keysym::x, PowerItem::Logout),
            (Keysym::r, PowerItem::Reboot),
            (Keysym::p, PowerItem::PowerOff),
        ] {
            assert_eq!(PowerItem::by_key(sym), Some(item));
            assert_eq!(
                item.row().cap.to_ascii_lowercase(),
                sym.key_char().unwrap().to_ascii_lowercase().to_string()
            );
        }
        assert_eq!(PowerItem::by_key(Keysym::e), None);
        assert_eq!(
            PowerItem::by_key(Keysym::Escape),
            None,
            "Esc closes, it is no item"
        );
        assert!(PowerItem::Reboot.held() && !PowerItem::Lock.held() && !PowerItem::Cancel.held());
    }
}
