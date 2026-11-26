//! 디스플레이: the displays as rectangles to drag into place (let go, one settles at the nearest
//! side of the others), and each display's resolution, refresh, scale, rotation and whether it
//! is on. With a monitor plugged in, how the displays go together: side by side, the monitors
//! mirroring the main display, or the monitors alone, and which display an external touchscreen
//! lies on (`[touch] output` of the file, written at once). Changes are applied by the compositor
//! (IPC `output-set`), which remembers them for the monitors plugged in, and are kept only when
//! confirmed within 15 seconds, as in GNOME.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

use adw::prelude::*;
use gtk::glib;
use subline_config::displays::arrange::Rect;
use subline_i18n::tr;
use subline_ipc::{OutputInfo, Request, Response};

use crate::{file::Shared, ipc, pages::PageCtx, ui::Ui, widgets::combo_row};

mod model;

use model::*;

const REFRESH_EVERY: Duration = Duration::from_secs(2);
const TURNS: [&str; 4] = ["normal", "90", "180", "270"];
/// How near, on screen, an edge lines up with its neighbour's when let go.
const ALIGN_PX: f64 = 24.0;
const CANVAS_HEIGHT: i32 = 280;

/// The displays after a request that answers with them.
async fn outputs(request: Request) -> Result<Vec<OutputInfo>, String> {
    match ipc::ask_async(request).await? {
        Response::Outputs(o) => Ok(o.outputs),
        other => Err(ipc::unexpected(other)),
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
    file: Shared,
    touch: adw::ComboRow,
    /// What each entry of `touch` writes: nothing for the first, then a connector's name, and
    /// last what the file has when that is no connector here.
    touch_outputs: RefCell<Vec<String>>,
    /// The rows are being set to what is edited, not edited.
    filling: Cell<bool>,
    apply: gtk::Button,
    reset: gtk::Button,
    groups: RefCell<Vec<adw::PreferencesGroup>>,
    /// The knob groups kept after the displays' own.
    tail: Vec<adw::PreferencesGroup>,
    /// As the compositor has them.
    current: RefCell<Vec<Display>>,
    /// As they are being edited.
    pending: RefCell<Vec<Display>>,
    drag: RefCell<Option<Drag>>,
    /// Asking whether to keep what was applied.
    asking: Cell<bool>,
}

pub fn page(ctx: &mut PageCtx) -> adw::PreferencesPage {
    let ui = ctx.ui;
    let page = adw::PreferencesPage::new();
    let mut tail = Vec::new();
    for group in ctx.page.groups {
        if group.keys.contains(&"display.scale") {
            continue;
        }
        let g = ctx.group(group);
        if group.keys.contains(&"display.auto_brightness") {
            // The backlight's rows first, the white point's after them.
            let after: Vec<adw::ActionRow> = group
                .keys
                .iter()
                .filter(|key| **key != "display.auto_brightness")
                .filter_map(|key| ctx.rows.get(key).cloned())
                .collect();
            for row in &after {
                g.remove(row);
            }
            g.add(&crate::display_page::very_dim_row(ui, ctx.file));
            for row in &after {
                g.add(row);
            }
        }
        if group.keys.contains(&"display.auto_brightness") || group.keys.contains(&"night.enabled")
        {
            page.add(&g);
        } else {
            tail.push(g);
        }
    }
    let arrangement = adw::PreferencesGroup::new();
    arrangement.set_title(&tr!("displays-arrangement"));
    arrangement.set_description(Some(&tr!("displays-arrangement-about")));
    let canvas = gtk::DrawingArea::new();
    canvas.set_content_height(CANVAS_HEIGHT);
    canvas.set_hexpand(true);
    let frame = gtk::Frame::new(None);
    frame.set_child(Some(&canvas));
    arrangement.add(&frame);
    let join = adw::ComboRow::new();
    join.set_title(&tr!("displays-mode"));
    join.set_subtitle(&tr!("displays-mode-about"));
    join.set_visible(false);
    arrangement.add(&join);
    let touch = adw::ComboRow::new();
    touch.set_title(&tr!("displays-touch"));
    touch.set_subtitle(&tr!("displays-touch-about"));
    touch.set_visible(false);
    arrangement.add(&touch);
    let status = adw::ActionRow::new();
    status.set_title(&tr!("displays-read-failed"));
    status.set_visible(false);
    arrangement.add(&status);
    page.add(&arrangement);
    for g in &tail {
        page.add(g);
    }

    let bar = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    bar.set_valign(gtk::Align::End);
    let reset = gtk::Button::with_label(&tr!("displays-reset"));
    reset.add_css_class("pill");
    let apply = gtk::Button::with_label(&tr!("displays-apply"));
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
        file: ctx.file.clone(),
        touch: touch.clone(),
        touch_outputs: RefCell::default(),
        filling: Cell::new(false),
        apply: apply.clone(),
        reset: reset.clone(),
        groups: RefCell::default(),
        tail,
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
            if this.filling.get() {
                return;
            }
            let ways = joins(&this.pending.borrow());
            let Some(&way) = ways.get(row.selected() as usize) else {
                return;
            };
            if join_of(&this.pending.borrow()) == Some(way) {
                return;
            }
            self::join(&mut this.pending.borrow_mut(), way);
            this.edited_now(true);
        });
    }
    {
        let weak = Rc::downgrade(&this);
        touch.connect_selected_notify(move |row| {
            let Some(this) = weak.upgrade() else { return };
            if this.filling.get() {
                return;
            }
            let Some(output) = this
                .touch_outputs
                .borrow()
                .get(row.selected() as usize)
                .cloned()
            else {
                return;
            };
            this.file
                .change(move |text| subline_config::edit_touch_output(text, &output));
        });
    }
    {
        let weak = Rc::downgrade(&this);
        ctx.file.listen(move |_| {
            if let Some(this) = weak.upgrade() {
                this.show_touch();
            }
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
        page.connect_map(move |_| this.clone().refresh());
    }
    {
        let weak = Rc::downgrade(&this);
        glib::timeout_add_local(REFRESH_EVERY, move || {
            let Some(this) = weak.upgrade() else {
                return glib::ControlFlow::Break;
            };
            if this.page.is_mapped()
                && !this.asking.get()
                && !this.edited()
                && this.drag.borrow().is_none()
            {
                this.refresh();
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
    fn refresh(self: Rc<Self>) {
        glib::spawn_future_local(async move {
            let result = outputs(Request::Outputs).await;
            self.render(result);
        });
    }

    fn render(self: &Rc<Self>, result: Result<Vec<OutputInfo>, String>) {
        match result {
            Ok(outputs) => {
                self.status.set_visible(false);
                let screens: Vec<Display> = outputs.iter().map(Display::of).collect();
                if *self.current.borrow() != screens || self.groups.borrow().is_empty() {
                    self.current.replace(screens.clone());
                    self.pending.replace(screens);
                    self.rebuild();
                    self.show_touch();
                }
            }
            Err(err) => {
                self.status.set_subtitle(&glib::markup_escape_text(&tr!(
                    "displays-ask-failed",
                    err = err
                )));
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
        self.filling.set(true);
        let labels: Vec<String> = ways.iter().map(|j| j.label()).collect();
        let labels: Vec<&str> = labels.iter().map(String::as_str).collect();
        self.join.set_model(Some(&gtk::StringList::new(&labels)));
        if let Some(i) = join_of(&pending).and_then(|j| ways.iter().position(|w| *w == j)) {
            self.join.set_selected(i as u32);
        }
        self.join.set_visible(!ways.is_empty());
        self.filling.set(false);
        let on = pending.iter().filter(|s| s.placed()).count();
        let mut groups = Vec::new();
        for (i, s) in pending.iter().enumerate() {
            let g = self.group(i, s, on);
            groups.push(g);
        }
        for g in &groups {
            self.page.add(g);
        }
        for g in &self.tail {
            self.page.remove(g);
            self.page.add(g);
        }
        self.groups.replace(groups);
        self.canvas.queue_draw();
        self.buttons();
    }

    /// The row for an external touchscreen's display: shown with a monitor plugged in, or while
    /// the file names one.
    fn show_touch(&self) {
        let wanted = self.file.settings().touch_output;
        let current = self.current.borrow();
        let (outputs, labels) = touch_choices(&current, &wanted);
        self.filling.set(true);
        if *self.touch_outputs.borrow() != outputs {
            let texts: Vec<&str> = labels.iter().map(String::as_str).collect();
            self.touch.set_model(Some(&gtk::StringList::new(&texts)));
        }
        let at = outputs.iter().position(|o| *o == wanted).unwrap_or(0) as u32;
        if self.touch.selected() != at {
            self.touch.set_selected(at);
        }
        self.touch
            .set_visible(current.len() > 1 || !wanted.is_empty());
        self.touch_outputs.replace(outputs);
        self.filling.set(false);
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

    fn group(self: &Rc<Self>, i: usize, s: &Display, on: usize) -> adw::PreferencesGroup {
        let g = adw::PreferencesGroup::new();
        g.set_title(&glib::markup_escape_text(&s.title()));
        let mut about = vec![s.name.clone()];
        if s.builtin {
            about.push(tr!("displays-builtin"));
        }
        if s.primary {
            about.push(tr!("displays-primary"));
        }
        g.set_description(Some(&about.join(" · ")));

        let power = adw::SwitchRow::new();
        power.set_title(&tr!("displays-on"));
        power.set_active(s.enabled);
        if s.placed() && on == 1 {
            power.set_sensitive(false);
            power.set_subtitle(&tr!("displays-keep-one"));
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
            shows.set_title(&tr!("displays-join-mirror"));
            let title = self
                .pending
                .borrow()
                .iter()
                .find(|o| o.name == *source)
                .map_or_else(|| source.clone(), Display::title);
            shows.set_subtitle(&glib::markup_escape_text(&tr!(
                "displays-mirrors",
                display = title
            )));
            g.add(&shows);
        }

        let sizes = sizes(&s.modes);
        let preferred: Vec<[i32; 2]> = s
            .modes
            .iter()
            .filter(|m| m.preferred)
            .map(|m| m.size)
            .collect();
        let labels: Vec<String> = sizes
            .iter()
            .map(|z| {
                if preferred.contains(z) {
                    tr!("displays-size-preferred", width = z[0], height = z[1])
                } else {
                    format!("{} × {}", z[0], z[1])
                }
            })
            .collect();
        let resolution = combo_row(
            &tr!("displays-resolution"),
            &labels,
            sizes.iter().position(|z| *z == s.mode),
        );
        {
            let this = self.clone();
            resolution.connect_selected_notify(move |row| {
                let Some(&size) = sizes.get(row.selected() as usize) else {
                    return;
                };
                let mut pending = this.pending.borrow_mut();
                if pending[i].mode == size {
                    return;
                }
                let rates = rates(&pending[i].modes, size);
                let refresh = pending[i].refresh;
                pending[i].refresh = rates
                    .iter()
                    .copied()
                    .find(|&r| r == refresh)
                    .or(rates.first().copied())
                    .unwrap_or(refresh);
                pending[i].mode = size;
                drop(pending);
                this.edited_now(true);
            });
        }
        g.add(&resolution);

        let rates = rates(&s.modes, s.mode);
        let labels: Vec<String> = rates
            .iter()
            .map(|r| format!("{:.2} Hz", *r as f64 / 1000.0))
            .collect();
        let refresh = combo_row(
            &tr!("displays-refresh"),
            &labels,
            rates.iter().position(|r| *r == s.refresh),
        );
        refresh.set_sensitive(rates.len() > 1);
        {
            let this = self.clone();
            refresh.connect_selected_notify(move |row| {
                let Some(&rate) = rates.get(row.selected() as usize) else {
                    return;
                };
                if this.pending.borrow()[i].refresh == rate {
                    return;
                }
                this.pending.borrow_mut()[i].refresh = rate;
                this.edited_now(false);
            });
        }
        g.add(&refresh);

        // One setting for every display that can; shown with each of them, by its rate.
        if s.vrr.is_some() {
            let vrr = adw::SwitchRow::new();
            vrr.set_title(&tr!("displays-vrr"));
            vrr.set_subtitle(&tr!("displays-vrr-about"));
            vrr.set_active(self.file.settings().flag("display.vrr"));
            let this = self.clone();
            vrr.connect_active_notify(move |row| {
                if this.file.settings().flag("display.vrr") != row.is_active() {
                    this.file.set(
                        "display.vrr",
                        Some(subline_config::Value::Bool(row.is_active())),
                    );
                }
            });
            g.add(&vrr);
        }

        let scales = scales(s.scale);
        let labels: Vec<String> = scales
            .iter()
            .map(|x| format!("{}%", (x * 100.0).round()))
            .collect();
        let scale = combo_row(
            &tr!("displays-scale"),
            &labels,
            scales.iter().position(|x| (x - s.scale).abs() < 1e-6),
        );
        scale.set_subtitle(&tr!("displays-scale-about"));
        scale.set_visible(s.mirror.is_none());
        {
            let this = self.clone();
            scale.connect_selected_notify(move |row| {
                let Some(&x) = scales.get(row.selected() as usize) else {
                    return;
                };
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
            turn.set_title(&tr!("displays-rotation"));
            turn.set_subtitle(&tr!("displays-rotation-auto"));
            g.add(&turn);
        } else {
            let label = |n: &str| match n {
                "normal" => tr!("displays-rotation-none"),
                n => format!("{n}°"),
            };
            let mut turns: Vec<(String, String)> =
                TURNS.iter().map(|n| (n.to_string(), label(n))).collect();
            if !turns.iter().any(|(n, _)| *n == s.transform) {
                turns.push((
                    s.transform.clone(),
                    tr!(
                        "displays-rotation-flipped",
                        transform = s.transform.as_str()
                    ),
                ));
            }
            let labels: Vec<String> = turns.iter().map(|(_, l)| l.clone()).collect();
            let turn = combo_row(
                &tr!("displays-rotation"),
                &labels,
                turns.iter().position(|(n, _)| *n == s.transform),
            );
            {
                let this = self.clone();
                turn.connect_selected_notify(move |row| {
                    let Some((name, _)) = turns.get(row.selected() as usize) else {
                        return;
                    };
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
        let rects: Vec<Rect> = self
            .pending
            .borrow()
            .iter()
            .filter(|s| s.placed())
            .map(Display::rect)
            .collect();
        Fit::new(&rects, width, height, 24.0)
    }

    fn draw(&self, area: &gtk::DrawingArea, cr: &gtk::cairo::Context, width: f64, height: f64) {
        let fit = self
            .drag
            .borrow()
            .as_ref()
            .map(|d| d.fit)
            .unwrap_or_else(|| self.fit(width, height));
        let fg = area.color();
        let (r, g, b) = (fg.red() as f64, fg.green() as f64, fg.blue() as f64);
        let dragged = self.drag.borrow().as_ref().map(|d| d.i);
        let pending = self.pending.borrow();
        let mut order: Vec<usize> = (0..pending.len())
            .filter(|&i| pending[i].placed())
            .collect();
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
            cr.select_font_face(
                "Sans",
                gtk::cairo::FontSlant::Normal,
                gtk::cairo::FontWeight::Bold,
            );
            cr.set_font_size(15.0);
            let mirrors = pending
                .iter()
                .filter(|m| m.enabled && m.mirror.as_ref() == Some(&s.name))
                .map(|m| m.name.as_str());
            centred(
                cr,
                &std::iter::once(s.name.as_str())
                    .chain(mirrors)
                    .collect::<Vec<_>>()
                    .join(" = "),
                x + w / 2.0,
                y + h / 2.0 - 4.0,
            );
            cr.select_font_face(
                "Sans",
                gtk::cairo::FontSlant::Normal,
                gtk::cairo::FontWeight::Normal,
            );
            cr.set_font_size(12.0);
            centred(
                cr,
                &format!("{}×{}", s.mode[0], s.mode[1]),
                x + w / 2.0,
                y + h / 2.0 + 14.0,
            );
        }
    }

    fn drag_begin(&self, x: f64, y: f64) {
        if self.asking.get() {
            return;
        }
        let fit = self.fit(self.canvas.width() as f64, self.canvas.height() as f64);
        let pending = self.pending.borrow();
        let hit = (0..pending.len())
            .rev()
            .filter(|&i| pending[i].placed())
            .find(|&i| {
                let (sx, sy, w, h) = fit.to_screen(&pending[i].rect());
                x >= sx && x <= sx + w && y >= sy && y <= sy + h
            });
        if pending.iter().filter(|s| s.placed()).count() < 2 {
            return;
        }
        if let Some(i) = hit {
            self.drag.replace(Some(Drag {
                i,
                start: pending[i].position,
                fit,
            }));
        }
    }

    fn drag_to(&self, dx: f64, dy: f64, end: bool) {
        let Some((i, start, fit)) = self.drag.borrow().as_ref().map(|d| (d.i, d.start, d.fit))
        else {
            return;
        };
        let at = (
            (start[0] as f64 + dx / fit.scale).round() as i32,
            (start[1] as f64 + dy / fit.scale).round() as i32,
        );
        if end {
            self.drag.replace(None);
            drop_at(
                &mut self.pending.borrow_mut(),
                i,
                at,
                (ALIGN_PX / fit.scale).round() as i32,
            );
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
            let result = outputs(Request::OutputSet(asked)).await;
            match result {
                Ok(outputs) => {
                    self.current.replace(Vec::new());
                    self.render(Ok(outputs));
                    self.keep_or_revert(before);
                }
                Err(err) => {
                    self.asking.set(false);
                    self.ui.report(&tr!("displays-apply-failed"), err);
                    self.current.replace(Vec::new());
                    self.clone().refresh();
                }
            }
        });
    }

    /// Asks whether to keep what was applied; without an answer it goes back after a while, and
    /// at once when the app quits first.
    fn keep_or_revert(self: &Rc<Self>, before: Vec<Display>) {
        let back = restore(&before);
        let quit_back = {
            let back = back.clone();
            move || {
                if let Err(err) = ipc::ask(&Request::OutputSet(back.clone())) {
                    eprintln!("subline-settings: the displays were not set back: {err}");
                }
            }
        };
        let this = self.clone();
        self.ui.keep_or_revert(
            &tr!("displays-keep-heading"),
            quit_back,
            move |keep, settled| {
                this.asking.set(false);
                if keep {
                    this.buttons();
                    return;
                }
                let (back, this) = (back.clone(), this.clone());
                glib::spawn_future_local(async move {
                    let result = outputs(Request::OutputSet(back)).await;
                    settled();
                    if let Err(err) = &result {
                        this.ui.report(&tr!("displays-revert-failed"), err);
                    }
                    this.current.replace(Vec::new());
                    this.clone().refresh();
                });
            },
        );
    }
}

pub(crate) fn rounded(cr: &gtk::cairo::Context, x: f64, y: f64, w: f64, h: f64, r: f64) {
    let r = r.min(w / 2.0).min(h / 2.0).max(0.0);
    let pi = std::f64::consts::PI;
    cr.new_sub_path();
    cr.arc(x + w - r, y + r, r, -pi / 2.0, 0.0);
    cr.arc(x + w - r, y + h - r, r, 0.0, pi / 2.0);
    cr.arc(x + r, y + h - r, r, pi / 2.0, pi);
    cr.arc(x + r, y + r, r, pi, 1.5 * pi);
    cr.close_path();
}

pub(crate) fn centred(cr: &gtk::cairo::Context, text: &str, x: f64, y: f64) {
    if let Ok(e) = cr.text_extents(text) {
        cr.move_to(x - e.width() / 2.0 - e.x_bearing(), y);
        let _ = cr.show_text(text);
    }
}
