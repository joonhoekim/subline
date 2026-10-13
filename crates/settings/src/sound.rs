//! 사운드: the output and input in use, their volume, and the apps playing, from PipeWire. The
//! graph is read from `pw-dump --monitor` while the page is shown, and changed with `wpctl`
//! (WirePlumber), which keeps the chosen default and volumes across logins.

use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    io::BufReader,
    os::unix::process::CommandExt,
    process::{Child, Command, Stdio},
    rc::Rc,
    time::{Duration, Instant},
};

use adw::prelude::*;
use gtk::{gio, glib};
use serde_json::Value;

use crate::{
    pages::PageCtx,
    ui::{Row, Rows},
    widgets,
};

mod graph;

use graph::*;

/// Runs wpctl without waiting on it; a failure is told on stderr only, as the graph shows the
/// outcome anyway.
fn wpctl(args: Vec<String>) {
    glib::spawn_future_local(async move {
        let shown = args.join(" ");
        let result = gio::spawn_blocking(move || Command::new("wpctl").args(&args).stdin(Stdio::null()).output()).await;
        match result {
            Ok(Ok(out)) if out.status.success() => {}
            Ok(Ok(out)) => eprintln!("subline-settings: wpctl {shown}: {}", String::from_utf8_lossy(&out.stderr).trim()),
            Ok(Err(err)) => eprintln!("subline-settings: wpctl {shown}: {err}"),
            Err(_) => {}
        }
    });
}

/// A volume slider that sets the volume of whichever node it is given, at most every 60 ms
/// while dragged, and does not follow the graph while a finger is on it. Its widgets hold it
/// weakly, so an app's row goes away with the app.
struct Slider {
    scale: gtk::Scale,
    mute: gtk::Button,
    label: gtk::Label,
    target: Cell<Option<u32>>,
    muted: Cell<bool>,
    kind: Kind,
    touched: Cell<Option<Instant>>,
    pending: Cell<Option<f64>>,
    sending: Cell<bool>,
    filling: Cell<bool>,
}

impl Slider {
    fn new(kind: Kind) -> Rc<Self> {
        let scale = gtk::Scale::with_range(gtk::Orientation::Horizontal, 0.0, 1.0, 0.01);
        scale.set_hexpand(true);
        scale.set_draw_value(false);
        scale.set_valign(gtk::Align::Center);
        scale.set_size_request(160, 40);
        let mute = widgets::icon_button(volume_icon(1.0, false, kind), "음소거");
        let label = gtk::Label::new(None);
        label.set_width_chars(5);
        label.set_xalign(1.0);
        label.add_css_class("numeric");
        label.add_css_class("dim-label");
        let this = Rc::new(Slider {
            scale,
            mute,
            label,
            target: Cell::new(None),
            muted: Cell::new(false),
            kind,
            touched: Cell::new(None),
            pending: Cell::new(None),
            sending: Cell::new(false),
            filling: Cell::new(false),
        });
        {
            let weak = Rc::downgrade(&this);
            this.scale.connect_value_changed(move |scale| {
                let Some(me) = weak.upgrade() else { return };
                me.label.set_text(&percent(scale.value()));
                me.mute.set_icon_name(volume_icon(scale.value(), me.muted.get(), me.kind));
                if me.filling.get() {
                    return;
                }
                me.touched.set(Some(Instant::now()));
                me.pending.set(Some(scale.value()));
                me.send();
            });
        }
        {
            let weak = Rc::downgrade(&this);
            this.mute.connect_clicked(move |_| {
                let Some(me) = weak.upgrade() else { return };
                let Some(id) = me.target.get() else { return };
                let mute = !me.muted.get();
                me.muted.set(mute);
                me.mute.set_icon_name(volume_icon(me.scale.value(), mute, me.kind));
                me.touched.set(Some(Instant::now()));
                wpctl(vec!["set-mute".into(), id.to_string(), if mute { "1" } else { "0" }.into()]);
            });
        }
        this
    }

    fn send(self: &Rc<Self>) {
        if self.sending.get() {
            return;
        }
        let Some(id) = self.target.get() else { return };
        let Some(volume) = self.pending.take() else { return };
        self.sending.set(true);
        wpctl(vec!["set-volume".into(), id.to_string(), format!("{volume:.3}")]);
        let me = self.clone();
        glib::timeout_add_local_once(Duration::from_millis(60), move || {
            me.sending.set(false);
            me.send();
        });
    }

    /// Shows a node's volume, unless the slider was touched a moment ago.
    fn fill(&self, id: Option<u32>, volume: f64, mute: bool) {
        self.scale.set_sensitive(id.is_some());
        self.mute.set_sensitive(id.is_some());
        let switched = self.target.get() != id;
        self.target.set(id);
        if !switched && self.touched.get().is_some_and(|t| t.elapsed() < Duration::from_millis(800)) {
            return;
        }
        self.muted.set(mute);
        self.filling.set(true);
        if (self.scale.value() - volume).abs() > 0.004 {
            self.scale.set_value(volume);
        }
        self.filling.set(false);
        self.label.set_text(&percent(volume));
        self.mute.set_icon_name(volume_icon(volume, mute, self.kind));
        self.mute.set_tooltip_text(Some(if mute { "소리 켜기" } else { "음소거" }));
    }

    fn row(&self, title: &str) -> adw::ActionRow {
        let row = adw::ActionRow::new();
        row.set_title(title);
        row.add_prefix(&self.mute);
        row.add_suffix(&self.scale);
        row.add_suffix(&self.label);
        row
    }
}

/// A device list with the default picked, and the default's volume.
struct Side {
    kind: Kind,
    group: adw::PreferencesGroup,
    choice: adw::ComboRow,
    names: gtk::StringList,
    ids: RefCell<Vec<u32>>,
    slider: Rc<Slider>,
    filling: Cell<bool>,
}

impl Side {
    fn new(kind: Kind, title: &str) -> Rc<Self> {
        let group = adw::PreferencesGroup::new();
        group.set_title(title);
        let title = match kind {
            Kind::Sink => "출력 장치",
            Kind::Source => "입력 장치",
        };
        let choice = widgets::combo_row(title, &[] as &[&str], None);
        let names = widgets::combo_list(&choice);
        group.add(&choice);
        let slider = Slider::new(kind);
        group.add(&slider.row("음량"));
        let this = Rc::new(Side { kind, group, choice, names, ids: RefCell::default(), slider, filling: Cell::new(false) });
        {
            let me = this.clone();
            this.choice.connect_selected_notify(move |row| {
                if me.filling.get() {
                    return;
                }
                if let Some(id) = me.ids.borrow().get(row.selected() as usize) {
                    wpctl(vec!["set-default".into(), id.to_string()]);
                }
            });
        }
        this
    }

    fn fill(&self, devices: &[Device], default: Option<u32>) {
        let ids: Vec<u32> = devices.iter().map(|d| d.id).collect();
        self.filling.set(true);
        let titles: Vec<String> = devices.iter().map(|d| d.title.clone()).collect();
        let shown: Vec<String> = (0..self.names.n_items()).filter_map(|i| self.names.string(i)).map(|s| s.to_string()).collect();
        if shown != titles || *self.ids.borrow() != ids {
            let refs: Vec<&str> = titles.iter().map(String::as_str).collect();
            self.names.splice(0, self.names.n_items(), &refs);
            self.ids.replace(ids.clone());
        }
        let selected = default.and_then(|d| ids.iter().position(|&i| i == d));
        self.choice.set_selected(selected.map_or(gtk::INVALID_LIST_POSITION, |i| i as u32));
        self.filling.set(false);
        self.choice.set_sensitive(!devices.is_empty());
        self.choice.set_subtitle(match (devices.is_empty(), selected.is_none(), self.kind) {
            (true, _, Kind::Sink) => "출력 장치가 없다",
            (true, _, Kind::Source) => "입력 장치가 없다",
            (false, true, _) => "고른 장치가 없다",
            _ => "",
        });
        let device = selected.map(|i| &devices[i]);
        self.slider.fill(device.map(|d| d.id), device.map_or(0.0, |d| d.volume), device.is_some_and(|d| d.mute));
    }
}

struct AppRow {
    row: adw::ActionRow,
    icon: gtk::Image,
    slider: Rc<Slider>,
}

impl Row for AppRow {
    fn row(&self) -> &adw::ActionRow {
        &self.row
    }
}

struct Page {
    outputs: Rc<Side>,
    inputs: Rc<Side>,
    apps: Rows<AppRow>,
    missing: adw::PreferencesGroup,
    graph: RefCell<Graph>,
    child: RefCell<Option<Child>>,
    /// Bumped on every start and stop, so a reader of an older pw-dump knows to go quiet.
    run: Cell<u64>,
    dirty: Cell<bool>,
}

pub fn page(ctx: &mut PageCtx) -> adw::PreferencesPage {
    let page = adw::PreferencesPage::new();
    let missing = adw::PreferencesGroup::new();
    let row = adw::ActionRow::new();
    row.set_title("PipeWire에 닿지 못했다");
    row.set_subtitle("pw-dump와 wpctl(WirePlumber)이 있어야 한다");
    row.add_prefix(&gtk::Image::from_icon_name("dialog-warning-symbolic"));
    missing.add(&row);
    missing.set_visible(false);
    page.add(&missing);
    let this = Rc::new(Page {
        outputs: Side::new(Kind::Sink, "출력"),
        inputs: Side::new(Kind::Source, "입력"),
        apps: Rows::new("앱", "소리를 내는 앱이 없다"),
        missing,
        graph: RefCell::default(),
        child: RefCell::default(),
        run: Cell::new(0),
        dirty: Cell::new(false),
    });
    page.add(&this.outputs.group);
    page.add(&this.inputs.group);
    page.add(&this.apps.group);
    ctx.add_groups(&page);
    {
        let me = this.clone();
        page.connect_map(move |_| me.start());
    }
    {
        let me = this.clone();
        page.connect_unmap(move |_| me.stop());
    }
    page
}

impl Page {
    fn start(self: &Rc<Self>) {
        self.stop();
        let run = self.run.get();
        let (tx, rx) = async_channel::unbounded::<Vec<Value>>();
        let mut command = Command::new("pw-dump");
        command.args(["--monitor", "--no-colors"]).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
        // pw-dump only notices a closed pipe on its next write, which may be long after we quit.
        unsafe {
            command.pre_exec(|| {
                libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM);
                Ok(())
            });
        }
        let spawned = command.spawn();
        let mut child = match spawned {
            Ok(child) => child,
            Err(err) => {
                eprintln!("subline-settings: pw-dump: {err}");
                self.missing.set_visible(true);
                return;
            }
        };
        let stdout = child.stdout.take().expect("piped");
        self.child.replace(Some(child));
        std::thread::spawn(move || {
            let chunks = serde_json::Deserializer::from_reader(BufReader::new(stdout)).into_iter::<Vec<Value>>();
            for chunk in chunks {
                let Ok(chunk) = chunk else { break };
                if tx.send_blocking(chunk).is_err() {
                    break;
                }
            }
        });
        let me = self.clone();
        glib::spawn_future_local(async move {
            let mut first = true;
            while let Ok(chunk) = rx.recv().await {
                if me.run.get() != run {
                    return;
                }
                apply(&mut me.graph.borrow_mut(), chunk);
                while let Ok(more) = rx.try_recv() {
                    apply(&mut me.graph.borrow_mut(), more);
                }
                if first {
                    first = false;
                    me.show();
                } else if !me.dirty.replace(true) {
                    let me = me.clone();
                    glib::timeout_add_local_once(Duration::from_millis(100), move || {
                        me.dirty.set(false);
                        me.show();
                    });
                }
            }
            if me.run.get() == run {
                me.missing.set_visible(true);
                me.stop();
            }
        });
    }

    fn stop(&self) {
        self.run.set(self.run.get() + 1);
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        self.graph.borrow_mut().clear();
    }

    fn show(self: &Rc<Self>) {
        self.missing.set_visible(false);
        let audio = audio(&self.graph.borrow());
        self.outputs.fill(&audio.sinks, audio.default_sink);
        self.inputs.fill(&audio.sources, audio.default_source);
        let keys: Vec<String> = audio.streams.iter().map(|s| s.id.to_string()).collect();
        let streams: BTreeMap<String, &Stream> = audio.streams.iter().map(|s| (s.id.to_string(), s)).collect();
        let make = |_: &str| {
            let slider = Slider::new(Kind::Sink);
            let row = slider.row("");
            row.set_use_markup(false);
            let icon = widgets::app_icon(None, None);
            row.add_prefix(&icon);
            AppRow { row, icon, slider }
        };
        let update = |key: &str, r: &AppRow| {
            let Some(s) = streams.get(key) else { return };
            r.row.set_title(&s.app);
            r.row.set_subtitle(&s.media);
            widgets::set_app_icon(&r.icon, None, s.icon.as_deref());
            r.slider.fill(Some(s.id), s.volume, s.mute);
        };
        self.apps.show(&keys, make, update);
    }
}

