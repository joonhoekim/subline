//! The control center's rows besides the tiles: the header's buttons, the sliders, the power
//! menu's items and the tiles' menus, each a table.

use subline_i18n::tr;

use crate::{
    panel::{PageKit, PanelKind},
    providers::{Providers, SystemCommand},
    state::Subline,
    surfaces::{Cx, Fx},
    look::pal,
};
use crate::look::{Role, role};

/// A button at the header's right end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Button {
    Power,
    Settings,
    Screenshot,
    Clipboard,
}

pub(super) struct ButtonRow {
    pub button: Button,
    pub icon: &'static str,
    pub tap: fn(&mut crate::panel::Panel, &mut Cx),
}

/// Right to left.
pub(super) static BUTTONS: [ButtonRow; 4] = [
    ButtonRow {
        button: Button::Power,
        icon: "system-shutdown-symbolic",
        tap: |panel, cx| {
            panel.cc.power_menu = !panel.cc.power_menu;
            panel.cc.back(None, std::time::Instant::now(), cx.config.spring_omega);
        },
    },
    ButtonRow {
        button: Button::Settings,
        icon: "preferences-system-symbolic",
        tap: |panel, cx| {
            panel.cc_close(cx);
            cx.fx.push(Fx::OpenSettings(None));
        },
    },
    ButtonRow {
        button: Button::Screenshot,
        icon: "camera-photo-symbolic",
        tap: |panel, cx| {
            panel.cc_close(cx);
            cx.fx.push(Fx::Screenshot);
        },
    },
    ButtonRow {
        button: Button::Clipboard,
        icon: "edit-paste-symbolic",
        tap: |panel, cx| {
            panel.cc_close(cx);
            cx.fx.push(Fx::ClipOpen);
        },
    },
];

impl Button {
    pub(super) fn row(self) -> &'static ButtonRow {
        BUTTONS.iter().find(|r| r.button == self).expect("every button has a row")
    }

    /// The clipboard's only while the history keeps something.
    pub(super) fn shown(self, settings: &subline_config::Settings) -> bool {
        self != Button::Clipboard || settings.number("clipboard.history") >= 1.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Slider {
    Brightness,
    Volume,
}

pub(super) struct SliderRow {
    pub slider: Slider,
    pub name: fn(&Providers) -> String,
    /// Every name it may show, for the names' column.
    pub names: fn() -> Vec<String>,
    /// 0..1; None while it cannot be set.
    pub value: fn(&Providers) -> Option<f64>,
    pub set: fn(&mut PageKit, f64),
    /// Its sound once let go of.
    pub feedback: bool,
    /// What the › at its right end opens.
    pub detail: Option<super::Detail>,
}

pub(super) static SLIDERS: [SliderRow; 2] = [
    SliderRow {
        slider: Slider::Brightness,
        name: |_| tr!("control-brightness"),
        names: || vec![tr!("control-brightness")],
        value: |p| Some(p.brightness().unwrap_or(0.5)),
        set: |kit, v| kit.providers.set_brightness(v),
        feedback: false,
        detail: None,
    },
    SliderRow {
        slider: Slider::Volume,
        name: |p| if p.audio.muted { tr!("control-muted") } else { tr!("control-volume") },
        names: || vec![tr!("control-volume"), tr!("control-muted")],
        value: |p| p.audio.volume,
        set: |kit, v| {
            kit.providers.audio.volume = Some(v);
            kit.providers.send(SystemCommand::Volume(v));
        },
        feedback: true,
        detail: Some(super::Detail::Sound),
    },
];

impl Slider {
    pub(super) fn row(self) -> &'static SliderRow {
        &SLIDERS[self as usize]
    }
}

/// An item of the power menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Item {
    Lock,
    Suspend,
    Logout,
    Reboot,
    PowerOff,
    Cancel,
}

#[derive(Clone, Copy)]
pub(super) enum Act {
    /// At once, the panel going away.
    Now(subline_power::Event),
    /// Once held long enough.
    Held(fn(&mut Subline)),
    Close,
}

pub(super) struct ItemRow {
    pub item: Item,
    pub name: fn() -> String,
    pub icon: Option<&'static str>,
    /// The letter that does it from the keyboard, as DankMaterialShell's.
    pub key: Option<char>,
    /// As its key cap shows it.
    pub cap: &'static str,
    pub color: fn() -> [u8; 4],
    pub act: Act,
}

/// Top to bottom.
pub(super) static ITEMS: [ItemRow; 6] = [
    ItemRow { item: Item::Lock, name: || tr!("control-lock"), icon: Some("system-lock-screen-symbolic"), key: Some('l'), cap: "L", color: || pal().raised, act: Act::Now(subline_power::Event::Lock) },
    ItemRow { item: Item::Suspend, name: || tr!("control-suspend"), icon: Some("weather-clear-night-symbolic"), key: Some('s'), cap: "S", color: || pal().raised, act: Act::Now(subline_power::Event::Suspend) },
    ItemRow { item: Item::Logout, name: || tr!("control-log-out"), icon: Some("system-log-out-symbolic"), key: Some('x'), cap: "X", color: || pal().raised, act: Act::Held(|s| s.loop_signal.stop()) },
    ItemRow { item: Item::Reboot, name: || tr!("control-restart"), icon: Some("system-reboot-symbolic"), key: Some('r'), cap: "R", color: || pal().raised, act: Act::Held(|s| s.cc_system(SystemCommand::Reboot)) },
    ItemRow { item: Item::PowerOff, name: || tr!("control-power-off"), icon: Some("system-shutdown-symbolic"), key: Some('p'), cap: "P", color: || role(Role::CcDanger), act: Act::Held(|s| s.cc_system(SystemCommand::PowerOff)) },
    ItemRow { item: Item::Cancel, name: || tr!("control-cancel"), icon: None, key: None, cap: "Esc", color: || role(Role::CcCard), act: Act::Close },
];

impl Item {
    pub(super) fn row(self) -> &'static ItemRow {
        &ITEMS[self as usize]
    }

    pub(super) fn held(self) -> bool {
        matches!(self.row().act, Act::Held(_))
    }

    pub(super) fn by_key(sym: smithay::input::keyboard::Keysym) -> Option<Item> {
        let key = sym.key_char()?.to_ascii_lowercase();
        ITEMS.iter().find(|r| r.key == Some(key)).map(|r| r.item)
    }
}

/// A menu a tile's right end opens under its row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Menu {
    /// The keyboard's: follow the physical keyboard.
    Follow,
}

pub(super) struct MenuRow {
    pub menu: Menu,
    pub title: fn() -> String,
    pub about: fn() -> String,
    /// Its switch's state.
    pub on: fn(&subline_config::Settings) -> bool,
    pub tap: fn(&mut Cx),
}

pub(super) const MENUS: usize = 1;

pub(super) static MENU_ROWS: [MenuRow; MENUS] = [MenuRow {
    menu: Menu::Follow,
    title: || tr!("control-follow-keyboard"),
    about: || tr!("control-follow-keyboard-detail"),
    on: |s| s.flag("keyboard.follow_physical"),
    tap: |cx| {
        let follow = !cx.settings.flag("keyboard.follow_physical");
        cx.fx.push(Fx::Settings(vec![("keyboard.follow_physical", subline_config::Value::Bool(follow))]));
    },
}];

impl Menu {
    pub(super) fn row(self) -> &'static MenuRow {
        let row = &MENU_ROWS[self as usize];
        debug_assert_eq!(row.menu, self);
        row
    }
}

impl crate::panel::Panel {
    /// The panel goes in, as after a button that leads elsewhere.
    pub(super) fn cc_close(&mut self, cx: &mut Cx) {
        self.settle(PanelKind::ControlCenter, false, std::time::Instant::now(), cx.config.spring_omega);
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
        for (i, row) in MENU_ROWS.iter().enumerate() {
            assert_eq!(row.menu as usize, i);
        }
    }

    #[test]
    fn the_power_menu_letters_are_dms_and_shown_on_their_buttons() {
        use smithay::input::keyboard::Keysym;
        for (sym, item) in [(Keysym::l, Item::Lock), (Keysym::S, Item::Suspend), (Keysym::x, Item::Logout), (Keysym::r, Item::Reboot), (Keysym::p, Item::PowerOff)] {
            assert_eq!(Item::by_key(sym), Some(item));
            assert_eq!(item.row().cap.to_ascii_lowercase(), sym.key_char().unwrap().to_ascii_lowercase().to_string());
        }
        assert_eq!(Item::by_key(Keysym::e), None);
        assert_eq!(Item::by_key(Keysym::Escape), None, "Esc closes, it is no item");
        assert!(Item::Reboot.held() && !Item::Lock.held() && !Item::Cancel.held());
    }
}
