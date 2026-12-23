//! 프린터: the queues CUPS has, the printers found on the network to add, and the jobs waiting.
//! CUPS is read with its own tools (see cups.rs) and changed through cups-pk-helper on the
//! system bus, which asks polkit. A printer that needs a driver gets the one CUPS has for it.

mod cups;

use std::{
    cell::{Cell, RefCell},
    rc::{Rc, Weak},
    time::Duration,
};

use adw::prelude::*;
use gtk::{gio, glib};
use subline_i18n::tr;
use zbus::proxy::MethodFlags;

use crate::{
    bus,
    pages::PageCtx,
    system::{self, System, SystemPage},
    ui::{Choice, Row, Rows},
    widgets,
};
use cups::{Found, Job, Printer, State};

const HELPER: &str = "org.opensuse.CupsPkHelper.Mechanism";
/// CUPS' own pages, for what this one leaves out.
const CUPS_PAGES: &str = "http://localhost:631/";
/// How long the network is listened to for printers.
const FIND_SECONDS: &str = "3";
/// No more of a maker's drivers than this are listed to pick from; HP alone has thousands.
const DRIVERS_LISTED: usize = 600;

/// How a queue's state reads, with what the printer reports of itself after it.
pub fn state_line(printer: &Printer, default: bool, waiting: usize) -> String {
    let state = match printer.state {
        State::Stopped => tr!("printers-stopped"),
        State::Printing => tr!("printers-printing"),
        State::Idle if !printer.accepting => tr!("printers-rejecting"),
        State::Idle => tr!("printers-ready"),
    };
    let mut parts = Vec::new();
    if default {
        parts.push(tr!("printers-default"));
    }
    parts.push(state);
    parts.extend(printer.reasons.iter().map(|r| reason(r)));
    if waiting > 0 {
        parts.push(tr!("printers-waiting", count = waiting as i64));
    }
    parts.join(" · ")
}

/// A printer's own word for what is the matter, said plainly where it is a common one.
pub fn reason(reason: &str) -> String {
    let word = reason
        .trim_end_matches("-error")
        .trim_end_matches("-warning")
        .trim_end_matches("-report");
    match word {
        "media-empty" | "media-needed" => tr!("printers-reason-paper"),
        "media-jam" => tr!("printers-reason-jam"),
        "toner-empty" | "marker-supply-empty" => tr!("printers-reason-ink-empty"),
        "toner-low" | "marker-supply-low" => tr!("printers-reason-ink-low"),
        "cover-open" | "door-open" => tr!("printers-reason-cover"),
        "offline" | "connecting-to-device" | "cups-missing-filter" => {
            tr!("printers-reason-offline")
        }
        "paused" => tr!("printers-stopped"),
        other => other.to_owned(),
    }
}

/// A job's state in a word.
pub fn job_state(state: &str) -> String {
    match state {
        "processing" => tr!("printers-printing"),
        "pending-held" => tr!("printers-job-held"),
        "processing-stopped" => tr!("printers-stopped"),
        _ => tr!("printers-job-pending"),
    }
}

/// A queue's row: what it is, and what can be done with it.
struct QueueRow {
    row: adw::ActionRow,
    default: gtk::Button,
    resume: gtk::Button,
}

impl Row for QueueRow {
    fn row(&self) -> &adw::PreferencesRow {
        self.row.upcast_ref()
    }
}

struct Page {
    sys: System,
    /// Shown instead of the lists while CUPS cannot be asked.
    down: adw::PreferencesGroup,
    queues: Rows<QueueRow>,
    found: Rows,
    jobs: Rows,
    finding: gtk::Spinner,
    known: RefCell<Vec<Printer>>,
    seen: RefCell<Vec<Found>>,
    is_default: RefCell<Option<String>>,
    looking: Cell<bool>,
}

impl SystemPage for Page {
    const SENDERS: &'static [&'static str] = &[];
    const DELAY: Duration = Duration::from_millis(300);
    const EVERY: Option<Duration> = Some(Duration::from_secs(4));

    fn system(&self) -> &System {
        &self.sys
    }

    async fn refresh(self: Rc<Self>) {
        let printers = match cups::ask(cups::PRINTERS).await {
            Ok(text) => cups::printers(&text),
            // No queue at all is an answer of its own, not CUPS being away.
            Err(_) if cups::ask(cups::JOBS).await.is_ok() => Vec::new(),
            Err(err) => {
                eprintln!("subline-settings: CUPS: {err}");
                self.down.set_visible(true);
                for group in [&self.queues.group, &self.found.group, &self.jobs.group] {
                    group.set_visible(false);
                }
                return;
            }
        };
        self.down.set_visible(false);
        let default = cups::ask(cups::DEFAULT)
            .await
            .ok()
            .and_then(|t| cups::default(&t));
        let jobs = cups::ask(cups::JOBS)
            .await
            .map(|t| cups::jobs(&t))
            .unwrap_or_default();
        self.known.replace(printers.clone());
        self.is_default.replace(default.clone());
        self.show_queues(&printers, default.as_deref(), &jobs);
        self.show_jobs(&printers, &jobs);
        self.show_found();
    }
}

impl Page {
    fn show_queues(self: &Rc<Self>, printers: &[Printer], default: Option<&str>, jobs: &[Job]) {
        self.queues.group.set_visible(true);
        let keys: Vec<String> = printers.iter().map(|p| p.name.clone()).collect();
        let weak = Rc::downgrade(self);
        self.queues.show(
            &keys,
            |name| queue_row(&weak, name),
            |name, row| {
                let Some(printer) = printers.iter().find(|p| p.name == name) else {
                    return;
                };
                let is_default = default == Some(name);
                row.row.set_title(&glib::markup_escape_text(&printer.info));
                row.row.set_subtitle(&glib::markup_escape_text(&state_line(
                    printer,
                    is_default,
                    jobs.iter().filter(|j| j.printer == name).count(),
                )));
                row.default.set_icon_name(if is_default {
                    "starred-symbolic"
                } else {
                    "non-starred-symbolic"
                });
                row.default.set_sensitive(!is_default);
                row.resume
                    .set_visible(printer.state == State::Stopped || !printer.accepting);
            },
        );
    }

    fn show_jobs(self: &Rc<Self>, printers: &[Printer], jobs: &[Job]) {
        self.jobs.group.set_visible(!jobs.is_empty());
        let keys: Vec<String> = jobs.iter().map(|j| j.id.to_string()).collect();
        let weak = Rc::downgrade(self);
        self.jobs.show(
            &keys,
            |id| {
                let row = adw::ActionRow::new();
                let cancel =
                    widgets::icon_button("edit-delete-symbolic", &tr!("printers-job-cancel"));
                row.add_suffix(&cancel);
                let (weak, id) = (weak.clone(), id.parse::<i32>().unwrap_or_default());
                cancel.connect_clicked(move |_| {
                    if let Some(page) = weak.upgrade() {
                        page.change(
                            "JobCancelPurge",
                            (id, false),
                            tr!("printers-job-cancel-failed"),
                        );
                    }
                });
                row
            },
            |id, row| {
                let Some(job) = jobs.iter().find(|j| j.id.to_string() == id) else {
                    return;
                };
                let name = if job.name.is_empty() {
                    tr!("printers-job-unnamed", id = job.id as i64)
                } else {
                    job.name.clone()
                };
                let printer = printers
                    .iter()
                    .find(|p| p.name == job.printer)
                    .map_or(job.printer.as_str(), |p| p.info.as_str());
                row.set_title(&glib::markup_escape_text(&name));
                row.set_subtitle(&glib::markup_escape_text(&format!(
                    "{printer} · {}",
                    job_state(&job.state)
                )));
            },
        );
    }

    /// The printers found that are no queue yet.
    fn show_found(self: &Rc<Self>) {
        self.found.group.set_visible(true);
        let known = self.known.borrow();
        let seen: Vec<Found> = self
            .seen
            .borrow()
            .iter()
            .filter(|f| !known.iter().any(|p| p.uri == f.uri || p.info == f.name))
            .cloned()
            .collect();
        let keys: Vec<String> = seen.iter().map(|f| f.uri.clone()).collect();
        let weak = Rc::downgrade(self);
        self.found.show(
            &keys,
            |uri| {
                let row = adw::ActionRow::new();
                let add = gtk::Button::with_label(&tr!("printers-add"));
                add.set_valign(gtk::Align::Center);
                row.add_suffix(&add);
                let (weak, uri) = (weak.clone(), uri.to_owned());
                add.connect_clicked(move |_| {
                    let Some(page) = weak.upgrade() else { return };
                    let found = page.seen.borrow().iter().find(|f| f.uri == uri).cloned();
                    if let Some(found) = found {
                        page.add(found);
                    }
                });
                row
            },
            |uri, row| {
                let Some(found) = seen.iter().find(|f| f.uri == uri) else {
                    return;
                };
                row.set_title(&glib::markup_escape_text(&found.name));
                row.set_subtitle(&glib::markup_escape_text(
                    if found.model.is_empty() || found.model == found.name {
                        &found.uri
                    } else {
                        &found.model
                    },
                ));
            },
        );
    }

    /// Listens to the network for printers a while, then shows them.
    fn find(self: &Rc<Self>) {
        if self.looking.replace(true) {
            return;
        }
        self.finding.set_spinning(true);
        let this = self.clone();
        glib::spawn_future_local(async move {
            let format = format!("%s{0}%s{0}%s\\n", "\\037");
            let found = [
                "-T",
                FIND_SECONDS,
                "_ipp._tcp",
                "--exec",
                "printf",
                format.as_str(),
                "{service_name}",
                "{service_uri}",
                "{txt_ty}",
                ";",
            ];
            // Asked for the URI of one that takes raw output, ippfind falls over.
            let raw = [
                "-T",
                FIND_SECONDS,
                "_pdl-datastream._tcp",
                "--exec",
                "printf",
                format.as_str(),
                "{service_name}",
                "{service_hostname}",
                "{service_port}",
                ";",
            ];
            // Either ends in an error where it finds none.
            let (found, raw) = futures_util::join!(
                cups::run("ippfind", &found, None),
                cups::run("ippfind", &raw, None)
            );
            let sockets = cups::sockets(&raw.unwrap_or_default());
            let mut seen = cups::found(&found.unwrap_or_default());
            for printer in &mut seen {
                printer.socket = sockets
                    .iter()
                    .find(|(name, _)| *name == printer.name)
                    .map(|(_, uri)| uri.clone());
            }
            this.seen.replace(seen);
            this.looking.set(false);
            this.finding.set_spinning(false);
            if !this.down.is_visible() {
                this.show_found();
            }
        });
    }

    /// A call to cups-pk-helper, which answers with CUPS' own error or nothing.
    async fn helper<B>(&self, method: &str, body: &B) -> Result<(), String>
    where
        B: zbus::export::serde::Serialize + zbus::zvariant::DynamicType,
    {
        let proxy = bus::proxy(&self.sys.bus, HELPER, "/", HELPER)
            .await
            .map_err(|e| bus::error_name(&e))?;
        let error: String = proxy
            .call_with_flags(method, MethodFlags::AllowInteractiveAuth.into(), body)
            .await
            .map_err(|e| bus::error_name(&e))?
            .unwrap_or_default();
        if error.is_empty() { Ok(()) } else { Err(error) }
    }

    /// One change, reported where it fails; the lists are read again either way.
    fn change<B>(self: &Rc<Self>, method: &'static str, body: B, failed: String)
    where
        B: zbus::export::serde::Serialize + zbus::zvariant::DynamicType + 'static,
    {
        let this = self.clone();
        glib::spawn_future_local(async move {
            if let Err(err) = this.helper(method, &body).await {
                this.sys.ui.report(&failed, err);
            }
            this.sys.kick();
        });
    }

    /// A queue for `printer`: one that prints without a driver where it does, else with the
    /// driver CUPS has for what it calls itself, picked from a list where that is not plain.
    /// The default where there was none.
    fn add(self: &Rc<Self>, printer: Found) {
        let this = self.clone();
        glib::spawn_future_local(async move {
            let taken: Vec<String> = this.known.borrow().iter().map(|p| p.name.clone()).collect();
            let name = cups::queue_name(&printer.name, &taken);
            this.sys
                .ui
                .toast(&tr!("printers-adding", name = printer.name.clone()));
            // CUPS makes the queue, then asks the printer what it prints, which may take half a
            // minute where the printer does not answer. A queue that came out with no driver
            // prints nothing.
            let added = this
                .helper(
                    "PrinterAdd",
                    &(
                        name.as_str(),
                        printer.uri.as_str(),
                        "everywhere",
                        printer.name.as_str(),
                        "",
                    ),
                )
                .await;
            let mut added = match added {
                Ok(()) => match cups::ask(cups::PRINTERS)
                    .await
                    .map(|text| cups::printers(&text))
                {
                    Ok(all) if all.iter().any(|p| p.name == name && p.model == cups::RAW) => {
                        let _ = this.helper("PrinterDelete", &(name.as_str(),)).await;
                        Err(tr!("printers-needs-driver"))
                    }
                    _ => Ok(String::new()),
                },
                // CUPS could not ask the printer anything.
                Err(err) if err.contains("device-error") => Err(tr!("printers-not-answering")),
                Err(err) => Err(err),
            };
            if added.is_err()
                && let Some(driver) = this.driver_for(&printer).await
            {
                let device = printer.socket.as_deref().unwrap_or(&printer.uri);
                added = this
                    .helper(
                        "PrinterAdd",
                        &(
                            name.as_str(),
                            device,
                            driver.name.as_str(),
                            printer.name.as_str(),
                            "",
                        ),
                    )
                    .await
                    .map(|()| driver.label);
            }
            match added {
                Ok(driver) => {
                    let _ = this
                        .helper("PrinterSetEnabled", &(name.as_str(), true))
                        .await;
                    let _ = this
                        .helper("PrinterSetAcceptJobs", &(name.as_str(), true, ""))
                        .await;
                    if this.is_default.borrow().is_none() {
                        let _ = this.helper("PrinterSetDefault", &(name.as_str(),)).await;
                    }
                    let said = if driver.is_empty() {
                        tr!("printers-added", name = printer.name)
                    } else {
                        tr!(
                            "printers-added-driver",
                            name = printer.name,
                            driver = driver
                        )
                    };
                    this.sys.ui.toast(&said);
                }
                Err(err) => this.sys.ui.report(&tr!("printers-add-failed"), err),
            }
            this.sys.kick();
        });
    }

    /// The driver for a printer that did not print without one: the one CUPS has for its
    /// model where there is just one, else the person's pick among those of its maker, the
    /// likely ones first. None where CUPS has none for the maker, or none was picked.
    async fn driver_for(&self, printer: &Found) -> Option<cups::Driver> {
        let all = cups::drivers(&cups::run("lpinfo", &["-m"], None).await.ok()?);
        let model = if printer.model.is_empty() {
            &printer.name
        } else {
            &printer.model
        };
        let likely = cups::matching(model, &all);
        if let [only] = likely[..] {
            return all.get(only).cloned();
        }
        let rest: Vec<usize> = cups::of_maker(model, &all)
            .into_iter()
            .filter(|i| !likely.contains(i))
            .take(DRIVERS_LISTED)
            .collect();
        let listed: Vec<usize> = likely.iter().copied().chain(rest).collect();
        if listed.is_empty() {
            return None;
        }
        let (mut rows, mut sections, mut texts) = (Vec::new(), Vec::new(), Vec::new());
        for (at, &i) in listed.iter().enumerate() {
            let row = adw::ActionRow::new();
            row.set_use_markup(false);
            row.set_title(&all[i].label);
            rows.push(row);
            sections.push(if at < likely.len() {
                tr!("printers-drivers-likely")
            } else {
                tr!("printers-drivers-maker")
            });
            texts.push(all[i].label.clone());
        }
        let choice = Choice {
            title: tr!("printers-driver-pick", name = printer.name.clone()),
            placeholder: tr!("printers-driver-find"),
            rows,
            filter: widgets::fuzzy_filter(texts),
            current: None,
            sections,
            found_only_from: None,
        };
        let picked = self.sys.ui.choose(choice).await?;
        listed.get(picked).and_then(|&i| all.get(i)).cloned()
    }

    fn add_by_address(self: &Rc<Self>) {
        let this = self.clone();
        glib::spawn_future_local(async move {
            let dialog = this.sys.ui.dialog(
                &tr!("printers-add-address"),
                &tr!("printers-add-address-about"),
            );
            let entry = gtk::Entry::new();
            entry.set_placeholder_text(Some("ipp://192.168.0.10/ipp/print"));
            entry.set_input_purpose(gtk::InputPurpose::Url);
            entry.set_activates_default(true);
            dialog.set_extra_child(Some(&entry));
            dialog.add_responses(&[("cancel", &tr!("ui-cancel")), ("add", &tr!("printers-add"))]);
            dialog.set_response_appearance("add", adw::ResponseAppearance::Suggested);
            dialog.set_default_response(Some("add"));
            dialog.set_close_response("cancel");
            if dialog.choose_future(Some(&this.sys.ui.window)).await != "add" {
                return;
            }
            let Some(uri) = address(&entry.text()) else {
                this.sys
                    .ui
                    .report(&tr!("printers-add-failed"), tr!("printers-address-bad"));
                return;
            };
            let host = uri
                .split("://")
                .nth(1)
                .and_then(|rest| rest.split(['/', ':']).next())
                .unwrap_or_default()
                .to_owned();
            this.add(Found {
                name: host,
                uri,
                model: String::new(),
                socket: None,
            });
        });
    }

    fn remove(self: &Rc<Self>, name: String) {
        let this = self.clone();
        glib::spawn_future_local(async move {
            let called = this
                .known
                .borrow()
                .iter()
                .find(|p| p.name == name)
                .map_or(name.clone(), |p| p.info.clone());
            if this
                .sys
                .ui
                .confirm(
                    &tr!("printers-remove-heading", name = called),
                    &tr!("printers-remove-body"),
                    &tr!("printers-remove"),
                )
                .await
            {
                this.change("PrinterDelete", (name,), tr!("printers-remove-failed"));
            }
        });
    }

    /// A line of text sent to the queue, to see that it prints.
    fn test(self: &Rc<Self>, name: String) {
        let this = self.clone();
        glib::spawn_future_local(async move {
            let text = format!(
                "{}\n\n{}\n",
                tr!("printers-test-text"),
                glib::DateTime::now_local()
                    .ok()
                    .and_then(|t| t.format("%F %R").ok())
                    .unwrap_or_default()
            );
            match cups::run("lp", &["-d", &name, "-t", "subline", "-"], Some(&text)).await {
                Ok(_) => {
                    this.sys.ui.toast(&tr!("printers-test-sent"));
                }
                Err(err) => this.sys.ui.report(&tr!("printers-test-failed"), err),
            }
            this.sys.kick();
        });
    }
}

/// An address typed in as a printer's URI: one with no scheme is taken for IPP.
pub fn address(text: &str) -> Option<String> {
    let text = text.trim();
    if text.is_empty() || text.contains(char::is_whitespace) {
        return None;
    }
    match text.split_once("://") {
        Some((scheme, rest)) => (["ipp", "ipps", "http", "https", "socket", "lpd"]
            .contains(&scheme)
            && !rest.is_empty())
        .then(|| text.to_owned()),
        None if text.contains('/') => Some(format!("ipp://{text}")),
        None => Some(format!("ipp://{text}/ipp/print")),
    }
}

fn queue_row(page: &Weak<Page>, name: &str) -> QueueRow {
    let row = adw::ActionRow::new();
    row.add_prefix(&gtk::Image::from_icon_name("printer-symbolic"));
    let button = |icon: &str, tip: String, act: fn(&Rc<Page>, String)| {
        let button = widgets::icon_button(icon, &tip);
        let (page, name) = (page.clone(), name.to_owned());
        button.connect_clicked(move |_| {
            if let Some(page) = page.upgrade() {
                act(&page, name.clone());
            }
        });
        row.add_suffix(&button);
        button
    };
    let resume = button(
        "media-playback-start-symbolic",
        tr!("printers-resume"),
        |page, name| {
            let this = page.clone();
            glib::spawn_future_local(async move {
                let enabled = this
                    .helper("PrinterSetEnabled", &(name.as_str(), true))
                    .await;
                let accepting = this
                    .helper("PrinterSetAcceptJobs", &(name.as_str(), true, ""))
                    .await;
                if let Err(err) = enabled.and(accepting) {
                    this.sys.ui.report(&tr!("printers-resume-failed"), err);
                }
                this.sys.kick();
            });
        },
    );
    let default = button(
        "non-starred-symbolic",
        tr!("printers-make-default"),
        |page, name| page.change("PrinterSetDefault", (name,), tr!("printers-default-failed")),
    );
    button(
        "document-print-symbolic",
        tr!("printers-test"),
        |page, name| page.test(name),
    );
    button(
        "user-trash-symbolic",
        tr!("printers-remove"),
        |page, name| page.remove(name),
    );
    QueueRow {
        row,
        default,
        resume,
    }
}

pub fn page(ctx: &mut PageCtx) -> adw::PreferencesPage {
    system::page(ctx.ui, |sys| {
        let unanswered = adw::ActionRow::new();
        unanswered.set_title(&tr!("printers-down"));
        unanswered.set_subtitle(&tr!("printers-down-about"));
        let down = adw::PreferencesGroup::new();
        down.add(&unanswered);
        down.set_visible(false);
        sys.page.add(&down);

        let queues = Rows::new(&tr!("printers-queues"), &tr!("printers-none"));
        sys.page.add(&queues.group);

        let found = Rows::new(&tr!("printers-found"), &tr!("printers-found-none"));
        found
            .group
            .set_description(Some(&tr!("printers-found-about")));
        let finding = gtk::Spinner::new();
        let again = widgets::icon_button("view-refresh-symbolic", &tr!("printers-find-again"));
        let header = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        header.append(&finding);
        header.append(&again);
        found.group.set_header_suffix(Some(&header));
        sys.page.add(&found.group);

        let jobs = Rows::new(&tr!("printers-jobs"), "");
        jobs.group.set_visible(false);
        sys.page.add(&jobs.group);

        let more = adw::PreferencesGroup::new();
        let by_address = widgets::nav_row(&tr!("printers-add-address"));
        let pages = widgets::nav_row(&tr!("printers-cups-pages"));
        pages.set_subtitle(&tr!("printers-cups-pages-about"));
        more.add(&by_address);
        more.add(&pages);
        sys.page.add(&more);

        let page = sys.page.clone();
        let this = Rc::new(Page {
            sys,
            down,
            queues,
            found,
            jobs,
            finding,
            known: RefCell::default(),
            seen: RefCell::default(),
            is_default: RefCell::default(),
            looking: Cell::new(false),
        });
        {
            let weak = Rc::downgrade(&this);
            page.connect_map(move |_| {
                if let Some(this) = weak.upgrade() {
                    this.find();
                }
            });
        }
        {
            let weak = Rc::downgrade(&this);
            again.connect_clicked(move |_| {
                if let Some(this) = weak.upgrade() {
                    this.find();
                }
            });
        }
        {
            let weak = Rc::downgrade(&this);
            by_address.connect_activated(move |_| {
                if let Some(this) = weak.upgrade() {
                    this.add_by_address();
                }
            });
        }
        {
            let ui = this.sys.ui.clone();
            pages.connect_activated(move |_| {
                if let Err(err) =
                    gio::AppInfo::launch_default_for_uri(CUPS_PAGES, gio::AppLaunchContext::NONE)
                {
                    ui.report(&tr!("printers-cups-pages-failed"), err);
                }
            });
        }
        this
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_typed_in_is_a_printers_uri() {
        assert_eq!(
            address("192.168.0.10").as_deref(),
            Some("ipp://192.168.0.10/ipp/print")
        );
        assert_eq!(
            address(" printer.local/ipp/print ").as_deref(),
            Some("ipp://printer.local/ipp/print")
        );
        assert_eq!(
            address("ipps://printer.local:631/ipp/print").as_deref(),
            Some("ipps://printer.local:631/ipp/print")
        );
        assert_eq!(
            address("socket://10.0.0.5:9100").as_deref(),
            Some("socket://10.0.0.5:9100")
        );
        assert_eq!(address("ftp://x"), None);
        assert_eq!(address("two words"), None);
        assert_eq!(address("  "), None);
    }

    #[test]
    fn a_queue_says_how_it_is_in_a_line() {
        subline_i18n::with_lang(subline_i18n::Lang::En, || {
            let mut printer = Printer {
                name: "p".into(),
                info: "P".into(),
                model: String::new(),
                state: State::Idle,
                reasons: Vec::new(),
                accepting: true,
                uri: String::new(),
            };
            assert_eq!(state_line(&printer, true, 0), "Default · Ready");
            printer.state = State::Stopped;
            printer.reasons = vec!["media-empty-error".into(), "something-odd".into()];
            assert_eq!(
                state_line(&printer, false, 2),
                "Paused · Out of paper · something-odd · 2 waiting"
            );
        });
    }
}
