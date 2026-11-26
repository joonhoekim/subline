//! control center 타일: `[control_center] tiles` as every tile in order, each shown or hidden,
//! moved up and down. All of them in their own order is no list at all.

use std::{cell::RefCell, rc::Rc};

use adw::prelude::*;
use subline_config::{CONTROL_CENTER_TILES, control_center_tiles_default};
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
        CONTROL_CENTER_TILES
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
    match tile {
        "wifi" => tr!("tile-wifi"),
        "bluetooth" => tr!("tile-bluetooth"),
        "airplane" => tr!("tile-airplane"),
        "rotation_lock" => tr!("tile-rotation-lock"),
        "keyboard" => tr!("tile-keyboard"),
        "do_not_disturb" => tr!("tile-do-not-disturb"),
        "power_saver" => tr!("tile-power-saver"),
        "dark_style" => tr!("tile-dark-style"),
        "night_light" => tr!("tile-night-light"),
        "white_point" => tr!("tile-white-point"),
        "screen_shader" => tr!("tile-screen-shader"),
        "microphone" => tr!("tile-microphone"),
        "recording" => tr!("tile-recording"),
        "lock" => tr!("tile-lock"),
        "input_pad" => tr!("tile-input-pad"),
        "lock_hold" => tr!("tile-lock-hold"),
        "keep_awake" => tr!("tile-keep-awake"),
        "color_picker" => tr!("tile-color-picker"),
        "torch" => tr!("tile-torch"),
        "hotspot" => tr!("tile-hotspot"),
        "haptics" => tr!("tile-haptics"),
        "resource_monitor" => tr!("tile-resource-monitor"),
        "power_mode" => tr!("tile-power-mode"),
        "grayscale" => tr!("tile-grayscale"),
        "invert_colors" => tr!("tile-invert-colors"),
        "vpn" => tr!("tile-vpn"),
        "charge_limit" => tr!("tile-charge-limit"),
        "reduce_motion" => tr!("tile-reduce-motion"),
        "focus_dim" => tr!("tile-focus-dim"),
        other => other.to_owned(),
    }
}

struct TileRow {
    row: adw::ActionRow,
    shown: gtk::Switch,
    up: gtk::Button,
    down: gtk::Button,
}

impl Row for TileRow {
    fn row(&self) -> &adw::ActionRow {
        &self.row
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
        assert_eq!(all.len(), CONTROL_CENTER_TILES.len());
    }

    #[test]
    fn hiding_showing_and_moving_write_the_list() {
        let second_last = CONTROL_CENTER_TILES[CONTROL_CENTER_TILES.len() - 2];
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
