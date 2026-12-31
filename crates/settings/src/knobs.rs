//! A row for each knob, of its kind: a number field with its unit, a switch, or a list of
//! choices. Each row has a reset button while it is off its default, to the left of the
//! control so the control does not move under a finger, and follows the file.

use std::{cell::Cell, collections::HashMap, rc::Rc};

use adw::prelude::*;
use gtk::glib;
use subline_config::{Kind, Knob, Unit, Value};
use subline_i18n::tr;

use crate::{
    file::Shared,
    pages::{Group, PageCtx},
    rules, widgets,
};

/// Words for a knob's choice values, where the value itself says little.
/// A class of keys by name, as a key sound's choice calls it.
fn class_label(class: &str) -> String {
    match class {
        "letter" => tr!("sound-class-letter"),
        "space" => tr!("sound-class-space"),
        "enter" => tr!("sound-class-enter"),
        "backspace" => tr!("sound-class-backspace"),
        "modifier" => tr!("sound-class-modifier"),
        "layer" => tr!("sound-class-layer"),
        _ => tr!("sound-class-other"),
    }
}

pub fn choice_label(key: &str, value: &str) -> String {
    match (key, value) {
        (k, "pack") if k.starts_with("keyboard.sound_") => tr!("choice-sound-pack"),
        (k, "none") if k.starts_with("keyboard.sound_") => tr!("choice-sound-none"),
        (k, class) if k.starts_with("keyboard.sound_") => {
            tr!("choice-sound-as", class = class_label(class))
        }
        ("capture.video_format", format) => format.to_uppercase(),
        ("monitor.sensors", "auto") => tr!("choice-sensors-auto"),
        ("keyboard.input_method", "auto") => tr!("choice-input-method-auto"),
        ("keyboard.input_method", "builtin") => tr!("choice-input-method-builtin"),
        ("keyboard.input_method", "external") => tr!("choice-input-method-external"),
        ("keyboard.right_alt_language", "auto") => tr!("choice-right-alt-auto"),
        ("keyboard.right_alt_language", "on") => tr!("choice-right-alt-on"),
        ("keyboard.right_alt_language", "off") => tr!("choice-right-alt-off"),
        ("appearance.motion", "full") => tr!("choice-motion-full"),
        ("appearance.motion", "reduced") => tr!("choice-motion-reduced"),
        ("appearance.motion", "off") => tr!("choice-motion-off"),
        ("dock.backdrop", "light") => tr!("choice-backdrop-light"),
        ("dock.backdrop", "outline") => tr!("choice-backdrop-outline"),
        ("capture.video_quality", "high") => tr!("choice-capture-high"),
        ("capture.video_quality", "normal") => tr!("choice-capture-normal"),
        ("capture.video_quality", "small") => tr!("choice-capture-small"),
        ("capture.video_audio", "none") => tr!("choice-capture-audio-none"),
        ("capture.video_audio", "system") => tr!("choice-capture-audio-system"),
        ("capture.video_audio", "microphone") => tr!("choice-capture-audio-microphone"),
        ("power.profile_ac" | "power.profile_battery", "keep") => tr!("choice-profile-keep"),
        ("power.profile_ac" | "power.profile_battery", "power-saver") => tr!("power-saver"),
        ("power.profile_ac" | "power.profile_battery", "balanced") => tr!("power-balanced"),
        ("power.profile_ac" | "power.profile_battery", "performance") => tr!("power-performance"),
        ("power.critical_action", "suspend") => tr!("choice-critical-suspend"),
        ("power.critical_action", "poweroff") => tr!("choice-critical-poweroff"),
        ("power.critical_action", "nothing") => tr!("choice-critical-nothing"),
        ("power.touch_wake", "double-tap") => tr!("choice-touch-wake-double"),
        ("power.touch_wake", "tap") => tr!("choice-touch-wake-tap"),
        ("power.touch_wake", "off") => tr!("choice-touch-wake-off"),
        ("picker.result", "copy") => tr!("choice-picker-copy"),
        ("picker.result", "copy-all") => tr!("choice-picker-copy-all"),
        ("picker.result", "show") => tr!("choice-picker-show"),
        ("picker.format", format) => format.to_uppercase(),
        ("keyboard.adjust", "resize") => tr!("choice-osk-adjust-resize"),
        ("keyboard.adjust", "pan") => tr!("choice-osk-adjust-pan"),
        ("display.auto_rotate", "tablet") => tr!("choice-auto-rotate-tablet"),
        ("display.auto_rotate", "always") => tr!("choice-auto-rotate-always"),
        ("display.auto_rotate", "never") => tr!("choice-auto-rotate-never"),
        ("keyboard.show", "auto") => tr!("choice-osk-show-auto"),
        ("keyboard.show", "typing") => tr!("choice-osk-show-typing"),
        ("keyboard.show", "manual") => tr!("choice-osk-show-manual"),
        ("keyboard.style_portrait" | "keyboard.style_landscape", "mobile") => {
            tr!("choice-osk-mobile")
        }
        ("keyboard.style_portrait" | "keyboard.style_landscape", "full") => tr!("choice-osk-full"),
        ("keyboard.style_portrait" | "keyboard.style_landscape", "wide") => tr!("choice-osk-wide"),
        ("pen.button" | "pen.button2", "right") => tr!("choice-pen-right"),
        ("pen.button" | "pen.button2", "middle") => tr!("choice-pen-middle"),
        ("pen.button" | "pen.button2", "none") => tr!("choice-pen-none"),
        ("grid.start", "default") => tr!("choice-start-default"),
        ("grid.start", "last") => tr!("choice-start-last"),
        ("tiles.mode", "bsp") => tr!("choice-tiles-bsp"),
        ("tiles.mode", "main") => tr!("choice-tiles-main"),
        ("tiles.main_side", "first") => tr!("choice-main-first"),
        ("tiles.main_side", "last") => tr!("choice-main-last"),
        ("tiles.main_new", "rest") => tr!("choice-main-new-rest"),
        ("tiles.main_new", "main") => tr!("choice-main-new-main"),
        ("home.style", "full") => tr!("choice-home-full"),
        ("home.style", "window") => tr!("choice-home-window"),
        ("notifications.time_format", "absolute") => tr!("choice-time-absolute"),
        ("notifications.time_format", "relative") => tr!("choice-time-relative"),
        ("overview.lifted_style", "follow") => tr!("choice-lifted-follow"),
        ("overview.lifted_style", "hole") => tr!("choice-empty-hole"),
        ("overview.lifted_style", "translucent") => tr!("choice-empty-translucent"),
        ("overview.lifted_style", "frosted") => tr!("choice-empty-frosted"),
        ("overview.empty_style", "hole") => tr!("choice-empty-hole"),
        ("overview.empty_style", "translucent") => tr!("choice-empty-translucent"),
        ("overview.empty_style", "frosted") => tr!("choice-empty-frosted"),
        ("top_bar.monitor_frame", "none") => tr!("choice-monitor-frame-none"),
        ("top_bar.monitor_frame", "each") => tr!("choice-monitor-frame-each"),
        ("top_bar.monitor_frame", "group") => tr!("choice-monitor-frame-group"),
        ("top_bar.ssh", "always") => tr!("choice-ssh-always"),
        ("top_bar.ssh", "connected") => tr!("choice-ssh-connected"),
        ("top_bar.grid_map", "all") => tr!("choice-grid-map-all"),
        ("top_bar.grid_map", "current") => tr!("choice-grid-map-current"),
        ("background.fit", "fill") => tr!("choice-fit-fill"),
        ("background.fit", "fit") => tr!("choice-fit-fit"),
        ("background.fit", "center") => tr!("choice-fit-center"),
        ("overview.follow", "center") => tr!("choice-follow-center"),
        ("overview.follow", "reveal") => tr!("choice-follow-reveal"),
        ("moves.easing", "spring") => tr!("choice-easing-spring"),
        ("moves.easing", "glide") => tr!("choice-easing-glide"),
        ("moves.easing", "smooth") => tr!("choice-easing-smooth"),
        ("moves.easing", "snappy") => tr!("choice-easing-snappy"),
        ("moves.easing", "overshoot") => tr!("choice-easing-overshoot"),
        ("moves.easing", "expo_out") => tr!("choice-easing-expo-out"),
        ("moves.easing", "quint_out") => tr!("choice-easing-quint-out"),
        ("moves.easing", "back_out") => tr!("choice-easing-back-out"),
        ("moves.easing", "elastic_out") => tr!("choice-easing-elastic-out"),
        ("moves.easing", "bounce_out") => tr!("choice-easing-bounce-out"),
        ("moves.easing", "custom") => tr!("choice-custom"),
        ("overview.labels_at", "top") => tr!("choice-labels-top"),
        ("overview.labels_at", "bottom") => tr!("choice-labels-bottom"),
        ("empty.content", "home") => tr!("choice-empty-home"),
        ("empty.content", "none") => tr!("choice-none"),
        ("empty.content", "cover") => tr!("choice-empty-cover"),
        ("focus.border_color", "accent") => tr!("choice-border-accent"),
        ("focus.border_color", "custom") => tr!("choice-custom"),
        ("focus.border_side", "inside") => tr!("choice-border-inside"),
        ("focus.border_side", "outside") => tr!("choice-border-outside"),
        ("appearance.accent", "custom") => tr!("choice-custom"),
        ("appearance.accent", name) => accent_label(name),
        ("appearance.language", "auto") => tr!("choice-language-auto"),
        ("control_center.layout", "tiles") => tr!("choice-cc-tiles"),
        ("control_center.layout", "icons") => tr!("choice-cc-icons"),
        ("panel.system_style", "follow") => tr!("choice-system-follow"),
        ("panel.system_style", "list") => tr!("choice-system-list"),
        ("panel.system_style", "cards") => tr!("choice-system-cards"),
        ("panel.system_style", "dots") => tr!("choice-system-dots"),
        ("power.lid", "suspend") | ("power.key", "suspend") => tr!("choice-power-suspend"),
        ("power.lid", "off") | ("power.key", "off") => tr!("choice-power-off"),
        ("power.lid", "nothing") => tr!("choice-power-nothing"),
        ("power.key", "off-lock") => tr!("choice-power-off-lock"),
        ("power.key_logind", "auto") => tr!("choice-key-logind-auto"),
        ("power.key_logind", "take") => tr!("choice-key-logind-take"),
        ("power.key_logind", "leave") => tr!("choice-key-logind-leave"),
        ("mouse.accel_profile" | "touchpad.accel_profile", "adaptive") => {
            tr!("choice-accel-adaptive")
        }
        ("mouse.accel_profile" | "touchpad.accel_profile", "flat") => tr!("choice-accel-flat"),
        ("touchpad.click_method", "default") => tr!("choice-click-default"),
        ("touchpad.click_method", "button_areas") => tr!("choice-click-areas"),
        ("touchpad.click_method", "clickfinger") => tr!("choice-click-fingers"),
        ("touchpad.scroll_method", "two_finger") => tr!("choice-scroll-two-finger"),
        ("touchpad.scroll_method", "edge") => tr!("choice-scroll-edge"),
        ("drawer.place", "edge") => tr!("choice-drawer-edge"),
        ("drawer.place", "center") => tr!("choice-drawer-center"),
        ("drawer.drop_effect", "none") => tr!("choice-drawer-drop-none"),
        ("drawer.drop_effect", "shrink") => tr!("choice-drawer-drop-shrink"),
        ("drawer.drop_effect", "fade") => tr!("choice-drawer-drop-fade"),
        ("drawer.side", "right") => tr!("choice-side-right"),
        ("drawer.side", "left") => tr!("choice-side-left"),
        ("drawer.side", "top") => tr!("choice-side-top"),
        ("drawer.side", "bottom") => tr!("choice-side-bottom"),
        ("night.schedule", "always") => tr!("choice-night-always"),
        ("night.schedule", "times") => tr!("choice-night-times"),
        ("appearance.language", "en") => "English".to_owned(),
        ("appearance.language", "ko") => "한국어".to_owned(),
        (_, value) => value_label(value),
    }
}

/// A lock style's name for people: the built-in five by what they show, one's own by its file.
pub fn lock_style_label(name: &str) -> String {
    match name {
        "a" => tr!("choice-lock-a"),
        "b" => tr!("choice-lock-b"),
        "c" => tr!("choice-lock-c"),
        "d" => tr!("choice-lock-d"),
        "e" => tr!("choice-lock-e"),
        other => tr!("choice-lock-user", name = other),
    }
}

/// The lock styles there are: the built-in five, then the files in the lock folder.
fn lock_styles() -> Vec<String> {
    use subline_config::lock_style;
    lock_style::BUILT_IN
        .iter()
        .map(|s| s.to_string())
        .chain(lock_style::FOLDER.found())
        .collect()
}

/// The looks there are: the built-in ones, then the files in the look folder.
fn looks() -> Vec<String> {
    subline_look::BUILT_IN
        .iter()
        .map(|s| s.to_string())
        .chain(subline_config::look_file::FOLDER.found())
        .collect()
}

fn look_groups(names: &[String]) -> impl Iterator<Item = &[String]> {
    names.chunk_by(|a, b| subline_look::family(a) == subline_look::family(b))
}

/// A look's name for people: a built-in one's by its words, one's own by what its file calls it.
pub fn look_title(name: &str) -> String {
    if subline_look::family(name).is_some() {
        tr!("choice-look", name = name)
    } else {
        subline_config::look_file::title(name).unwrap_or_else(|| name.to_owned())
    }
}

fn look_label(name: &str) -> String {
    match subline_look::family(name) {
        Some(_) => look_title(name),
        None => tr!("choice-look-user", name = look_title(name)),
    }
}

fn look_group(name: &str) -> String {
    use subline_look::Family;
    match subline_look::family(name) {
        Some(Family::Digital) => tr!("look-group-digital"),
        Some(Family::Filled) => tr!("look-group-filled"),
        Some(Family::Outlined) => tr!("look-group-outlined"),
        Some(Family::Translucent) => tr!("look-group-translucent"),
        None => tr!("look-group-user"),
    }
}

pub fn look_words() -> impl Iterator<Item = String> {
    subline_look::BUILT_IN.into_iter().flat_map(|name| {
        [
            look_group(name),
            look_title(name),
            tr!("look-detail", name = name),
        ]
    })
}

/// What a look is told apart by at a glance: its panel, and on it its text, what is lit, its
/// accent and its outline. None for one whose file does not read.
type Swatch = Option<[[u8; 4]; 5]>;

fn swatch(name: &str) -> Swatch {
    let p = subline_config::look_file::named(name).ok()?.palette;
    let solid = |[r, g, b, _]: [u8; 4]| [r, g, b, 255];
    Some([p.panel_bg, p.white, p.lit, p.accent, p.edge].map(solid))
}

fn draw_swatch(cr: &gtk::cairo::Context, height: f64, colors: [[u8; 4]; 5]) {
    let set = |c: [u8; 4]| {
        let [r, g, b, a] = c.map(|v| f64::from(v) / 255.0);
        cr.set_source_rgba(r, g, b, a);
    };
    let [panel, dots @ .., edge] = colors;
    let (r, turn) = (height / 2.0 - 0.5, std::f64::consts::FRAC_PI_2);
    let right = SWATCH_WIDTH - 0.5 - r;
    cr.arc(r + 0.5, height / 2.0, r, turn, 3.0 * turn);
    cr.arc(right, height / 2.0, r, -turn, turn);
    cr.close_path();
    set(panel);
    let _ = cr.fill_preserve();
    set(edge);
    cr.set_line_width(1.0);
    let _ = cr.stroke();
    for (i, dot) in dots.into_iter().enumerate() {
        set(dot);
        let x = SWATCH_WIDTH * (i + 1) as f64 / (dots.len() + 1) as f64;
        cr.arc(x, height / 2.0, height / 5.0, 0.0, 4.0 * turn);
        let _ = cr.fill();
    }
}

const SWATCH_WIDTH: f64 = 52.0;
const SWATCH_HEIGHT: f64 = 20.0;

fn look_headers() -> gtk::SignalListItemFactory {
    let factory = gtk::SignalListItemFactory::new();
    factory.connect_bind(|_, item| {
        let Some(header) = item.downcast_ref::<gtk::ListHeader>() else {
            return;
        };
        let Some(name) = header.item().and_downcast::<gtk::StringObject>() else {
            return;
        };
        let title = gtk::Label::builder()
            .label(look_group(&name.string()))
            .margin_start(16)
            .xalign(0.0)
            .css_classes(["heading"])
            .margin_top(8)
            .margin_bottom(4)
            .build();
        header.set_child(Some(&title));
    });
    factory
}

fn look_items(expanded: bool) -> gtk::SignalListItemFactory {
    let factory = gtk::SignalListItemFactory::new();
    factory.connect_bind(move |_, item| {
        let Some(item) = item.downcast_ref::<gtk::ListItem>() else {
            return;
        };
        let Some(name) = item.item().and_downcast::<gtk::StringObject>() else {
            return;
        };
        let name = name.string();
        let line = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        if let Some(colors) = swatch(&name) {
            let area = gtk::DrawingArea::new();
            area.set_content_width(SWATCH_WIDTH as i32);
            area.set_content_height(SWATCH_HEIGHT as i32);
            area.set_valign(gtk::Align::Center);
            area.set_draw_func(move |_, cr, _, height| draw_swatch(cr, height as f64, colors));
            line.append(&area);
        }
        let words = gtk::Box::new(gtk::Orientation::Vertical, 2);
        let title = if expanded {
            look_title(&name)
        } else {
            look_label(&name)
        };
        words.append(
            &gtk::Label::builder()
                .label(title)
                .xalign(0.0)
                .ellipsize(gtk::pango::EllipsizeMode::End)
                .max_width_chars(20)
                .build(),
        );
        if expanded {
            let detail = match subline_look::family(&name) {
                Some(_) => tr!("look-detail", name = name.as_str()),
                None => format!("{name}.toml"),
            };
            words.append(
                &gtk::Label::builder()
                    .label(detail)
                    .xalign(0.0)
                    .css_classes(["caption", "dim-label"])
                    .wrap(true)
                    .width_chars(28)
                    .max_width_chars(36)
                    .wrap_mode(gtk::pango::WrapMode::WordChar)
                    .build(),
            );
        }
        line.append(&words);
        item.set_child(Some(&line));
    });
    factory
}

/// The keyboard shapes there are: the built-in one (empty), then the files in the osk folder.
fn osk_layouts() -> Vec<String> {
    std::iter::once(String::new())
        .chain(subline_config::osk_shape::FOLDER.found())
        .collect()
}

pub fn osk_layout_label(name: &str) -> String {
    if name.is_empty() {
        tr!("choice-osk-built-in")
    } else {
        tr!("choice-osk-user", name = name)
    }
}

/// Found on its own (empty), then the known terminals installed.
fn terminals() -> Vec<String> {
    std::iter::once(String::new())
        .chain(
            subline_desktop::terminal::installed()
                .into_iter()
                .map(str::to_owned),
        )
        .collect()
}

/// A terminal by its app's name, the program's own when no app runs it.
fn terminal_label(program: &str) -> String {
    let named = |program: &str| {
        let file = std::path::Path::new(program)
            .file_name()
            .unwrap_or_default();
        // An entry with no Exec (quickshell's, only there for its icon) has a NULL executable,
        // which gio-rs reads as a string anyway and crashes; such an entry has no commandline.
        gtk::gio::AppInfo::all()
            .into_iter()
            .find(|a| a.commandline().is_some() && a.executable().file_name() == Some(file))
            .map_or_else(|| program.to_owned(), |a| a.display_name().to_string())
    };
    match program {
        "" => match subline_desktop::terminal::find("") {
            Some(t) => tr!("choice-terminal-auto-now", name = named(t.program())),
            None => tr!("choice-terminal-auto"),
        },
        program => named(program),
    }
}

/// A text knob picked from names that may grow, as files are put in their folder or programs
/// are installed: the names there are now, and what each is called.
struct Named {
    key: &'static str,
    names: fn() -> Vec<String>,
    label: fn(&str) -> String,
    drawn: Drawn,
}

/// How a list of names draws each.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Drawn {
    Words,
    /// A font family, in itself.
    Faces,
    /// A look, with its colours.
    Looks,
}

/// The font families installed after the system's own choice (empty), only the fixed-width ones
/// when `mono`. Pango's generic names are fontconfig's roles themselves, not families to put in one.
fn families(mono: bool) -> Vec<String> {
    let mut names: Vec<String> = gtk::Label::new(None)
        .pango_context()
        .list_families()
        .iter()
        .filter(|f| !mono || f.is_monospace())
        .map(|f| f.name().to_string())
        .filter(|n| !["Sans", "Serif", "Monospace", "System-ui"].contains(&n.as_str()))
        .collect();
    names.sort_by_key(|n| n.to_lowercase());
    names.dedup();
    std::iter::once(String::new()).chain(names).collect()
}

fn fonts() -> Vec<String> {
    families(false)
}

fn mono_fonts() -> Vec<String> {
    families(true)
}

fn font_label(name: &str) -> String {
    if name.is_empty() {
        tr!("choice-font-system")
    } else {
        name.to_owned()
    }
}

/// The key sound packs there are: the built-in ones, then the folders in osk-sounds.
fn sound_packs() -> Vec<String> {
    use subline_config::sound_pack::{BUILT_IN, FOLDER};
    BUILT_IN
        .iter()
        .map(|s| s.to_string())
        .chain(FOLDER.found())
        .collect()
}

fn sound_pack_label(name: &str) -> String {
    match name {
        "soft" => tr!("choice-sounds-soft"),
        "click" => tr!("choice-sounds-click"),
        "typewriter" => tr!("choice-sounds-typewriter"),
        other => tr!("choice-sounds-user", name = other),
    }
}

/// The keyboard skins there are: the look's own keyboard (empty), then the files in osk-skin.
fn skins() -> Vec<String> {
    std::iter::once(String::new())
        .chain(subline_config::osk_skin::FOLDER.found())
        .collect()
}

fn skin_label(name: &str) -> String {
    if name.is_empty() {
        tr!("choice-skin-look")
    } else {
        tr!("choice-skin-user", name = name)
    }
}

const NAMED: [Named; 9] = [
    Named {
        key: "lock.style",
        names: lock_styles,
        label: lock_style_label,
        drawn: Drawn::Words,
    },
    Named {
        key: "keyboard.osk_layout",
        names: osk_layouts,
        label: osk_layout_label,
        drawn: Drawn::Words,
    },
    Named {
        key: "appearance.look",
        names: looks,
        label: look_label,
        drawn: Drawn::Looks,
    },
    Named {
        key: "launch.terminal",
        names: terminals,
        label: terminal_label,
        drawn: Drawn::Words,
    },
    Named {
        key: "keyboard.sound_pack",
        names: sound_packs,
        label: sound_pack_label,
        drawn: Drawn::Words,
    },
    Named {
        key: "keyboard.skin",
        names: skins,
        label: skin_label,
        drawn: Drawn::Words,
    },
    Named {
        key: "appearance.fonts.sans",
        names: fonts,
        label: font_label,
        drawn: Drawn::Faces,
    },
    Named {
        key: "appearance.fonts.serif",
        names: fonts,
        label: font_label,
        drawn: Drawn::Faces,
    },
    Named {
        key: "appearance.fonts.mono",
        names: mono_fonts,
        label: font_label,
        drawn: Drawn::Faces,
    },
];

impl Named {
    /// The names as a drop-down's list has them, and what else of them it shows: where either is
    /// not as it was the list is set anew.
    fn items(&self, names: &[String]) -> Vec<(String, Swatch)> {
        names
            .iter()
            .map(|n| match self.drawn {
                Drawn::Words | Drawn::Faces => ((self.label)(n), None),
                Drawn::Looks => ((self.label)(n), swatch(n)),
            })
            .collect()
    }

    fn model(&self, names: &[String], items: &[(String, Swatch)]) -> gtk::gio::ListModel {
        if self.drawn != Drawn::Looks {
            let labels: Vec<_> = items.iter().map(|(label, _)| label.as_str()).collect();
            return gtk::StringList::new(&labels).upcast();
        }
        let sections = gtk::gio::ListStore::new::<gtk::StringList>();
        for group in look_groups(names) {
            let ids: Vec<_> = group.iter().map(String::as_str).collect();
            sections.append(&gtk::StringList::new(&ids));
        }
        gtk::FlattenListModel::new(Some(sections)).upcast()
    }
}

fn named(key: &str) -> Option<&'static Named> {
    NAMED.iter().find(|n| n.key == key)
}

fn value_label(value: &str) -> String {
    match value {
        "none" => tr!("choice-none"),
        "turn" => tr!("choice-turn"),
        "super" => "Super".to_owned(),
        "alt" => "Alt".to_owned(),
        other => subline_config::Action::named(other)
            .map_or_else(|| other.to_owned(), |a| subline_config::Label::label(&a)),
    }
}

fn accent_label(name: &str) -> String {
    match name {
        "blue" => tr!("accent-blue"),
        "teal" => tr!("accent-teal"),
        "green" => tr!("accent-green"),
        "yellow" => tr!("accent-yellow"),
        "orange" => tr!("accent-orange"),
        "red" => tr!("accent-red"),
        "pink" => tr!("accent-pink"),
        "purple" => tr!("accent-purple"),
        "slate" => tr!("accent-slate"),
        other => other.to_owned(),
    }
}

/// How a number is shown: the file's value times `scale`, with `unit` after it.
pub struct Shown {
    pub scale: f64,
    pub unit: String,
    pub step: f64,
    pub digits: u32,
}

pub fn shown(knob: &Knob) -> Shown {
    let Kind::Number { min, max } = knob.kind else {
        return Shown {
            scale: 1.0,
            unit: String::new(),
            step: 1.0,
            digits: 0,
        };
    };
    if matches!(knob.unit, Unit::ScreenHeight | Unit::Fraction) {
        return Shown {
            scale: 100.0,
            unit: "%".to_owned(),
            step: 5.0,
            digits: 0,
        };
    }
    if knob.unit == Unit::ShorterSide {
        return Shown {
            scale: 100.0,
            unit: "%".to_owned(),
            step: 0.5,
            digits: 1,
        };
    }
    if matches!(knob.unit, Unit::Count | Unit::Ordinal) {
        return Shown {
            scale: 1.0,
            unit: knob.unit.text(),
            step: 1.0,
            digits: 0,
        };
    }
    let span = max - min;
    let (step, digits) = if span <= 2.0 {
        (0.05, 2)
    } else if span <= 20.0 {
        (0.5, 1)
    } else if span <= 200.0 {
        (1.0, 0)
    } else {
        (10.0, 0)
    };
    Shown {
        scale: 1.0,
        unit: knob.unit.text(),
        step,
        digits,
    }
}

/// A number already formatted, with its unit after it as the unit wants.
fn with_unit(n: String, unit: &str) -> String {
    match unit {
        "" => n,
        "%" => format!("{n}%"),
        unit if unit.starts_with('/') => format!("{n}{unit}"),
        "개" | "번째" => format!("{n}{unit}"),
        unit => format!("{n} {unit}"),
    }
}

/// A value as the screen shows it: "3.5 mm", "60%", "On".
pub fn value_text(knob: &Knob, value: Value) -> String {
    match value {
        Value::Number(v) => {
            let s = shown(knob);
            with_unit(format!("{:.*}", s.digits as usize, v * s.scale), &s.unit)
        }
        Value::Bool(true) => tr!("value-on"),
        Value::Bool(false) => tr!("value-off"),
        Value::Choice(c) => choice_label(knob.key, c),
        Value::Color(c) => subline_config::color_text(c),
        Value::Text(t) if let Some(named) = named(knob.key) => (named.label)(t),
        Value::Text("") => tr!("value-empty"),
        Value::Text(t) => t.to_owned(),
    }
}

fn reset_button(knob: &Knob) -> gtk::Button {
    let tooltip = match worked_out(knob.key) {
        true => tr!("knob-reset-auto"),
        false => tr!("knob-reset", value = value_text(knob, knob.default)),
    };
    widgets::icon_button("edit-undo-symbolic", &tooltip)
}

/// Whether the shell works the knob's value out itself while the file leaves it out.
fn worked_out(key: &str) -> bool {
    key == "display.scale"
}

/// What the shell has worked out for such a knob now.
async fn worked_out_value(key: &str) -> Option<Value> {
    match key {
        "display.scale" => match crate::ipc::ask_async(subline_ipc::Request::Outputs)
            .await
            .ok()?
        {
            subline_ipc::Response::Outputs(o) => o
                .outputs
                .into_iter()
                .find(|o| o.builtin)
                .map(|o| Value::Number(o.scale)),
            _ => None,
        },
        _ => None,
    }
}

fn text_of(widget: &gtk::Widget) -> Option<gtk::Text> {
    let mut child = widget.first_child();
    while let Some(c) = child {
        if let Ok(text) = c.clone().downcast::<gtk::Text>() {
            return Some(text);
        }
        if let Some(text) = text_of(&c) {
            return Some(text);
        }
        child = c.next_sibling();
    }
    None
}

/// A tap on the -/+ of a spin button focuses its text, which brings up the on-screen keyboard.
/// The text takes the focus only when it is tapped itself, for typing a value.
pub fn touch_spin(spin: &gtk::SpinButton) {
    let Some(text) = text_of(spin.upcast_ref()) else {
        return;
    };
    text.set_focusable(false);
    let tap = gtk::GestureClick::new();
    tap.set_propagation_phase(gtk::PropagationPhase::Capture);
    tap.connect_pressed(|gesture, _, _, _| {
        if let Some(text) = gesture
            .widget()
            .and_then(|w| w.downcast::<gtk::Text>().ok())
        {
            text.set_focusable(true);
            text.grab_focus();
        }
    });
    text.add_controller(tap);
    let focus = gtk::EventControllerFocus::new();
    focus.connect_leave(|focus| {
        if let Some(text) = focus.widget() {
            text.set_focusable(false);
        }
    });
    text.add_controller(focus);
}

/// How many letters a drop-down shows of what is picked, so the row's title keeps its room.
const DROP_CHARS: i32 = 16;

/// A drop-down's words, cut after `chars` letters.
fn word_items(drawn: Drawn, chars: Option<i32>) -> gtk::SignalListItemFactory {
    let factory = gtk::SignalListItemFactory::new();
    factory.connect_setup(move |_, item| {
        let label = gtk::Label::builder().xalign(0.0).build();
        if let Some(item) = item.downcast_ref::<gtk::ListItem>() {
            item.set_child(Some(&label));
        }
    });
    factory.connect_bind(move |_, item| {
        let Some(item) = item.downcast_ref::<gtk::ListItem>() else {
            return;
        };
        let (Some(label), Some(text)) = (
            item.child().and_downcast::<gtk::Label>(),
            item.item().and_downcast::<gtk::StringObject>(),
        ) else {
            return;
        };
        if drawn == Drawn::Faces {
            let attrs = gtk::pango::AttrList::new();
            attrs.insert(gtk::pango::AttrString::new_family(&text.string()));
            label.set_attributes(Some(&attrs));
        }
        label.set_text(&text.string());
        if let Some(chars) = chars {
            cut(&label, chars);
        }
    });
    factory
}

/// Cuts the label's text to `chars` letters. Text that fits is not made to ellipsize: a label that
/// does gives up its room before the row's title does, and "Soft" would show as "S…".
fn cut(label: &gtk::Label, chars: i32) {
    let layout = label.create_pango_layout(Some(&label.text()));
    layout.set_attributes(label.attributes().as_ref());
    let metrics = label.pango_context().metrics(None, None);
    let letter = metrics
        .approximate_char_width()
        .max(metrics.approximate_digit_width());
    let (ellipsize, chars) = if layout.size().0 > letter * chars {
        (gtk::pango::EllipsizeMode::End, chars)
    } else {
        (gtk::pango::EllipsizeMode::None, -1)
    };
    label.set_ellipsize(ellipsize);
    label.set_width_chars(chars);
    label.set_max_width_chars(chars);
}

/// Cuts what the button shows; the list keeps GTK's own rows, whole and with their check mark.
fn shorten(drop: &gtk::DropDown) {
    drop.set_list_factory(drop.factory().as_ref());
    drop.set_factory(Some(&word_items(Drawn::Words, Some(DROP_CHARS))));
}

/// The control at the end of a knob's row, of the knob's kind.
enum Control {
    Number {
        spin: gtk::SpinButton,
        scale: f64,
    },
    Bool(gtk::Switch),
    Choice {
        drop: gtk::DropDown,
        choices: &'static [&'static str],
    },
    Color(gtk::ColorDialogButton),
    /// Written to the file when Enter is pressed or the focus leaves it.
    Text(gtk::Entry),
    /// Text picked from names that may grow: lock styles and keyboard shapes, built in and found.
    Named {
        named: &'static Named,
        drop: gtk::DropDown,
        names: std::cell::RefCell<Vec<String>>,
        items: std::cell::RefCell<Vec<(String, Swatch)>>,
    },
}

fn rgba([r, g, b]: [u8; 3]) -> gtk::gdk::RGBA {
    gtk::gdk::RGBA::new(r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, 1.0)
}

fn bytes(c: &gtk::gdk::RGBA) -> [u8; 3] {
    [c.red(), c.green(), c.blue()].map(|v| (v * 255.0).round().clamp(0.0, 255.0) as u8)
}

impl Control {
    fn new(knob: &'static Knob) -> Self {
        match knob.kind {
            Kind::Number { min, max } => {
                let s = shown(knob);
                let spin = crate::widgets::no_scroll(gtk::SpinButton::with_range(
                    min * s.scale,
                    max * s.scale,
                    s.step,
                ));
                spin.set_digits(s.digits);
                spin.set_numeric(false);
                spin.set_width_chars(8);
                touch_spin(&spin);
                let (unit, digits) = (s.unit, s.digits as usize);
                spin.connect_output(move |spin| {
                    let text = with_unit(format!("{:.*}", digits, spin.value()), &unit);
                    if spin.text() != text {
                        spin.set_text(&text);
                    }
                    glib::Propagation::Stop
                });
                spin.connect_input(|spin| {
                    let text = spin.text();
                    let number: String = text
                        .trim()
                        .chars()
                        .take_while(|c| c.is_ascii_digit() || *c == '.' || *c == '-')
                        .collect();
                    Some(number.parse::<f64>().map_err(|_| ()))
                });
                Control::Number {
                    spin,
                    scale: s.scale,
                }
            }
            Kind::Bool => Control::Bool(gtk::Switch::new()),
            Kind::Choice(choices) => {
                let labels: Vec<String> =
                    choices.iter().map(|c| choice_label(knob.key, c)).collect();
                let labels: Vec<&str> = labels.iter().map(String::as_str).collect();
                let drop = gtk::DropDown::from_strings(&labels);
                shorten(&drop);
                Control::Choice { drop, choices }
            }
            Kind::Color => Control::Color(gtk::ColorDialogButton::new(Some(
                gtk::ColorDialog::builder()
                    .with_alpha(false)
                    .title(knob.title())
                    .build(),
            ))),
            Kind::Text if let Some(named) = named(knob.key) => {
                let names = (named.names)();
                let items = named.items(&names);
                let list = named.model(&names, &items);
                let drop = gtk::DropDown::new(Some(list), None::<gtk::Expression>);
                match named.drawn {
                    Drawn::Words => shorten(&drop),
                    Drawn::Faces => {
                        drop.set_expression(Some(gtk::PropertyExpression::new(
                            gtk::StringObject::static_type(),
                            None::<gtk::Expression>,
                            "string",
                        )));
                        drop.set_enable_search(true);
                        drop.set_factory(Some(&word_items(Drawn::Faces, Some(DROP_CHARS))));
                        drop.set_list_factory(Some(&word_items(Drawn::Faces, None)));
                    }
                    Drawn::Looks => {
                        drop.set_factory(Some(&look_items(false)));
                        drop.set_list_factory(Some(&look_items(true)));
                        drop.set_header_factory(Some(&look_headers()));
                    }
                }
                Control::Named {
                    named,
                    drop,
                    names: names.into(),
                    items: items.into(),
                }
            }
            Kind::Text => {
                let entry = gtk::Entry::new();
                entry.set_width_chars(18);
                Control::Text(entry)
            }
        }
    }

    fn widget(&self) -> gtk::Widget {
        match self {
            Control::Number { spin, .. } => spin.clone().upcast(),
            Control::Bool(switch) => switch.clone().upcast(),
            Control::Choice { drop, .. } => drop.clone().upcast(),
            Control::Color(button) => button.clone().upcast(),
            Control::Text(entry) => entry.clone().upcast(),
            Control::Named { drop, .. } => drop.clone().upcast(),
        }
    }

    /// The value set in the control.
    fn value(&self) -> Option<Value> {
        match self {
            Control::Number { spin, scale, .. } => Some(Value::Number(spin.value() / scale)),
            Control::Bool(switch) => Some(Value::Bool(switch.is_active())),
            Control::Choice { drop, choices } => choices
                .get(drop.selected() as usize)
                .map(|c| Value::Choice(c)),
            Control::Color(button) => Some(Value::Color(bytes(&button.rgba()))),
            Control::Text(entry) => Some(Value::Text(subline_config::intern(entry.text().trim()))),
            Control::Named { drop, names, .. } => names
                .borrow()
                .get(drop.selected() as usize)
                .map(|n| Value::Text(subline_config::intern(n))),
        }
    }

    /// Shows `value`, unless it shows it already or someone is typing into it.
    fn render(&self, value: Value) {
        match (self, value) {
            (Control::Number { spin, scale, .. }, Value::Number(v)) => {
                if !widgets::is_editing(spin) && (spin.value() - v * scale).abs() > 1e-9 {
                    spin.set_value(v * scale);
                }
            }
            (Control::Bool(switch), Value::Bool(v)) => {
                if switch.is_active() != v {
                    switch.set_active(v);
                }
            }
            (Control::Choice { drop, choices }, Value::Choice(v)) => {
                if let Some(i) = choices.iter().position(|c| *c == v)
                    && drop.selected() != i as u32
                {
                    drop.set_selected(i as u32);
                }
            }
            (Control::Color(button), Value::Color(c)) => {
                if bytes(&button.rgba()) != c {
                    button.set_rgba(&rgba(c));
                }
            }
            (Control::Text(entry), Value::Text(t)) => {
                if !entry.has_focus() && entry.text() != t {
                    entry.set_text(t);
                }
            }
            (
                Control::Named {
                    named,
                    drop,
                    names,
                    items,
                },
                Value::Text(t),
            ) => {
                // Files put in the folder since or gone from it, and a name the file gives that
                // is not there.
                let mut now = (named.names)();
                if !now.iter().any(|n| n == t) {
                    now.push(t.to_owned());
                }
                let shown = named.items(&now);
                if *names.borrow() != now || *items.borrow() != shown {
                    names.replace(now);
                    drop.set_model(Some(&named.model(&names.borrow(), &shown)));
                    items.replace(shown);
                }
                if let Some(i) = names.borrow().iter().position(|n| n == t)
                    && drop.selected() != i as u32
                {
                    drop.set_selected(i as u32);
                }
            }
            _ => {}
        }
    }

    fn connect_changed(&self, f: impl Fn() + 'static) {
        match self {
            Control::Number { spin, .. } => {
                spin.connect_value_changed(move |_| f());
            }
            Control::Bool(switch) => {
                switch.connect_active_notify(move |_| f());
            }
            Control::Choice { drop: d, .. } | Control::Named { drop: d, .. } => {
                d.connect_selected_notify(move |_| f());
            }
            Control::Color(button) => {
                button.connect_rgba_notify(move |_| f());
            }
            Control::Text(entry) => {
                let f = Rc::new(f);
                let g = f.clone();
                entry.connect_activate(move |_| g());
                let leave = gtk::EventControllerFocus::new();
                leave.connect_leave(move |_| f());
                entry.add_controller(leave);
            }
        }
    }

    /// A number field keeps to the knob's steps, where it has some.
    fn keep_steps(&self, knob: &Knob) {
        if let Control::Number { spin, .. } = self
            && let Some(step) = rules::steps(knob)
        {
            spin.set_increments(step, step);
            spin.set_snap_to_ticks(true);
        }
    }
}

/// A lead-in shorter than this many letters is kept with what its colon introduces.
const LEAD: usize = 12;

/// What a description says first, and what follows: its first sentence, or the words before a
/// colon that lists what they introduce. A full stop or colon inside brackets or before
/// anything but a space ends nothing.
pub fn brief(text: &str) -> (&str, &str) {
    let mut depth = 0i32;
    let mut chars = text.char_indices().enumerate().peekable();
    while let Some((n, (i, c))) = chars.next() {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            '.' | ':' if depth <= 0 && chars.peek().is_some_and(|(_, (_, next))| *next == ' ') => {
                let rest = text[i + 1..].trim_start();
                if !rest.is_empty() && (c == '.' || n >= LEAD) {
                    return (&text[..i], rest);
                }
            }
            _ => {}
        }
    }
    (text, "")
}

pub fn row(knob: &'static Knob, file: &Shared) -> adw::ActionRow {
    let row = adw::ActionRow::new();
    row.set_title(&knob.title());
    row.set_subtitle_lines(0);
    let more = gtk::ToggleButton::new();
    more.set_icon_name("help-about-symbolic");
    more.set_tooltip_text(Some(&tr!("knob-more")));
    more.add_css_class("flat");
    more.add_css_class("circular");
    more.add_css_class("dim-label");
    more.set_valign(gtk::Align::Center);
    let reset = reset_button(knob);
    row.add_suffix(&reset);
    row.add_suffix(&more);
    let control = Rc::new(Control::new(knob));
    control.keep_steps(knob);
    let widget = control.widget();
    widget.set_valign(gtk::Align::Center);
    row.add_suffix(&widget);
    if !matches!(*control, Control::Number { .. } | Control::Text(_)) {
        row.set_activatable_widget(Some(&widget));
    }
    let set_reset = {
        let reset = reset.clone();
        move |value: Value| reset.set_visible(value != knob.default)
    };
    {
        let (file, weak, set_reset) = (file.clone(), Rc::downgrade(&control), set_reset.clone());
        control.connect_changed(move || {
            let Some(control) = weak.upgrade() else {
                return;
            };
            if file.updating() {
                return;
            }
            let Some(v) = control.value() else { return };
            if matches!(
                *control,
                Control::Color(_) | Control::Text(_) | Control::Named { .. }
            ) && Some(v) == file.settings().value(knob.key)
            {
                return;
            }
            set_reset(v);
            file.set(knob.key, Some(v));
        });
    }
    {
        let file = file.clone();
        reset.connect_clicked(move |_| file.set(knob.key, None));
    }
    let row2 = row.clone();
    let reset_shown = reset.clone();
    let (weak_file, asked) = (Rc::downgrade(file), Rc::new(Cell::new(0u64)));
    // What the row says, and whether it is the knob's own description: what a rule says of a
    // dimmed row is shown whole, as the button of a dimmed row cannot be pressed.
    let said: Rc<std::cell::RefCell<(String, bool)>> = Rc::default();
    let say = {
        let (row, more, said) = (row.clone(), more.clone(), said.clone());
        move || {
            let said = said.borrow();
            let (text, own) = (said.0.as_str(), said.1);
            let (first, rest) = brief(text);
            more.set_visible(own && !rest.is_empty());
            row.set_subtitle(&glib::markup_escape_text(if more.is_active() || !own {
                text
            } else {
                first
            }));
        }
    };
    {
        let say = say.clone();
        more.connect_toggled(move |_| say());
    }
    file.listen(move |settings| {
        let look = rules::look(knob, settings);
        row2.set_title(&look.title);
        let now = (look.subtitle, look.sensitive);
        if *said.borrow() != now {
            said.replace(now);
            say();
        }
        row2.set_sensitive(look.sensitive);
        if let Some(visible) = look.visible {
            row2.set_visible(visible);
        }
        let value = settings.value(knob.key).unwrap_or(knob.default);
        asked.set(asked.get() + 1);
        match worked_out(knob.key) {
            true => reset_shown.set_visible(settings.is_set(knob.key)),
            false => set_reset(value),
        }
        control.render(value);
        if worked_out(knob.key) && !settings.is_set(knob.key) {
            let (control, file, asked, now) = (
                control.clone(),
                weak_file.clone(),
                asked.clone(),
                asked.get(),
            );
            glib::spawn_future_local(async move {
                let Some(value) = worked_out_value(knob.key).await else {
                    return;
                };
                if let Some(file) = file.upgrade()
                    && asked.get() == now
                {
                    file.quietly(|| control.render(value));
                }
            });
        }
    });
    row
}

/// A page of knob rows only.
pub fn page(ctx: &mut PageCtx) -> adw::PreferencesPage {
    let page = adw::PreferencesPage::new();
    ctx.add_groups(&page);
    page
}

/// A group of knob rows; each row is also put in `rows` by key, for search to find.
pub fn group(
    group: &Group,
    file: &Shared,
    rows: &mut HashMap<&'static str, adw::ActionRow>,
) -> adw::PreferencesGroup {
    let g = adw::PreferencesGroup::new();
    let title = (group.title)();
    let whole = group
        .keys
        .iter()
        .all(|key| crate::pages::FOLDED.contains(key));
    if !whole && !title.is_empty() {
        g.set_title(&title);
    }
    let mut folded = None;
    for key in group.keys {
        let knob = Knob::get(key).expect("pages name knobs");
        let r = row(knob, file);
        if crate::pages::FOLDED.contains(key) {
            let more = folded.get_or_insert_with(|| {
                let more = adw::ExpanderRow::builder()
                    .title(if whole && !title.is_empty() {
                        title.clone()
                    } else {
                        tr!("group-folded")
                    })
                    .build();
                if whole {
                    more.set_subtitle(&tr!("group-folded-count", count = group.keys.len()));
                }
                g.add(&more);
                more
            });
            more.add_row(&r);
        } else {
            g.add(&r);
        }
        rows.insert(knob.key, r);
    }
    g
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn looks_start_with_the_default_and_keep_user_files_separate() {
        let built_in = subline_look::BUILT_IN;
        assert_eq!(
            Knob::get("appearance.look").unwrap().default,
            Value::Text(built_in[0])
        );
        let mut names = built_in.map(str::to_owned).to_vec();
        names.extend(["mine".to_owned(), "missing".to_owned()]);
        let groups: Vec<_> = look_groups(&names).collect();
        assert_eq!(*groups.last().unwrap(), ["mine", "missing"]);
        assert_eq!(groups.concat(), names);
        assert!(
            groups[..groups.len() - 1]
                .iter()
                .all(|group| group.len() >= 2)
        );
    }

    #[test]
    fn a_description_is_cut_after_its_first_sentence() {
        assert_eq!(
            brief("Locks by itself. Even when off"),
            ("Locks by itself", "Even when off")
        );
        assert_eq!(
            brief("Shown at 0.1x (a guess. Really) and dragged"),
            ("Shown at 0.1x (a guess. Really) and dragged", "")
        );
        assert_eq!(brief("One sentence."), ("One sentence.", ""));
        assert_eq!(brief("한 줄이다. 나머지"), ("한 줄이다", "나머지"));
        assert_eq!(
            brief("What an empty cell shows: home, none or a cover"),
            ("What an empty cell shows", "home, none or a cover")
        );
        assert_eq!(
            brief("Bottom drag: an overview stage"),
            ("Bottom drag: an overview stage", ""),
            "too short a lead to stand alone"
        );
        assert_eq!(
            brief("창이 없는 칸에 보일 것: home(홈), none"),
            ("창이 없는 칸에 보일 것", "home(홈), none")
        );
    }

    #[test]
    fn values_read_well() {
        subline_i18n::with_lang(subline_i18n::Lang::Ko, values_read_well_in_korean);
        let k = |key| Knob::get(key).unwrap();
        subline_i18n::with_lang(subline_i18n::Lang::En, || {
            assert_eq!(value_text(k("haptics.keys"), Value::Bool(true)), "On");
            assert_eq!(
                value_text(k("panel.system_style"), Value::Choice("dots")),
                "Dot matrix"
            );
        });
    }

    fn values_read_well_in_korean() {
        let k = |key| Knob::get(key).unwrap();
        assert_eq!(
            value_text(k("gesture.edge_mm"), Value::Number(3.5)),
            "3.5 mm"
        );
        assert_eq!(
            value_text(k("edges.right.bottom_start"), Value::Number(0.6)),
            "60%"
        );
        assert_eq!(
            value_text(k("gesture.commit_mm"), Value::Number(50.0)),
            "50 mm"
        );
        assert_eq!(value_text(k("haptics.keys"), Value::Bool(true)), "켬");
        assert_eq!(
            value_text(k("display.rotation_animation"), Value::Choice("turn")),
            "함께 돌기"
        );
        assert_eq!(
            value_text(k("gestures.four.pinch_in"), Value::Choice("overview")),
            "오버뷰"
        );
        assert_eq!(value_text(k("grid.rows"), Value::Number(3.0)), "3개");
        assert_eq!(
            value_text(k("grid.start"), Value::Choice("default")),
            "가운데 칸"
        );
        assert_eq!(
            value_text(k("focus.dim_strength"), Value::Number(0.15)),
            "15%"
        );
        assert_eq!(
            value_text(k("focus.border_custom"), Value::Color([0x35, 0x84, 0xe4])),
            "#3584e4"
        );
        assert_eq!(
            value_text(k("panel.system_style"), Value::Choice("cards")),
            "게이지 카드"
        );
        assert_eq!(lock_style_label("e"), "E · 점");
        assert_eq!(lock_style_label("mine"), "mine (사용자 스타일)");
        every_choice_has_words();
    }

    fn every_choice_has_words() {
        let mut bare = Vec::new();
        for knob in subline_config::KNOBS {
            let Kind::Choice(choices) = knob.kind else {
                continue;
            };
            bare.extend(
                choices
                    .iter()
                    .filter(|c| choice_label(knob.key, c) == **c)
                    .map(|c| format!("{} {c}", knob.key)),
            );
        }
        assert!(bare.is_empty(), "choices with no words: {bare:?}");
        for action in subline_config::GESTURE_ACTIONS {
            assert_ne!(
                choice_label("gestures.three.up", action),
                *action,
                "{action} has words"
            );
        }
    }

    #[test]
    fn every_choice_has_words_in_english_too() {
        subline_i18n::with_lang(subline_i18n::Lang::En, every_choice_has_words);
    }
}
