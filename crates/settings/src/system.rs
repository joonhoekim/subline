//! A page that shows a service on the system bus: it reads the service when shown, again a
//! moment after the service signals a change, and, for some, every so often while shown.

use std::{
    cell::{Cell, OnceCell},
    future::Future,
    rc::Rc,
    time::Duration,
};

use adw::prelude::*;
use gtk::glib;
use subline_i18n::tr;
use zbus::Connection;

use crate::{
    bus::{self, Kick},
    ui::Ui,
    widgets,
};

/// What every system page has.
pub struct System {
    pub ui: Ui,
    pub bus: Connection,
    pub page: adw::PreferencesPage,
    kick: OnceCell<Kick>,
    filling: Cell<bool>,
}

impl System {
    /// Reads the service again, after the refresh running now if there is one.
    pub fn kick(&self) {
        if let Some(k) = self.kick.get() {
            k.kick();
        }
    }

    /// Sets widgets from what was read: their handlers see `filling()` and do nothing.
    pub fn fill(&self, f: impl FnOnce()) {
        let was = self.filling.replace(true);
        f();
        self.filling.set(was);
    }

    pub fn filling(&self) -> bool {
        self.filling.get()
    }

    /// The bus for `subline_services`' calls, which wait: made with `gio::spawn_blocking`.
    pub fn blocking(&self) -> zbus::blocking::Connection {
        self.bus.clone().into()
    }
}

pub trait SystemPage: 'static {
    /// The services whose signals make the page read again.
    const SENDERS: &'static [&'static str];
    /// How long after the last of a burst of signals.
    const DELAY: Duration;
    /// While shown, read again this often too.
    const EVERY: Option<Duration> = None;

    fn system(&self) -> &System;

    /// Reads the service and shows what it says. Never two at once.
    fn refresh(self: Rc<Self>) -> impl Future<Output = ()>;
}

/// The page, or one that says the bus could not be reached. `make` adds the widgets and
/// connects them; the page's state lives as long as the window.
pub fn page<P: SystemPage>(ui: &Ui, make: impl FnOnce(System) -> Rc<P>) -> adw::PreferencesPage {
    let Some(bus) = ui.bus.clone() else {
        return widgets::no_bus_page(&tr!("no-bus"));
    };
    let page = adw::PreferencesPage::new();
    let system = System {
        ui: ui.clone(),
        bus: bus.clone(),
        page: page.clone(),
        kick: OnceCell::new(),
        filling: Cell::new(false),
    };
    let this = make(system);
    let kick = {
        let this = this.clone();
        bus::watch(&bus, P::SENDERS, &page, P::DELAY, move || {
            this.clone().refresh()
        })
    };
    if let Some(every) = P::EVERY {
        let weak = Rc::downgrade(&this);
        glib::timeout_add_local(every, move || {
            let Some(this) = weak.upgrade() else {
                return glib::ControlFlow::Break;
            };
            if this.system().page.is_mapped() {
                this.system().kick();
            }
            glib::ControlFlow::Continue
        });
    }
    let _ = this.system().kick.set(kick);
    page
}
