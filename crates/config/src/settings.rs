//! Settings read from a file: the knobs' values, the lists and tables beside them, and the warnings.

use std::collections::{BTreeMap, BTreeSet};

use subline_i18n::tr;

use crate::*;

impl Settings {
    /// The accent colour: the named one picked, or the custom one.
    pub fn accent(&self) -> [u8; 3] {
        match self.choice("appearance.accent") {
            "custom" => self.color("appearance.accent_color"),
            name => ACCENTS
                .iter()
                .find(|(n, _)| *n == name)
                .map_or(ACCENTS[0].1, |(_, c)| *c),
        }
    }

    /// The named accent closest to the accent, for what knows only the named ones.
    pub fn accent_name(&self) -> &'static str {
        let accent = self.accent();
        let distance = |c: &[u8; 3]| {
            (0..3)
                .map(|i| (c[i] as i32 - accent[i] as i32).pow(2))
                .sum::<i32>()
        };
        ACCENTS
            .iter()
            .min_by_key(|(_, c)| distance(c))
            .map_or("blue", |(n, _)| n)
    }

    pub fn focus_border_color(&self) -> [u8; 3] {
        match self.choice("focus.border_color") {
            "custom" => self.color("focus.border_custom"),
            _ => self.accent(),
        }
    }
}

/// `"#rrggbb"` (the `#` optional).
pub(crate) fn parse_color(text: &str) -> Option<[u8; 3]> {
    let hex = text.trim().strip_prefix('#').unwrap_or(text.trim());
    if hex.len() != 6 || !hex.is_ascii() {
        return None;
    }
    let byte = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).ok();
    Some([byte(0)?, byte(2)?, byte(4)?])
}

pub fn color_text([r, g, b]: [u8; 3]) -> String {
    format!("#{r:02x}{g:02x}{b:02x}")
}

#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    values: BTreeMap<&'static str, Value>,
    /// Knobs the file gives a usable value, or the shell set.
    given: BTreeSet<&'static str>,
    /// `[keys.bind]`: key combination → action, in file order.
    pub bindings: Vec<(String, String)>,
    /// The names of each grid's cells, by grid counted from 0: `[grid] names` for grid 1,
    /// `names_2` … `names_9` for the others; empty for none.
    names: BTreeMap<usize, Vec<String>>,
    /// `[grid] size_1` … `size_9` = `"칸x줄"`: a grid's own (rows, columns);
    /// the others have `count` and `columns`.
    pub grid_sizes: BTreeMap<usize, (usize, usize)>,
    /// `[dock] pinned`: desktop file ids or app_ids, in dock order.
    pub dock_pinned: Vec<String>,
    /// `[home] hidden`: desktop file ids home's grid and search leave out.
    pub home_hidden: Vec<String>,
    /// `[background] image`: a picture file's path; empty for the plain colour.
    pub background_image: String,
    /// `[touch] output`: the display an external (USB) touchscreen lies on, by connector
    /// ("DP-1") or a piece of its EDID ("make|model|serial"); empty for the first monitor.
    pub touch_output: String,
    /// `[shaders] chain`: the screen shaders, first applied first.
    pub shader_chain: Vec<String>,
    /// `[shaders] marks`: app ID globs; a tile's mark is the first one its app matches, from 1.
    pub shader_marks: Vec<String>,
    /// `[shaders.values."<name>"]`: knobs turned, by shader.
    pub shader_values: BTreeMap<String, Vec<(String, f64)>>,
    /// `[shaders.presets.<name>]`: lists with their values written in at once, by the settings
    /// app or control center's shader tile.
    pub shader_presets: BTreeMap<String, shaders::Preset>,
    /// `[look.<name>]`: what is turned in look `<name>`, by name, as written: the look's own
    /// numbers (the look knows which it has and how far each goes) and the knobs each look has a
    /// value of its own of (`PER_LOOK`).
    pub look_tunes: BTreeMap<String, Vec<(String, Turned)>>,
    /// The tiles shown, in order (names from `CONTROL_CENTER_TILES`), from `[control_center]
    /// hidden` and `order`; None for all of them but `CONTROL_CENTER_TILES_OFF`.
    pub control_center_tiles: Option<Vec<String>>,
    /// `[pip] rules`: windows that are picture in picture besides the browsers' own.
    pub pip_rules: Vec<pip::Rule>,
    /// `[home] commands`, as written.
    pub commands: Vec<commands::Command>,
    /// `[[home.categories]]`, as written.
    pub home_categories: Vec<categories::Category>,
    /// The power saver is on: the knobs it covers read as it has them. Not in the file.
    saving: bool,
}

/// What the power saver does to a knob while its own knob says so.
pub(crate) const SAVER: [(&str, &str, Value); 3] = [
    ("top_bar.monitor", "power.saver_monitor", Value::Bool(false)),
    (
        "appearance.motion",
        "power.saver_motion",
        Value::Choice("reduced"),
    ),
    ("haptics.enabled", "power.saver_haptics", Value::Bool(false)),
];

/// Control center's tiles by their names in `[control_center]`, in their order where `order`
/// does not put them.
pub const CONTROL_CENTER_TILES: [&str; 29] = [
    "wifi",
    "bluetooth",
    "airplane",
    "rotation_lock",
    "keyboard",
    "do_not_disturb",
    "power_saver",
    "dark_style",
    "night_light",
    "white_point",
    "screen_shader",
    "microphone",
    "recording",
    "lock",
    "input_pad",
    "lock_hold",
    "keep_awake",
    "color_picker",
    "torch",
    "hotspot",
    "haptics",
    "resource_monitor",
    "power_mode",
    "grayscale",
    "invert_colors",
    "vpn",
    "charge_limit",
    "reduce_motion",
    "focus_dim",
];

/// The tiles hidden when `[control_center] hidden` is not given.
pub const CONTROL_CENTER_TILES_OFF: [&str; 2] = ["lock", "input_pad"];

/// The tiles shown when `[control_center]` says nothing, in their order.
pub fn control_center_tiles_default() -> impl Iterator<Item = &'static str> {
    CONTROL_CENTER_TILES
        .into_iter()
        .filter(|t| !CONTROL_CENTER_TILES_OFF.contains(t))
}

/// Every tile is shown but those hidden, those in `order` first and the rest in their own order,
/// so a tile subline gains shows up. The old `tiles` named those shown and hid the rest.
fn control_center_shown(
    listed: Option<Vec<String>>,
    order: Vec<String>,
    hidden: Option<Vec<String>>,
) -> Option<Vec<String>> {
    if let Some(listed) = listed.filter(|_| hidden.is_none() && order.is_empty()) {
        return Some(listed);
    }
    if hidden.is_none() && order.is_empty() {
        return None;
    }
    let hidden: Vec<String> = hidden.unwrap_or_else(|| {
        CONTROL_CENTER_TILES_OFF
            .iter()
            .map(|t| t.to_string())
            .collect()
    });
    let rest = CONTROL_CENTER_TILES.iter().map(|t| t.to_string());
    let mut shown: Vec<String> = Vec::new();
    for tile in order.into_iter().chain(rest) {
        if !hidden.contains(&tile) && !shown.contains(&tile) {
            shown.push(tile);
        }
    }
    Some(shown)
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            values: KNOBS.iter().map(|k| (k.key, k.default)).collect(),
            given: BTreeSet::new(),
            bindings: Vec::new(),
            names: BTreeMap::new(),
            grid_sizes: BTreeMap::new(),
            dock_pinned: Vec::new(),
            home_hidden: Vec::new(),
            background_image: String::new(),
            touch_output: String::new(),
            shader_chain: Vec::new(),
            shader_marks: Vec::new(),
            shader_values: BTreeMap::new(),
            shader_presets: BTreeMap::new(),
            look_tunes: BTreeMap::new(),
            control_center_tiles: None,
            pip_rules: Vec::new(),
            commands: Vec::new(),
            home_categories: Vec::new(),
            saving: false,
        }
    }
}

impl Settings {
    /// Reads a settings file; anything it cannot use is left at its default and reported.
    pub fn parse(text: &str) -> (Self, Vec<String>) {
        let mut settings = Self::default();
        let mut warnings = Vec::new();
        let (mut tiles_listed, mut tiles_order, mut tiles_hidden) = (None, Vec::new(), None);
        let table: toml::Table = match text.parse() {
            Ok(table) => table,
            Err(err) => {
                return (
                    settings,
                    vec![tr!("warning-unreadable", error = err.to_string())],
                );
            }
        };
        for (section, entries) in &table {
            if section == "version" {
                match entries.as_integer() {
                    Some(v) if v > VERSION => {
                        warnings.push(tr!("warning-newer-version", version = v, known = VERSION))
                    }
                    Some(_) => {}
                    None => warnings.push(tr!("warning-version-not-integer")),
                }
                continue;
            }
            let Some(entries) = entries.as_table() else {
                warnings.push(tr!("config-section-not-table", section = section.as_str()));
                continue;
            };
            for (name, value) in entries {
                let key = format!("{section}.{name}");
                if key == "shaders.chain" {
                    settings.shader_chain = shaders::read_chain(value, &key, &mut warnings);
                    continue;
                }
                if key == "shaders.marks" {
                    settings.shader_marks = shaders::read_chain(value, &key, &mut warnings);
                    continue;
                }
                if key == "shaders.values" {
                    settings.shader_values = shaders::read_values(value, &key, &mut warnings);
                    continue;
                }
                if key == "shaders.presets" {
                    settings.shader_presets = shaders::read_presets(value, &key, &mut warnings);
                    continue;
                }
                if section == "look" {
                    match value.as_table() {
                        Some(tunes) => {
                            let mut turned = Vec::new();
                            for (tune, value) in tunes {
                                match (
                                    value.as_float().or(value.as_integer().map(|i| i as f64)),
                                    value.as_str(),
                                ) {
                                    (Some(v), _) => turned.push((tune.clone(), Turned::Number(v))),
                                    (_, Some(w)) => turned
                                        .push((tune.clone(), Turned::Word(w.trim().to_owned()))),
                                    _ => warnings.push(tr!(
                                        "warning-bad-value",
                                        key = format!("{key}.{tune}"),
                                        reason = tr!("value-not-number")
                                    )),
                                }
                            }
                            settings.look_tunes.insert(name.clone(), turned);
                        }
                        None => {
                            warnings.push(tr!("config-section-not-table", section = key.as_str()))
                        }
                    }
                    continue;
                }
                if key == "keys.bind" {
                    match value.as_table() {
                        Some(binds) => {
                            for (combo, action) in binds {
                                match action.as_str() {
                                    Some(action) => {
                                        settings.bindings.push((combo.clone(), action.to_owned()))
                                    }
                                    None => warnings.push(tr!(
                                        "warning-binding-not-string",
                                        combo = combo.as_str()
                                    )),
                                }
                            }
                        }
                        None => {
                            warnings.push(tr!("config-section-not-table", section = "keys.bind"))
                        }
                    }
                    continue;
                }
                if key == "grid.names" {
                    match value.as_array() {
                        Some(names) => {
                            _ = settings.names.insert(
                                0,
                                names
                                    .iter()
                                    .map(|n| n.as_str().unwrap_or("").trim().to_owned())
                                    .collect(),
                            )
                        }
                        None => warnings.push(tr!("warning-not-string-list", key = "grid.names")),
                    }
                    continue;
                }
                if let Some(n) = key
                    .strip_prefix("grid.names_")
                    .and_then(|n| n.parse::<usize>().ok())
                    .filter(|n| (2..=9).contains(n))
                {
                    match value.as_array() {
                        Some(names) => {
                            settings.names.insert(
                                n - 1,
                                names
                                    .iter()
                                    .map(|n| n.as_str().unwrap_or("").trim().to_owned())
                                    .collect(),
                            );
                        }
                        None => warnings.push(tr!("warning-not-string-list", key = key.as_str())),
                    }
                    continue;
                }
                if let Some(n) = key
                    .strip_prefix("grid.size_")
                    .and_then(|n| n.parse::<usize>().ok())
                    .filter(|n| (1..=9).contains(n))
                {
                    match value.as_str().and_then(parse_grid_size) {
                        Some((rows, columns)) => {
                            let odd = |n: usize| n | 1;
                            if (odd(rows), odd(columns)) != (rows, columns) {
                                warnings.push(tr!(
                                    "warning-grid-size-odd",
                                    key = key.as_str(),
                                    size = grid_size_text((odd(rows), odd(columns)))
                                ));
                            }
                            settings.grid_sizes.insert(n, (odd(rows), odd(columns)));
                        }
                        None => warnings.push(tr!("warning-grid-size-form", key = key.as_str())),
                    }
                    continue;
                }
                if key == "dock.pinned" {
                    match value.as_array() {
                        Some(apps) => {
                            for app in apps {
                                match app.as_str().map(str::trim) {
                                    Some(id)
                                        if !id.is_empty()
                                            && !settings.dock_pinned.iter().any(|p| p == id) =>
                                    {
                                        settings.dock_pinned.push(id.to_owned())
                                    }
                                    Some(_) => {}
                                    None => warnings.push(tr!("warning-pinned-app-not-string")),
                                }
                            }
                        }
                        None => warnings.push(tr!("warning-not-string-list", key = "dock.pinned")),
                    }
                    continue;
                }
                if key == "home.hidden" {
                    match value.as_array() {
                        Some(apps) => {
                            for app in apps {
                                match app.as_str().map(str::trim) {
                                    Some(id)
                                        if !id.is_empty()
                                            && !settings.home_hidden.iter().any(|h| h == id) =>
                                    {
                                        settings.home_hidden.push(id.to_owned())
                                    }
                                    Some(_) => {}
                                    None => warnings
                                        .push(tr!("warning-not-string-list", key = "home.hidden")),
                                }
                            }
                        }
                        None => warnings.push(tr!("warning-not-string-list", key = "home.hidden")),
                    }
                    continue;
                }
                if let Some(which) = key
                    .strip_prefix("control_center.")
                    .filter(|k| ["tiles", "order", "hidden"].contains(k))
                {
                    let named = match value.as_array() {
                        Some(names) => {
                            let mut tiles: Vec<String> = Vec::new();
                            for name in names {
                                match name.as_str().map(str::trim) {
                                    Some(n) if CONTROL_CENTER_TILES.contains(&n) => {
                                        if !tiles.iter().any(|t| t == n) {
                                            tiles.push(n.to_owned());
                                        }
                                    }
                                    Some(n) => warnings.push(tr!("warning-unknown-tile", name = n)),
                                    None => warnings
                                        .push(tr!("warning-not-string-list", key = key.as_str())),
                                }
                            }
                            tiles
                        }
                        None => {
                            warnings.push(tr!("warning-not-string-list", key = key.as_str()));
                            continue;
                        }
                    };
                    match which {
                        "tiles" => tiles_listed = Some(named),
                        "order" => tiles_order = named,
                        _ => tiles_hidden = Some(named),
                    }
                    continue;
                }
                if key == "pip.rules" {
                    settings.pip_rules = pip::read(value, &mut warnings);
                    continue;
                }
                if key == "home.commands" {
                    settings.commands = commands::read(value, &mut warnings);
                    continue;
                }
                if key == "home.categories" {
                    settings.home_categories = categories::read(value, &mut warnings);
                    continue;
                }
                if key == "touch.output" {
                    match value.as_str() {
                        Some(output) => settings.touch_output = output.trim().to_owned(),
                        None => warnings.push(tr!("warning-not-string", key = "touch.output")),
                    }
                    continue;
                }
                if key == "background.image" {
                    match value.as_str() {
                        Some(path) => settings.background_image = path.trim().to_owned(),
                        None => warnings.push(tr!("warning-not-path", key = "background.image")),
                    }
                    continue;
                }
                settings.read_knob(key, value, &mut warnings);
            }
        }
        let look = settings.text("appearance.look");
        for (key, tune) in PER_LOOK {
            let Some(turned) = settings.look_tune(look, tune) else {
                continue;
            };
            let value = match turned {
                Turned::Number(n) => toml::Value::Float(*n),
                Turned::Word(w) => toml::Value::String(w.clone()),
            };
            let knob = Knob::get(key).expect("PER_LOOK names knobs");
            match read(knob, &value) {
                Ok(v) => {
                    settings.values.insert(knob.key, v);
                    settings.given.insert(knob.key);
                }
                Err(why) => warnings.push(tr!(
                    "warning-bad-value",
                    key = format!("look.{look}.{tune}"),
                    reason = why
                )),
            }
        }
        for key in ["grid.rows", "grid.columns"] {
            let n = settings.number(key).round();
            if n % 2.0 == 0.0 {
                warnings.push(tr!(
                    "warning-grid-count-odd",
                    key = key,
                    given = n,
                    read = n + 1.0
                ));
                settings.values.insert(key, Value::Number(n + 1.0));
            }
        }
        settings.control_center_tiles =
            control_center_shown(tiles_listed, tiles_order, tiles_hidden);
        (settings, warnings)
    }

    /// A knob's value, or a table of knobs under `key` (`[gestures] three.left = ...`).
    fn read_knob(&mut self, key: String, value: &toml::Value, warnings: &mut Vec<String>) {
        // Before `appearance.motion`: true is reduced, unless the file says otherwise.
        if key == "appearance.reduce_motion" {
            match value.as_bool() {
                Some(true) if !self.given.contains("appearance.motion") => {
                    self.values
                        .insert("appearance.motion", Value::Choice("reduced"));
                    self.given.insert("appearance.motion");
                }
                Some(_) => {}
                None => warnings.push(tr!(
                    "warning-bad-value",
                    key = key.as_str(),
                    reason = tr!("value-not-bool")
                )),
            }
            return;
        }
        let Some(knob) = KNOBS.iter().find(|k| k.key == key) else {
            let prefix = format!("{key}.");
            match value.as_table() {
                Some(table) if KNOBS.iter().any(|k| k.key.starts_with(&prefix)) => {
                    for (name, value) in table {
                        self.read_knob(format!("{prefix}{name}"), value, warnings);
                    }
                }
                _ => warnings.push(tr!("config-unknown", key = key.as_str())),
            }
            return;
        };
        match read(knob, value) {
            Ok(v) => {
                self.values.insert(knob.key, v);
                self.given.insert(knob.key);
            }
            Err(why) => warnings.push(tr!("warning-bad-value", key = key.as_str(), reason = why)),
        }
    }

    /// The names of grid `grid`'s cells (counted from 0) in order.
    pub fn cell_names(&self, grid: usize) -> &[String] {
        self.names.get(&grid).map_or(&[], Vec::as_slice)
    }

    /// Grid `grid`'s (counted from 0) rows and columns: its own size, else
    /// `grid.rows` by `grid.columns`.
    pub fn grid_size(&self, grid: usize) -> (usize, usize) {
        self.grid_sizes
            .get(&(grid + 1))
            .copied()
            .unwrap_or_else(|| self.default_grid_size())
    }

    pub fn default_grid_size(&self) -> (usize, usize) {
        (
            self.number("grid.rows").round() as usize,
            self.number("grid.columns").round() as usize,
        )
    }

    pub fn number(&self, key: &str) -> f64 {
        match self.values.get(key) {
            Some(Value::Number(v)) => *v,
            _ => panic!("no number setting {key}"),
        }
    }

    pub fn flag(&self, key: &str) -> bool {
        match self.saved(key).or_else(|| self.values.get(key)) {
            Some(Value::Bool(v)) => *v,
            _ => panic!("no flag setting {key}"),
        }
    }

    pub fn saving(&self) -> bool {
        self.saving
    }

    pub fn set_saving(&mut self, on: bool) {
        self.saving = on;
    }

    /// The power saver's value for `key`, while it is on and covers it.
    fn saved(&self, key: &str) -> Option<&Value> {
        if !self.saving {
            return None;
        }
        let (_, own, value) = SAVER.iter().find(|(k, ..)| *k == key)?;
        matches!(self.values.get(own), Some(Value::Bool(true))).then_some(value)
    }

    /// The power saver's choice goes only further than the one set (its list is in order of how
    /// far): saving, motion is at least reduced, and off stays off.
    pub fn choice(&self, key: &str) -> &'static str {
        let set = match self.values.get(key) {
            Some(Value::Choice(v)) => *v,
            _ => panic!("no choice setting {key}"),
        };
        match (self.saved(key), Knob::get(key).map(|k| &k.kind)) {
            (Some(Value::Choice(saved)), Some(Kind::Choice(list)))
                if list.iter().position(|c| c == saved) > list.iter().position(|c| *c == set) =>
            {
                saved
            }
            _ => set,
        }
    }

    /// The language chosen over the session's, `None` to follow the session.
    pub fn language(&self) -> Option<subline_i18n::Lang> {
        subline_i18n::Lang::parse(self.choice("appearance.language"))
    }

    pub fn color(&self, key: &str) -> [u8; 3] {
        match self.values.get(key) {
            Some(Value::Color(v)) => *v,
            _ => panic!("no color setting {key}"),
        }
    }

    /// The screen shaders in order: `[shaders] chain`.
    pub fn screen_shaders(&self) -> Vec<String> {
        self.shader_chain.clone()
    }

    /// Which of `[shaders] marks` app `app_id` matches first, from 1; 0 for none.
    pub fn shader_mark(&self, app_id: &str) -> usize {
        self.shader_marks
            .iter()
            .position(|g| crate::pip::glob(g, app_id))
            .map_or(0, |i| i + 1)
    }

    /// The knobs turned in shader `name`.
    pub fn shader_values(&self, name: &str) -> &[(String, f64)] {
        self.shader_values.get(name).map_or(&[], Vec::as_slice)
    }

    /// What is turned in look `look`.
    pub(crate) fn look_tunes(&self, look: &str) -> &[(String, Turned)] {
        self.look_tunes.get(look).map_or(&[], Vec::as_slice)
    }

    /// The numbers turned in look `look`, by name.
    pub fn look_numbers(&self, look: &str) -> Vec<(String, f64)> {
        self.look_tunes(look)
            .iter()
            .filter_map(|(n, t)| match t {
                Turned::Number(v) => Some((n.clone(), *v)),
                Turned::Word(_) => None,
            })
            .collect()
    }

    /// Tune `tune` of look `look`, if turned.
    pub(crate) fn look_tune(&self, look: &str, tune: &str) -> Option<&Turned> {
        self.look_tunes(look)
            .iter()
            .rev()
            .find(|(n, _)| n == tune)
            .map(|(_, v)| v)
    }

    /// Number `tune` of look `look`, if turned.
    pub fn look_number(&self, look: &str, tune: &str) -> Option<f64> {
        match self.look_tune(look, tune)? {
            Turned::Number(v) => Some(*v),
            Turned::Word(_) => None,
        }
    }

    pub fn text(&self, key: &str) -> &'static str {
        match self.values.get(key) {
            Some(Value::Text(v)) => v,
            _ => panic!("no text setting {key}"),
        }
    }
}

pub(crate) fn read(knob: &Knob, value: &toml::Value) -> Result<Value, String> {
    match knob.kind {
        Kind::Number { min, max } => {
            let v = value
                .as_float()
                .or_else(|| value.as_integer().map(|i| i as f64))
                .ok_or_else(|| tr!("value-not-number"))?;
            if (min..=max).contains(&v) {
                Ok(Value::Number(v))
            } else {
                Err(tr!("value-out-of-range", value = v, min = min, max = max))
            }
        }
        Kind::Bool => value
            .as_bool()
            .map(Value::Bool)
            .ok_or_else(|| tr!("value-not-bool")),
        Kind::Choice(choices) => {
            let v = value.as_str().ok_or_else(|| tr!("value-not-string"))?;
            choices
                .iter()
                .find(|c| **c == v)
                .map(|c| Value::Choice(c))
                .ok_or_else(|| {
                    tr!(
                        "value-not-a-choice",
                        value = v,
                        choices = choices.join(", ")
                    )
                })
        }
        Kind::Color => {
            let v = value
                .as_str()
                .ok_or_else(|| tr!("value-not-color-string"))?;
            parse_color(v)
                .map(Value::Color)
                .ok_or_else(|| tr!("value-not-color", value = v))
        }
        Kind::Text => value
            .as_str()
            .map(|v| Value::Text(intern(v.trim())))
            .ok_or_else(|| tr!("value-not-string")),
    }
}

impl Settings {
    /// The value of a knob, whatever its kind.
    pub fn value(&self, key: &str) -> Option<Value> {
        self.values.get(key).copied()
    }

    /// Sets a knob as a change from the shell would; an unknown key or a value of the wrong
    /// kind is ignored.
    pub fn set(&mut self, key: &str, value: Value) {
        if let Some(knob) = Knob::get(key)
            && std::mem::discriminant(&knob.default) == std::mem::discriminant(&value)
        {
            self.values.insert(knob.key, value);
            self.given.insert(knob.key);
        }
    }

    /// Whether the knob has a value of its own rather than its default; some defaults are
    /// worked out from the machine (`display.scale` from the panel's density).
    pub fn is_set(&self, key: &str) -> bool {
        self.given.contains(key)
    }
}
