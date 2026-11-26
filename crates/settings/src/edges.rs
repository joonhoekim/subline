//! The edges page: a picture of the screen's four edges, each in its three zones, where a zone is
//! tapped to pick what a swipe in from it does (from a list in parts with a search over all of
//! it) and the marks between zones are dragged; the same zones as rows, folded; the page's knobs.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use adw::prelude::*;
use gtk::glib;
use subline_config::{Action, ActionGroup, DRAWERS, KNOBS, Kind, Knob, Label, Value, bind::Bound};
use subline_i18n::tr;

use crate::{
    displays::{centred, rounded},
    file::Shared,
    installed,
    pages::{Group, PageCtx},
    ui::{Choice, Ui},
    widgets,
};

/// The actions whose pull follows the finger from an edge; the rest are done once.
const FOLLOW: [Action; 5] = [Action::Overview, Action::Notifications, Action::ControlCenter, Action::Home, Action::ToggleKeyboard];

/// The command an installed app starts with, its field codes left out.
fn command_of(app: &gtk::gio::AppInfo) -> Option<String> {
    let line = app.commandline()?;
    let words: Vec<&str> = line.to_str()?.split_whitespace().filter(|word| !word.starts_with('%')).collect();
    (!words.is_empty()).then(|| words.join(" "))
}

/// What a zone bound to `value` is said to do.
fn label(value: &str, apps: &[installed::App]) -> String {
    match Bound::parse(value) {
        Some(Bound::Unbind) => tr!("choice-none"),
        Some(Bound::Spawn(command)) => match apps.iter().find(|a| command_of(&a.info).as_deref() == Some(command.as_str())) {
            Some(app) => tr!("edge-app", name = app.info.display_name().to_string()),
            None => tr!("edge-run", command = command),
        },
        Some(Bound::Drawer(n, command)) if command.is_empty() => tr!("edge-drawer", n = n),
        Some(Bound::Drawer(n, command)) => match apps.iter().find(|a| command_of(&a.info).as_deref() == Some(command.as_str())) {
            Some(app) => tr!("edge-drawer-app", name = app.info.display_name().to_string(), n = n),
            None => tr!("edge-drawer-app", name = command, n = n),
        },
        _ => crate::keys::action_label(value),
    }
}

/// The drawer a zone bound to `now` opens an app in: its own if it has one, else the lowest that
/// none of the `others` (what the other zones are bound to) has. None when every drawer is taken.
fn free_drawer<'a>(now: &str, others: impl Iterator<Item = &'a str>) -> Option<usize> {
    if let Some(Bound::Drawer(n, _)) = Bound::parse(now) {
        return Some(n);
    }
    let taken: Vec<usize> = others.filter_map(|value| match Bound::parse(value) {
        Some(Bound::Drawer(n, _)) => Some(n),
        _ => None,
    }).collect();
    (1..=DRAWERS).find(|n| !taken.contains(n))
}

/// What a row of the list stands for.
enum Pick {
    Value(String),
    /// On to the list of apps.
    App,
    /// On to the list of apps, for one that opens in a drawer.
    DrawerApp,
    /// On to a command typed in.
    Command,
}

/// The list a zone's action is picked from: nothing, opening something, the shell's actions in
/// their groups, and, for a search only, every installed app.
fn picks(apps: &[installed::App]) -> (Vec<Pick>, Choice) {
    let mut picks = Vec::new();
    let (mut rows, mut sections, mut texts) = (Vec::new(), Vec::new(), Vec::new());
    let mut add = |pick: Pick, title: String, subtitle: Option<String>, section: String, icon: Option<gtk::Widget>| {
        let row = adw::ActionRow::new();
        row.set_use_markup(false);
        row.set_title(&title);
        if let Some(subtitle) = &subtitle {
            row.set_subtitle(subtitle);
        }
        if let Some(icon) = icon {
            row.add_prefix(&icon);
        }
        if matches!(pick, Pick::App | Pick::DrawerApp | Pick::Command) {
            row.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
        }
        texts.push(format!("{title} {section} {}", match &pick {
            Pick::Value(value) => value.as_str(),
            _ => "",
        }));
        picks.push(pick);
        rows.push(row);
        sections.push(section);
    };
    add(Pick::Value("none".into()), tr!("choice-none"), Some(tr!("edge-none-about")), String::new(), None);
    let open = tr!("edge-group-open");
    add(Pick::App, tr!("edge-pick-app"), None, open.clone(), None);
    add(Pick::DrawerApp, tr!("edge-pick-drawer-app"), Some(tr!("edge-pick-drawer-app-about")), open.clone(), None);
    add(Pick::Command, tr!("edge-pick-command"), None, open, None);
    for group in ActionGroup::ALL {
        for action in Action::ALL.iter().filter(|a| a.group() == group) {
            let follows = FOLLOW.contains(action).then(|| tr!("edge-follows"));
            add(Pick::Value(action.name().to_owned()), action.label(), follows, group.label(), None);
        }
    }
    let browsed = 4 + Action::ALL.len();
    for app in apps {
        let Some(command) = command_of(&app.info) else { continue };
        let icon = widgets::app_icon(app.info.icon().as_ref(), None);
        add(Pick::Value(format!("spawn:{command}")), tr!("edge-app", name = app.info.display_name().to_string()), None, tr!("edge-group-apps"), Some(icon.upcast()));
    }
    debug_assert!(picks.len() >= browsed && matches!(picks.get(browsed - 1), Some(Pick::Value(v)) if !v.starts_with("spawn:")));
    let choice = Choice {
        title: String::new(),
        placeholder: tr!("edge-find"),
        rows,
        filter: widgets::fuzzy_filter(texts),
        current: None,
        sections,
        found_only_from: Some(browsed),
    };
    (picks, choice)
}

/// A command typed in, or none when put away.
async fn ask_command(ui: &Ui, was: &str) -> Option<String> {
    let dialog = ui.dialog(&tr!("edge-pick-command"), &tr!("edge-command-about"));
    let entry = gtk::Entry::new();
    entry.set_text(was);
    entry.set_activates_default(true);
    dialog.set_extra_child(Some(&entry));
    dialog.add_responses(&[("cancel", &tr!("ui-cancel")), ("set", &tr!("edge-command-set"))]);
    dialog.set_response_appearance("set", adw::ResponseAppearance::Suggested);
    dialog.set_default_response(Some("set"));
    dialog.set_close_response("cancel");
    let answer = dialog.choose_future(Some(&ui.window)).await;
    let command = entry.text().trim().to_owned();
    (answer == "set" && !command.is_empty()).then_some(command)
}

/// Asks what the zone of `knob` is to do and writes it.
async fn pick(ui: Ui, file: Shared, knob: &'static Knob) {
    let apps = installed::list();
    let now = file.settings().text(knob.key).to_owned();
    let (picks, mut choice) = picks(&apps);
    choice.title = knob.title();
    choice.current = match Bound::parse(&now) {
        Some(Bound::Spawn(_)) if !apps.iter().any(|a| command_of(&a.info).is_some_and(|c| now == format!("spawn:{c}"))) => picks.iter().position(|p| matches!(p, Pick::Command)),
        Some(Bound::Spawn(_)) => picks.iter().position(|p| matches!(p, Pick::App)),
        Some(Bound::Drawer(..)) => picks.iter().position(|p| matches!(p, Pick::DrawerApp)),
        _ => picks.iter().position(|p| matches!(p, Pick::Value(v) if *v == now)),
    };
    let Some(picked) = ui.choose(choice).await.and_then(|i| picks.get(i)) else { return };
    let value = match picked {
        Pick::Value(value) => Some(value.clone()),
        Pick::App => {
            let listed: Vec<&installed::App> = apps.iter().filter(|a| command_of(&a.info).is_some()).collect();
            let choice = installed::choice(tr!("edge-pick-app"), listed.iter().map(|a| &a.info));
            ui.choose(choice).await.and_then(|i| listed.get(i)).and_then(|a| command_of(&a.info)).map(|c| format!("spawn:{c}"))
        }
        Pick::DrawerApp => {
            let settings = file.settings();
            let others = KNOBS.iter().filter(|k| k.key.starts_with("edges.") && k.key != knob.key && matches!(k.kind, Kind::Text)).map(|k| settings.text(k.key));
            let Some(n) = free_drawer(&now, others) else {
                ui.toast(&tr!("edge-drawers-taken"));
                return;
            };
            let listed: Vec<&installed::App> = apps.iter().filter(|a| command_of(&a.info).is_some()).collect();
            let choice = installed::choice(tr!("edge-pick-drawer-app"), listed.iter().map(|a| &a.info));
            ui.choose(choice).await.and_then(|i| listed.get(i)).and_then(|a| command_of(&a.info)).map(|c| Bound::Drawer(n, c).to_string())
        }
        Pick::Command => ask_command(&ui, now.strip_prefix("spawn:").unwrap_or_default()).await.map(|c| format!("spawn:{c}")),
    };
    if let Some(value) = value.filter(|v| *v != now) {
        file.set(knob.key, Some(Value::Text(subline_config::intern(&value))));
    }
}

/// One zone: its name, what it does now, and a tap to pick something else.
fn row(ui: &Ui, file: &Shared, knob: &'static Knob, apps: &Rc<Vec<installed::App>>) -> adw::ActionRow {
    let row = adw::ActionRow::new();
    row.set_title(&knob.title());
    row.set_activatable(true);
    let Value::Text(default) = knob.default else { unreachable!("the zones' knobs are text") };
    let reset = widgets::icon_button("edit-undo-symbolic", &tr!("knob-reset", value = label(default, &[])));
    let shown = gtk::Label::new(None);
    shown.add_css_class("dim-label");
    shown.set_ellipsize(gtk::pango::EllipsizeMode::End);
    shown.set_max_width_chars(28);
    row.add_suffix(&reset);
    row.add_suffix(&shown);
    row.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
    {
        let file = file.clone();
        reset.connect_clicked(move |_| file.set(knob.key, None));
    }
    {
        let (ui, file) = (ui.clone(), file.clone());
        row.connect_activated(move |_| {
            glib::spawn_future_local(pick(ui.clone(), file.clone(), knob));
        });
    }
    {
        let apps = apps.clone();
        file.listen(move |settings| {
            let value = settings.text(knob.key);
            shown.set_text(&label(value, &apps));
            reset.set_visible(Value::Text(value) != knob.default);
        });
    }
    row
}

/// Whether the group is the zones' actions, not knobs set in place.
fn is_zones(group: &Group) -> bool {
    group.keys.iter().all(|key| key.starts_with("edges.") && Knob::get(key).is_some_and(|k| matches!(k.kind, Kind::Text)))
}

/// An edge of the picture: its three zones' knobs along it and the two boundaries between them.
struct Edge {
    zones: [&'static str; 3],
    bounds: [&'static str; 2],
    /// Along the top or the bottom; else down a side.
    across: bool,
    /// At the top or the left; else at the bottom or the right.
    first: bool,
}

const EDGES: [Edge; 4] = [
    Edge { zones: ["edges.top.left", "edges.top.center", "edges.top.right"], bounds: ["edges.top.left_end", "edges.top.right_start"], across: true, first: true },
    Edge { zones: ["edges.bottom.left", "edges.bottom.center", "edges.bottom.right"], bounds: ["edges.bottom.left_end", "edges.bottom.right_start"], across: true, first: false },
    Edge { zones: ["edges.left.top", "edges.left.center", "edges.left.bottom"], bounds: ["edges.left.top_end", "edges.left.bottom_start"], across: false, first: true },
    Edge { zones: ["edges.right.top", "edges.right.center", "edges.right.bottom"], bounds: ["edges.right.top_end", "edges.right.bottom_start"], across: false, first: false },
];

const MAP_HEIGHT: i32 = 320;
/// How thick an edge is drawn, and how far in from it a press still takes its zone.
const BAND: f64 = 22.0;
const REACH: f64 = 48.0;
/// How near a boundary's mark a press takes the mark and not the zone.
const MARK_REACH: f64 = 16.0;
/// A press that moves less than this is a tap.
const TAP: f64 = 10.0;

type Rect = (f64, f64, f64, f64);

/// The screen as drawn in a picture of `width` by `height`: 16 to 10, in the middle.
fn screen(width: f64, height: f64) -> Rect {
    let h = (height - 16.0).max(1.0);
    let w = (h * 1.6).min(width - 16.0).max(1.0);
    let h = w / 1.6;
    ((width - w) / 2.0, (height - h) / 2.0, w, h)
}

/// The stretch of the picture an edge's boundaries are measured along: the whole of the top and
/// the bottom, the sides between them.
fn run(edge: &Edge, (x, y, w, h): Rect) -> (f64, f64) {
    match edge.across {
        true => (x, w),
        false => (y + BAND, h - 2.0 * BAND),
    }
}

/// Zone `i` of an edge whose boundaries are at `bounds`, `depth` thick.
fn zone((x, y, w, h): Rect, edge: &Edge, bounds: [f64; 2], i: usize, depth: f64) -> Rect {
    let (start, length) = run(edge, (x, y, w, h));
    let from = [0.0, bounds[0], bounds[1]][i];
    let to = [bounds[0], bounds[1], 1.0][i];
    let (a, len) = (start + from * length, ((to - from) * length).max(0.0));
    match (edge.across, edge.first) {
        (true, true) => (a, y, len, depth),
        (true, false) => (a, y + h - depth, len, depth),
        (false, true) => (x, a, depth, len),
        (false, false) => (x + w - depth, a, depth, len),
    }
}

/// The middle of boundary `j`'s mark.
fn mark((x, y, w, h): Rect, edge: &Edge, bounds: [f64; 2], j: usize) -> (f64, f64) {
    let (start, length) = run(edge, (x, y, w, h));
    let along = start + bounds[j] * length;
    match (edge.across, edge.first) {
        (true, true) => (along, y + BAND / 2.0),
        (true, false) => (along, y + h - BAND / 2.0),
        (false, true) => (x + BAND / 2.0, along),
        (false, false) => (x + w - BAND / 2.0, along),
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Hit {
    /// (edge, zone)
    Zone(usize, usize),
    /// (edge, boundary)
    Mark(usize, usize),
}

/// What a press at (px, py) takes: a boundary's mark near it, else the zone whose band it is on,
/// else the zone it is just inside of. The top and the bottom come before the sides at the
/// corners.
fn hit(screen: Rect, bounds: &[[f64; 2]; 4], px: f64, py: f64) -> Option<Hit> {
    let marks = EDGES.iter().enumerate().flat_map(|(e, edge)| (0..2).map(move |j| (e, j, edge)));
    let near = marks
        .map(|(e, j, edge)| {
            let (mx, my) = mark(screen, edge, bounds[e], j);
            (((px - mx).powi(2) + (py - my).powi(2)).sqrt(), e, j)
        })
        .filter(|(d, ..)| *d <= MARK_REACH)
        .min_by(|a, b| a.0.total_cmp(&b.0));
    if let Some((_, e, j)) = near {
        return Some(Hit::Mark(e, j));
    }
    [BAND, REACH].into_iter().find_map(|depth| {
        EDGES.iter().enumerate().find_map(|(e, edge)| {
            (0..3).find_map(|i| {
                let (x, y, w, h) = zone(screen, edge, bounds[e], i, depth);
                (px >= x && px <= x + w && py >= y && py <= y + h).then_some(Hit::Zone(e, i))
            })
        })
    })
}

/// Where along its edge a boundary dragged to (px, py) lies: a hundredth at a time, never past
/// the edge's other boundary.
fn dragged(screen: Rect, edge: &Edge, bounds: [f64; 2], j: usize, px: f64, py: f64) -> f64 {
    let (start, length) = run(edge, screen);
    let at = (if edge.across { px } else { py } - start) / length.max(1.0);
    let (low, high) = if j == 0 { (0.0, (bounds[1] * 100.0).floor() / 100.0) } else { ((bounds[0] * 100.0).ceil() / 100.0, 1.0) };
    ((at * 100.0).round() / 100.0).max(low).min(high)
}

/// The boundary a drag that set out by `along` holds, having pressed boundary `j`: of two in
/// one place, the one that can go that way.
fn held(bounds: [f64; 2], j: usize, along: f64) -> usize {
    match bounds[0] == bounds[1] {
        true => usize::from(along > 0.0),
        false => j,
    }
}

/// `text` cut to fit `width`, with an ellipsis where it was cut.
fn fitted(cr: &gtk::cairo::Context, text: &str, width: f64) -> String {
    let wide = |t: &str| cr.text_extents(t).map_or(0.0, |e| e.x_advance());
    if wide(text) <= width {
        return text.to_owned();
    }
    let mut cut: Vec<char> = text.chars().collect();
    while cut.pop().is_some() {
        let short = format!("{}…", cut.iter().collect::<String>().trim_end());
        if wide(&short) <= width {
            return short;
        }
    }
    String::new()
}

/// The picture of the edges.
struct Map {
    ui: Ui,
    file: Shared,
    area: gtk::DrawingArea,
    bounds: RefCell<[[f64; 2]; 4]>,
    /// What each zone does, in words; empty for nothing.
    labels: RefCell<[[String; 3]; 4]>,
    /// What was pressed, where (for a mark, its middle: the mark keeps its place under the
    /// finger), and whether the press has moved past a tap.
    press: Cell<Option<(Hit, f64, f64, bool)>>,
}

impl Map {
    fn new(ui: &Ui, file: &Shared, apps: &Rc<Vec<installed::App>>) -> Rc<Self> {
        let area = gtk::DrawingArea::new();
        area.set_content_height(MAP_HEIGHT);
        area.set_hexpand(true);
        let this = Rc::new(Map { ui: ui.clone(), file: file.clone(), area: area.clone(), bounds: RefCell::new([[1.0 / 3.0, 2.0 / 3.0]; 4]), labels: Default::default(), press: Cell::new(None) });
        {
            let weak = Rc::downgrade(&this);
            area.set_draw_func(move |area, cr, w, h| {
                if let Some(this) = weak.upgrade() {
                    this.draw(area, cr, w as f64, h as f64);
                }
            });
        }
        let drag = gtk::GestureDrag::new();
        {
            let weak = Rc::downgrade(&this);
            drag.connect_drag_begin(move |gesture, x, y| {
                let Some(this) = weak.upgrade() else { return };
                let found = hit(this.screen(), &this.bounds.borrow(), x, y);
                this.press.set(found.map(|h| match h {
                    Hit::Mark(e, j) => {
                        let (mx, my) = mark(this.screen(), &EDGES[e], this.bounds.borrow()[e], j);
                        (h, mx, my, false)
                    }
                    Hit::Zone(..) => (h, x, y, false),
                }));
                // A finger on a mark moves the mark, not the page under it.
                if matches!(found, Some(Hit::Mark(..))) {
                    gesture.set_state(gtk::EventSequenceState::Claimed);
                }
                this.area.queue_draw();
            });
        }
        {
            let weak = Rc::downgrade(&this);
            drag.connect_drag_update(move |_, dx, dy| {
                if let Some(this) = weak.upgrade() {
                    this.moved(dx, dy);
                }
            });
        }
        {
            let weak = Rc::downgrade(&this);
            drag.connect_drag_end(move |_, dx, dy| {
                if let Some(this) = weak.upgrade() {
                    this.moved(dx, dy);
                    this.released();
                }
            });
        }
        {
            // The page taking the touch for its scroll cancels, then ends: nothing was tapped
            // and nothing dragged.
            let weak = Rc::downgrade(&this);
            drag.connect_cancel(move |_, _| {
                let Some(this) = weak.upgrade() else { return };
                if let Some((Hit::Mark(e, j), ..)) = this.press.take() {
                    this.bounds.borrow_mut()[e][j] = this.file.settings().number(EDGES[e].bounds[j]);
                }
                this.area.queue_draw();
            });
        }
        area.add_controller(drag);
        {
            let (weak, apps) = (Rc::downgrade(&this), apps.clone());
            file.listen(move |settings| {
                let Some(this) = weak.upgrade() else { return };
                let held = this.press.get().map(|p| p.0);
                let was = *this.bounds.borrow();
                this.bounds.replace(std::array::from_fn(|e| std::array::from_fn(|j| if held == Some(Hit::Mark(e, j)) { was[e][j] } else { settings.number(EDGES[e].bounds[j]) })));
                this.labels.replace(std::array::from_fn(|e| {
                    EDGES[e].zones.map(|key| match settings.text(key) {
                        "none" | "" => String::new(),
                        value => label(value, &apps),
                    })
                }));
                this.area.queue_draw();
            });
        }
        this
    }

    fn screen(&self) -> Rect {
        screen(self.area.width() as f64, self.area.height() as f64)
    }

    fn moved(&self, dx: f64, dy: f64) {
        let Some((hit, x, y, far)) = self.press.get() else { return };
        // A mark goes only along its edge, so that is the way its press has to move. Past a tap
        // it starts from where it lay, and of two marks in one place the way says which is held.
        let gone = match hit {
            Hit::Mark(e, _) => if EDGES[e].across { dx } else { dy }.abs(),
            Hit::Zone(..) => dx.hypot(dy),
        };
        let (hit, x, y) = match hit {
            Hit::Mark(e, j) if !far && gone > TAP => {
                let j = held(self.bounds.borrow()[e], j, if EDGES[e].across { dx } else { dy });
                (Hit::Mark(e, j), x - dx, y - dy)
            }
            _ => (hit, x, y),
        };
        let far = far || gone > TAP;
        self.press.set(Some((hit, x, y, far)));
        if let (Hit::Mark(e, j), true) = (hit, far) {
            let mut bounds = self.bounds.borrow_mut();
            bounds[e][j] = dragged(self.screen(), &EDGES[e], bounds[e], j, x + dx, y + dy);
            drop(bounds);
            self.area.queue_draw();
        }
    }

    fn released(&self) {
        match self.press.take() {
            Some((Hit::Mark(e, j), _, _, true)) => {
                let at = self.bounds.borrow()[e][j];
                self.file.set(EDGES[e].bounds[j], Some(Value::Number(at)));
            }
            Some((Hit::Mark(e, j), _, _, false)) => self.bounds.borrow_mut()[e][j] = self.file.settings().number(EDGES[e].bounds[j]),
            Some((Hit::Zone(e, i), _, _, false)) => {
                let knob = Knob::get(EDGES[e].zones[i]).expect("the picture names knobs");
                glib::spawn_future_local(pick(self.ui.clone(), self.file.clone(), knob));
            }
            _ => {}
        }
        self.area.queue_draw();
    }

    fn draw(&self, area: &gtk::DrawingArea, cr: &gtk::cairo::Context, width: f64, height: f64) {
        let screen = screen(width, height);
        let (sx, sy, sw, sh) = screen;
        let fg = area.color();
        let (r, g, b) = (fg.red() as f64, fg.green() as f64, fg.blue() as f64);
        let (bounds, labels) = (self.bounds.borrow(), self.labels.borrow());
        let held = self.press.get().map(|p| p.0);
        rounded(cr, sx, sy, sw, sh, 10.0);
        cr.set_source_rgba(r, g, b, 0.04);
        let _ = cr.fill_preserve();
        cr.set_source_rgba(r, g, b, 0.25);
        cr.set_line_width(1.0);
        let _ = cr.stroke();
        cr.select_font_face("Sans", gtk::cairo::FontSlant::Normal, gtk::cairo::FontWeight::Normal);
        cr.set_font_size(12.0);
        for (e, edge) in EDGES.iter().enumerate() {
            for i in 0..3 {
                let (x, y, w, h) = zone(screen, edge, bounds[e], i, BAND);
                if w < 4.0 || h < 4.0 {
                    continue;
                }
                let bound = !labels[e][i].is_empty();
                rounded(cr, x + 1.5, y + 1.5, w - 3.0, h - 3.0, 6.0);
                match (bound, held == Some(Hit::Zone(e, i))) {
                    (_, true) => cr.set_source_rgba(0.21, 0.52, 0.89, 0.75),
                    (true, false) => cr.set_source_rgba(0.21, 0.52, 0.89, 0.45),
                    (false, false) => cr.set_source_rgba(r, g, b, 0.10),
                }
                let _ = cr.fill();
                if !bound {
                    continue;
                }
                cr.set_source_rgba(r, g, b, 0.9);
                match edge.across {
                    true => {
                        let text = fitted(cr, &labels[e][i], w - 8.0);
                        centred(cr, &text, x + w / 2.0, if edge.first { y + h + 17.0 } else { y - 8.0 });
                    }
                    false => {
                        let text = fitted(cr, &labels[e][i], sw / 2.0 - BAND - 16.0);
                        let line = (y + h / 2.0 + 4.0).min(sy + sh - BAND - 26.0).max(sy + BAND + 38.0);
                        let wide = cr.text_extents(&text).map_or(0.0, |x| x.x_advance());
                        cr.move_to(if edge.first { x + w + 8.0 } else { x - 8.0 - wide }, line);
                        let _ = cr.show_text(&text);
                    }
                }
            }
            for j in 0..2 {
                let (mx, my) = mark(screen, edge, bounds[e], j);
                cr.arc(mx, my, if held == Some(Hit::Mark(e, j)) { 7.0 } else { 5.0 }, 0.0, std::f64::consts::TAU);
                cr.set_source_rgba(r, g, b, 1.0);
                let _ = cr.fill();
            }
        }
    }
}

pub fn page(ctx: &mut PageCtx) -> adw::PreferencesPage {
    let page = adw::PreferencesPage::new();
    for group in ctx.page.groups {
        if !is_zones(group) {
            page.add(&ctx.group(group));
            continue;
        }
        let g = adw::PreferencesGroup::new();
        g.set_title(&(group.title)());
        g.set_description(Some(&tr!("gesture-edge-actions-about")));
        // The apps are listed once: a name read from the file as it changes costs no scan of them.
        let apps = Rc::new(installed::list());
        let map = Map::new(ctx.ui, ctx.file, &apps);
        let frame = gtk::Frame::new(None);
        frame.set_child(Some(&map.area));
        // The picture lives as long as its widget.
        let keep = map.clone();
        frame.connect_destroy(move |_| {
            let _ = &keep;
        });
        g.add(&frame);
        let list = adw::ExpanderRow::builder().title(tr!("gesture-edge-list")).build();
        for key in group.keys {
            let knob = Knob::get(key).expect("pages name knobs");
            let row = row(ctx.ui, ctx.file, knob, &apps);
            list.add_row(&row);
            ctx.rows.insert(knob.key, row);
        }
        let rows = adw::PreferencesGroup::new();
        rows.add(&list);
        page.add(&g);
        page.add(&rows);
    }
    page
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_zone_does_is_said_in_words() {
        subline_i18n::with_lang(subline_i18n::Lang::En, || {
            assert_eq!(label("none", &[]), "None");
            assert_eq!(label("overview", &[]), "Overview");
            assert_eq!(label("spawn:thunar ~", &[]), "Run: thunar ~");
            assert_eq!(label("drawer:2", &[]), "Drawer 2");
            assert_eq!(label("drawer:2:thunar ~", &[]), "thunar ~ (drawer 2)");
        });
        subline_i18n::with_lang(subline_i18n::Lang::Ko, || {
            assert_eq!(label("drawer:2", &[]), "서랍 2");
            assert_eq!(label("drawer:2:thunar ~", &[]), "thunar ~ (서랍 2)");
        });
    }

    #[test]
    fn an_app_takes_the_lowest_drawer_no_other_zone_has() {
        assert_eq!(free_drawer("none", [].into_iter()), Some(1));
        assert_eq!(free_drawer("overview", ["drawer:1:foot", "spawn:foot", "drawer:3", "none"].into_iter()), Some(2));
        assert_eq!(free_drawer("drawer:3:foot", ["drawer:1", "drawer:2"].into_iter()), Some(3), "its own drawer stays");
        assert_eq!(free_drawer("drawer:1", ["drawer:1:foot"].into_iter()), Some(1));
        assert_eq!(free_drawer("send-to-drawer:1", ["send-to-drawer:1", "toggle-drawer"].into_iter()), Some(1), "only what opens a drawer takes it");
        let all: Vec<String> = (1..=DRAWERS).map(|n| format!("drawer:{n}")).collect();
        assert_eq!(free_drawer("none", all.iter().map(String::as_str)), None);
    }

    #[test]
    fn a_press_takes_a_zone_or_a_mark() {
        let s = (0.0, 0.0, 480.0, 300.0);
        let thirds = [[1.0 / 3.0, 2.0 / 3.0]; 4];
        assert_eq!(hit(s, &thirds, 60.0, 10.0), Some(Hit::Zone(0, 0)));
        assert_eq!(hit(s, &thirds, 240.0, 40.0), Some(Hit::Zone(0, 1)), "just inside the edge still");
        assert_eq!(hit(s, &thirds, 400.0, 295.0), Some(Hit::Zone(1, 2)));
        assert_eq!(hit(s, &thirds, 10.0, 150.0), Some(Hit::Zone(2, 1)));
        assert_eq!(hit(s, &thirds, 470.0, 250.0), Some(Hit::Zone(3, 2)));
        assert_eq!(hit(s, &thirds, 162.0, 12.0), Some(Hit::Mark(0, 0)));
        assert_eq!(hit(s, &thirds, 240.0, 150.0), None, "the middle of the screen is no edge");
        assert_eq!(hit(s, &thirds, 5.0, 5.0), Some(Hit::Zone(0, 0)), "the top has the corner");
        assert_eq!(hit(s, &thirds, 10.0, 40.0), Some(Hit::Zone(2, 0)), "a side's band is its own up to the top's");
        assert_eq!(hit(s, &thirds, 470.0, 262.0), Some(Hit::Zone(3, 2)));
        assert_eq!(hit(s, &thirds, 60.0, 40.0), Some(Hit::Zone(0, 0)), "past the side's band the top reaches in");
    }

    #[test]
    fn a_mark_is_at_its_boundary_even_past_the_other() {
        let s = (0.0, 0.0, 480.0, 300.0);
        assert_eq!(mark(s, &EDGES[0], [0.75, 0.25], 0), (360.0, BAND / 2.0));
        assert_eq!(mark(s, &EDGES[0], [0.75, 0.25], 1), (120.0, BAND / 2.0));
        assert_eq!(mark(s, &EDGES[3], [0.5, 1.0], 1), (480.0 - BAND / 2.0, 300.0 - BAND));
    }

    #[test]
    fn a_dragged_boundary_stays_on_its_side_of_the_other() {
        let s = (0.0, 0.0, 480.0, 300.0);
        let top = &EDGES[0];
        assert_eq!(dragged(s, top, [1.0 / 3.0, 2.0 / 3.0], 0, 120.0, 0.0), 0.25);
        assert_eq!(dragged(s, top, [0.25, 0.5], 0, 400.0, 0.0), 0.5);
        assert_eq!(dragged(s, top, [0.25, 0.5], 1, 10.0, 0.0), 0.25);
        assert_eq!(dragged(s, top, [0.25, 0.5], 1, 900.0, 0.0), 1.0);
        assert_eq!(dragged(s, top, [1.0 / 3.0, 2.0 / 3.0], 0, 470.0, 0.0), 0.66, "a hundredth even at the other boundary");
        assert_eq!(dragged(s, top, [1.0 / 3.0, 2.0 / 3.0], 1, 5.0, 0.0), 0.34);
        let left = &EDGES[2];
        assert_eq!(dragged(s, left, [0.2, 0.8], 0, 0.0, 150.0), 0.5, "a side is measured between the top and the bottom");
    }

    #[test]
    fn of_two_marks_in_one_place_the_drags_way_takes_one() {
        assert_eq!(held([0.46, 0.46], 0, 30.0), 1);
        assert_eq!(held([0.46, 0.46], 0, -30.0), 0);
        assert_eq!(held([0.0, 0.0], 0, 12.0), 1, "both at the start can still part");
        assert_eq!(held([1.0, 1.0], 1, -12.0), 0);
        assert_eq!(held([0.3, 0.6], 1, -30.0), 1);
    }

    #[test]
    fn the_picture_has_every_zone_and_boundary() {
        let page = crate::pages::PAGES.iter().find(|p| p.id == "edges").unwrap();
        let zones = page.groups.iter().find(|g| is_zones(g)).unwrap();
        let drawn: Vec<&str> = EDGES.iter().flat_map(|e| e.zones).collect();
        assert_eq!(drawn, zones.keys);
        for key in EDGES.iter().flat_map(|e| e.bounds) {
            assert!(matches!(Knob::get(key).map(|k| k.kind), Some(Kind::Number { .. })), "{key}");
        }
    }

    #[test]
    fn the_zones_group_is_told_from_the_knobs() {
        let page = crate::pages::PAGES.iter().find(|p| p.id == "edges").unwrap();
        assert_eq!(page.groups.iter().filter(|g| is_zones(g)).count(), 1);
    }
}
