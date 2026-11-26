//! A saved network's details: the addresses it has while connected, whether it is joined by
//! itself, whether its data is paid for by use, and its IPv4 address taken from the network or
//! set by hand. Saving writes the saved connection back whole with these changed.

use std::rc::Rc;

use adw::prelude::*;
use gtk::glib;
use subline_i18n::tr;

use super::{CONNECTION, NM, Page, nm::*};
use crate::{bus, widgets};

const METERED: [i32; 3] = [0, 1, 2];

fn property(title: &str, value: &str) -> adw::ActionRow {
    let row = adw::ActionRow::new();
    row.add_css_class("property");
    row.set_title(title);
    row.set_subtitle(value);
    row.set_subtitle_selectable(true);
    row
}

struct Detail {
    page: Rc<Page>,
    path: String,
    name: String,
    was: Profile,
    dialog: adw::Dialog,
    autoconnect: adw::SwitchRow,
    metered: adw::ComboRow,
    method: adw::ComboRow,
    address: adw::EntryRow,
    prefix: adw::SpinRow,
    gateway: adw::EntryRow,
    dns: adw::EntryRow,
    hint: gtk::Label,
    save: gtk::Button,
}

impl Page {
    pub(super) fn detail(self: &Rc<Self>, key: &str) {
        let Some(net) = self.networks.borrow().get(key).cloned() else {
            return;
        };
        let Some(path) = net.saved.clone() else {
            return;
        };
        let connected = self.current_key.borrow().as_deref() == Some(key)
            && self.state.get() == DEVICE_ACTIVATED;
        let device = self.device.borrow().clone().filter(|_| connected);
        let this = self.clone();
        glib::spawn_future_local(async move {
            let bus = &this.sys.bus;
            let saved = match bus::proxy(bus, NM, &path, CONNECTION).await {
                Ok(p) => p.call::<_, _, Saved>("GetSettings", &()).await,
                Err(e) => Err(e),
            };
            let was = match saved {
                Ok(saved) => profile(&saved),
                Err(err) => {
                    this.sys.ui.toast(&tr!(
                        "wifi-detail-read-failed",
                        name = net.name.as_str(),
                        why = bus::error_name(&err)
                    ));
                    return;
                }
            };
            let addresses = match &device {
                Some(device) => addresses(bus, device).await.ok(),
                None => None,
            };
            Detail::open(this.clone(), path, net.name, was, addresses);
        });
    }
}

impl Detail {
    fn open(
        page: Rc<Page>,
        path: String,
        name: String,
        was: Profile,
        addresses: Option<Addresses>,
    ) {
        let column = gtk::Box::new(gtk::Orientation::Vertical, 18);
        for margin in [
            gtk::Widget::set_margin_top,
            gtk::Widget::set_margin_bottom,
            gtk::Widget::set_margin_start,
            gtk::Widget::set_margin_end,
        ] {
            margin(column.upcast_ref(), 12);
        }
        if let Some(a) = addresses.filter(|a| !a.address.is_empty()) {
            let now = adw::PreferencesGroup::new();
            now.set_title(&tr!("wifi-current"));
            now.add(&property(&tr!("wifi-detail-address"), &a.address));
            if !a.gateway.is_empty() {
                now.add(&property(&tr!("wifi-detail-gateway"), &a.gateway));
            }
            if !a.dns.is_empty() {
                now.add(&property(&tr!("wifi-detail-dns"), &a.dns));
            }
            column.append(&now);
        }

        let joining = adw::PreferencesGroup::new();
        let autoconnect = adw::SwitchRow::new();
        autoconnect.set_title(&tr!("wifi-detail-autoconnect"));
        autoconnect.set_subtitle(&tr!("wifi-detail-autoconnect-about"));
        autoconnect.set_active(was.autoconnect);
        joining.add(&autoconnect);
        let metered = widgets::combo_row(
            &tr!("wifi-detail-metered"),
            &[
                tr!("wifi-detail-metered-auto"),
                tr!("wifi-detail-metered-yes"),
                tr!("wifi-detail-metered-no"),
            ],
            Some(METERED.iter().position(|m| *m == was.metered).unwrap_or(0)),
        );
        metered.set_subtitle(&tr!("wifi-detail-metered-about"));
        joining.add(&metered);
        column.append(&joining);

        let ipv4 = adw::PreferencesGroup::new();
        ipv4.set_title("IPv4");
        ipv4.set_description(Some(&tr!("wifi-detail-ipv4-about")));
        let mut methods = vec![tr!("wifi-detail-ipv4-auto"), tr!("wifi-detail-ipv4-manual")];
        let picked = match &was.ipv4 {
            Ipv4::Auto => 0,
            Ipv4::Manual { .. } => 1,
            Ipv4::Other(method) => {
                methods.push(method.clone());
                2
            }
        };
        let method = widgets::combo_row(&tr!("wifi-detail-ipv4-method"), &methods, Some(picked));
        ipv4.add(&method);
        let field = |title: String| {
            let row = adw::EntryRow::new();
            row.set_title(&title);
            row.set_input_purpose(gtk::InputPurpose::Number);
            row
        };
        let address = field(tr!("wifi-detail-address"));
        let prefix = widgets::no_scroll(adw::SpinRow::with_range(1.0, 32.0, 1.0));
        prefix.set_title(&tr!("wifi-detail-prefix"));
        prefix.set_focus_on_click(false);
        prefix.set_value(24.0);
        let gateway = field(tr!("wifi-detail-gateway"));
        let dns = field(tr!("wifi-detail-dns-field"));
        if let Ipv4::Manual {
            address: a,
            prefix: p,
            gateway: g,
            dns: d,
        } = &was.ipv4
        {
            address.set_text(&a.to_string());
            prefix.set_value(*p as f64);
            gateway.set_text(&g.map(|g| g.to_string()).unwrap_or_default());
            dns.set_text(
                &d.iter()
                    .map(|d| d.to_string())
                    .collect::<Vec<_>>()
                    .join(", "),
            );
        }
        ipv4.add(&address);
        ipv4.add(&prefix);
        ipv4.add(&gateway);
        ipv4.add(&dns);
        column.append(&ipv4);

        let hint = gtk::Label::new(None);
        hint.add_css_class("error");
        hint.set_wrap(true);
        hint.set_xalign(0.0);
        column.append(&hint);
        let cancel = gtk::Button::with_label(&tr!("ui-cancel"));
        cancel.add_css_class("pill");
        let save = gtk::Button::with_label(&tr!("wifi-detail-save"));
        save.add_css_class("pill");
        save.add_css_class("suggested-action");
        let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        buttons.set_halign(gtk::Align::End);
        buttons.append(&cancel);
        buttons.append(&save);
        column.append(&buttons);

        let clamp = adw::Clamp::new();
        clamp.set_child(Some(&column));
        let view = adw::ToolbarView::new();
        view.add_top_bar(&adw::HeaderBar::new());
        view.set_content(Some(
            &gtk::ScrolledWindow::builder()
                .hscrollbar_policy(gtk::PolicyType::Never)
                .propagate_natural_height(true)
                .child(&clamp)
                .build(),
        ));
        let dialog = adw::Dialog::new();
        dialog.set_title(&name);
        dialog.set_content_width(480);
        dialog.set_child(Some(&view));

        let this = Rc::new(Detail {
            page,
            path,
            name,
            was,
            dialog,
            autoconnect,
            metered,
            method,
            address,
            prefix,
            gateway,
            dns,
            hint,
            save,
        });
        {
            let dialog = this.dialog.downgrade();
            cancel.connect_clicked(move |_| {
                if let Some(dialog) = dialog.upgrade() {
                    dialog.close();
                }
            });
        }
        let check = {
            let weak = Rc::downgrade(&this);
            move || {
                if let Some(this) = weak.upgrade() {
                    this.check();
                }
            }
        };
        this.autoconnect.connect_active_notify({
            let check = check.clone();
            move |_| check()
        });
        for row in [&this.metered, &this.method] {
            let check = check.clone();
            row.connect_selected_notify(move |_| check());
        }
        for row in [&this.address, &this.gateway, &this.dns] {
            let check = check.clone();
            row.connect_changed(move |_| check());
        }
        this.prefix.connect_value_notify(move |_| check());
        this.check();
        {
            let weak = Rc::downgrade(&this);
            this.save.connect_clicked(move |_| {
                if let Some(this) = weak.upgrade() {
                    this.write();
                }
            });
        }
        this.page.sys.ui.present(&this.dialog);
        // The dialog's handlers hold it weakly; it lives until it is closed.
        let keep = std::cell::RefCell::new(Some(this.clone()));
        this.dialog.connect_closed(move |_| drop(keep.take()));
    }

    /// What the rows say, or which field cannot be read.
    fn picked(&self) -> Result<Profile, Bad> {
        let ipv4 = match self.method.selected() {
            0 => Ipv4::Auto,
            1 => manual(
                &self.address.text(),
                self.prefix.value() as u32,
                &self.gateway.text(),
                &self.dns.text(),
            )?,
            _ => self.was.ipv4.clone(),
        };
        Ok(Profile {
            autoconnect: self.autoconnect.is_active(),
            metered: METERED[(self.metered.selected() as usize).min(2)],
            ipv4,
        })
    }

    fn check(&self) {
        let by_hand = self.method.selected() == 1;
        for row in [
            self.address.upcast_ref::<gtk::Widget>(),
            self.prefix.upcast_ref(),
            self.gateway.upcast_ref(),
            self.dns.upcast_ref(),
        ] {
            row.set_visible(by_hand);
        }
        let picked = self.picked();
        for (row, bad) in [
            (&self.address, Bad::Address),
            (&self.gateway, Bad::Gateway),
            (&self.dns, Bad::Dns),
        ] {
            let wrong = picked.as_ref().err() == Some(&bad) && !row.text().is_empty();
            if wrong {
                row.add_css_class("error");
            } else {
                row.remove_css_class("error");
            }
        }
        self.hint.set_text("");
        self.hint.set_visible(false);
        self.save.set_sensitive(picked.is_ok_and(|p| p != self.was));
    }

    fn write(self: Rc<Self>) {
        let Ok(to) = self.picked() else { return };
        self.save.set_sensitive(false);
        glib::spawn_future_local(async move {
            let bus = &self.page.sys.bus;
            let result = match saved_whole(bus, &self.path).await {
                Ok(mut saved) => {
                    apply(&mut saved, &to);
                    bus::call_auth(bus, NM, &self.path, CONNECTION, "Update", &(saved,)).await
                }
                Err(e) => Err(e),
            };
            match result {
                Ok(()) => {
                    self.dialog.close();
                    self.page
                        .sys
                        .ui
                        .toast(&tr!("wifi-detail-saved", name = self.name.as_str()));
                    self.page.sys.kick();
                }
                Err(err) => {
                    eprintln!("subline-settings: update {}: {err}", self.name);
                    self.check();
                    self.hint
                        .set_text(&tr!("wifi-detail-save-failed", why = bus::error_name(&err)));
                    self.hint.set_visible(true);
                }
            }
        });
    }
}
