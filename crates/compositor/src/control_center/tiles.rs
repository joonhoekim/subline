use subline_config::Value;
use subline_i18n::tr;

use crate::{panel::PageKit, providers::SystemCommand, state::Subline};

/// A control center tile. Its place in `TILES` is its number.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tile {
    Wifi,
    Bluetooth,
    RotationLock,
    Keyboard,
    DoNotDisturb,
    PowerSaver,
    DarkStyle,
    NightLight,
    Lock,
}

/// What a tap on a tile does: at once to what the page holds, or to the shell after the page.
#[derive(Clone, Copy)]
pub(super) enum Tap {
    Page(fn(&mut PageKit)),
    Shell(fn(&mut Subline)),
}

/// A menu a tile's right end opens under its row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Menu {
    /// The keyboard's: follow the physical keyboard.
    Follow,
}

/// A tile's own view, opened by a long press.
pub(super) enum Detail {}

pub(super) struct TileRow {
    pub tile: Tile,
    pub name: fn() -> String,
    /// On, off or unavailable (`None`), and the line under its name.
    pub state: fn(&Subline) -> (Option<bool>, String),
    pub tap: Tap,
    pub menu: Option<Menu>,
    // No tile has one yet.
    #[allow(dead_code)]
    pub detail: Option<Detail>,
}

pub(super) const COUNT: usize = 9;

/// The tiles, two to a row in this order; an odd last one is alone.
pub(super) static TILES: [TileRow; COUNT] = [
    TileRow {
        tile: Tile::Wifi,
        name: || tr!("control-wifi"),
        state: |s| {
            let wifi = s.providers.network.wifi;
            match (wifi, &s.providers.network.connection) {
                (Some(true), Some(name)) => (wifi, name.clone()),
                _ => (wifi, word(wifi)),
            }
        },
        tap: Tap::Page(|kit| {
            let s = &mut *kit.providers;
            if let Some(on) = s.network.wifi {
                s.network.wifi = Some(!on);
                s.send(SystemCommand::Wifi(!on));
            }
        }),
        menu: None,
        detail: None,
    },
    TileRow {
        tile: Tile::Bluetooth,
        name: || tr!("control-bluetooth"),
        state: |s| (s.providers.bluetooth.on, word(s.providers.bluetooth.on)),
        tap: Tap::Page(|kit| {
            let s = &mut *kit.providers;
            if let Some(on) = s.bluetooth.on {
                s.bluetooth.on = Some(!on);
                s.send(SystemCommand::Bluetooth(!on));
            }
        }),
        menu: None,
        detail: None,
    },
    TileRow {
        tile: Tile::RotationLock,
        name: || tr!("control-rotation-lock"),
        state: |s| (Some(s.rotation.lock), word(Some(s.rotation.lock))),
        tap: Tap::Shell(|s| s.toggle_rotation_lock()),
        menu: None,
        detail: None,
    },
    TileRow {
        tile: Tile::Keyboard,
        name: || tr!("control-keyboard"),
        state: |s| s.cc_keyboard_state(),
        tap: Tap::Shell(|s| s.cc_keyboard_tap()),
        menu: Some(Menu::Follow),
        detail: None,
    },
    TileRow {
        tile: Tile::DoNotDisturb,
        name: || tr!("control-do-not-disturb"),
        state: |s| (Some(s.notes.quiet), word(Some(s.notes.quiet))),
        tap: Tap::Page(|kit| kit.notes.quiet = !kit.notes.quiet),
        menu: None,
        detail: None,
    },
    TileRow {
        tile: Tile::PowerSaver,
        name: || tr!("control-power-saver"),
        state: |s| (s.providers.power.saver, word(s.providers.power.saver)),
        tap: Tap::Page(|kit| {
            let s = &mut *kit.providers;
            if let Some(on) = s.power.saver {
                s.power.saver = Some(!on);
                s.send(SystemCommand::PowerSaver(!on));
            }
        }),
        menu: None,
        detail: None,
    },
    TileRow {
        tile: Tile::DarkStyle,
        name: || tr!("control-dark-style"),
        state: |s| {
            let dark = s.settings.flag("appearance.dark");
            (Some(dark), word(Some(dark)))
        },
        tap: Tap::Shell(|s| {
            let dark = !s.settings.flag("appearance.dark");
            s.settings_set(&[("appearance.dark", Value::Bool(dark))]);
        }),
        menu: None,
        detail: None,
    },
    TileRow {
        tile: Tile::NightLight,
        name: || tr!("control-night-light"),
        state: |s| {
            let enabled = s.settings.flag("night.enabled");
            match s.night_from() {
                Some(from) => {
                    let time = from.to_string();
                    (Some(true), tr!("control-night-from", time = time.as_str()))
                }
                None => (Some(enabled), word(Some(enabled))),
            }
        },
        tap: Tap::Shell(|s| {
            let on = !s.settings.flag("night.enabled");
            s.settings_set(&[("night.enabled", Value::Bool(on))]);
        }),
        menu: None,
        detail: None,
    },
    TileRow {
        tile: Tile::Lock,
        name: || tr!("control-lock"),
        state: |_| (Some(false), tr!("control-lock-now")),
        tap: Tap::Shell(|s| s.power_event(subline_power::Event::Lock)),
        menu: None,
        detail: None,
    },
];

fn word(on: Option<bool>) -> String {
    match on {
        Some(true) => tr!("control-on"),
        Some(false) => tr!("control-off"),
        None => tr!("control-unavailable"),
    }
}

impl Tile {
    pub(super) fn row(self) -> &'static TileRow {
        &TILES[self as usize]
    }
}

impl Subline {
    /// The shell's part of a tap on `tile`.
    pub fn cc_tile_tapped(&mut self, tile: Tile) {
        if let Tap::Shell(tap) = tile.row().tap {
            tap(self);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tile_is_its_place_in_the_table() {
        for (i, row) in TILES.iter().enumerate() {
            assert_eq!(row.tile as usize, i, "{:?}", row.tile);
            assert_eq!(row.tile.row().tile, row.tile);
        }
    }
}
