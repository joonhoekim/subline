//! A row for each knob, of its kind: a number field with its unit, a switch, or a list of
//! choices. Each row has a reset button while it is off its default, to the left of the
//! control so the control does not move under a finger, and follows the file.

use std::collections::HashMap;

use adw::prelude::*;
use gtk::glib;
use subline_config::{Kind, Knob, Settings, Value};

use crate::{file::Shared, pages::Group};

/// Words for a knob's choice values, where the value itself says little.
pub fn choice_label<'a>(key: &str, value: &'a str) -> &'a str {
    match (key, value) {
        ("workspaces.mode", "grid") => "격자",
        ("workspaces.mode", "fixed") => "고정",
        ("workspaces.mode", "dynamic") => "아래로 쌓기",
        ("workspaces.start", "default") => "기본 워크스페이스",
        ("workspaces.start", "last") => "마지막에 있던 곳",
        ("background.fit", "fill") => "채우기",
        ("background.fit", "fit") => "맞추기",
        ("background.fit", "center") => "가운데",
        ("empty.content", "home") => "홈",
        ("empty.content", "none") => "없음",
        ("empty.content", "cover") => "칸 표지",
        ("focus.border_color", "accent") => "강조색 따르기",
        ("focus.border_color", "custom") => "직접 고르기",
        ("appearance.accent", "custom") => "직접 고르기",
        ("appearance.accent", name) => accent_label(name),
        (_, value) => value_label(value),
    }
}

fn value_label(value: &str) -> &str {
    match value {
        "none" => "없음",
        "turn" => "함께 돌기",
        "default" => "subline 기본",
        "ijkl" => "IJKL (niri·Hyprland)",
        "super" => "Super",
        "alt" => "Alt",
        other => crate::keys::ACTIONS.iter().find(|(name, _)| *name == other).map_or(other, |(_, label)| label),
    }
}

fn accent_label(name: &str) -> &str {
    match name {
        "blue" => "파랑",
        "teal" => "청록",
        "green" => "초록",
        "yellow" => "노랑",
        "orange" => "주황",
        "red" => "빨강",
        "pink" => "분홍",
        "purple" => "보라",
        "slate" => "회색",
        other => other,
    }
}

/// How a number is shown: the file's value times `scale`, with `unit` after it.
pub struct Shown {
    pub scale: f64,
    pub unit: &'static str,
    pub step: f64,
    pub digits: u32,
}

pub fn shown(knob: &Knob) -> Shown {
    let Kind::Number { min, max } = knob.kind else { return Shown { scale: 1.0, unit: "", step: 1.0, digits: 0 } };
    if matches!(knob.unit, "화면 높이 비율" | "비율") {
        return Shown { scale: 100.0, unit: "%", step: 5.0, digits: 0 };
    }
    if matches!(knob.unit, "개" | "번째") {
        return Shown { scale: 1.0, unit: knob.unit, step: 1.0, digits: 0 };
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
    Shown { scale: 1.0, unit: knob.unit, step, digits }
}

/// A value as the screen shows it: "3.5 mm", "60%", "켬".
pub fn value_text(knob: &Knob, value: Value) -> String {
    match value {
        Value::Number(v) => {
            let s = shown(knob);
            let n = format!("{:.*}", s.digits as usize, v * s.scale);
            match s.unit {
                "" => n,
                "%" => format!("{n}%"),
                unit @ ("개" | "번째") => format!("{n}{unit}"),
                unit => format!("{n} {unit}"),
            }
        }
        Value::Bool(true) => "켬".to_owned(),
        Value::Bool(false) => "끔".to_owned(),
        Value::Choice(c) => choice_label(knob.key, c).to_owned(),
        Value::Color(c) => subline_config::color_text(c),
    }
}

fn reset_button(knob: &Knob) -> gtk::Button {
    let button = gtk::Button::from_icon_name("edit-undo-symbolic");
    button.set_valign(gtk::Align::Center);
    button.add_css_class("flat");
    button.add_css_class("circular");
    button.add_css_class("touch");
    let tooltip = match worked_out(knob.key) {
        true => "화면에 맞게 자동으로".to_owned(),
        false => format!("기본값({})으로", value_text(knob, knob.default)),
    };
    button.set_tooltip_text(Some(&tooltip));
    button
}

/// Whether the shell works the knob's value out itself while the file leaves it out.
fn worked_out(key: &str) -> bool {
    key == "display.scale"
}

/// What the shell has worked out for such a knob now.
fn worked_out_value(key: &str) -> Option<Value> {
    match key {
        "display.scale" => crate::displays::outputs().ok()?.into_iter().find(|o| o.builtin).map(|o| Value::Number(o.scale)),
        _ => None,
    }
}

/// The row's control has the keyboard focus: someone is typing into it.
fn editing(widget: &impl IsA<gtk::Widget>) -> bool {
    widget.root().and_then(|w| w.focus()).is_some_and(|f| f.is_ancestor(widget) || &f == widget.upcast_ref())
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
    let Some(text) = text_of(spin.upcast_ref()) else { return };
    text.set_focusable(false);
    let tap = gtk::GestureClick::new();
    tap.set_propagation_phase(gtk::PropagationPhase::Capture);
    tap.connect_pressed(|gesture, _, _, _| {
        if let Some(text) = gesture.widget().and_then(|w| w.downcast::<gtk::Text>().ok()) {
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

const NOT_STACKED: &str = "아래로 쌓기에서는 쓰지 않는다. 방식을 '격자'나 '고정'으로 바꾸면 고를 수 있다";

/// Knobs other settings decide for or leave unused: (knob, when, what the row says then).
const RULED: &[(&str, fn(&Settings) -> bool, &str)] = &[
    ("keyboard.auto_show", |s| s.flag("keyboard.follow_physical"), "물리 키보드를 따라 자동으로 정해진다. 위의 '물리 키보드 따라가기'를 끄면 직접 고를 수 있다"),
    ("empty.content", |s| s.flag("empty.follow_physical"), "물리 키보드를 따라 자동으로 정해진다: 키보드가 있으면 없음, 없으면 홈. 위의 '물리 키보드 따라가기'를 끄면 직접 고를 수 있다"),
    ("workspaces.count", stacked, NOT_STACKED),
    ("workspaces.start", stacked, NOT_STACKED),
    ("focus.border", |s| !s.flag("focus.highlight"), NO_HIGHLIGHT),
    ("focus.border_color", |s| !s.flag("focus.highlight") || !s.flag("focus.border"), "테두리를 켜면 고를 수 있다"),
    ("focus.dim", |s| !s.flag("focus.highlight"), NO_HIGHLIGHT),
    ("focus.dim_strength", |s| !s.flag("focus.highlight") || !s.flag("focus.dim"), "'다른 창 어둡게'를 켜면 고를 수 있다"),
];

const NO_HIGHLIGHT: &str = "'포커스 강조'를 켜면 고를 수 있다";

/// Knobs that mean something only while another knob is set so: (knob, when it is shown).
const SHOWN: &[(&str, fn(&Settings) -> bool)] = &[
    ("appearance.accent_color", |s| s.choice("appearance.accent") == "custom"),
    ("focus.border_custom", |s| s.choice("focus.border_color") == "custom"),
];

fn stacked(s: &Settings) -> bool {
    s.choice("workspaces.mode") == "dynamic"
}

pub fn row(knob: &'static Knob, file: &Shared) -> adw::ActionRow {
    let row = adw::ActionRow::new();
    row.set_title(knob.title);
    row.set_subtitle(&glib::markup_escape_text(knob.about));
    row.set_subtitle_lines(0);
    if let Some(&(_, ruled, note)) = RULED.iter().find(|r| r.0 == knob.key) {
        let row = row.clone();
        file.listen(move |settings| {
            let ruled = ruled(settings);
            row.set_sensitive(!ruled);
            row.set_subtitle(&glib::markup_escape_text(if ruled { note } else { knob.about }));
        });
    }
    if let Some(&(_, shown)) = SHOWN.iter().find(|r| r.0 == knob.key) {
        let row = row.clone();
        file.listen(move |settings| row.set_visible(shown(settings)));
    }
    let reset = reset_button(knob);
    row.add_suffix(&reset);
    let set_reset = {
        let reset = reset.clone();
        move |value: Value| reset.set_visible(value != knob.default)
    };
    let value_of = move |s: &Settings| s.value(knob.key).unwrap_or(knob.default);
    match knob.kind {
        Kind::Number { min, max } => {
            let s = shown(knob);
            let spin = gtk::SpinButton::with_range(min * s.scale, max * s.scale, s.step);
            spin.set_digits(s.digits);
            spin.set_valign(gtk::Align::Center);
            spin.set_numeric(false);
            spin.set_width_chars(8);
            touch_spin(&spin);
            let unit = s.unit;
            let digits = s.digits as usize;
            spin.connect_output(move |spin| {
                let n = format!("{:.*}", digits, spin.value());
                let text = match unit {
                    "" => n,
                    "%" => format!("{n}%"),
                    unit @ ("개" | "번째") => format!("{n}{unit}"),
                    unit => format!("{n} {unit}"),
                };
                if spin.text() != text {
                    spin.set_text(&text);
                }
                glib::Propagation::Stop
            });
            spin.connect_input(|spin| {
                let text = spin.text();
                let number: String = text.trim().chars().take_while(|c| c.is_ascii_digit() || *c == '.' || *c == '-').collect();
                Some(number.parse::<f64>().map_err(|_| ()))
            });
            row.add_suffix(&spin);
            let scale = s.scale;
            {
                let file = file.clone();
                let set_reset = set_reset.clone();
                spin.connect_value_changed(move |spin| {
                    if file.updating() {
                        return;
                    }
                    let v = Value::Number(spin.value() / scale);
                    set_reset(v);
                    file.set(knob.key, Some(v));
                });
            }
            {
                let file = file.clone();
                reset.connect_clicked(move |_| file.set(knob.key, None));
            }
            let reset_shown = reset.clone();
            file.listen(move |settings| {
                match knob.key {
                    "workspaces.default" => spin.set_range(min, settings.number("workspaces.count")),
                    "workspaces.count" | "workspaces.columns" => {
                        let odd = knob.key == "workspaces.columns" || settings.choice("workspaces.mode") == "grid";
                        let step = if odd { 2.0 } else { 1.0 };
                        spin.set_increments(step, step);
                        spin.set_snap_to_ticks(odd);
                    }
                    _ => {}
                }
                let value = match worked_out(knob.key) && !settings.is_set(knob.key) {
                    true => worked_out_value(knob.key).unwrap_or_else(|| value_of(settings)),
                    false => value_of(settings),
                };
                match worked_out(knob.key) {
                    true => reset_shown.set_visible(settings.is_set(knob.key)),
                    false => set_reset(value),
                }
                if let Value::Number(v) = value
                    && !editing(&spin)
                    && (spin.value() - v * scale).abs() > 1e-9
                {
                    spin.set_value(v * scale);
                }
            });
        }
        Kind::Bool => {
            let switch = gtk::Switch::new();
            switch.set_valign(gtk::Align::Center);
            row.add_suffix(&switch);
            row.set_activatable_widget(Some(&switch));
            {
                let file = file.clone();
                let set_reset = set_reset.clone();
                switch.connect_active_notify(move |switch| {
                    if file.updating() {
                        return;
                    }
                    let v = Value::Bool(switch.is_active());
                    set_reset(v);
                    file.set(knob.key, Some(v));
                });
            }
            {
                let file = file.clone();
                reset.connect_clicked(move |_| file.set(knob.key, None));
            }
            file.listen(move |settings| {
                let value = value_of(settings);
                set_reset(value);
                if let Value::Bool(v) = value
                    && switch.is_active() != v
                {
                    switch.set_active(v);
                }
            });
        }
        Kind::Choice(choices) => {
            let labels: Vec<&str> = choices.iter().map(|c| choice_label(knob.key, c)).collect();
            let drop = gtk::DropDown::from_strings(&labels);
            drop.set_valign(gtk::Align::Center);
            row.add_suffix(&drop);
            row.set_activatable_widget(Some(&drop));
            {
                let file = file.clone();
                let set_reset = set_reset.clone();
                drop.connect_selected_notify(move |drop| {
                    if file.updating() {
                        return;
                    }
                    if let Some(c) = choices.get(drop.selected() as usize) {
                        let v = Value::Choice(c);
                        set_reset(v);
                        file.set(knob.key, Some(v));
                    }
                });
            }
            {
                let file = file.clone();
                reset.connect_clicked(move |_| file.set(knob.key, None));
            }
            file.listen(move |settings| {
                let value = value_of(settings);
                set_reset(value);
                if let Value::Choice(v) = value
                    && let Some(i) = choices.iter().position(|c| *c == v)
                    && drop.selected() != i as u32
                {
                    drop.set_selected(i as u32);
                }
            });
        }
        Kind::Color => {
            let button = gtk::ColorDialogButton::new(Some(gtk::ColorDialog::builder().with_alpha(false).title(knob.title).build()));
            button.set_valign(gtk::Align::Center);
            row.add_suffix(&button);
            row.set_activatable_widget(Some(&button));
            let rgba = |[r, g, b]: [u8; 3]| gtk::gdk::RGBA::new(r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, 1.0);
            let bytes = |c: &gtk::gdk::RGBA| [c.red(), c.green(), c.blue()].map(|v| (v * 255.0).round().clamp(0.0, 255.0) as u8);
            {
                let file = file.clone();
                let set_reset = set_reset.clone();
                button.connect_rgba_notify(move |button| {
                    if file.updating() {
                        return;
                    }
                    let v = Value::Color(bytes(&button.rgba()));
                    if Some(v) == file.settings().value(knob.key) {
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
            file.listen(move |settings| {
                let value = value_of(settings);
                set_reset(value);
                if let Value::Color(c) = value
                    && bytes(&button.rgba()) != c
                {
                    button.set_rgba(&rgba(c));
                }
            });
        }
    }
    row
}

/// A group of knob rows; each row is also put in `rows` by key, for search to find.
pub fn group(group: &Group, file: &Shared, rows: &mut HashMap<&'static str, adw::ActionRow>) -> adw::PreferencesGroup {
    let g = adw::PreferencesGroup::new();
    if !group.title.is_empty() {
        g.set_title(group.title);
    }
    for key in group.keys {
        let knob = Knob::get(key).expect("pages name knobs");
        let r = row(knob, file);
        g.add(&r);
        rows.insert(knob.key, r);
    }
    g
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_read_well() {
        let k = |key| Knob::get(key).unwrap();
        assert_eq!(value_text(k("gesture.edge_mm"), Value::Number(3.5)), "3.5 mm");
        assert_eq!(value_text(k("gesture.keyboard_edge_from"), Value::Number(0.6)), "60%");
        assert_eq!(value_text(k("gesture.home_mm"), Value::Number(50.0)), "50 mm");
        assert_eq!(value_text(k("haptics.keys"), Value::Bool(true)), "켬");
        assert_eq!(value_text(k("display.rotation_animation"), Value::Choice("turn")), "함께 돌기");
        assert_eq!(value_text(k("gestures.four.pinch_in"), Value::Choice("overview")), "오버뷰");
        assert_eq!(value_text(k("workspaces.count"), Value::Number(3.0)), "3개");
        assert_eq!(value_text(k("workspaces.start"), Value::Choice("default")), "기본 워크스페이스");
        assert_eq!(value_text(k("keys.preset"), Value::Choice("default")), "subline 기본");
        assert_eq!(value_text(k("workspaces.mode"), Value::Choice("grid")), "격자");
        assert_eq!(value_text(k("focus.dim_strength"), Value::Number(0.15)), "15%");
        assert_eq!(value_text(k("focus.border_custom"), Value::Color([0x35, 0x84, 0xe4])), "#3584e4");
        for key in ["workspaces.mode", "workspaces.start", "background.fit", "empty.content", "appearance.accent", "focus.border_color"] {
            let Kind::Choice(choices) = k(key).kind else { panic!() };
            for c in choices {
                assert_ne!(choice_label(key, c), *c, "{key} {c} has words");
            }
        }
        for action in subline_config::GESTURE_ACTIONS {
            assert_ne!(choice_label("gestures.three.up", action), *action, "{action} has words");
        }
    }
}
