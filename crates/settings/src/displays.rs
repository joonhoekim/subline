//! 디스플레이: the displays as rectangles to drag into place (let go, one settles at the nearest
//! side of the others), and each display's resolution, refresh, scale, rotation and whether it
//! is on. With a monitor plugged in, how the displays go together: side by side, the monitors
//! mirroring the main display, or the monitors alone. Changes are applied by the compositor
//! (IPC `output-set`), which remembers them for the monitors plugged in, and are kept only when
//! confirmed within 15 seconds, as in GNOME.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

use adw::prelude::*;
use gtk::{gio, glib};
use subline_config::displays::{
    Transform,
    arrange::{self, Rect},
};
use subline_ipc::{ModeInfo, OutputChange, OutputInfo, Request, Response, Socket};

use crate::ui::Ui;

const KEEP_SECONDS: u32 = 15;
const REFRESH_EVERY: Duration = Duration::from_secs(2);
const SCALES: [f64; 9] = [1.0, 1.25, 1.5, 1.75, 2.0, 2.25, 2.5, 2.75, 3.0];
const TURNS: [(&str, &str); 4] = [("normal", "없음"), ("90", "90°"), ("180", "180°"), ("270", "270°")];
/// How near, on screen, an edge lines up with its neighbour's when let go.
const ALIGN_PX: f64 = 24.0;
const CANVAS_HEIGHT: i32 = 280;

/// One display as the compositor reports it, or as it is being edited.
#[derive(Debug, Clone, PartialEq)]
pub struct Screen {
    pub name: String,
    pub make: String,
    pub model: String,
    pub builtin: bool,
    pub primary: bool,
    pub enabled: bool,
    pub mode: [i32; 2],
    pub refresh: i32,
    pub scale: f64,
    pub transform: String,
    pub position: [i32; 2],
    pub modes: Vec<ModeInfo>,
    /// The display it shows, by name.
    pub mirror: Option<String>,
}

/// How the displays go together.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Join {
    /// Side by side, each with a place of its own.
    Extend,
    /// The others show the main display's picture.
    Mirror,
    /// The built-in panel off, the monitors side by side.
    External,
}

impl Join {
    pub const ALL: [Self; 3] = [Self::Extend, Self::Mirror, Self::External];

    pub fn label(self) -> &'static str {
        match self {
            Self::Extend => "확장",
            Self::Mirror => "거울",
            Self::External => "외부만",
        }
    }
}

impl Screen {
    pub fn of(o: &OutputInfo) -> Self {
        Self {
            name: o.name.clone(),
            make: o.make.clone(),
            model: o.model.clone(),
            builtin: o.builtin,
            primary: o.primary,
            enabled: o.enabled,
            mode: o.mode,
            refresh: o.refresh_mhz,
            scale: o.scale,
            transform: o.transform.clone(),
            position: [o.logical[0], o.logical[1]],
            modes: o.modes.clone(),
            mirror: o.mirror.clone(),
        }
    }

    /// On with a place of its own: drawn in the arrangement.
    pub fn placed(&self) -> bool {
        self.enabled && self.mirror.is_none()
    }

    /// Its size in the arrangement: the mode at its scale, turned.
    pub fn size(&self) -> (i32, i32) {
        let w = (self.mode[0] as f64 / self.scale).ceil() as i32;
        let h = (self.mode[1] as f64 / self.scale).ceil() as i32;
        match Transform::parse(&self.transform).is_some_and(Transform::sideways) {
            true => (h, w),
            false => (w, h),
        }
    }

    pub fn rect(&self) -> Rect {
        let (w, h) = self.size();
        Rect::new(self.position[0], self.position[1], w, h)
    }

    pub fn title(&self) -> String {
        match (self.make.as_str(), self.model.as_str()) {
            ("subline", "panel") | ("Unknown", _) | ("", _) => self.name.clone(),
            (make, model) => format!("{make} {model}"),
        }
    }
}

/// The sizes it can show, largest first.
pub fn sizes(modes: &[ModeInfo]) -> Vec<[i32; 2]> {
    let mut sizes: Vec<[i32; 2]> = Vec::new();
    for m in modes {
        if !sizes.contains(&m.size) {
            sizes.push(m.size);
        }
    }
    sizes.sort_by_key(|s| std::cmp::Reverse((s[0] as i64 * s[1] as i64, s[0])));
    sizes
}

/// The refresh rates it can show at `size`, highest first.
pub fn rates(modes: &[ModeInfo], size: [i32; 2]) -> Vec<i32> {
    let mut rates: Vec<i32> = modes.iter().filter(|m| m.size == size).map(|m| m.refresh_mhz).collect();
    rates.sort_unstable_by(|a, b| b.cmp(a));
    rates.dedup();
    rates
}

fn mode_text(size: [i32; 2], refresh: i32) -> String {
    format!("{}x{}@{}.{:03}", size[0], size[1], refresh / 1000, refresh % 1000)
}

/// The displays with a place of their own, settled side by side without overlap; the main one
/// holds still and the top left of them all is the origin, as the compositor will have them. A
/// mirror lies where what it shows does.
pub fn settle(screens: &mut [Screen]) {
    let on: Vec<usize> = (0..screens.len()).filter(|&i| screens[i].placed()).collect();
    let rects: Vec<Rect> = on.iter().map(|&i| screens[i].rect()).collect();
    for (&i, r) in on.iter().zip(arrange::settle(&rects)) {
        screens[i].position = [r.x, r.y];
    }
    for i in 0..screens.len() {
        if let Some(at) = screens[i].mirror.as_ref().and_then(|m| screens.iter().find(|s| s.name == *m)).map(|s| s.position) {
            screens[i].position = at;
        }
    }
}

/// Display `i` let go at `at`: at the nearest place beside the others, edges within `align`
/// lined up with a neighbour's.
pub fn drop_at(screens: &mut [Screen], i: usize, at: (i32, i32), align: i32) {
    let others: Vec<Rect> = (0..screens.len()).filter(|&j| j != i && screens[j].placed()).map(|j| screens[j].rect()).collect();
    let r = Rect { x: at.0, y: at.1, ..screens[i].rect() };
    let r = if others.is_empty() { r } else { arrange::snap(&others, r, align) };
    screens[i].position = [r.x, r.y];
    settle(screens);
}

/// A display turned on, or no longer mirroring, comes right of the others.
pub fn turn_on(screens: &mut [Screen], i: usize) {
    let right = screens.iter().filter(|s| s.placed()).map(|s| s.rect()).map(|r| r.x + r.w).max().unwrap_or(0);
    screens[i].enabled = true;
    screens[i].mirror = None;
    screens[i].position = [right, 0];
    settle(screens);
}

/// A display turned off; those that mirrored it get places of their own.
pub fn turn_off(screens: &mut [Screen], i: usize) {
    screens[i].enabled = false;
    screens[i].mirror = None;
    let name = screens[i].name.clone();
    for j in 0..screens.len() {
        if screens[j].mirror.as_ref() == Some(&name) {
            turn_on(screens, j);
        }
    }
    settle(screens);
}

/// How the displays go together now; None with no monitor plugged in.
pub fn join_of(screens: &[Screen]) -> Option<Join> {
    if screens.len() < 2 {
        return None;
    }
    Some(match () {
        _ if screens.iter().any(|s| s.enabled && s.mirror.is_some()) => Join::Mirror,
        _ if screens.iter().any(|s| s.builtin && !s.enabled) && screens.iter().any(|s| !s.builtin && s.enabled) => Join::External,
        _ => Join::Extend,
    })
}

/// The ways the displays can go together: the monitors alone only beside a built-in panel.
pub fn joins(screens: &[Screen]) -> Vec<Join> {
    match screens.len() < 2 {
        true => Vec::new(),
        false => Join::ALL.into_iter().filter(|j| *j != Join::External || screens.iter().any(|s| s.builtin)).collect(),
    }
}

/// The display the others mirror: the built-in panel, else the main display.
fn main_screen(screens: &[Screen]) -> Option<usize> {
    screens.iter().position(|s| s.builtin).or_else(|| screens.iter().position(|s| s.primary)).or((!screens.is_empty()).then_some(0))
}

/// Every display set up to go together as `join` asks.
pub fn join(screens: &mut [Screen], join: Join) {
    let Some(main) = main_screen(screens) else { return };
    match join {
        Join::Extend | Join::External => {
            for i in 0..screens.len() {
                let off = join == Join::External && screens[i].builtin;
                if off {
                    screens[i].enabled = false;
                    screens[i].mirror = None;
                } else if !screens[i].placed() {
                    turn_on(screens, i);
                }
            }
        }
        Join::Mirror => {
            let name = screens[main].name.clone();
            if !screens[main].placed() {
                turn_on(screens, main);
            }
            for (i, s) in screens.iter_mut().enumerate() {
                if i != main {
                    s.enabled = true;
                    s.mirror = Some(name.clone());
                }
            }
        }
    }
    settle(screens);
}

/// What to ask of the compositor to go from `before` to `after`. Once one display moves,
/// every display that is on is given its place.
pub fn changes(before: &[Screen], after: &[Screen]) -> Vec<OutputChange> {
    let moved = after.iter().filter(|a| a.placed()).any(|a| before.iter().find(|b| b.name == a.name).is_none_or(|b| !b.placed() || b.position != a.position));
    after
        .iter()
        .filter_map(|a| {
            let b = before.iter().find(|b| b.name == a.name)?;
            let mut c = OutputChange { name: a.name.clone(), ..Default::default() };
            if a.enabled != b.enabled {
                c.enabled = Some(a.enabled);
            }
            if a.enabled {
                if (a.mode, a.refresh) != (b.mode, b.refresh) || !b.enabled {
                    c.mode = Some(mode_text(a.mode, a.refresh));
                }
                if (a.scale - b.scale).abs() > 1e-6 {
                    c.scale = Some(a.scale);
                }
                if a.transform != b.transform {
                    c.transform = Some(a.transform.clone());
                }
                if a.mirror != b.mirror {
                    c.mirror = Some(a.mirror.clone().unwrap_or_default());
                }
                if moved && a.placed() {
                    c.position = Some(a.position);
                }
            }
            (c != OutputChange { name: a.name.clone(), ..Default::default() }).then_some(c)
        })
        .collect()
}

/// Everything as it was in `before`, for going back. The panel's rotation is the sensor's.
pub fn restore(before: &[Screen]) -> Vec<OutputChange> {
    before
        .iter()
        .map(|b| OutputChange {
            name: b.name.clone(),
            enabled: Some(b.enabled),
            mode: b.enabled.then(|| mode_text(b.mode, b.refresh)),
            scale: b.enabled.then_some(b.scale),
            transform: (b.enabled && !b.builtin).then(|| b.transform.clone()),
            position: b.placed().then_some(b.position),
            mirror: (b.enabled && !b.builtin).then(|| b.mirror.clone().unwrap_or_default()),
        })
        .collect()
}

/// How the arrangement is drawn: logical pixels scaled down and centred.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fit {
    pub scale: f64,
    pub x: f64,
    pub y: f64,
}

impl Fit {
    pub fn new(rects: &[Rect], width: f64, height: f64, margin: f64) -> Self {
        let x0 = rects.iter().map(|r| r.x).min().unwrap_or(0) as f64;
        let y0 = rects.iter().map(|r| r.y).min().unwrap_or(0) as f64;
        let w = (rects.iter().map(|r| r.x + r.w).max().unwrap_or(1) as f64 - x0).max(1.0);
        let h = (rects.iter().map(|r| r.y + r.h).max().unwrap_or(1) as f64 - y0).max(1.0);
        let scale = ((width - 2.0 * margin) / w).min((height - 2.0 * margin) / h).max(0.01);
        Self { scale, x: (width - w * scale) / 2.0 - x0 * scale, y: (height - h * scale) / 2.0 - y0 * scale }
    }

    pub fn to_screen(&self, r: &Rect) -> (f64, f64, f64, f64) {
        (self.x + r.x as f64 * self.scale, self.y + r.y as f64 * self.scale, r.w as f64 * self.scale, r.h as f64 * self.scale)
    }
}

pub fn outputs() -> Result<Vec<OutputInfo>, String> {
    let mut socket = Socket::connect().map_err(|e| e.to_string())?;
    match socket.send(&Request::Outputs).map_err(|e| e.to_string())? {
        Ok(Response::Outputs(o)) => Ok(o.outputs),
        Ok(other) => Err(format!("{other:?}")),
        Err(err) => Err(err),
    }
}

fn output_set(changes: Vec<OutputChange>) -> Result<Vec<OutputInfo>, String> {
    let mut socket = Socket::connect().map_err(|e| e.to_string())?;
    match socket.send(&Request::OutputSet(changes)).map_err(|e| e.to_string())? {
        Ok(Response::Outputs(o)) => Ok(o.outputs),
        Ok(other) => Err(format!("{other:?}")),
        Err(err) => Err(err),
    }
}

struct Drag {
    i: usize,
    start: [i32; 2],
    fit: Fit,
}

struct Page {
    ui: Ui,
    page: adw::PreferencesPage,
    canvas: gtk::DrawingArea,
    status: adw::ActionRow,
    join: adw::ComboRow,
    /// The rows are being set to what is edited, not edited.
    updating: Cell<bool>,
    apply: gtk::Button,
    reset: gtk::Button,
    groups: RefCell<Vec<adw::PreferencesGroup>>,
    /// As the compositor has them.
    current: RefCell<Vec<Screen>>,
    /// As they are being edited.
    pending: RefCell<Vec<Screen>>,
    drag: RefCell<Option<Drag>>,
    /// Asking whether to keep what was applied.
    asking: Cell<bool>,
}

pub fn page(ui: &Ui) -> adw::PreferencesPage {
    let page = adw::PreferencesPage::new();
    let arrangement = adw::PreferencesGroup::new();
    arrangement.set_title("배치");
    arrangement.set_description(Some("끌어 옮기면 가장 가까운 변에 붙는다"));
    let canvas = gtk::DrawingArea::new();
    canvas.set_content_height(CANVAS_HEIGHT);
    canvas.set_hexpand(true);
    let frame = gtk::Frame::new(None);
    frame.set_child(Some(&canvas));
    arrangement.add(&frame);
    let join = adw::ComboRow::new();
    join.set_title("모드");
    join.set_subtitle("모니터를 화면 옆에 붙일지, 같은 화면을 보일지, 모니터만 쓸지");
    join.set_visible(false);
    arrangement.add(&join);
    let status = adw::ActionRow::new();
    status.set_title("디스플레이를 읽지 못했다");
    status.set_visible(false);
    arrangement.add(&status);
    page.add(&arrangement);

    let bar = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    bar.set_valign(gtk::Align::End);
    let reset = gtk::Button::with_label("되돌리기");
    reset.add_css_class("pill");
    let apply = gtk::Button::with_label("적용");
    apply.add_css_class("pill");
    apply.add_css_class("suggested-action");
    bar.append(&reset);
    bar.append(&apply);
    arrangement.set_header_suffix(Some(&bar));

    let this = Rc::new(Page {
        ui: ui.clone(),
        page: page.clone(),
        canvas: canvas.clone(),
        status,
        join: join.clone(),
        updating: Cell::new(false),
        apply: apply.clone(),
        reset: reset.clone(),
        groups: RefCell::default(),
        current: RefCell::default(),
        pending: RefCell::default(),
        drag: RefCell::default(),
        asking: Cell::new(false),
    });
    {
        let weak = Rc::downgrade(&this);
        canvas.set_draw_func(move |area, cr, w, h| {
            if let Some(this) = weak.upgrade() {
                this.draw(area, cr, w as f64, h as f64);
            }
        });
    }
    let drag = gtk::GestureDrag::new();
    {
        let weak = Rc::downgrade(&this);
        drag.connect_drag_begin(move |_, x, y| {
            if let Some(this) = weak.upgrade() {
                this.drag_begin(x, y);
            }
        });
    }
    {
        let weak = Rc::downgrade(&this);
        drag.connect_drag_update(move |_, dx, dy| {
            if let Some(this) = weak.upgrade() {
                this.drag_to(dx, dy, false);
            }
        });
    }
    {
        let weak = Rc::downgrade(&this);
        drag.connect_drag_end(move |_, dx, dy| {
            if let Some(this) = weak.upgrade() {
                this.drag_to(dx, dy, true);
            }
        });
    }
    canvas.add_controller(drag);
    {
        let weak = Rc::downgrade(&this);
        join.connect_selected_notify(move |row| {
            let Some(this) = weak.upgrade() else { return };
            if this.updating.get() {
                return;
            }
            let ways = joins(&this.pending.borrow());
            let Some(&way) = ways.get(row.selected() as usize) else { return };
            if join_of(&this.pending.borrow()) == Some(way) {
                return;
            }
            self::join(&mut this.pending.borrow_mut(), way);
            this.edited_now(true);
        });
    }
    {
        let this = this.clone();
        apply.connect_clicked(move |_| this.clone().apply());
    }
    {
        let this = this.clone();
        reset.connect_clicked(move |_| {
            let current = this.current.borrow().clone();
            this.pending.replace(current);
            this.rebuild();
        });
    }
    {
        let this = this.clone();
        page.connect_map(move |_| this.clone().read());
    }
    {
        let weak = Rc::downgrade(&this);
        glib::timeout_add_local(REFRESH_EVERY, move || {
            let Some(this) = weak.upgrade() else { return glib::ControlFlow::Break };
            if this.page.is_mapped() && !this.asking.get() && !this.edited() && this.drag.borrow().is_none() {
                this.read();
            }
            glib::ControlFlow::Continue
        });
    }
    page
}

impl Page {
    fn edited(&self) -> bool {
        !changes(&self.current.borrow(), &self.pending.borrow()).is_empty()
    }

    /// Reads the displays again; shown anew only if they changed.
    fn read(self: Rc<Self>) {
        glib::spawn_future_local(async move {
            let result = gio::spawn_blocking(outputs).await.unwrap_or_else(|_| Err("읽다가 멈췄다".into()));
            self.show(result);
        });
    }

    fn show(self: &Rc<Self>, result: Result<Vec<OutputInfo>, String>) {
        match result {
            Ok(outputs) => {
                self.status.set_visible(false);
                let screens: Vec<Screen> = outputs.iter().map(Screen::of).collect();
                if *self.current.borrow() != screens || self.groups.borrow().is_empty() {
                    self.current.replace(screens.clone());
                    self.pending.replace(screens);
                    self.rebuild();
                }
            }
            Err(err) => {
                self.status.set_subtitle(&glib::markup_escape_text(&format!("subline에 묻지 못했다: {err}")));
                self.status.set_visible(true);
            }
        }
    }

    /// The groups of rows made anew from what is being edited.
    fn rebuild(self: &Rc<Self>) {
        for g in self.groups.borrow_mut().drain(..) {
            self.page.remove(&g);
        }
        let pending = self.pending.borrow().clone();
        let ways = joins(&pending);
        self.updating.set(true);
        let labels: Vec<&str> = ways.iter().map(|j| j.label()).collect();
        self.join.set_model(Some(&gtk::StringList::new(&labels)));
        if let Some(i) = join_of(&pending).and_then(|j| ways.iter().position(|w| *w == j)) {
            self.join.set_selected(i as u32);
        }
        self.join.set_visible(!ways.is_empty());
        self.updating.set(false);
        let on = pending.iter().filter(|s| s.placed()).count();
        let mut groups = Vec::new();
        for (i, s) in pending.iter().enumerate() {
            let g = self.group(i, s, on);
            groups.push(g);
        }
        for g in &groups {
            self.page.add(g);
        }
        self.groups.replace(groups);
        self.canvas.queue_draw();
        self.buttons();
    }

    fn buttons(&self) {
        let edited = self.edited();
        self.apply.set_sensitive(edited && !self.asking.get());
        self.reset.set_sensitive(edited && !self.asking.get());
    }

    /// Something edited: the others settle, the canvas and buttons follow; `rows` when the
    /// rows themselves change (the rates of another size, a display turned on or off).
    fn edited_now(self: &Rc<Self>, rows: bool) {
        settle(&mut self.pending.borrow_mut());
        self.canvas.queue_draw();
        self.buttons();
        if rows {
            let this = self.clone();
            glib::idle_add_local_once(move || this.rebuild());
        }
    }

    fn group(self: &Rc<Self>, i: usize, s: &Screen, on: usize) -> adw::PreferencesGroup {
        let g = adw::PreferencesGroup::new();
        g.set_title(&glib::markup_escape_text(&s.title()));
        let mut about = vec![s.name.clone()];
        if s.builtin {
            about.push("내장".into());
        }
        if s.primary {
            about.push("주 디스플레이".into());
        }
        g.set_description(Some(&about.join(" · ")));

        let power = adw::SwitchRow::new();
        power.set_title("켜기");
        power.set_active(s.enabled);
        if s.placed() && on == 1 {
            power.set_sensitive(false);
            power.set_subtitle("디스플레이 하나는 켜 둔다");
        }
        {
            let this = self.clone();
            power.connect_active_notify(move |row| {
                let mut pending = this.pending.borrow_mut();
                if pending[i].enabled == row.is_active() {
                    return;
                }
                match row.is_active() {
                    true => turn_on(&mut pending, i),
                    false => turn_off(&mut pending, i),
                }
                drop(pending);
                this.edited_now(true);
            });
        }
        g.add(&power);
        if !s.enabled {
            return g;
        }
        if let Some(source) = &s.mirror {
            let shows = adw::ActionRow::new();
            shows.set_title("거울");
            let title = self.pending.borrow().iter().find(|o| o.name == *source).map_or_else(|| source.clone(), Screen::title);
            shows.set_subtitle(&glib::markup_escape_text(&format!("{title}의 화면을 비율대로 보인다")));
            g.add(&shows);
        }

        let sizes = sizes(&s.modes);
        let preferred: Vec<[i32; 2]> = s.modes.iter().filter(|m| m.preferred).map(|m| m.size).collect();
        let labels: Vec<String> = sizes.iter().map(|z| format!("{} × {}{}", z[0], z[1], if preferred.contains(z) { " (권장)" } else { "" })).collect();
        let resolution = combo("해상도", &labels, sizes.iter().position(|z| *z == s.mode));
        {
            let this = self.clone();
            resolution.connect_selected_notify(move |row| {
                let Some(&size) = sizes.get(row.selected() as usize) else { return };
                let mut pending = this.pending.borrow_mut();
                if pending[i].mode == size {
                    return;
                }
                let rates = rates(&pending[i].modes, size);
                let refresh = pending[i].refresh;
                pending[i].refresh = rates.iter().copied().find(|&r| r == refresh).or(rates.first().copied()).unwrap_or(refresh);
                pending[i].mode = size;
                drop(pending);
                this.edited_now(true);
            });
        }
        g.add(&resolution);

        let rates = rates(&s.modes, s.mode);
        let labels: Vec<String> = rates.iter().map(|r| format!("{:.2} Hz", *r as f64 / 1000.0)).collect();
        let refresh = combo("주사율", &labels, rates.iter().position(|r| *r == s.refresh));
        refresh.set_sensitive(rates.len() > 1);
        {
            let this = self.clone();
            refresh.connect_selected_notify(move |row| {
                let Some(&rate) = rates.get(row.selected() as usize) else { return };
                if this.pending.borrow()[i].refresh == rate {
                    return;
                }
                this.pending.borrow_mut()[i].refresh = rate;
                this.edited_now(false);
            });
        }
        g.add(&refresh);

        let mut scales = SCALES.to_vec();
        if !scales.iter().any(|x| (x - s.scale).abs() < 1e-6) {
            scales.push(s.scale);
            scales.sort_by(f64::total_cmp);
        }
        let labels: Vec<String> = scales.iter().map(|x| format!("{}%", (x * 100.0).round())).collect();
        let scale = combo("배율", &labels, scales.iter().position(|x| (x - s.scale).abs() < 1e-6));
        scale.set_subtitle("글자와 버튼의 크기");
        scale.set_visible(s.mirror.is_none());
        {
            let this = self.clone();
            scale.connect_selected_notify(move |row| {
                let Some(&x) = scales.get(row.selected() as usize) else { return };
                if (this.pending.borrow()[i].scale - x).abs() < 1e-6 {
                    return;
                }
                this.pending.borrow_mut()[i].scale = x;
                this.edited_now(false);
            });
        }
        g.add(&scale);

        if s.builtin {
            let turn = adw::ActionRow::new();
            turn.set_title("회전");
            turn.set_subtitle("기기를 돌리면 따라 돈다. control center에서 잠근다");
            g.add(&turn);
        } else {
            let mut turns: Vec<(String, String)> = TURNS.iter().map(|(n, l)| (n.to_string(), l.to_string())).collect();
            if !turns.iter().any(|(n, _)| *n == s.transform) {
                turns.push((s.transform.clone(), format!("뒤집힘 ({})", s.transform)));
            }
            let labels: Vec<String> = turns.iter().map(|(_, l)| l.clone()).collect();
            let turn = combo("회전", &labels, turns.iter().position(|(n, _)| *n == s.transform));
            {
                let this = self.clone();
                turn.connect_selected_notify(move |row| {
                    let Some((name, _)) = turns.get(row.selected() as usize) else { return };
                    if this.pending.borrow()[i].transform == *name {
                        return;
                    }
                    this.pending.borrow_mut()[i].transform = name.clone();
                    this.edited_now(false);
                });
            }
            g.add(&turn);
        }
        g
    }

    fn fit(&self, width: f64, height: f64) -> Fit {
        let rects: Vec<Rect> = self.pending.borrow().iter().filter(|s| s.placed()).map(Screen::rect).collect();
        Fit::new(&rects, width, height, 24.0)
    }

    fn draw(&self, area: &gtk::DrawingArea, cr: &gtk::cairo::Context, width: f64, height: f64) {
        let fit = self.drag.borrow().as_ref().map(|d| d.fit).unwrap_or_else(|| self.fit(width, height));
        let fg = area.color();
        let (r, g, b) = (fg.red() as f64, fg.green() as f64, fg.blue() as f64);
        let dragged = self.drag.borrow().as_ref().map(|d| d.i);
        let pending = self.pending.borrow();
        let mut order: Vec<usize> = (0..pending.len()).filter(|&i| pending[i].placed()).collect();
        order.sort_by_key(|&i| Some(i) == dragged);
        for i in order {
            let s = &pending[i];
            let (x, y, w, h) = fit.to_screen(&s.rect());
            let (x, y, w, h) = (x + 2.0, y + 2.0, w - 4.0, h - 4.0);
            rounded(cr, x, y, w, h, 8.0);
            match Some(i) == dragged {
                true => cr.set_source_rgba(0.21, 0.52, 0.89, 0.45),
                false => cr.set_source_rgba(r, g, b, 0.10),
            }
            let _ = cr.fill_preserve();
            match s.primary {
                true => cr.set_source_rgba(0.21, 0.52, 0.89, 0.9),
                false => cr.set_source_rgba(r, g, b, 0.45),
            }
            cr.set_line_width(2.0);
            let _ = cr.stroke();
            cr.set_source_rgba(r, g, b, 0.9);
            cr.select_font_face("Sans", gtk::cairo::FontSlant::Normal, gtk::cairo::FontWeight::Bold);
            cr.set_font_size(15.0);
            let mirrors = pending.iter().filter(|m| m.enabled && m.mirror.as_ref() == Some(&s.name)).map(|m| m.name.as_str());
            centred(cr, &std::iter::once(s.name.as_str()).chain(mirrors).collect::<Vec<_>>().join(" = "), x + w / 2.0, y + h / 2.0 - 4.0);
            cr.select_font_face("Sans", gtk::cairo::FontSlant::Normal, gtk::cairo::FontWeight::Normal);
            cr.set_font_size(12.0);
            centred(cr, &format!("{}×{}", s.mode[0], s.mode[1]), x + w / 2.0, y + h / 2.0 + 14.0);
        }
    }

    fn drag_begin(&self, x: f64, y: f64) {
        if self.asking.get() {
            return;
        }
        let fit = self.fit(self.canvas.width() as f64, self.canvas.height() as f64);
        let pending = self.pending.borrow();
        let hit = (0..pending.len()).rev().filter(|&i| pending[i].placed()).find(|&i| {
            let (sx, sy, w, h) = fit.to_screen(&pending[i].rect());
            x >= sx && x <= sx + w && y >= sy && y <= sy + h
        });
        if pending.iter().filter(|s| s.placed()).count() < 2 {
            return;
        }
        if let Some(i) = hit {
            self.drag.replace(Some(Drag { i, start: pending[i].position, fit }));
        }
    }

    fn drag_to(&self, dx: f64, dy: f64, end: bool) {
        let Some((i, start, fit)) = self.drag.borrow().as_ref().map(|d| (d.i, d.start, d.fit)) else { return };
        let at = ((start[0] as f64 + dx / fit.scale).round() as i32, (start[1] as f64 + dy / fit.scale).round() as i32);
        if end {
            self.drag.replace(None);
            drop_at(&mut self.pending.borrow_mut(), i, at, (ALIGN_PX / fit.scale).round() as i32);
            self.buttons();
        } else {
            self.pending.borrow_mut()[i].position = [at.0, at.1];
        }
        self.canvas.queue_draw();
    }

    fn apply(self: Rc<Self>) {
        let before = self.current.borrow().clone();
        let asked = changes(&before, &self.pending.borrow());
        if asked.is_empty() {
            return;
        }
        self.asking.set(true);
        self.buttons();
        glib::spawn_future_local(async move {
            let result = gio::spawn_blocking(move || output_set(asked)).await.unwrap_or_else(|_| Err("적용하다 멈췄다".into()));
            match result {
                Ok(outputs) => {
                    self.current.replace(Vec::new());
                    self.show(Ok(outputs));
                    self.keep_or_revert(before);
                }
                Err(err) => {
                    self.asking.set(false);
                    self.ui.toast(&format!("적용하지 못했다: {err}"));
                    self.current.replace(Vec::new());
                    self.clone().read();
                }
            }
        });
    }

    /// Asks whether to keep what was applied; without an answer it goes back after a while.
    fn keep_or_revert(self: &Rc<Self>, before: Vec<Screen>) {
        let body = |n: u32| format!("{n}초 뒤 이전 설정으로 돌아간다.");
        let dialog = self.ui.dialog("이 디스플레이 설정을 유지할까?", &body(KEEP_SECONDS));
        dialog.add_responses(&[("revert", "되돌리기"), ("keep", "유지")]);
        dialog.set_response_appearance("keep", adw::ResponseAppearance::Suggested);
        dialog.set_default_response(Some("keep"));
        dialog.set_close_response("revert");
        let done = Rc::new(Cell::new(false));
        let finish = {
            let (this, done) = (self.clone(), done.clone());
            move |keep: bool| {
                if done.replace(true) {
                    return;
                }
                this.asking.set(false);
                if keep {
                    this.buttons();
                    return;
                }
                let back = restore(&before);
                let this = this.clone();
                glib::spawn_future_local(async move {
                    let result = gio::spawn_blocking(move || output_set(back)).await.unwrap_or_else(|_| Err("되돌리다 멈췄다".into()));
                    if let Err(err) = &result {
                        this.ui.toast(&format!("되돌리지 못했다: {err}"));
                    }
                    this.current.replace(Vec::new());
                    this.clone().read();
                });
            }
        };
        {
            let finish = finish.clone();
            dialog.connect_response(None, move |_, response| finish(response == "keep"));
        }
        let left = Cell::new(KEEP_SECONDS);
        let weak = dialog.downgrade();
        glib::timeout_add_seconds_local(1, move || {
            if done.get() {
                return glib::ControlFlow::Break;
            }
            let n = left.get().saturating_sub(1);
            left.set(n);
            let Some(dialog) = weak.upgrade() else { return glib::ControlFlow::Break };
            if n == 0 {
                finish(false);
                dialog.force_close();
                return glib::ControlFlow::Break;
            }
            dialog.set_body(&body(n));
            glib::ControlFlow::Continue
        });
        self.ui.present(&dialog);
    }
}

fn combo(title: &str, labels: &[String], selected: Option<usize>) -> adw::ComboRow {
    let row = adw::ComboRow::new();
    row.set_title(title);
    let list = gtk::StringList::new(&labels.iter().map(String::as_str).collect::<Vec<_>>());
    row.set_model(Some(&list));
    if let Some(i) = selected {
        row.set_selected(i as u32);
    }
    row
}

fn rounded(cr: &gtk::cairo::Context, x: f64, y: f64, w: f64, h: f64, r: f64) {
    let r = r.min(w / 2.0).min(h / 2.0).max(0.0);
    let pi = std::f64::consts::PI;
    cr.new_sub_path();
    cr.arc(x + w - r, y + r, r, -pi / 2.0, 0.0);
    cr.arc(x + w - r, y + h - r, r, 0.0, pi / 2.0);
    cr.arc(x + r, y + h - r, r, pi / 2.0, pi);
    cr.arc(x + r, y + r, r, pi, 1.5 * pi);
    cr.close_path();
}

fn centred(cr: &gtk::cairo::Context, text: &str, x: f64, y: f64) {
    if let Ok(e) = cr.text_extents(text) {
        cr.move_to(x - e.width() / 2.0 - e.x_bearing(), y);
        let _ = cr.show_text(text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mode(w: i32, h: i32, hz: i32, preferred: bool) -> ModeInfo {
        ModeInfo { size: [w, h], refresh_mhz: hz * 1000, preferred }
    }

    fn screen(name: &str, mode: [i32; 2], scale: f64, position: [i32; 2]) -> Screen {
        Screen {
            name: name.into(),
            make: "Unknown".into(),
            model: "Unknown".into(),
            builtin: false,
            primary: false,
            enabled: true,
            mode,
            refresh: 60000,
            scale,
            transform: "normal".into(),
            position,
            modes: vec![mode_info(mode)],
            mirror: None,
        }
    }

    fn mode_info(size: [i32; 2]) -> ModeInfo {
        ModeInfo { size, refresh_mhz: 60000, preferred: true }
    }

    #[test]
    fn modes_group_by_size_then_rate() {
        let modes = [mode(1920, 1080, 60, true), mode(3840, 2160, 30, false), mode(1920, 1080, 144, false), mode(1280, 720, 60, false), mode(3840, 2160, 60, false)];
        assert_eq!(sizes(&modes), [[3840, 2160], [1920, 1080], [1280, 720]]);
        assert_eq!(rates(&modes, [1920, 1080]), [144000, 60000]);
        assert_eq!(rates(&modes, [800, 600]), Vec::<i32>::new());
    }

    #[test]
    fn size_follows_scale_and_rotation() {
        let mut s = screen("DP-1", [3840, 2160], 1.5, [0, 0]);
        assert_eq!(s.size(), (2560, 1440));
        s.transform = "90".into();
        assert_eq!(s.size(), (1440, 2560));
        s.scale = 1.25;
        s.transform = "flipped-270".into();
        assert_eq!(s.size(), (1728, 3072));
    }

    #[test]
    fn a_display_let_go_snaps_beside_without_overlap() {
        let mut screens = vec![screen("eDP-1", [1520, 952], 1.0, [0, 0]), screen("DP-1", [1920, 1080], 1.0, [1520, 0])];
        screens[0].primary = true;
        drop_at(&mut screens, 1, (-1900, 30), 48);
        assert_eq!(screens[1].position, [0, 0], "left of the panel, tops lined up, the origin its top left");
        assert_eq!(screens[0].position, [1920, 0]);
        let mut screens = vec![screen("eDP-1", [1520, 952], 1.0, [0, 0]), screen("DP-1", [1920, 1080], 1.0, [1520, 0])];
        drop_at(&mut screens, 1, (1400, 200), 0);
        assert_eq!(screens[1].position, [1520, 200], "over the panel: out to its nearest side");
        assert_eq!(screens[0].position, [0, 0]);
        let r = (screens[0].rect(), screens[1].rect());
        assert!(!arrange::overlaps(&r.0, &r.1) && arrange::touches(&r.0, &r.1));
    }

    #[test]
    fn a_scale_change_keeps_them_side_by_side() {
        let mut screens = vec![screen("eDP-1", [1520, 952], 1.0, [0, 0]), screen("DP-1", [1920, 1080], 1.0, [1520, 0])];
        screens[0].scale = 0.5;
        settle(&mut screens);
        let (panel, monitor) = (screens[0].rect(), screens[1].rect());
        assert!(!arrange::overlaps(&panel, &monitor) && arrange::touches(&panel, &monitor), "{panel:?} {monitor:?}");
        assert_eq!((monitor.x, monitor.y + monitor.h), (1520, panel.y), "out of the way of the bigger panel at its nearest side, above");
    }

    #[test]
    fn turned_on_it_comes_right_of_the_others() {
        let mut screens = vec![screen("eDP-1", [1520, 952], 1.0, [0, 0]), screen("DP-1", [1920, 1080], 1.0, [0, 0])];
        screens[1].enabled = false;
        turn_on(&mut screens, 1);
        assert_eq!(screens[1].position, [1520, 0]);
    }

    #[test]
    fn only_what_changed_is_asked() {
        let before = vec![screen("eDP-1", [1520, 952], 1.0, [0, 0]), screen("DP-1", [1920, 1080], 1.0, [1520, 0])];
        assert!(changes(&before, &before).is_empty());
        let mut after = before.clone();
        after[1].scale = 1.5;
        assert_eq!(changes(&before, &after), [OutputChange { name: "DP-1".into(), scale: Some(1.5), ..Default::default() }]);
        after[1].position = [0, 952];
        let asked = changes(&before, &after);
        assert_eq!(asked.len(), 2, "a move places every display");
        assert_eq!(asked[0].position, Some([0, 0]));
        after[1].enabled = false;
        assert_eq!(changes(&before, &after), [OutputChange { name: "DP-1".into(), enabled: Some(false), ..Default::default() }]);
    }

    #[test]
    fn going_back_sets_everything_as_it_was() {
        let mut before = vec![screen("eDP-1", [1520, 952], 2.0, [0, 0]), screen("DP-1", [1920, 1080], 1.0, [760, 0])];
        before[0].builtin = true;
        before[1].enabled = false;
        let back = restore(&before);
        assert_eq!(back[0].transform, None, "the panel's rotation is the sensor's");
        assert_eq!(back[0].mode.as_deref(), Some("1520x952@60.000"));
        assert_eq!(back[0].scale, Some(2.0));
        assert_eq!(back[1], OutputChange { name: "DP-1".into(), enabled: Some(false), ..Default::default() });
    }

    fn tablet() -> Vec<Screen> {
        let mut screens = vec![screen("eDP-1", [1520, 952], 1.0, [0, 0]), screen("DP-1", [1920, 1080], 1.0, [1520, 0])];
        screens[0].builtin = true;
        screens[0].primary = true;
        screens
    }

    #[test]
    fn the_ways_to_go_together_with_a_monitor() {
        let mut alone = tablet();
        alone.truncate(1);
        assert_eq!(joins(&alone), [], "nothing to choose without a monitor");
        assert_eq!(join_of(&alone), None);
        assert_eq!(joins(&tablet()), Join::ALL);
        assert_eq!(join_of(&tablet()), Some(Join::Extend));
        let desk = vec![screen("DP-1", [1920, 1080], 1.0, [0, 0]), screen("DP-2", [1920, 1080], 1.0, [1920, 0])];
        assert_eq!(joins(&desk), [Join::Extend, Join::Mirror], "the monitors alone only beside a panel");
    }

    #[test]
    fn mirroring_and_back() {
        let before = tablet();
        let mut after = before.clone();
        join(&mut after, Join::Mirror);
        assert_eq!(join_of(&after), Some(Join::Mirror));
        assert_eq!(after[1].mirror.as_deref(), Some("eDP-1"));
        assert_eq!(after[1].position, [0, 0], "it lies where the panel does");
        assert_eq!(changes(&before, &after), [OutputChange { name: "DP-1".into(), mirror: Some("eDP-1".into()), ..Default::default() }]);
        assert_eq!(restore(&before)[1].mirror.as_deref(), Some(""), "going back stops it mirroring");

        let mirrored = after.clone();
        join(&mut after, Join::Extend);
        assert_eq!(after, before, "right of the panel again");
        assert_eq!(changes(&mirrored, &after)[1].mirror.as_deref(), Some(""));
    }

    #[test]
    fn the_monitor_alone() {
        let before = tablet();
        let mut after = before.clone();
        join(&mut after, Join::External);
        assert_eq!(join_of(&after), Some(Join::External));
        assert!(!after[0].enabled && after[1].enabled);
        assert_eq!(after[1].position, [0, 0], "the monitor alone at the origin");
        let asked = changes(&before, &after);
        assert_eq!(asked[0], OutputChange { name: "eDP-1".into(), enabled: Some(false), ..Default::default() });
        assert_eq!(asked[1].position, Some([0, 0]));
        join(&mut after, Join::Mirror);
        assert!(after[0].enabled && after[1].mirror.as_deref() == Some("eDP-1"), "mirroring brings the panel back");
    }

    #[test]
    fn turning_off_what_is_mirrored_gives_the_mirror_a_place() {
        let mut screens = tablet();
        screens.push(screen("DP-2", [1280, 720], 1.0, [0, 0]));
        join(&mut screens, Join::Mirror);
        screens[0].builtin = false;
        turn_off(&mut screens, 0);
        assert!(screens[1].placed() && screens[2].placed());
        assert_eq!((screens[1].position, screens[2].position), ([0, 0], [1920, 0]));
    }

    #[test]
    fn the_arrangement_fits_the_canvas() {
        let rects = [Rect::new(0, 0, 1000, 500), Rect::new(1000, 0, 1000, 500)];
        let fit = Fit::new(&rects, 420.0, 300.0, 10.0);
        assert_eq!(fit.scale, 0.2);
        assert_eq!(fit.to_screen(&rects[0]), (10.0, 100.0, 200.0, 100.0), "centred top to bottom");
        assert_eq!(fit.to_screen(&rects[1]).0, 210.0);
    }
}
