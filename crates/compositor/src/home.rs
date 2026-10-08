//! Home (10장): where new work starts. A widget slot (clock and date) over a grid of the installed
//! apps (.desktop entries); one finger scrolls it, a tap launches.

use std::{
    collections::HashMap,
    fs,
    path::Path,
    process::Command,
    time::Instant,
};

use smithay::{
    backend::renderer::{ImportAll, ImportMem, Renderer},
    utils::{Logical, Point, Rectangle},
};
use subline_gesture::{projected, rubber_band};

use crate::{
    icons::data_dirs,
    motion::{Motion, SETTLED_PX},
    render::ShellElement,
    state::Subline,
    strip::STRIP_H,
    text::Label,
};

const CELL: (i32, i32) = (108, 116);
const ICON: i32 = 60;
const LABEL_FONT: f32 = 13.0;
const TILE_FONT: f32 = 28.0;
const CLOCK_FONT: f32 = 52.0;
const DATE_FONT: f32 = 17.0;
const WIDGET_H: i32 = 168;
/// The search box under the clock and date.
const SEARCH: (i32, i32) = (480, 44);
const SEARCH_TOP: i32 = 106;
const SEARCH_FONT: f32 = 16.0;
const SEARCH_BG: [u8; 4] = [44, 47, 53, 255];
const PAD: i32 = 16;
/// Room kept above the bottom edge and its handle.
const BOTTOM: i32 = 40;
/// How far home sits below its place while it fades in, rising as it comes (원칙 2).
const RISE: f64 = 40.0;
const WHITE: [u8; 4] = [235, 235, 235, 255];
const DIM: [u8; 4] = [180, 180, 180, 255];

pub struct App {
    pub name: String,
    /// Lowercased name, generic name and keywords, for search.
    terms: String,
    pub icon: Option<String>,
    exec: String,
    terminal: bool,
}

#[derive(Default)]
pub struct Home {
    apps: Option<Vec<App>>,
    /// Settled scroll offset (logical px, 0 or less) and the motion around it.
    scroll: f64,
    motion: Motion,
    labels: HashMap<(String, u32), Option<Label>>,
    /// Stand-in tiles for apps without an icon, by app.
    tiles: HashMap<usize, Option<Label>>,
    launch: Option<Launch>,
    search_bg: Option<Label>,
    card: Option<smithay::backend::renderer::element::solid::SolidColorBuffer>,
}

/// An app on its way: a card grown from its icon holds the window's place until the window
/// draws, then fades to show it (or to show home again if none comes).
struct Launch {
    icon: Option<String>,
    name: String,
    from: Rectangle<i32, Logical>,
    start: Instant,
    end: Option<Instant>,
}

/// The card's spring, a touch quicker than the shell's [잠정].
const CARD_OMEGA: f64 = 18.0;
const CARD: [f32; 4] = [0.15, 0.16, 0.18, 1.0];
const CARD_ICON: i32 = 96;

fn spring(since: Instant, now: Instant) -> f64 {
    let t = now.saturating_duration_since(since).as_secs_f64();
    1.0 - (1.0 + CARD_OMEGA * t) * (-CARD_OMEGA * t).exp()
}

impl Home {
    pub fn is_moving(&self) -> bool {
        self.motion.is_moving() || self.launch.is_some()
    }

    pub fn tick(&mut self, now: Instant) -> bool {
        if let Some(launch) = &mut self.launch {
            if launch.end.is_none() && now.duration_since(launch.start) > crate::handlers::LAUNCH_WAIT {
                launch.end = Some(now);
            }
            if launch.end.is_some_and(|end| spring(end, now) > 0.995) {
                self.launch = None;
            }
        }
        self.motion.tick(now, SETTLED_PX)
    }

    /// The launched app's window has drawn: the card makes way.
    pub fn arrived(&mut self) {
        if let Some(launch) = &mut self.launch {
            launch.end.get_or_insert(Instant::now());
        }
    }

    fn apps(&mut self) -> &[App] {
        self.apps.get_or_insert_with(load_apps)
    }

    /// The apps matching `query` (every one when it is empty): names that start with it first,
    /// then names with it inside, then generic names and keywords, each by name.
    fn shown(&mut self, query: &str) -> Vec<usize> {
        let query = query.trim().to_lowercase();
        let mut found: Vec<(u8, usize)> = self
            .apps()
            .iter()
            .enumerate()
            .filter_map(|(i, a)| {
                let name = a.name.to_lowercase();
                let rank = if query.is_empty() || name.split_whitespace().any(|w| w.starts_with(&query)) {
                    0
                } else if name.contains(&query) {
                    1
                } else if a.terms.contains(&query) {
                    2
                } else {
                    return None;
                };
                Some((rank, i))
            })
            .collect();
        found.sort();
        found.into_iter().map(|(_, i)| i).collect()
    }
}

struct Cell {
    icon: Rectangle<i32, Logical>,
    label: Point<i32, Logical>,
    app: usize,
}

impl Subline {
    /// The grid, scrolled to `offset`: each app's icon and the top center of its label, plus the
    /// grid's visible area and the range the scroll may take.
    fn home_cells(&mut self, offset: f64) -> Option<(Vec<Cell>, Rectangle<i32, Logical>, f64)> {
        let view = self.space.outputs().next().and_then(|o| self.space.output_geometry(o))?;
        let shown = self.home.shown(&self.home_query());
        let count = shown.len() as i32;
        let columns = ((view.size.w - 2 * PAD) / CELL.0).max(3);
        let left = view.loc.x + (view.size.w - columns * CELL.0) / 2;
        let top = view.loc.y + STRIP_H + PAD + WIDGET_H;
        // Above the keyboard while searching.
        let bottom = self.osk_rect().map_or(view.loc.y + view.size.h - BOTTOM, |(_, r)| r.loc.y.min(view.loc.y + view.size.h - BOTTOM));
        let area = Rectangle::new((view.loc.x, top).into(), (view.size.w, bottom - top).into());
        let rows = (count + columns - 1) / columns;
        let min = (area.size.h - rows * CELL.1).min(0) as f64;
        let cells = (0..count)
            .map(|i| {
                let (col, row) = (i % columns, i / columns);
                let x = left + col * CELL.0 + (CELL.0 - ICON) / 2;
                let y = top + row * CELL.1 + offset.round() as i32 + 8;
                Cell {
                    icon: Rectangle::new((x, y).into(), (ICON, ICON).into()),
                    label: (x + ICON / 2, y + ICON + 6).into(),
                    app: shown[i as usize],
                }
            })
            .collect();
        Some((cells, area, min))
    }

    /// What is typed in home's search, the syllable being composed included.
    fn home_query(&self) -> String {
        match (&self.field, self.greeter.is_none()) {
            (Some(field), true) => format!("{}{}", field.text, field.preedit),
            _ => String::new(),
        }
    }

    fn search_box(&self) -> Option<Rectangle<i32, Logical>> {
        let view = self.space.outputs().next().and_then(|o| self.space.output_geometry(o))?;
        let w = SEARCH.0.min(view.size.w - 2 * PAD);
        Some(Rectangle::new((view.loc.x + (view.size.w - w) / 2, view.loc.y + STRIP_H + PAD + SEARCH_TOP).into(), (w, SEARCH.1).into()))
    }

    /// A tap on home that is not on an app: into the search box, or out of the search.
    /// Returns whether the tap was the search's.
    pub fn home_search_tap(&mut self, pos: Point<f64, Logical>) -> bool {
        if self.search_box().is_some_and(|r| r.to_f64().contains(pos)) {
            if self.field.is_none() {
                self.field = Some(crate::field::Field::new(false));
                self.home.scroll = 0.0;
            }
            self.osk_wake();
            return true;
        }
        if self.field.is_some() {
            self.home_search_end();
            return true;
        }
        false
    }

    /// Search over: the box empties and the keyboard goes.
    pub fn home_search_end(&mut self) {
        if self.greeter.is_some() || self.field.is_none() {
            return;
        }
        self.compose_flush();
        self.field = None;
        self.home.scroll = 0.0;
        self.osk_wake();
    }

    /// Enter in the search launches the first app found.
    pub fn home_check_submit(&mut self) {
        if !self.field.as_ref().is_some_and(|f| f.submitted) || self.greeter.is_some() {
            return;
        }
        if let Some(field) = &mut self.field {
            field.submitted = false;
        }
        let query = self.home_query();
        if let Some(&first) = self.home.shown(&query).first() {
            self.home_launch(first);
            self.home_search_end();
        }
    }

    fn home_offset(&self, now: Instant) -> f64 {
        self.home.scroll + self.home.motion.value(now)
    }

    /// Where a finger on home lands: the app under it, if any.
    pub fn home_app_at(&mut self, pos: Point<f64, Logical>) -> Option<usize> {
        let offset = self.home_offset(Instant::now());
        let (cells, area, _) = self.home_cells(offset)?;
        if !area.to_f64().contains(pos) {
            return None;
        }
        cells.into_iter().find(|c| {
            let hit = Rectangle::new(c.icon.loc - Point::from(((CELL.0 - ICON) / 2, 8)), CELL.into());
            hit.to_f64().contains(pos)
        }).map(|c| c.app)
    }

    pub fn home_drag_begin(&mut self) -> f64 {
        let now = Instant::now();
        let base = self.home.motion.value(now);
        self.home.motion = Motion::Drag { offset: base };
        base
    }

    /// The grid follows the finger, giving way past either end.
    pub fn home_drag(&mut self, base: f64, along: f64) {
        let Some((_, area, min)) = self.home_cells(0.0) else { return };
        let raw = self.home.scroll + base + along;
        let limit = area.size.h as f64 * 0.1;
        let shown = if raw > 0.0 {
            rubber_band(raw, limit)
        } else if raw < min {
            min - rubber_band(min - raw, limit)
        } else {
            raw
        };
        self.home.motion = Motion::Drag { offset: shown - self.home.scroll };
        self.request_redraw();
    }

    /// Let go, it glides on with the finger's speed and settles within the grid.
    pub fn home_drag_end(&mut self, velocity: f64) {
        let Some((_, _, min)) = self.home_cells(0.0) else { return };
        let now = Instant::now();
        let config = &self.recognizer.config;
        let (decel, omega) = (config.projection_decel_s, config.spring_omega);
        let current = self.home_offset(now);
        let target = projected(current, velocity, decel).clamp(min, 0.0);
        self.home.motion = Motion::Drag { offset: current - target };
        self.home.scroll = target;
        let inside = (min..=0.0).contains(&current);
        self.home.motion.release(if inside { velocity } else { 0.0 }, now, omega);
        self.request_redraw();
    }

    pub fn home_launch(&mut self, index: usize) {
        let offset = self.home_offset(Instant::now());
        let from = self.home_cells(offset).and_then(|(cells, _, _)| cells.into_iter().find(|c| c.app == index)).map(|c| c.icon);
        let Some(app) = self.home.apps().get(index) else { return };
        if let Some(from) = from {
            self.home.launch = Some(Launch { icon: app.icon.clone(), name: app.name.clone(), from, start: Instant::now(), end: None });
        }
        let Some(app) = self.home.apps().get(index) else { return };
        let command = if app.terminal { format!("x-terminal-emulator -e {}", app.exec) } else { app.exec.clone() };
        tracing::info!(name = app.name, command, "launch");
        match Command::new("sh").arg("-c").arg(&command).spawn() {
            // Reaped on its own thread so it does not linger as a zombie.
            Ok(mut child) => drop(std::thread::spawn(move || child.wait())),
            Err(err) => tracing::warn!(%err, command, "launch failed"),
        }
        // Home stays until the app's window has something to show (handlers' commit).
        self.launched = Some(Instant::now());
    }

    pub fn home_elements<R>(&mut self, renderer: &mut R, scale: f64) -> Vec<ShellElement<R>>
    where
        R: Renderer + ImportAll + ImportMem,
        R::TextureId: Clone + Send + 'static,
    {
        let now = Instant::now();
        let alpha = 1.0 - self.camera.presence(now);
        let Some(view) = self.space.outputs().next().and_then(|o| self.space.output_geometry(o)) else { return Vec::new() };
        if alpha <= 0.01 {
            return Vec::new();
        }
        let rise = ((1.0 - alpha) * RISE).round() as i32;
        let offset = self.home_offset(now);
        let Some((cells, area, _)) = self.home_cells(offset) else { return Vec::new() };
        let alpha = alpha as f32;
        let mut elements = Vec::new();

        let mut texts: Vec<(String, f32, [u8; 4], Point<i32, Logical>)> = Vec::new();
        let center_x = view.loc.x + view.size.w / 2;
        let widget_top = view.loc.y + STRIP_H + PAD + rise;
        texts.push((crate::strip::clock(), CLOCK_FONT, WHITE, (center_x, widget_top).into()));
        texts.push((date(), DATE_FONT, DIM, (center_x, widget_top + 70).into()));
        let query = self.home_query();
        let mut search = Vec::new();
        if let Some(mut field) = self.search_box() {
            field.loc.y += rise;
            let (text, color) = match (&self.field, query.is_empty()) {
                (Some(_), false) => (format!("{query}|"), WHITE),
                (Some(_), true) => ("|".to_owned(), WHITE),
                (None, _) => ("앱 검색".to_owned(), DIM),
            };
            texts.push((text, SEARCH_FONT, color, Point::from((center_x, field.loc.y + (field.size.h - SEARCH_FONT as i32 * 5 / 4) / 2))));
            crate::text::rounded(&mut self.home.search_bg, field.size, field.size.h / 2, SEARCH_BG, scale);
            search.extend(self.home.search_bg.as_ref().and_then(|b| b.element(renderer, field.loc, scale, alpha)).map(ShellElement::Memory));
        }
        if cells.is_empty() && !query.is_empty() {
            texts.push(("찾는 앱이 없습니다".to_owned(), LABEL_FONT + 2.0, DIM, (center_x, area.loc.y + 24 + rise).into()));
        }

        let px = (ICON as f64 * scale).round() as u32;
        let mut tiles = Vec::new();
        let names: Vec<(String, Option<String>)> = self.home.apps().iter().map(|a| (a.name.clone(), a.icon.clone())).collect();
        for cell in &cells {
            let mut icon = cell.icon;
            icon.loc.y += rise;
            if icon.loc.y + ICON < area.loc.y || icon.loc.y > area.loc.y + area.size.h {
                continue;
            }
            let (name, icon_name) = &names[cell.app];
            if let Some(i) = icon_name.as_deref().and_then(|n| self.icons.named(n, px)) {
                elements.extend(i.element(renderer, icon, scale, alpha).map(ShellElement::Memory));
            } else {
                // No icon to be found: a tile in the app's color with its initial.
                let initial: String = name.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default();
                texts.push((initial, TILE_FONT, WHITE, icon.loc + Point::from((ICON / 2, (ICON - TILE_FONT as i32 * 5 / 4) / 2))));
                let color = crate::dock::app_color(Some(name)).map(|c| (c * 255.0) as u8);
                let slot = self.home.tiles.entry(cell.app).or_default();
                crate::text::rounded(slot, icon.size, ICON / 4, color, scale);
                tiles.push((cell.app, icon.loc));
            }
            let label = fit(&mut self.strip, name, CELL.0 - 8);
            texts.push((label, LABEL_FONT, WHITE, cell.label + Point::from((0, rise))));
        }

        let tile_elements: Vec<_> = tiles
            .into_iter()
            .filter_map(|(app, loc)| self.home.tiles[&app].as_ref().and_then(|t| t.element(renderer, loc, scale, alpha)))
            .map(ShellElement::Memory)
            .collect();
        for (text, font, color, top_center) in texts {
            let slot = self.home.labels.entry((text.clone(), font as u32)).or_default();
            self.strip.text_mut().label(slot, &text, font, color, scale);
            let label = slot.as_ref().unwrap();
            let loc = top_center - Point::from((label.size.w / 2, 0));
            elements.extend(label.element(renderer, loc, scale, alpha).map(ShellElement::Memory));
        }
        elements.extend(tile_elements);
        elements.extend(search);
        elements
    }
}

impl Subline {
    /// The launch card, drawn over home and windows and under the strip.
    pub fn launch_elements<R>(&mut self, renderer: &mut R, scale: f64) -> Vec<ShellElement<R>>
    where
        R: Renderer + ImportAll + ImportMem,
        R::TextureId: Clone + Send + 'static,
    {
        use smithay::backend::renderer::element::{Kind, solid::{SolidColorBuffer, SolidColorRenderElement}};
        let Some(launch) = &self.home.launch else { return Vec::new() };
        let Some(view) = self.space.outputs().next().and_then(|o| self.space.output_geometry(o)) else { return Vec::new() };
        let now = Instant::now();
        let grow = spring(launch.start, now);
        let alpha = (1.0 - launch.end.map_or(0.0, |end| spring(end, now))) as f32;
        let target = Rectangle::<i32, Logical>::new((view.loc.x, view.loc.y + STRIP_H).into(), (view.size.w, view.size.h - STRIP_H).into());
        let lerp = |a: i32, b: i32| (a as f64 + (b - a) as f64 * grow).round() as i32;
        let rect = Rectangle::<i32, Logical>::new(
            (lerp(launch.from.loc.x, target.loc.x), lerp(launch.from.loc.y, target.loc.y)).into(),
            (lerp(launch.from.size.w, target.size.w), lerp(launch.from.size.h, target.size.h)).into(),
        );
        let side = lerp(ICON, CARD_ICON);
        let icon = Rectangle::<i32, Logical>::new((rect.loc.x + (rect.size.w - side) / 2, rect.loc.y + (rect.size.h - side) / 2).into(), (side, side).into());
        let (icon_name, name) = (launch.icon.clone(), launch.name.clone());

        let mut elements = Vec::new();
        let px = (CARD_ICON as f64 * scale).round() as u32;
        match icon_name.as_deref().and_then(|n| self.icons.named(n, px)) {
            Some(i) => elements.extend(i.element(renderer, icon, scale, alpha).map(ShellElement::Memory)),
            None => {
                let initial: String = name.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default();
                let slot = self.home.labels.entry((initial.clone(), TILE_FONT as u32)).or_default();
                self.strip.text_mut().label(slot, &initial, TILE_FONT, WHITE, scale);
                let label = slot.as_ref().unwrap();
                let loc = icon.loc + Point::from(((side - label.size.w) / 2, (side - label.size.h) / 2));
                elements.extend(label.element(renderer, loc, scale, alpha).map(ShellElement::Memory));
            }
        }
        let card = self.home.card.get_or_insert_with(|| SolidColorBuffer::new((1, 1), CARD));
        card.update(rect.size, CARD);
        elements.push(ShellElement::Solid(SolidColorRenderElement::from_buffer(
            card,
            rect.loc.to_physical_precise_round(scale),
            scale,
            alpha,
            Kind::Unspecified,
        )));
        elements
    }
}

/// `name` cut with an ellipsis to fit `width` logical px.
fn fit(strip: &mut crate::strip::Strip, name: &str, width: i32) -> String {
    let text = strip.text_mut();
    if text.width(name, LABEL_FONT) <= width {
        return name.to_owned();
    }
    let mut cut: String = name.to_owned();
    while !cut.is_empty() && text.width(&format!("{cut}…"), LABEL_FONT) > width {
        cut.pop();
    }
    format!("{}…", cut.trim_end())
}

pub fn date() -> String {
    // Safety: localtime_r only writes the tm we pass it.
    let tm = unsafe {
        let now = libc::time(std::ptr::null_mut());
        let mut tm = std::mem::zeroed::<libc::tm>();
        libc::localtime_r(&now, &mut tm);
        tm
    };
    const DAYS: [&str; 7] = ["일", "월", "화", "수", "목", "금", "토"];
    format!("{}월 {}일 {}요일", tm.tm_mon + 1, tm.tm_mday, DAYS[tm.tm_wday as usize % 7])
}

/// The apps to show: every visible .desktop entry, the user's own first, sorted by name.
fn load_apps() -> Vec<App> {
    let lang = std::env::var("LANG").unwrap_or_default();
    let lang = lang.split(['.', '@']).next().unwrap_or("").to_owned();
    let mut seen = std::collections::HashSet::new();
    let mut apps = Vec::new();
    for dir in data_dirs().into_iter().map(|d| d.join("applications")) {
        let Ok(entries) = fs::read_dir(&dir) else { continue };
        let mut paths: Vec<_> = entries.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "desktop")).collect();
        paths.sort();
        for path in paths {
            let id = path.file_name().unwrap().to_string_lossy().into_owned();
            if !seen.insert(id) {
                continue;
            }
            if let Some(app) = parse(&path, &lang) {
                apps.push(app);
            }
        }
    }
    apps.sort_by_key(|a| a.name.to_lowercase());
    tracing::info!(apps = apps.len(), "home");
    apps
}

fn parse(path: &Path, lang: &str) -> Option<App> {
    let text = fs::read_to_string(path).ok()?;
    let mut keys = HashMap::new();
    let mut in_entry = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_entry = line == "[Desktop Entry]";
        } else if in_entry && let Some((k, v)) = line.split_once('=') {
            keys.entry(k.trim().to_owned()).or_insert_with(|| v.trim().to_owned());
        }
    }
    let flag = |k: &str| keys.get(k).is_some_and(|v| v == "true");
    if keys.get("Type").map(String::as_str) != Some("Application") || flag("NoDisplay") || flag("Hidden") {
        return None;
    }
    // TODO(미결): GNOME-only entries (OnlyShowIn=GNOME, e.g. Settings) are hidden; 10장 does not
    // say whether subline should show them.
    let shown_in = |k: &str| keys.get(k).map(|v| v.split(';').any(|d| d.eq_ignore_ascii_case("subline")));
    if shown_in("OnlyShowIn") == Some(false) || shown_in("NotShowIn") == Some(true) {
        return None;
    }
    let localized = |k: &str| {
        let short = lang.split('_').next().unwrap_or("");
        keys.get(&format!("{k}[{lang}]")).or_else(|| keys.get(&format!("{k}[{short}]"))).or_else(|| keys.get(k)).cloned()
    };
    let exec = keys.get("Exec")?;
    let name = localized("Name")?;
    let terms = [Some(name.clone()), localized("GenericName"), localized("Keywords")].into_iter().flatten().collect::<Vec<_>>().join(" ").to_lowercase();
    Some(App {
        terms,
        name,
        icon: keys.get("Icon").cloned(),
        exec: strip_field_codes(exec),
        terminal: flag("Terminal"),
    })
}

/// Exec without its field codes (%f, %U, ...): home launches with no files.
fn strip_field_codes(exec: &str) -> String {
    let mut out = String::new();
    let mut chars = exec.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '%' {
            match chars.next() {
                Some('%') => out.push('%'),
                _ => {}
            }
        } else {
            out.push(c);
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exec_field_codes() {
        assert_eq!(strip_field_codes("gnome-text-editor %U"), "gnome-text-editor");
        assert_eq!(strip_field_codes("foo --bar=%% %f baz"), "foo --bar=% baz");
    }

    #[test]
    fn desktop_entries() {
        let dir = std::env::temp_dir().join(format!("subline-home-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let write = |name: &str, body: &str| {
            let p = dir.join(name);
            fs::write(&p, body).unwrap();
            p
        };
        let app = write("a.desktop", "[Desktop Entry]\nType=Application\nName=Text Editor\nName[ko]=텍스트 편집기\nExec=edit %U\nIcon=edit\n");
        let parsed = parse(&app, "ko_KR").unwrap();
        assert_eq!((parsed.name.as_str(), parsed.exec.as_str(), parsed.icon.as_deref()), ("텍스트 편집기", "edit", Some("edit")));
        assert_eq!(parse(&app, "en_US").unwrap().name, "Text Editor");
        let hidden = write("b.desktop", "[Desktop Entry]\nType=Application\nName=B\nExec=b\nNoDisplay=true\n");
        assert!(parse(&hidden, "en_US").is_none());
        let gnome = write("c.desktop", "[Desktop Entry]\nType=Application\nName=C\nExec=c\nOnlyShowIn=GNOME;\n");
        assert!(parse(&gnome, "en_US").is_none());
        fs::remove_dir_all(dir).unwrap();
    }
}
