/// A control center tile. Its place in `TILES` is its number.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tile {
    Wifi,
    Bluetooth,
    Airplane,
    RotationLock,
    Keyboard,
    DoNotDisturb,
    PowerSaver,
    DarkStyle,
    NightLight,
    WhitePoint,
    ScreenShader,
    Microphone,
    Recording,
    Lock,
    InputPad,
    LockHold,
    KeepAwake,
    ColorPicker,
    Torch,
    Hotspot,
    Haptics,
    ResourceMonitor,
    PowerMode,
    Grayscale,
    InvertColors,
    Vpn,
    ChargeLimit,
    ReduceMotion,
    FocusDim,
}

use subline_config::Value;
use subline_i18n::tr;

use super::Detail;
use crate::{
    panel::PageKit,
    providers::{Radio, SystemCommand, Turn},
    state::Subline,
};
use subline_services::nm::{Link, Vpn};
use subline_services::radio::Phase;

/// What a tap on a tile does: at once to what the page holds, or to the shell after the page.
#[derive(Clone, Copy)]
pub(super) enum Tap {
    Page(fn(&mut PageKit)),
    Shell(fn(&mut Subline)),
    /// It opens its detail, as its long press does: there is more than on and off to pick.
    Detail,
}

pub(super) struct TileRow {
    pub tile: Tile,
    /// Its name in `control_center.tiles`.
    pub id: &'static str,
    pub name: fn() -> String,
    /// On, off or unavailable (`None`), and the line under its name.
    pub state: fn(&Subline) -> (Option<bool>, String),
    pub tap: Tap,
    /// The panel goes in after a tap.
    pub closes: bool,
    /// The radio it switches: while that is on its way, a ring goes round the tile.
    pub radio: Option<Radio>,
    /// What a long press opens.
    pub detail: Option<Detail>,
    /// Whether it is there at all: it may need a program this machine lacks.
    pub there: fn(&mut Subline) -> bool,
}

pub(super) const COUNT: usize = 29;

/// The tiles, two to a row in this order unless `control_center.tiles` says otherwise.
pub(super) static TILES: [TileRow; COUNT] = [
    TileRow {
        tile: Tile::Wifi,
        id: "wifi",
        name: || tr!("control-wifi"),
        state: |s| {
            let network = &s.providers.network;
            let wifi = network.wifi.filter(|_| network.wireless);
            let line = match (s.providers.turning(Radio::Wifi), &network.connection) {
                (Some(turn), _) => turning_line(turn),
                (None, Some(name)) if wifi == Some(true) => name.clone(),
                (None, _) if wifi == Some(true) && network.connecting => tr!("control-connecting"),
                _ => word(wifi),
            };
            (wifi, line)
        },
        tap: Tap::Page(|kit| {
            if let Some(on) = kit
                .providers
                .network
                .wifi
                .filter(|_| kit.providers.network.wireless)
            {
                kit.providers.turn(Radio::Wifi, !on);
            }
        }),
        closes: false,
        radio: Some(Radio::Wifi),
        detail: Some(Detail::Wifi),
        there: |_| true,
    },
    TileRow {
        tile: Tile::Bluetooth,
        id: "bluetooth",
        name: || tr!("control-bluetooth"),
        state: |s| {
            let on = s.providers.bluetooth.on;
            (
                on,
                s.providers
                    .turning(Radio::Bluetooth)
                    .map_or_else(|| word(on), turning_line),
            )
        },
        tap: Tap::Page(|kit| {
            if let Some(on) = kit.providers.bluetooth.on {
                kit.providers.turn(Radio::Bluetooth, !on);
            }
        }),
        closes: false,
        radio: Some(Radio::Bluetooth),
        detail: Some(Detail::Bluetooth),
        there: |_| true,
    },
    TileRow {
        tile: Tile::Airplane,
        id: "airplane",
        name: || tr!("control-airplane"),
        state: |s| {
            (
                s.providers.network.airplane,
                word(s.providers.network.airplane),
            )
        },
        tap: Tap::Page(|kit| {
            let s = &mut *kit.providers;
            if let Some(on) = s.network.airplane {
                s.network.airplane = Some(!on);
                s.send(SystemCommand::Airplane(!on));
            }
        }),
        closes: false,
        radio: None,
        detail: None,
        there: |_| true,
    },
    TileRow {
        tile: Tile::RotationLock,
        id: "rotation_lock",
        name: || tr!("control-rotation-lock"),
        state: |s| (Some(s.rotation.lock), word(Some(s.rotation.lock))),
        tap: Tap::Shell(|s| s.toggle_rotation_lock()),
        closes: false,
        radio: None,
        detail: None,
        there: |_| true,
    },
    TileRow {
        tile: Tile::Keyboard,
        id: "keyboard",
        name: || tr!("control-keyboard"),
        state: |s| s.cc_keyboard_state(),
        tap: Tap::Shell(|s| s.osk_toggle_manual(false)),
        closes: false,
        radio: None,
        detail: Some(Detail::Keyboard),
        there: |_| true,
    },
    TileRow {
        tile: Tile::DoNotDisturb,
        id: "do_not_disturb",
        name: || tr!("control-do-not-disturb"),
        state: |s| (Some(s.notes.quiet), word(Some(s.notes.quiet))),
        tap: Tap::Shell(|s| {
            s.notes.quiet = !s.notes.quiet;
            s.session_changed();
        }),
        closes: false,
        radio: None,
        detail: None,
        there: |_| true,
    },
    TileRow {
        tile: Tile::PowerSaver,
        id: "power_saver",
        name: || tr!("control-power-saver"),
        state: |s| (Some(s.saving()), word(Some(s.saving()))),
        tap: Tap::Shell(|s| s.saver_toggle()),
        closes: false,
        radio: None,
        detail: None,
        there: |_| true,
    },
    TileRow {
        tile: Tile::DarkStyle,
        id: "dark_style",
        name: || tr!("control-dark-style"),
        state: |s| {
            let dark = s.settings.flag("appearance.dark");
            (Some(dark), word(Some(dark)))
        },
        tap: Tap::Shell(|s| {
            let dark = !s.settings.flag("appearance.dark");
            s.settings_set(&[("appearance.dark", Value::Bool(dark))]);
        }),
        closes: false,
        radio: None,
        detail: None,
        there: |_| true,
    },
    TileRow {
        tile: Tile::NightLight,
        id: "night_light",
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
        closes: false,
        radio: None,
        detail: None,
        there: |_| true,
    },
    TileRow {
        tile: Tile::WhitePoint,
        id: "white_point",
        name: || tr!("control-white-point"),
        state: |s| {
            let on = s.settings.flag("white_point.enabled");
            (
                Some(on),
                if on {
                    super::detail::percent(s.settings.number("white_point.level"))
                } else {
                    word(Some(false))
                },
            )
        },
        tap: Tap::Shell(|s| {
            let on = !s.settings.flag("white_point.enabled");
            s.settings_set(&[("white_point.enabled", Value::Bool(on))]);
        }),
        closes: false,
        radio: None,
        detail: Some(Detail::WhitePoint),
        there: |_| true,
    },
    TileRow {
        tile: Tile::ScreenShader,
        id: "screen_shader",
        name: || tr!("control-screen-shader"),
        state: |s| (s.shader_on(), word(s.shader_on())),
        tap: Tap::Shell(|s| {
            if s.shader_on().is_some() {
                s.shader_flip();
            }
        }),
        closes: false,
        radio: None,
        detail: Some(Detail::Shaders),
        there: |s| s.shader_offered(),
    },
    TileRow {
        tile: Tile::Microphone,
        id: "microphone",
        name: || tr!("control-microphone"),
        state: |s| match s.providers.audio.mic_muted {
            Some(muted) => (
                Some(!muted),
                if muted {
                    tr!("control-muted")
                } else {
                    tr!("control-on")
                },
            ),
            None => (None, word(None)),
        },
        tap: Tap::Page(|kit| {
            let s = &mut *kit.providers;
            if let Some(muted) = s.audio.mic_muted {
                s.audio.mic_muted = Some(!muted);
                s.send(SystemCommand::ToggleMicMute);
            }
        }),
        closes: false,
        radio: None,
        detail: Some(Detail::Sound),
        there: |_| true,
    },
    TileRow {
        tile: Tile::Recording,
        id: "recording",
        name: || tr!("control-recording"),
        state: |s| match s.screencast.since() {
            Some(Some(since)) => {
                let secs = since.elapsed().as_secs();
                let time = format!("{}:{:02}", secs / 60, secs % 60);
                (
                    Some(true),
                    tr!("control-recording-for", time = time.as_str()),
                )
            }
            Some(None) => (Some(true), tr!("control-recording-soon")),
            None => (Some(false), tr!("control-recording-start")),
        },
        tap: Tap::Shell(|s| s.screencast_tile()),
        closes: true,
        radio: None,
        detail: None,
        there: |s| s.screencast.available(),
    },
    TileRow {
        tile: Tile::Lock,
        id: "lock",
        name: || tr!("control-lock"),
        state: |_| (Some(false), tr!("control-lock-now")),
        tap: Tap::Shell(|s| s.power_event(subline_power::Event::Lock)),
        closes: false,
        radio: None,
        detail: None,
        there: |_| true,
    },
    TileRow {
        tile: Tile::InputPad,
        id: "input_pad",
        name: || tr!("control-input-pad"),
        state: |s| match s.displays.list.len() > 1 {
            true => (Some(s.input_pad.on), word(Some(s.input_pad.on))),
            false => (None, tr!("control-input-pad-alone")),
        },
        // Tapped on the pad, its display is at hand for the finger: the pad goes after.
        tap: Tap::Shell(|s| {
            let on = !s.input_pad.on;
            if s.displays.list.len() > 1 {
                s.loop_handle
                    .insert_idle(move |state| state.input_pad_set(on));
            }
        }),
        closes: true,
        radio: None,
        detail: None,
        there: |s| !s.touch_displays().is_empty(),
    },
    TileRow {
        tile: Tile::LockHold,
        id: "lock_hold",
        name: || tr!("control-lock-hold"),
        state: |s| (Some(s.power.lock_hold), word(Some(s.power.lock_hold))),
        tap: Tap::Shell(|s| s.lock_hold_set(!s.power.lock_hold)),
        closes: false,
        radio: None,
        detail: None,
        // Nothing to hold off where nothing locks by itself.
        there: |s| s.settings.flag("lock.enabled"),
    },
    TileRow {
        tile: Tile::KeepAwake,
        id: "keep_awake",
        name: || tr!("control-keep-awake"),
        state: |s| (Some(s.power.keep_awake), word(Some(s.power.keep_awake))),
        tap: Tap::Shell(|s| s.keep_awake_set(!s.power.keep_awake)),
        closes: false,
        radio: None,
        detail: None,
        there: |_| true,
    },
    TileRow {
        tile: Tile::ColorPicker,
        id: "color_picker",
        name: || tr!("control-color-picker"),
        state: |_| (Some(false), tr!("control-color-picker-pick")),
        tap: Tap::Shell(|s| s.picker_toggle()),
        closes: true,
        radio: None,
        detail: None,
        there: |_| true,
    },
    TileRow {
        tile: Tile::Torch,
        id: "torch",
        name: || tr!("control-torch"),
        state: |s| match s.providers.torch {
            Some(_) => (Some(s.providers.torch_on), word(Some(s.providers.torch_on))),
            None => (None, word(None)),
        },
        tap: Tap::Shell(|s| s.providers.set_torch(!s.providers.torch_on)),
        closes: false,
        radio: None,
        detail: None,
        there: |_| true,
    },
    TileRow {
        tile: Tile::Hotspot,
        id: "hotspot",
        name: || tr!("control-hotspot"),
        state: |s| {
            let network = &s.providers.network;
            let on = network.hotspot;
            let line = match (
                s.providers.turning(Radio::Hotspot),
                on,
                &network.hotspot_ssid,
            ) {
                (Some(turn), _, _) => turning_line(turn),
                (None, Some(true), Some(ssid)) => ssid.clone(),
                // TODO(미결): how to warn that Wi-Fi drops; for now the line under the name.
                (None, Some(false), _) => tr!("control-hotspot-drops-wifi"),
                _ => word(on),
            };
            (on, line)
        },
        tap: Tap::Page(|kit| {
            if let Some(on) = kit.providers.network.hotspot {
                kit.providers.turn(Radio::Hotspot, !on);
            }
        }),
        closes: false,
        radio: Some(Radio::Hotspot),
        // TODO(미결): a long press's detail (the name, the password shown, a QR code).
        detail: None,
        there: |_| true,
    },
    TileRow {
        tile: Tile::Haptics,
        id: "haptics",
        name: || tr!("control-haptics"),
        state: |s| {
            let on = s
                .haptics
                .has_motors()
                .then(|| s.settings.flag("haptics.enabled"));
            (on, word(on))
        },
        // TODO(미결): under the power saver haptics.enabled reads off whatever the file says, so
        // a tap that writes it on changes nothing seen.
        tap: Tap::Shell(|s| {
            if s.haptics.has_motors() {
                let on = !s.settings.flag("haptics.enabled");
                s.settings_set(&[("haptics.enabled", Value::Bool(on))]);
            }
        }),
        closes: false,
        radio: None,
        detail: Some(Detail::Haptics),
        there: |_| true,
    },
    TileRow {
        tile: Tile::ResourceMonitor,
        id: "resource_monitor",
        name: || tr!("control-resource-monitor"),
        state: |s| {
            let on = s.settings.value("top_bar.monitor") == Some(Value::Bool(true));
            (Some(on), saved_word(s, on, "power.saver_monitor"))
        },
        tap: Tap::Shell(|s| {
            let on = s.settings.value("top_bar.monitor") != Some(Value::Bool(true));
            s.settings_set(&[("top_bar.monitor", Value::Bool(on))]);
        }),
        closes: false,
        radio: None,
        detail: None,
        there: |s| s.settings.flag("shell.top_bar"),
    },
    TileRow {
        tile: Tile::PowerMode,
        id: "power_mode",
        name: || tr!("control-power-mode"),
        state: |s| match &s.providers.power.profile {
            Some(profile) => (
                Some(profile == "performance"),
                super::detail::profile_name(profile),
            ),
            None => (None, word(None)),
        },
        tap: Tap::Detail,
        closes: false,
        radio: None,
        detail: Some(Detail::Power),
        there: |_| true,
    },
    TileRow {
        tile: Tile::Grayscale,
        id: "grayscale",
        name: || tr!("control-grayscale"),
        state: |s| {
            (
                Some(s.settings.flag("color.grayscale")),
                word(Some(s.settings.flag("color.grayscale"))),
            )
        },
        tap: Tap::Shell(|s| {
            let on = !s.settings.flag("color.grayscale");
            s.settings_set(&[("color.grayscale", Value::Bool(on))]);
        }),
        closes: false,
        radio: None,
        detail: None,
        there: |_| true,
    },
    TileRow {
        tile: Tile::InvertColors,
        id: "invert_colors",
        name: || tr!("control-invert-colors"),
        state: |s| {
            (
                Some(s.settings.flag("color.invert")),
                word(Some(s.settings.flag("color.invert"))),
            )
        },
        tap: Tap::Shell(|s| {
            let on = !s.settings.flag("color.invert");
            s.settings_set(&[("color.invert", Value::Bool(on))]);
        }),
        closes: false,
        radio: None,
        detail: None,
        // Inverting is the screen shader's: without one the tile would change nothing seen.
        there: |s| s.caps.shader,
    },
    TileRow {
        tile: Tile::Vpn,
        id: "vpn",
        name: || tr!("control-vpn"),
        state: |s| {
            let vpns = &s.providers.vpns;
            let coming = |v: &&Vpn| {
                matches!(v.link, Link::Coming(_))
                    || v.link == Link::Down && s.providers.busy.contains(&v.path)
            };
            if let Some(up) = vpns.iter().find(|v| matches!(v.link, Link::Up(_))) {
                (Some(true), up.name.clone())
            } else if vpns.iter().any(|v| coming(&v)) {
                (Some(true), tr!("control-connecting"))
            } else {
                (
                    (!vpns.is_empty()).then_some(false),
                    word((!vpns.is_empty()).then_some(false)),
                )
            }
        },
        tap: Tap::Shell(|s| s.vpn_toggle()),
        closes: false,
        radio: None,
        detail: Some(Detail::Vpn),
        there: |_| true,
    },
    TileRow {
        tile: Tile::ChargeLimit,
        id: "charge_limit",
        name: || tr!("control-charge-limit"),
        state: |s| match s.providers.power.charge_limit {
            Some((true, end)) => (Some(true), format!("{end}%")),
            Some((false, _)) => (Some(false), word(Some(false))),
            None => (None, word(None)),
        },
        tap: Tap::Page(|kit| {
            if let Some((on, _)) = &mut kit.providers.power.charge_limit {
                *on = !*on;
                let on = *on;
                kit.providers.send(SystemCommand::ChargeLimit(on));
            }
        }),
        closes: false,
        radio: None,
        detail: None,
        there: |_| true,
    },
    TileRow {
        tile: Tile::ReduceMotion,
        id: "reduce_motion",
        name: || tr!("control-reduce-motion"),
        state: |s| {
            let on = s.settings.value("appearance.motion") != Some(Value::Choice("full"));
            let line = if s.settings.saving() && s.settings.flag("power.saver_motion") {
                tr!("control-power-saver")
            } else if s.settings.value("appearance.motion") == Some(Value::Choice("off")) {
                tr!("control-motion-off")
            } else {
                word(Some(on))
            };
            (Some(on), line)
        },
        tap: Tap::Shell(|s| {
            let full = s.settings.value("appearance.motion") == Some(Value::Choice("full"));
            s.settings_set(&[(
                "appearance.motion",
                Value::Choice(if full { "reduced" } else { "full" }),
            )]);
        }),
        closes: false,
        radio: None,
        detail: Some(Detail::Motion),
        there: |_| true,
    },
    TileRow {
        tile: Tile::FocusDim,
        id: "focus_dim",
        name: || tr!("control-focus-dim"),
        state: |s| {
            let on = s.settings.flag("focus.highlight") && s.settings.flag("focus.dim");
            (Some(on), word(Some(on)))
        },
        // Nothing is dimmed while the highlight is off: turned on, it turns that on too.
        tap: Tap::Shell(|s| {
            if s.settings.flag("focus.highlight") && s.settings.flag("focus.dim") {
                s.settings_set(&[("focus.dim", Value::Bool(false))]);
            } else {
                s.settings_set(&[
                    ("focus.highlight", Value::Bool(true)),
                    ("focus.dim", Value::Bool(true)),
                ]);
            }
        }),
        closes: false,
        radio: None,
        detail: None,
        there: |_| true,
    },
];

/// The line under a tile whose setting the power saver covers (`covers`), from what the file
/// says: the saver's name while it holds the setting, so a tap is seen to wait for it.
fn saved_word(s: &Subline, on: bool, covers: &str) -> String {
    if s.settings.saving() && s.settings.flag(covers) {
        tr!("control-power-saver")
    } else {
        word(Some(on))
    }
}

/// The line under a radio's name while it is on its way.
fn turning_line(turn: Turn) -> String {
    match turn.phase {
        Phase::Looking => tr!("control-looking"),
        Phase::Joining => tr!("control-connecting"),
        Phase::Turning | Phase::Done if turn.on => tr!("control-turning-on"),
        Phase::Turning | Phase::Done => tr!("control-turning-off"),
    }
}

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

    pub fn id(self) -> &'static str {
        self.row().id
    }
}

/// The tiles that have been usable (on or off, not neither) while control center was in sight,
/// since the compositor started: a tile that came once stays, so none leaves from under a finger
/// when its service is late to answer.
pub struct Seen([bool; COUNT]);

impl Default for Seen {
    fn default() -> Self {
        Self([false; COUNT])
    }
}

/// The tiles shown, in order: the settings' list, or every tile; each only if it is there.
pub(super) fn shown(list: Option<&[String]>, there: impl Fn(Tile) -> bool) -> Vec<Tile> {
    let all: Vec<Tile> = TILES
        .iter()
        .filter(|r| !subline_config::CONTROL_CENTER_TILES_OFF.contains(&r.id))
        .map(|r| r.tile)
        .collect();
    let chosen = match list {
        Some(names) => names
            .iter()
            .filter_map(|n| TILES.iter().find(|r| r.id == n).map(|r| r.tile))
            .collect(),
        None => all,
    };
    chosen.into_iter().filter(|t| there(*t)).collect()
}

impl Subline {
    /// The shell's part of a tap on `tile`.
    pub fn cc_tile_tapped(&mut self, tile: Tile) {
        if let Tap::Shell(tap) = tile.row().tap {
            tap(self);
        }
    }

    /// The VPN's switch: what is up (or coming) goes down, or with none up the last used comes.
    pub(super) fn vpn_toggle(&mut self) {
        let vpns = self.providers.vpns.clone();
        let up: Vec<&Vpn> = vpns.iter().filter(|v| v.active().is_some()).collect();
        let turn = if up.is_empty() {
            subline_services::nm::vpn_to_use(&vpns)
                .into_iter()
                .collect()
        } else {
            up
        };
        for vpn in turn {
            if !self.providers.busy.contains(&vpn.path)
                && self.providers.send(SystemCommand::Vpn {
                    path: vpn.path.clone(),
                    active: vpn.active().map(str::to_owned),
                })
            {
                self.providers.busy.push(vpn.path.clone());
            }
        }
    }

    /// Which tiles show, in order. The input pad's while it is on, wherever the list leaves it:
    /// it is the way back.
    pub(super) fn cc_tiles(&mut self) -> Vec<Tile> {
        let list = self.settings.control_center_tiles.clone();
        let there: Vec<bool> = TILES.iter().map(|r| (r.there)(self)).collect();
        let mut tiles = shown(list.as_deref(), |t| there[t as usize]);
        let all = self.settings.flag("control_center.show_unavailable");
        // The screen shader's tile is the way to its presets while no shader is on.
        tiles.retain(|&tile| {
            let seen = self.cc_seen.0[tile as usize]
                || tile == Tile::ScreenShader
                || (tile.row().state)(self).0.is_some();
            self.cc_seen.0[tile as usize] = seen;
            all || seen
        });
        if self.input_pad.on && !tiles.contains(&Tile::InputPad) {
            tiles.push(Tile::InputPad);
        }
        tiles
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

    #[test]
    fn the_tiles_are_the_settings_tiles() {
        let ids: Vec<&str> = TILES.iter().map(|r| r.id).collect();
        assert_eq!(ids, subline_config::CONTROL_CENTER_TILES);
    }

    #[test]
    fn the_list_orders_and_hides() {
        assert_eq!(shown(None, |_| true).len(), COUNT - 2);
        assert!(
            !shown(None, |_| true).contains(&Tile::InputPad),
            "the input pad only where the list names it"
        );
        assert!(
            !shown(None, |_| true).contains(&Tile::Lock),
            "the lock is in the power menu"
        );
        assert_eq!(
            shown(Some(&["input_pad".to_owned()]), |_| true),
            [Tile::InputPad]
        );
        assert!(
            !shown(None, |t| t != Tile::Recording).contains(&Tile::Recording),
            "a tile not there is hidden"
        );
        let list = ["lock".to_owned(), "nothing".to_owned(), "wifi".to_owned()];
        assert_eq!(shown(Some(&list), |_| true), [Tile::Lock, Tile::Wifi]);
    }
}
