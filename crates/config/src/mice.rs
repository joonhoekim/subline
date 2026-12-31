//! `[[mouse.devices]]`: one mouse told from the others by its name, with the `[mouse]` knobs it
//! has values of its own of, what its buttons do and the cursor shown while it is used.

use std::collections::BTreeMap;

use subline_i18n::tr;

use crate::{KNOBS, Settings, Value, bind::Bound};

/// A button that can be given something else to do; the left one always clicks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum MouseButton {
    Right,
    Middle,
    /// The thumb's, back in most apps.
    Side,
    /// The thumb's other one, forward in most apps.
    Extra,
    Forward,
    Back,
    Task,
}

impl MouseButton {
    pub const ALL: [Self; 7] = [
        Self::Right,
        Self::Middle,
        Self::Side,
        Self::Extra,
        Self::Forward,
        Self::Back,
        Self::Task,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Right => "right",
            Self::Middle => "middle",
            Self::Side => "side",
            Self::Extra => "extra",
            Self::Forward => "forward",
            Self::Back => "back",
            Self::Task => "task",
        }
    }

    /// The kernel's code (`BTN_RIGHT`, …).
    pub fn code(self) -> u32 {
        match self {
            Self::Right => 0x111,
            Self::Middle => 0x112,
            Self::Side => 0x113,
            Self::Extra => 0x114,
            Self::Forward => 0x115,
            Self::Back => 0x116,
            Self::Task => 0x117,
        }
    }

    pub fn of_code(code: u32) -> Option<Self> {
        Self::ALL.into_iter().find(|b| b.code() == code)
    }

    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|b| b.name() == name)
    }
}

/// What a button does in place of its own click.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Press {
    /// Another button's click (`click:middle`), `None` the left one's.
    Click(Option<MouseButton>),
    /// What a key can be bound to; `none` for nothing.
    Bound(Bound),
}

impl Press {
    pub fn parse(text: &str) -> Option<Self> {
        match text.trim().strip_prefix("click:") {
            Some("left") => Some(Self::Click(None)),
            Some(name) => MouseButton::named(name).map(|b| Self::Click(Some(b))),
            None => Bound::parse(text).map(Self::Bound),
        }
    }
}

impl std::fmt::Display for Press {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Click(button) => {
                write!(f, "click:{}", button.map_or("left", MouseButton::name))
            }
            Self::Bound(bound) => write!(f, "{bound}"),
        }
    }
}

/// The knobs a mouse can have its own value of, in the order they are shown.
pub const OWN: [&str; 6] = [
    "mouse.speed",
    "mouse.accel_profile",
    "mouse.natural_scroll",
    "mouse.scroll_factor",
    "mouse.middle_pan",
    "mouse.left_handed",
];

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Mouse {
    /// As the system calls it (`subline msg inputs`), compared without case.
    pub name: String,
    /// Its own values, by the `mouse.` knob each stands in for.
    pub values: BTreeMap<&'static str, Value>,
    /// A cursor theme in place of `appearance.cursor_theme`.
    pub cursor: Option<String>,
    pub buttons: BTreeMap<MouseButton, Press>,
}

impl Mouse {
    pub fn new(name: &str) -> Self {
        Self {
            name: name.trim().to_owned(),
            ..Self::default()
        }
    }

    /// Whether it says nothing a mouse without an entry does not have.
    pub fn is_plain(&self) -> bool {
        self.values.is_empty() && self.cursor.is_none() && self.buttons.is_empty()
    }
}

/// The file's `[[mouse.devices]]`; what cannot be used is left out and told.
pub(crate) fn read(value: &toml::Value, warnings: &mut Vec<String>) -> Vec<Mouse> {
    let Some(list) = value.as_array() else {
        warnings.push(tr!("warning-mice"));
        return Vec::new();
    };
    let mut mice: Vec<Mouse> = Vec::new();
    for entry in list {
        let name = entry
            .get("name")
            .and_then(|n| n.as_str())
            .map(str::trim)
            .filter(|n| !n.is_empty());
        let (Some(table), Some(name)) = (entry.as_table(), name) else {
            warnings.push(tr!("warning-mice"));
            continue;
        };
        if mice.iter().any(|m| same_name(&m.name, name)) {
            warnings.push(tr!("warning-mice-twice", name = name));
            continue;
        }
        mice.push(read_mouse(name, table, warnings));
    }
    mice
}

/// Whether two names are one mouse's. Some mice report spaces around theirs.
pub fn same_name(a: &str, b: &str) -> bool {
    a.trim().to_lowercase() == b.trim().to_lowercase()
}

fn read_mouse(name: &str, table: &toml::Table, warnings: &mut Vec<String>) -> Mouse {
    let mut mouse = Mouse::new(name);
    for (field, value) in table {
        let key = format!("mouse.devices.{field}");
        match field.as_str() {
            "name" => {}
            "cursor" => match value.as_str().map(str::trim) {
                Some(theme) => mouse.cursor = (!theme.is_empty()).then(|| theme.to_owned()),
                None => warnings.push(tr!("warning-not-string", key = key)),
            },
            "buttons" => match value.as_table() {
                Some(buttons) => read_buttons(&mut mouse, buttons, &key, warnings),
                None => warnings.push(tr!("config-section-not-table", section = key)),
            },
            _ => {
                let own = OWN
                    .iter()
                    .find(|k| k.strip_prefix("mouse.") == Some(field))
                    .and_then(|k| KNOBS.iter().find(|knob| knob.key == *k));
                match own.map(|knob| (knob.key, crate::settings::read(knob, value))) {
                    None => warnings.push(tr!("config-unknown", key = key)),
                    Some((own, Ok(value))) => {
                        mouse.values.insert(own, value);
                    }
                    Some((_, Err(why))) => {
                        warnings.push(tr!("warning-bad-value", key = key, reason = why))
                    }
                }
            }
        }
    }
    mouse
}

fn read_buttons(mouse: &mut Mouse, buttons: &toml::Table, key: &str, warnings: &mut Vec<String>) {
    for (button, press) in buttons {
        let key = format!("{key}.{button}");
        let Some(button) = MouseButton::named(button) else {
            warnings.push(tr!("config-unknown", key = key));
            continue;
        };
        match press.as_str().and_then(Press::parse) {
            Some(press) => {
                mouse.buttons.insert(button, press);
            }
            None => warnings.push(tr!("warning-mice-button", key = key)),
        }
    }
}

/// `text` with the entries of `[[mouse.devices]]` as `mice` have them. Only what differs is
/// written: comments stay, and so does what could not be read, for its owner to put right. A
/// mouse left with nothing of its own loses its entry.
pub fn edit(text: &str, mice: &[Mouse]) -> Result<String, String> {
    let mut doc = crate::document(text)?;
    let had = doc
        .get_mut("mouse")
        .and_then(|m| m.as_table_like_mut())
        .and_then(|m| m.remove("devices"));
    let mut tables = match had.map(toml_edit::Item::into_array_of_tables) {
        Some(Ok(tables)) => tables,
        Some(Err(_)) | None => toml_edit::ArrayOfTables::new(),
    };
    let mut met: Vec<String> = Vec::new();
    let mut emptied = Vec::new();
    for (at, table) in tables.iter_mut().enumerate() {
        let Some(name) = table.get("name").and_then(|n| n.as_str()) else {
            continue;
        };
        let name = name.to_owned();
        if met.iter().any(|m| same_name(m, &name)) {
            continue;
        }
        let plain = Mouse::new(&name);
        let mouse = mice.iter().find(|m| same_name(&m.name, &name));
        write_mouse(table, mouse.unwrap_or(&plain));
        if table.len() == 1 {
            emptied.push(at);
        }
        met.push(name);
    }
    for at in emptied.into_iter().rev() {
        tables.remove(at);
    }
    for mouse in mice.iter().filter(|m| !m.is_plain()) {
        if !met.iter().any(|m| same_name(m, &mouse.name)) {
            let mut table = toml_edit::Table::new();
            table.insert("name", toml_edit::value(mouse.name.as_str()));
            write_mouse(&mut table, mouse);
            tables.push(table);
        }
    }
    if tables.is_empty() {
        crate::remove_in(&mut doc, "mouse", &["devices"]);
        return Ok(doc.to_string());
    }
    let section = crate::section_mut(&mut doc, "mouse")?;
    section.insert("devices", toml_edit::Item::ArrayOfTables(tables));
    Ok(doc.to_string())
}

/// Makes the entry say what `mouse` does, touching only the keys that say something else.
fn write_mouse(table: &mut toml_edit::Table, mouse: &Mouse) {
    let said = toml::from_str::<toml::Table>(&table.to_string()).unwrap_or_default();
    let said = read_mouse(&mouse.name, &said, &mut Vec::new());
    for key in OWN {
        let field = key.strip_prefix("mouse.").unwrap_or(key);
        match mouse.values.get(key) {
            now if now == said.values.get(key) => {}
            Some(value) => {
                crate::edit::set_value(table, field, crate::edit::toml_value(*value));
            }
            None => {
                table.remove(field);
            }
        }
    }
    if mouse.cursor != said.cursor {
        match &mouse.cursor {
            Some(cursor) => crate::edit::set_value(table, "cursor", cursor.as_str().into()),
            None => {
                table.remove("cursor");
            }
        }
    }
    if mouse.buttons == said.buttons {
        return;
    }
    if table.get("buttons").is_none_or(|b| !b.is_table_like()) {
        table.insert("buttons", toml_edit::value(toml_edit::InlineTable::new()));
    }
    let Some(buttons) = table.get_mut("buttons").and_then(|b| b.as_table_like_mut()) else {
        return;
    };
    for button in MouseButton::ALL {
        match mouse.buttons.get(&button) {
            now if now == said.buttons.get(&button) => {}
            Some(press) => {
                crate::edit::set_value(buttons, button.name(), press.to_string().into());
            }
            None => {
                buttons.remove(button.name());
            }
        }
    }
    if buttons.is_empty() {
        table.remove("buttons");
    }
}

/// The `[mouse]` knobs as one mouse has them.
#[derive(Clone, Copy)]
pub struct MouseKnobs<'a> {
    settings: &'a Settings,
    own: Option<&'a Mouse>,
}

impl Settings {
    /// The entry of the mouse called `name`.
    pub fn mouse(&self, name: &str) -> Option<&Mouse> {
        self.mice.iter().find(|m| same_name(&m.name, name))
    }

    /// The `[mouse]` knobs of the mouse called `name`: its own values, else everyone's.
    pub fn mouse_knobs(&self, name: &str) -> MouseKnobs<'_> {
        MouseKnobs {
            settings: self,
            own: self.mouse(name),
        }
    }
}

impl MouseKnobs<'_> {
    fn own(&self, key: &str) -> Option<Value> {
        self.own.and_then(|m| m.values.get(key)).copied()
    }

    pub fn number(&self, key: &str) -> f64 {
        match self.own(key) {
            Some(Value::Number(v)) => v,
            _ => self.settings.number(key),
        }
    }

    pub fn flag(&self, key: &str) -> bool {
        match self.own(key) {
            Some(Value::Bool(v)) => v,
            _ => self.settings.flag(key),
        }
    }

    pub fn choice(&self, key: &str) -> &'static str {
        match self.own(key) {
            Some(Value::Choice(v)) => v,
            _ => self.settings.choice(key),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Action;

    const FILE: &str = r#"version = 1
[mouse]
speed = 0.5
[[mouse.devices]]
name = "Logitech G Pro"
speed = -0.3
accel_profile = "flat"
cursor = "cat"
buttons = { side = "overview", extra = "click:middle", task = "none" }
"#;

    #[test]
    fn a_mouse_has_its_own_values_over_everyones() {
        let (s, warnings) = Settings::parse(FILE);
        assert!(warnings.is_empty(), "{warnings:?}");
        let own = s.mouse_knobs("logitech g pro");
        assert_eq!(own.number("mouse.speed"), -0.3);
        assert_eq!(own.choice("mouse.accel_profile"), "flat");
        assert_eq!(own.number("mouse.scroll_factor"), 1.0, "not its own");
        let other = s.mouse_knobs("Another");
        assert_eq!(other.number("mouse.speed"), 0.5);
        assert_eq!(other.choice("mouse.accel_profile"), "adaptive");
        let mouse = s.mouse("Logitech G Pro").unwrap();
        assert_eq!(mouse.cursor.as_deref(), Some("cat"));
        assert_eq!(
            mouse.buttons.values().cloned().collect::<Vec<_>>(),
            [
                Press::Bound(Bound::Action(Action::Overview)),
                Press::Click(Some(MouseButton::Middle)),
                Press::Bound(Bound::Unbind),
            ]
        );
    }

    #[test]
    fn middle_pan_is_off_by_default_and_can_be_overridden_per_mouse() {
        assert!(!Settings::default().flag("mouse.middle_pan"));
        let text = "version = 1\n[mouse]\nmiddle_pan = true\n";
        let mut mouse = Mouse::new("Trackball");
        mouse.values.insert("mouse.middle_pan", Value::Bool(false));
        let edited = edit(text, &[mouse]).unwrap();
        let (s, warnings) = Settings::parse(&edited);
        assert!(warnings.is_empty(), "{warnings:?}");
        assert!(!s.mouse_knobs("Trackball").flag("mouse.middle_pan"));
        assert!(s.mouse_knobs("Another").flag("mouse.middle_pan"));

        let restored = edit(&edited, &[]).unwrap();
        let (s, warnings) = Settings::parse(&restored);
        assert!(warnings.is_empty(), "{warnings:?}");
        assert!(s.mouse_knobs("Trackball").flag("mouse.middle_pan"));
    }

    #[test]
    fn what_cannot_be_used_is_told_and_the_rest_stays() {
        let (s, warnings) = Settings::parse(
            r#"version = 1
[[mouse.devices]]
name = "a"
speed = 3
dpi = 800
cursor = 1
buttons = { left = "none", side = "fly", extra = "files" }
[[mouse.devices]]
speed = 1
[[mouse.devices]]
name = "A"
"#,
        );
        assert_eq!(warnings.len(), 7, "{warnings:#?}");
        let mouse = &s.mice[..];
        assert_eq!(mouse.len(), 1);
        assert!(mouse[0].values.is_empty());
        assert_eq!(mouse[0].buttons.len(), 1);
    }

    #[test]
    fn a_name_with_spaces_around_it_is_the_same_mouse() {
        let (s, _) =
            Settings::parse("[[mouse.devices]]\nname = \" USB OPTICAL MOUSE \"\nspeed = 1.0\n");
        assert_eq!(
            s.mouse_knobs("USB Optical Mouse  ").number("mouse.speed"),
            1.0
        );
    }

    #[test]
    fn an_edit_leaves_what_it_does_not_change() {
        let text = r#"version = 1
# mine
[[mouse.devices]]
name = "a" # the grey one
speed = 0.5 # slow
dpi = 800
buttons = { side = "fly", extra = "files" }

# the other
[[mouse.devices]]
name = "b"
cursor = "cat"

[[mouse.devices]]
name = "A"
speed = 1.0
"#;
        let (mut s, _) = Settings::parse(text);
        s.mice[0].values.insert("mouse.speed", Value::Number(-0.5));
        s.mice[0].buttons.remove(&MouseButton::Extra);
        s.mice[1].cursor = None;
        let edited = edit(text, &s.mice).unwrap();
        let expected = text
            .replace("speed = 0.5", "speed = -0.5")
            .replace(", extra = \"files\"", "")
            .replace(
                "\n# the other\n[[mouse.devices]]\nname = \"b\"\ncursor = \"cat\"\n",
                "",
            );
        assert_eq!(edited.replace(" }", "}"), expected.replace(" }", "}"));
        assert_eq!(edit(text, &Settings::parse(text).0.mice).unwrap(), text);
    }

    #[test]
    fn button_words_are_read_and_written() {
        for text in [
            "click:left",
            "click:right",
            "overview",
            "none",
            "spawn:foot",
        ] {
            assert_eq!(Press::parse(text).unwrap().to_string(), text);
        }
        for text in ["click:", "click:wheel", "", "side"] {
            assert_eq!(Press::parse(text), None, "{text}");
        }
        for button in MouseButton::ALL {
            assert_eq!(MouseButton::of_code(button.code()), Some(button));
        }
    }
}
