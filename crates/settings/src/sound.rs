//! 사운드: the output and input in use, their volume, and the apps playing, from PipeWire. The
//! graph is read from `pw-dump --monitor` while the page is shown, and changed with `wpctl`
//! (WirePlumber), which keeps the chosen default and volumes across logins.

use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, HashSet},
    io::BufReader,
    os::unix::process::CommandExt,
    process::{Child, Command, Stdio},
    rc::Rc,
    time::{Duration, Instant},
};

use adw::prelude::*;
use gtk::{gio, glib};
use serde_json::Value;

use crate::ui::{Row, Rows};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Sink,
    Source,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Device {
    pub id: u32,
    pub name: String,
    pub title: String,
    /// Cubic, as wpctl shows and takes it: 0.0–1.0 and more.
    pub volume: f64,
    pub mute: bool,
    priority: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Stream {
    pub id: u32,
    pub app: String,
    pub media: String,
    pub icon: Option<String>,
    pub volume: f64,
    pub mute: bool,
}

#[derive(Debug, Default, PartialEq)]
pub struct Audio {
    pub sinks: Vec<Device>,
    pub sources: Vec<Device>,
    pub streams: Vec<Stream>,
    pub default_sink: Option<u32>,
    pub default_source: Option<u32>,
    /// Sinks left out for being behind a filter.
    pub hidden_sinks: usize,
}

/// The graph as pw-dump has told it so far, by object id.
pub type Graph = BTreeMap<u64, Value>;

/// Takes in one array from pw-dump: objects replace what was there under their id, and an
/// object without a type is one that went away.
pub fn apply(graph: &mut Graph, chunk: Vec<Value>) {
    for object in chunk {
        let Some(id) = object.get("id").and_then(Value::as_u64) else { continue };
        if object.get("type").is_none() {
            graph.remove(&id);
        } else {
            graph.insert(id, object);
        }
    }
}

fn props(object: &Value) -> Option<&serde_json::Map<String, Value>> {
    object.get("info")?.get("props")?.as_object()
}

fn text(props: &serde_json::Map<String, Value>, key: &str) -> Option<String> {
    match props.get(key)? {
        Value::String(s) if !s.is_empty() => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

fn is(object: &Value, kind: &str) -> bool {
    object.get("type").and_then(Value::as_str).is_some_and(|t| t.rsplit(':').next() == Some(kind))
}

/// Volume and mute from a node's Props: the mean of the channel volumes, cube-rooted.
fn level(object: &Value) -> (f64, bool) {
    let props = object.get("info").and_then(|i| i.get("params")).and_then(|p| p.get("Props")).and_then(Value::as_array);
    let Some(p) = props.and_then(|p| p.iter().find(|p| p.get("channelVolumes").is_some())) else { return (1.0, false) };
    let volumes: Vec<f64> = p.get("channelVolumes").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_f64).collect()).unwrap_or_default();
    let mean = if volumes.is_empty() { 1.0 } else { volumes.iter().sum::<f64>() / volumes.len() as f64 };
    (mean.cbrt(), p.get("mute").and_then(Value::as_bool).unwrap_or(false))
}

/// The node name the "default" metadata gives for `key`, whose value is `{"name": …}` (or
/// that as a string, from older versions).
fn default_name(graph: &Graph, key: &str) -> Option<String> {
    for object in graph.values().filter(|o| is(o, "Metadata")) {
        for entry in object.get("metadata").and_then(Value::as_array).into_iter().flatten() {
            if entry.get("key").and_then(Value::as_str) != Some(key) || entry.get("subject").and_then(Value::as_u64) != Some(0) {
                continue;
            }
            let value = match entry.get("value") {
                Some(Value::String(s)) => serde_json::from_str(s).ok(),
                other => other.cloned(),
            };
            if let Some(name) = value.as_ref().and_then(|v| v.get("name")).and_then(Value::as_str) {
                return Some(name.to_owned());
            }
        }
    }
    None
}

/// Devices that a filter (a filter-chain, echo cancelling) plays into or records from: choosing
/// them would go around the filter, which on this tablet protects the speakers.
fn behind_filters(graph: &Graph) -> HashSet<u64> {
    let mut filters: Vec<(u64, bool, Option<String>)> = Vec::new();
    for (id, object) in graph {
        let Some(p) = props(object) else { continue };
        if p.get("node.link-group").is_none() {
            continue;
        }
        match p.get("media.class").and_then(Value::as_str) {
            Some("Stream/Output/Audio") => filters.push((*id, true, text(p, "target.object"))),
            Some("Stream/Input/Audio") => filters.push((*id, false, text(p, "target.object"))),
            _ => {}
        }
    }
    let mut hidden = HashSet::new();
    for (id, object) in graph {
        if is(object, "Link") {
            let info = object.get("info");
            let from = info.and_then(|i| i.get("output-node-id")).and_then(Value::as_u64);
            let to = info.and_then(|i| i.get("input-node-id")).and_then(Value::as_u64);
            for (filter, output, _) in &filters {
                match (output, from, to) {
                    (true, Some(f), Some(t)) if f == *filter => hidden.insert(t),
                    (false, Some(f), Some(t)) if t == *filter => hidden.insert(f),
                    _ => false,
                };
            }
        } else if let Some(p) = props(object) {
            let names = [text(p, "node.name"), text(p, "object.serial")];
            if filters.iter().any(|(_, _, target)| target.is_some() && names.contains(target)) {
                hidden.insert(*id);
            }
        }
    }
    hidden
}

pub fn audio(graph: &Graph) -> Audio {
    let hidden = behind_filters(graph);
    let default_sink = default_name(graph, "default.audio.sink");
    let default_source = default_name(graph, "default.audio.source");
    let mut audio = Audio::default();
    for (&id, object) in graph {
        if !is(object, "Node") {
            continue;
        }
        let Some(p) = props(object) else { continue };
        let class = p.get("media.class").and_then(Value::as_str).unwrap_or_default();
        let name = text(p, "node.name").unwrap_or_default();
        let (volume, mute) = level(object);
        let kind = if class.starts_with("Audio/Sink") {
            Some(Kind::Sink)
        } else if class.starts_with("Audio/Source") {
            Some(Kind::Source)
        } else {
            None
        };
        if let Some(kind) = kind {
            let is_default = match kind {
                Kind::Sink => default_sink.as_deref() == Some(name.as_str()),
                Kind::Source => default_source.as_deref() == Some(name.as_str()),
            };
            if hidden.contains(&id) && !is_default {
                audio.hidden_sinks += usize::from(kind == Kind::Sink);
                continue;
            }
            let device = Device {
                id: id as u32,
                title: text(p, "node.description").or_else(|| text(p, "node.nick")).unwrap_or_else(|| name.clone()),
                name,
                volume,
                mute,
                priority: p.get("priority.session").and_then(Value::as_i64).unwrap_or(0),
            };
            let list = match kind {
                Kind::Sink => &mut audio.sinks,
                Kind::Source => &mut audio.sources,
            };
            if is_default {
                match kind {
                    Kind::Sink => audio.default_sink = Some(device.id),
                    Kind::Source => audio.default_source = Some(device.id),
                }
            }
            list.push(device);
        } else if class == "Stream/Output/Audio" && p.get("node.link-group").is_none() && p.get("stream.monitor").and_then(Value::as_bool) != Some(true) {
            let app = text(p, "application.name").or_else(|| text(p, "node.description")).unwrap_or_else(|| name.clone());
            audio.streams.push(Stream {
                id: id as u32,
                media: text(p, "media.name").filter(|m| *m != app).unwrap_or_default(),
                app,
                icon: text(p, "application.icon-name").or_else(|| text(p, "application.process.binary")),
                volume,
                mute,
            });
        }
    }
    for list in [&mut audio.sinks, &mut audio.sources] {
        list.sort_by(|a, b| b.priority.cmp(&a.priority).then(a.title.cmp(&b.title)));
    }
    audio.streams.sort_by(|a, b| a.app.cmp(&b.app).then(a.id.cmp(&b.id)));
    audio
}

pub fn percent(volume: f64) -> String {
    format!("{}%", (volume * 100.0).round() as i64)
}

fn volume_icon(volume: f64, mute: bool, kind: Kind) -> &'static str {
    match (kind, mute || volume <= 0.0) {
        (Kind::Source, true) => "microphone-disabled-symbolic",
        (Kind::Source, false) => "audio-input-microphone-symbolic",
        (Kind::Sink, true) => "audio-volume-muted-symbolic",
        (Kind::Sink, false) if volume < 0.34 => "audio-volume-low-symbolic",
        (Kind::Sink, false) if volume < 0.67 => "audio-volume-medium-symbolic",
        _ => "audio-volume-high-symbolic",
    }
}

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
        let mute = gtk::Button::new();
        mute.add_css_class("flat");
        mute.add_css_class("circular");
        mute.add_css_class("touch");
        mute.set_valign(gtk::Align::Center);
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
        let names = gtk::StringList::new(&[]);
        let choice = adw::ComboRow::new();
        choice.set_title(match kind {
            Kind::Sink => "출력 장치",
            Kind::Source => "입력 장치",
        });
        choice.set_model(Some(&names));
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

pub fn page() -> adw::PreferencesPage {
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
        self.outputs.group.set_description((audio.hidden_sinks > 0).then_some("스피커 보호 필터처럼 다른 출력이 거쳐 가는 장치는 목록에 없다."));
        self.inputs.fill(&audio.sources, audio.default_source);
        let keys: Vec<String> = audio.streams.iter().map(|s| s.id.to_string()).collect();
        let streams: BTreeMap<String, &Stream> = audio.streams.iter().map(|s| (s.id.to_string(), s)).collect();
        let make = |_: &str| {
            let slider = Slider::new(Kind::Sink);
            let row = slider.row("");
            row.set_use_markup(false);
            let icon = gtk::Image::new();
            icon.set_pixel_size(32);
            row.add_prefix(&icon);
            AppRow { row, icon, slider }
        };
        let update = |key: &str, r: &AppRow| {
            let Some(s) = streams.get(key) else { return };
            r.row.set_title(&s.app);
            r.row.set_subtitle(&s.media);
            let theme = gtk::IconTheme::for_display(&r.row.display());
            let icon = s.icon.as_deref().filter(|i| theme.has_icon(i)).unwrap_or("application-x-executable");
            r.icon.set_icon_name(Some(icon));
            r.slider.fill(Some(s.id), s.volume, s.mute);
        };
        self.apps.show(&keys, make, update);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn graph() -> Graph {
        let mut graph = Graph::new();
        apply(&mut graph, serde_json::from_str(include_str!("fixtures/pw-dump.json")).unwrap());
        graph
    }

    #[test]
    fn devices_streams_and_defaults() {
        let audio = audio(&graph());
        let titles: Vec<&str> = audio.sinks.iter().map(|d| d.title.as_str()).collect();
        assert_eq!(titles, ["Speakers"], "the raw speaker sink is behind the protecting filter");
        assert_eq!(audio.hidden_sinks, 1);
        assert_eq!(audio.default_sink, Some(36));
        assert_eq!(percent(audio.sinks[0].volume), "97%");
        assert_eq!(audio.sources.len(), 1);
        assert_eq!(audio.default_source, Some(81));
        assert_eq!(audio.sources[0].title, "Built-in Audio Internal Microphones");
        assert_eq!(audio.streams.len(), 1, "the filter's own stream is no app");
        let firefox = &audio.streams[0];
        assert_eq!((firefox.app.as_str(), firefox.media.as_str(), firefox.mute), ("Firefox", "AudioStream", true));
        assert_eq!(percent(firefox.volume), "50%");
    }

    #[test]
    fn a_device_behind_a_filter_shows_when_it_is_the_default() {
        let mut graph = graph();
        for object in graph.values_mut() {
            if let Some(entries) = object.get_mut("metadata").and_then(Value::as_array_mut) {
                for e in entries {
                    if e["key"] == "default.audio.sink" {
                        e["value"] = serde_json::json!({"name": "alsa_output.platform-sound.HiFi__Speaker__sink"});
                    }
                }
            }
        }
        let audio = audio(&graph);
        assert_eq!(audio.sinks.len(), 2);
        assert_eq!(audio.default_sink, Some(80));
    }

    #[test]
    fn monitor_updates_and_removals() {
        let mut graph = graph();
        let mut node: Value = graph[&120].clone();
        node["info"]["params"]["Props"][0]["channelVolumes"] = serde_json::json!([1.0, 1.0]);
        apply(&mut graph, vec![node]);
        assert_eq!(percent(audio(&graph).streams[0].volume), "100%");
        apply(&mut graph, vec![serde_json::json!({"id": 120, "info": null})]);
        assert!(audio(&graph).streams.is_empty());
        apply(&mut graph, vec![serde_json::json!({"id": 43, "metadata": null})]);
        assert_eq!(audio(&graph).default_sink, None);
    }

    #[test]
    fn string_metadata_values() {
        let mut graph = graph();
        apply(
            &mut graph,
            vec![serde_json::json!({"id": 43, "type": "PipeWire:Interface:Metadata", "metadata": [
                {"subject": 0, "key": "default.audio.source", "type": "Spa:String:JSON", "value": "{\"name\": \"alsa_input.platform-sound.HiFi__Mic__source\"}"}
            ]})],
        );
        let audio = audio(&graph);
        assert_eq!(audio.default_source, Some(81));
        assert_eq!(audio.default_sink, None);
    }

    #[test]
    fn icons() {
        assert_eq!(volume_icon(0.5, true, Kind::Sink), "audio-volume-muted-symbolic");
        assert_eq!(volume_icon(0.0, false, Kind::Sink), "audio-volume-muted-symbolic");
        assert_eq!(volume_icon(0.2, false, Kind::Sink), "audio-volume-low-symbolic");
        assert_eq!(volume_icon(0.9, false, Kind::Sink), "audio-volume-high-symbolic");
        assert_eq!(volume_icon(0.9, true, Kind::Source), "microphone-disabled-symbolic");
    }
}
