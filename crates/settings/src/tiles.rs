//! control center 타일: `[control_center] tiles` as every tile in order, each shown or hidden,
//! moved up and down. All of them in their own order is no list at all.

use std::{cell::RefCell, rc::Rc};

use adw::prelude::*;
use subline_config::{ControlTile, control_center_tiles_default};
use subline_i18n::tr;

use crate::{
    file::Shared,
    ui::{Row, Rows},
    widgets::icon_button,
};

/// Every tile, the shown ones first in their order, then the hidden ones in theirs.
pub fn every(list: Option<&[String]>) -> Vec<(String, bool)> {
    let default: Vec<String> = control_center_tiles_default().map(String::from).collect();
    let list = list.unwrap_or(&default);
    let mut all: Vec<(String, bool)> = list.iter().map(|t| (t.clone(), true)).collect();
    all.extend(
        ControlTile::NAMES
            .iter()
            .filter(|t| !list.iter().any(|l| l == *t))
            .map(|t| (t.to_string(), false)),
    );
    all
}

/// What to write for the tiles shown: nothing when it is the tiles shown by default in their
/// order.
pub fn written(shown: Vec<String>) -> Option<Vec<String>> {
    (!shown
        .iter()
        .map(String::as_str)
        .eq(control_center_tiles_default()))
    .then_some(shown)
}

/// The list with `tile` shown or hidden; shown, it goes after the shown ones.
pub fn toggled(list: Option<&[String]>, tile: &str) -> Option<Vec<String>> {
    let all = every(list);
    let mut shown: Vec<String> = all
        .iter()
        .filter(|(_, s)| *s)
        .map(|(t, _)| t.clone())
        .collect();
    match shown.iter().position(|t| t == tile) {
        Some(i) => {
            shown.remove(i);
        }
        None => shown.push(tile.to_owned()),
    }
    written(shown)
}

/// The list with a shown `tile` one place toward the start (`up`) or the end.
pub fn moved(list: Option<&[String]>, tile: &str, up: bool) -> Option<Vec<String>> {
    let mut shown: Vec<String> = every(list)
        .into_iter()
        .filter(|(_, s)| *s)
        .map(|(t, _)| t)
        .collect();
    let Some(i) = shown.iter().position(|t| t == tile) else {
        return written(shown);
    };
    let j = if up { i.checked_sub(1) } else { Some(i + 1) };
    if let Some(j) = j.filter(|&j| j < shown.len()) {
        shown.swap(i, j);
    }
    written(shown)
}

fn name(tile: &str) -> String {
    let Some(tile) = ControlTile::named(tile) else {
        return tile.to_owned();
    };
    match tile {
        ControlTile::Wifi => tr!("tile-wifi"),
        ControlTile::Bluetooth => tr!("tile-bluetooth"),
        ControlTile::Airplane => tr!("tile-airplane"),
        ControlTile::RotationLock => tr!("tile-rotation-lock"),
        ControlTile::Keyboard => tr!("tile-keyboard"),
        ControlTile::DoNotDisturb => tr!("tile-do-not-disturb"),
        ControlTile::PowerSaver => tr!("tile-power-saver"),
        ControlTile::DarkStyle => tr!("tile-dark-style"),
        ControlTile::NightLight => tr!("tile-night-light"),
        ControlTile::WhitePoint => tr!("tile-white-point"),
        ControlTile::ScreenShader => tr!("tile-screen-shader"),
        ControlTile::Microphone => tr!("tile-microphone"),
        ControlTile::Recording => tr!("tile-recording"),
        ControlTile::Lock => tr!("tile-lock"),
        ControlTile::InputPad => tr!("tile-input-pad"),
        ControlTile::LockHold => tr!("tile-lock-hold"),
        ControlTile::KeepAwake => tr!("tile-keep-awake"),
        ControlTile::ColorPicker => tr!("tile-color-picker"),
        ControlTile::Torch => tr!("tile-torch"),
        ControlTile::Hotspot => tr!("tile-hotspot"),
        ControlTile::Haptics => tr!("tile-haptics"),
        ControlTile::ResourceMonitor => tr!("tile-resource-monitor"),
        ControlTile::PowerMode => tr!("tile-power-mode"),
        ControlTile::Grayscale => tr!("tile-grayscale"),
        ControlTile::InvertColors => tr!("tile-invert-colors"),
        ControlTile::Vpn => tr!("tile-vpn"),
        ControlTile::ChargeLimit => tr!("tile-charge-limit"),
        ControlTile::ReduceMotion => tr!("tile-reduce-motion"),
        ControlTile::FocusDim => tr!("tile-focus-dim"),
    }
}

struct TileRow {
    row: adw::ActionRow,
    shown: gtk::Switch,
    up: gtk::Button,
    down: gtk::Button,
}

impl Row for TileRow {
    fn row(&self) -> &adw::PreferencesRow {
        self.row.upcast_ref()
    }
}

struct Tiles {
    file: Shared,
    rows: Rows<TileRow>,
    list: RefCell<Option<Vec<String>>>,
    /// Set while the rows are filled in, so a switch set from the file writes nothing back.
    filling: std::cell::Cell<bool>,
}

pub fn group(file: &Shared) -> adw::PreferencesGroup {
    let rows = Rows::new(&tr!("tiles-title"), "").ordered();
    rows.group.set_description(Some(&tr!("tiles-about")));
    let group = rows.group.clone();
    let this = Rc::new(Tiles {
        file: file.clone(),
        rows,
        list: RefCell::default(),
        filling: Default::default(),
    });
    let me = this.clone();
    file.listen(move |settings| {
        me.list.replace(settings.control_center_tiles.clone());
        me.render();
    });
    group
}

impl Tiles {
    fn render(self: &Rc<Self>) {
        let all = every(self.list.borrow().as_deref());
        let keys: Vec<String> = all.iter().map(|(t, _)| t.clone()).collect();
        let shown_count = all.iter().filter(|(_, s)| *s).count();
        let make = |tile: &str| {
            let row = adw::ActionRow::new();
            row.set_title(&name(tile));
            let (up, down) = (
                icon_button("go-up-symbolic", &tr!("tiles-up")),
                icon_button("go-down-symbolic", &tr!("tiles-down")),
            );
            let shown = gtk::Switch::new();
            shown.set_valign(gtk::Align::Center);
            for w in [
                up.upcast_ref::<gtk::Widget>(),
                down.upcast_ref(),
                shown.upcast_ref(),
            ] {
                row.add_suffix(w);
            }
            for (b, up) in [(&up, true), (&down, false)] {
                let (this, tile) = (self.clone(), tile.to_owned());
                b.connect_clicked(move |_| {
                    let list = moved(this.list.borrow().as_deref(), &tile, up);
                    this.write(list);
                });
            }
            {
                let (this, tile) = (self.clone(), tile.to_owned());
                shown.connect_active_notify(move |_| {
                    if this.filling.get() {
                        return;
                    }
                    let list = toggled(this.list.borrow().as_deref(), &tile);
                    this.write(list);
                });
            }
            TileRow {
                row,
                shown,
                up,
                down,
            }
        };
        self.filling.set(true);
        let update = |tile: &str, r: &TileRow| {
            let (i, shown) = all
                .iter()
                .enumerate()
                .find(|(_, (t, _))| t == tile)
                .map(|(i, (_, s))| (i, *s))
                .unwrap_or((0, false));
            r.shown.set_active(shown);
            r.up.set_sensitive(shown && i > 0);
            r.down.set_sensitive(shown && i + 1 < shown_count);
        };
        self.rows.show(&keys, make, update);
        self.filling.set(false);
    }

    fn write(self: &Rc<Self>, list: Option<Vec<String>>) {
        self.file
            .change(move |text| subline_config::edit_control_center_tiles(text, list.as_deref()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn every_tile_shown_or_hidden() {
        assert!(
            every(None)
                .iter()
                .all(|(t, s)| *s != subline_config::CONTROL_CENTER_TILES_OFF.contains(&t.as_str())),
            "all but the input pad"
        );
        assert_eq!(
            toggled(None, "input_pad")
                .unwrap()
                .last()
                .map(String::as_str),
            Some("input_pad")
        );
        let all = every(Some(&names(&["lock", "wifi"])));
        assert_eq!(
            all[..3],
            [
                ("lock".into(), true),
                ("wifi".into(), true),
                ("bluetooth".into(), false)
            ]
        );
        assert_eq!(all.len(), ControlTile::NAMES.len());
    }

    #[test]
    fn hiding_showing_and_moving_write_the_list() {
        let second_last = ControlTile::NAMES[ControlTile::NAMES.len() - 2];
        let hidden = toggled(None, second_last).unwrap();
        assert!(!hidden.contains(&second_last.to_owned()));
        assert_eq!(
            toggled(Some(&hidden), second_last)
                .unwrap()
                .last()
                .map(String::as_str),
            Some(second_last),
            "shown again at the end"
        );
        assert_eq!(
            moved(
                Some(&toggled(Some(&hidden), second_last).unwrap()),
                second_last,
                true
            ),
            None,
            "every tile in its order again: no list"
        );
        assert_eq!(
            moved(None, "bluetooth", true).unwrap()[..2],
            names(&["bluetooth", "wifi"])
        );
        assert_eq!(moved(None, "wifi", true), None, "the first stays first");
        let two = names(&["lock", "wifi"]);
        assert_eq!(
            moved(Some(&two), "wifi", true).unwrap(),
            names(&["wifi", "lock"])
        );
        assert_eq!(
            toggled(Some(&two), "airplane").unwrap(),
            names(&["lock", "wifi", "airplane"]),
            "shown after the shown ones"
        );
    }
}
