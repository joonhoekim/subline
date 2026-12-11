//! The keyboard's backlight, at the head of the keyboard page while a keyboard with one is
//! attached: a slider over its few steps, which follows the keyboard's own key.

use std::{
    cell::Cell,
    rc::Rc,
    time::{Duration, Instant},
};

use adw::prelude::*;
use gtk::glib;
use subline_i18n::tr;
use subline_ipc::{Request, Response};

use crate::{ipc, widgets};

const READ_EVERY: Duration = Duration::from_secs(1);
/// After the slider moved, how long what is read is not shown on it.
const SETTLE: Duration = Duration::from_millis(800);
/// With more steps than this they are not marked.
const MARKED: u32 = 10;

struct Backlight {
    group: adw::PreferencesGroup,
    scale: gtk::Scale,
    max: Cell<u32>,
    touched: Cell<Option<Instant>>,
    pending: Cell<Option<u32>>,
    sending: Cell<bool>,
    reading: Cell<bool>,
    filling: Cell<bool>,
}

impl Backlight {
    fn read(self: Rc<Self>) {
        if self.reading.replace(true) {
            return;
        }
        glib::spawn_future_local(async move {
            let answer = ipc::ask_async(Request::KeyboardBacklight(None)).await;
            self.reading.set(false);
            match answer {
                Ok(Response::KeyboardBacklight { value, max }) => self.show(value, max),
                _ => self.group.set_visible(false),
            }
        });
    }

    fn show(&self, value: u32, max: u32) {
        self.group.set_visible(true);
        if self.touched.get().is_some_and(|t| t.elapsed() < SETTLE) {
            return;
        }
        self.filling.set(true);
        if self.max.replace(max) != max {
            self.scale.set_range(0.0, max.max(1) as f64);
            self.scale.clear_marks();
            if max <= MARKED {
                for step in 0..=max {
                    self.scale
                        .add_mark(step as f64, gtk::PositionType::Bottom, None);
                }
            }
        }
        self.scale.set_value(value as f64);
        self.filling.set(false);
    }

    /// The last value asked for, once the one before it is done.
    fn send(self: Rc<Self>) {
        if self.sending.get() {
            return;
        }
        let Some(value) = self.pending.take() else {
            return;
        };
        self.sending.set(true);
        glib::spawn_future_local(async move {
            if let Err(err) = ipc::ask_async(Request::KeyboardBacklight(Some(value))).await {
                eprintln!("subline-settings: the keyboard backlight was not set: {err}");
            }
            self.sending.set(false);
            self.send();
        });
    }
}

/// Its group, hidden until there is one; kept up to date while `page` shows.
pub fn group(page: &adw::PreferencesPage) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::new();
    group.set_title(&tr!("keyboard-backlight"));
    group.set_visible(false);
    let scale = widgets::no_scroll(gtk::Scale::with_range(
        gtk::Orientation::Horizontal,
        0.0,
        1.0,
        1.0,
    ));
    scale.set_round_digits(0);
    scale.set_draw_value(false);
    scale.set_hexpand(true);
    scale.set_valign(gtk::Align::Center);
    scale.set_size_request(160, 40);
    let row = adw::ActionRow::new();
    row.set_title(&tr!("keyboard-backlight-level"));
    row.add_suffix(&scale);
    group.add(&row);
    let this = Rc::new(Backlight {
        group: group.clone(),
        scale,
        max: Cell::new(0),
        touched: Cell::new(None),
        pending: Cell::new(None),
        sending: Cell::new(false),
        reading: Cell::new(false),
        filling: Cell::new(false),
    });
    {
        let weak = Rc::downgrade(&this);
        this.scale.connect_value_changed(move |scale| {
            let Some(this) = weak.upgrade() else { return };
            if this.filling.get() {
                return;
            }
            this.touched.set(Some(Instant::now()));
            this.pending.set(Some(scale.value().round() as u32));
            this.send();
        });
    }
    {
        let (weak, page) = (Rc::downgrade(&this), page.downgrade());
        glib::timeout_add_local(READ_EVERY, move || {
            let (Some(this), Some(page)) = (weak.upgrade(), page.upgrade()) else {
                return glib::ControlFlow::Break;
            };
            if page.is_mapped() {
                this.read();
            }
            glib::ControlFlow::Continue
        });
    }
    page.connect_map(move |_| this.clone().read());
    group
}
