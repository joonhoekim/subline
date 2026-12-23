//! 사운드: the output and input in use, their volume, the profile of each card that has more
//! than one, and the apps playing, from PipeWire. The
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
use subline_i18n::tr;

use crate::{
    pages::PageCtx,
    ui::{Row, Rows},
    widgets,
};

use subline_services::audio as graph;

use graph::*;

/// Runs wpctl without waiting on it; a failure is told on stderr only, as the graph shows the
/// outcome anyway.
fn wpctl(args: Vec<String>) {
    glib::spawn_future_local(async move {
        let shown = args.join(" ");
        let result = gio::spawn_blocking(move || {
            Command::new("wpctl")
                .args(&args)
                .stdin(Stdio::null())
                .output()
        })
        .await;
        match result {
            Ok(Ok(out)) if out.status.success() => {}
            Ok(Ok(out)) => eprintln!(
                "subline-settings: wpctl {shown}: {}",
                String::from_utf8_lossy(&out.stderr).trim()
            ),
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
    direction: Direction,
    touched: Cell<Option<Instant>>,
    pending: Cell<Option<f64>>,
    sending: Cell<bool>,
    filling: Cell<bool>,
}

impl Slider {
    fn new(direction: Direction) -> Rc<Self> {
        let scale = crate::widgets::no_scroll(gtk::Scale::with_range(
            gtk::Orientation::Horizontal,
            0.0,
            1.0,
            0.01,
        ));
        scale.set_hexpand(true);
        scale.set_draw_value(false);
        scale.set_valign(gtk::Align::Center);
        scale.set_size_request(160, 40);
        let mute = widgets::icon_button(volume_icon(1.0, false, direction), &tr!("sound-mute"));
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
            direction,
            touched: Cell::new(None),
            pending: Cell::new(None),
            sending: Cell::new(false),
            filling: Cell::new(false),
        });
        {
            let weak = Rc::downgrade(&this);
            this.scale.connect_value_changed(move |scale| {
                let Some(this) = weak.upgrade() else { return };
                this.label.set_text(&percent(scale.value()));
                this.mute.set_icon_name(volume_icon(
                    scale.value(),
                    this.muted.get(),
                    this.direction,
                ));
                if this.filling.get() {
                    return;
                }
                this.touched.set(Some(Instant::now()));
                this.pending.set(Some(scale.value()));
                this.send();
            });
        }
        {
            let weak = Rc::downgrade(&this);
            this.mute.connect_clicked(move |_| {
                let Some(this) = weak.upgrade() else { return };
                let Some(id) = this.target.get() else { return };
                let mute = !this.muted.get();
                this.muted.set(mute);
                this.mute
                    .set_icon_name(volume_icon(this.scale.value(), mute, this.direction));
                this.touched.set(Some(Instant::now()));
                wpctl(vec![
                    "set-mute".into(),
                    id.to_string(),
                    if mute { "1" } else { "0" }.into(),
                ]);
            });
        }
        this
    }

    fn send(self: &Rc<Self>) {
        if self.sending.get() {
            return;
        }
        let Some(id) = self.target.get() else { return };
        let Some(volume) = self.pending.take() else {
            return;
        };
        self.sending.set(true);
        wpctl(vec![
            "set-volume".into(),
            id.to_string(),
            format!("{volume:.3}"),
        ]);
        let this = self.clone();
        glib::timeout_add_local_once(Duration::from_millis(60), move || {
            this.sending.set(false);
            this.send();
        });
    }

    /// Shows a node's volume, unless the slider was touched a moment ago.
    fn render(&self, id: Option<u32>, volume: f64, mute: bool) {
        self.scale.set_sensitive(id.is_some());
        self.mute.set_sensitive(id.is_some());
        let switched = self.target.get() != id;
        self.target.set(id);
        if !switched
            && self
                .touched
                .get()
                .is_some_and(|t| t.elapsed() < Duration::from_millis(800))
        {
            return;
        }
        self.muted.set(mute);
        self.filling.set(true);
        if (self.scale.value() - volume).abs() > 0.004 {
            self.scale.set_value(volume);
        }
        self.filling.set(false);
        self.label.set_text(&percent(volume));
        self.mute
            .set_icon_name(volume_icon(volume, mute, self.direction));
        self.mute.set_tooltip_text(Some(&if mute {
            tr!("sound-unmute")
        } else {
            tr!("sound-mute")
        }));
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
    direction: Direction,
    group: adw::PreferencesGroup,
    choice: adw::ComboRow,
    names: gtk::StringList,
    ids: RefCell<Vec<u32>>,
    slider: Rc<Slider>,
    filling: Cell<bool>,
}

impl Side {
    fn new(direction: Direction, title: &str) -> Rc<Self> {
        let group = adw::PreferencesGroup::new();
        group.set_title(title);
        let title = match direction {
            Direction::Sink => tr!("sound-output-device"),
            Direction::Source => tr!("sound-input-device"),
        };
        let choice = widgets::combo_row(&title, &[] as &[&str], None);
        let names = widgets::combo_list(&choice);
        group.add(&choice);
        let slider = Slider::new(direction);
        group.add(&slider.row(&tr!("sound-volume")));
        let this = Rc::new(Side {
            direction,
            group,
            choice,
            names,
            ids: RefCell::default(),
            slider,
            filling: Cell::new(false),
        });
        {
            let weak = Rc::downgrade(&this);
            this.choice.connect_selected_notify(move |row| {
                let Some(this) = weak.upgrade() else { return };
                if this.filling.get() {
                    return;
                }
                if let Some(id) = this.ids.borrow().get(row.selected() as usize) {
                    wpctl(vec!["set-default".into(), id.to_string()]);
                }
            });
        }
        this
    }

    fn render(&self, devices: &[Device], default: Option<u32>) {
        let ids: Vec<u32> = devices.iter().map(|d| d.id).collect();
        self.filling.set(true);
        let titles: Vec<String> = devices.iter().map(|d| d.title.clone()).collect();
        let shown: Vec<String> = (0..self.names.n_items())
            .filter_map(|i| self.names.string(i))
            .map(|s| s.to_string())
            .collect();
        if shown != titles || *self.ids.borrow() != ids {
            let refs: Vec<&str> = titles.iter().map(String::as_str).collect();
            self.names.splice(0, self.names.n_items(), &refs);
            self.ids.replace(ids.clone());
        }
        let selected = default.and_then(|d| ids.iter().position(|&i| i == d));
        self.choice
            .set_selected(selected.map_or(gtk::INVALID_LIST_POSITION, |i| i as u32));
        self.filling.set(false);
        self.choice.set_sensitive(!devices.is_empty());
        self.choice.set_subtitle(
            &match (devices.is_empty(), selected.is_none(), self.direction) {
                (true, _, Direction::Sink) => tr!("sound-no-output"),
                (true, _, Direction::Source) => tr!("sound-no-input"),
                (false, true, _) => tr!("sound-none-chosen"),
                _ => String::new(),
            },
        );
        let device = selected.map(|i| &devices[i]);
        self.slider.render(
            device.map(|d| d.id),
            device.map_or(0.0, |d| d.volume),
            device.is_some_and(|d| d.mute),
        );
    }
}

/// One of a card's profiles: what its jacks and channels are used as.
#[derive(Debug, Clone, PartialEq)]
pub struct Profile {
    pub index: u32,
    pub title: String,
    /// Its jack is plugged, as far as the card knows.
    pub available: bool,
}

/// A sound card (a PipeWire device) with more than one profile to pick from.
#[derive(Debug, Clone, PartialEq)]
pub struct Card {
    pub id: u32,
    pub title: String,
    pub profiles: Vec<Profile>,
    pub current: Option<u32>,
}

/// The cards with a choice of profile, by name.
pub fn cards(graph: &Graph) -> Vec<Card> {
    let mut cards: Vec<Card> = graph
        .values()
        .filter(|o| is(o, "Device"))
        .filter_map(|o| {
            let info = o.get("info")?;
            let props = info.get("props")?;
            if props.get("media.class").and_then(Value::as_str) != Some("Audio/Device") {
                return None;
            }
            let params = info.get("params")?;
            let index = |p: &Value| p.get("index").and_then(Value::as_u64).map(|i| i as u32);
            let profiles: Vec<Profile> = params
                .get("EnumProfile")?
                .as_array()?
                .iter()
                .filter_map(|p| {
                    let name = p
                        .get("description")
                        .or(p.get("name"))
                        .and_then(Value::as_str)?;
                    Some(Profile {
                        index: index(p)?,
                        title: name.to_owned(),
                        available: p.get("available").and_then(Value::as_str) != Some("no"),
                    })
                })
                .collect();
            let title = ["device.description", "device.nick", "device.name"]
                .iter()
                .find_map(|k| props.get(*k).and_then(Value::as_str))?;
            Some(Card {
                id: o.get("id")?.as_u64()? as u32,
                title: title.to_owned(),
                profiles,
                current: params.get("Profile").and_then(|p| p.get(0)).and_then(index),
            })
        })
        .filter(|c| c.profiles.len() > 1)
        .collect();
    cards.sort_by(|a, b| (&a.title, a.id).cmp(&(&b.title, b.id)));
    cards
}

/// The cards' rows: made anew when the cards or their profiles change, else only the pick
/// follows the graph.
struct Cards {
    group: adw::PreferencesGroup,
    rows: RefCell<Vec<adw::ComboRow>>,
    shown: Rc<RefCell<Vec<Card>>>,
    filling: Rc<Cell<bool>>,
}

impl Cards {
    fn new() -> Self {
        let group = adw::PreferencesGroup::new();
        group.set_title(&tr!("sound-cards"));
        group.set_description(Some(&tr!("sound-cards-about")));
        group.set_visible(false);
        Cards {
            group,
            rows: RefCell::default(),
            shown: Rc::default(),
            filling: Rc::default(),
        }
    }

    fn render(&self, cards: Vec<Card>) {
        let same =
            |a: &Card, b: &Card| a.id == b.id && a.title == b.title && a.profiles == b.profiles;
        let kept = self.shown.borrow().len() == cards.len()
            && self
                .shown
                .borrow()
                .iter()
                .zip(&cards)
                .all(|(a, b)| same(a, b));
        self.filling.set(true);
        if !kept {
            for row in self.rows.borrow_mut().drain(..) {
                self.group.remove(&row);
            }
            for (at, card) in cards.iter().enumerate() {
                let labels: Vec<String> = card
                    .profiles
                    .iter()
                    .map(|p| {
                        if p.available {
                            p.title.clone()
                        } else {
                            tr!("sound-profile-unplugged", profile = p.title.as_str())
                        }
                    })
                    .collect();
                let row = widgets::combo_row(&card.title, &labels, None);
                row.set_use_markup(false);
                row.set_use_subtitle(true);
                let (shown, filling) = (self.shown.clone(), self.filling.clone());
                row.connect_selected_notify(move |row| {
                    if filling.get() {
                        return;
                    }
                    let shown = shown.borrow();
                    let Some(card) = shown.get(at) else { return };
                    if let Some(profile) = card.profiles.get(row.selected() as usize) {
                        wpctl(vec![
                            "set-profile".into(),
                            card.id.to_string(),
                            profile.index.to_string(),
                        ]);
                    }
                });
                self.group.add(&row);
                self.rows.borrow_mut().push(row);
            }
        }
        for (row, card) in self.rows.borrow().iter().zip(&cards) {
            let at = card
                .current
                .and_then(|c| card.profiles.iter().position(|p| p.index == c));
            row.set_selected(at.map_or(gtk::INVALID_LIST_POSITION, |i| i as u32));
        }
        self.group.set_visible(!cards.is_empty());
        self.shown.replace(cards);
        self.filling.set(false);
    }
}

struct AppRow {
    row: adw::ActionRow,
    icon: gtk::Image,
    slider: Rc<Slider>,
}

impl Row for AppRow {
    fn row(&self) -> &adw::PreferencesRow {
        self.row.upcast_ref()
    }
}

struct Page {
    outputs: Rc<Side>,
    inputs: Rc<Side>,
    cards: Cards,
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
    row.set_title(&tr!("sound-no-pipewire"));
    row.set_subtitle(&tr!("sound-no-pipewire-about"));
    row.add_prefix(&gtk::Image::from_icon_name("dialog-warning-symbolic"));
    missing.add(&row);
    missing.set_visible(false);
    page.add(&missing);
    let this = Rc::new(Page {
        outputs: Side::new(Direction::Sink, &tr!("sound-output")),
        inputs: Side::new(Direction::Source, &tr!("sound-input")),
        cards: Cards::new(),
        apps: Rows::new(&tr!("sound-apps"), &tr!("sound-apps-empty")),
        missing,
        graph: RefCell::default(),
        child: RefCell::default(),
        run: Cell::new(0),
        dirty: Cell::new(false),
    });
    page.add(&this.outputs.group);
    page.add(&this.inputs.group);
    page.add(&this.cards.group);
    page.add(&this.apps.group);
    ctx.add_groups(&page);
    {
        let this = this.clone();
        page.connect_map(move |_| this.start());
    }
    {
        let this = this.clone();
        page.connect_unmap(move |_| this.stop());
    }
    page
}

impl Page {
    fn start(self: &Rc<Self>) {
        self.stop();
        let run = self.run.get();
        let (tx, rx) = async_channel::unbounded::<Vec<Value>>();
        let mut command = Command::new("pw-dump");
        command
            .args(["--monitor", "--no-colors"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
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
            let chunks = serde_json::Deserializer::from_reader(BufReader::new(stdout))
                .into_iter::<Vec<Value>>();
            for chunk in chunks {
                let Ok(chunk) = chunk else { break };
                if tx.send_blocking(chunk).is_err() {
                    break;
                }
            }
        });
        let this = self.clone();
        glib::spawn_future_local(async move {
            let mut first = true;
            while let Ok(chunk) = rx.recv().await {
                if this.run.get() != run {
                    return;
                }
                apply(&mut this.graph.borrow_mut(), chunk);
                while let Ok(more) = rx.try_recv() {
                    apply(&mut this.graph.borrow_mut(), more);
                }
                if first {
                    first = false;
                    this.render();
                } else if !this.dirty.replace(true) {
                    let this = this.clone();
                    glib::timeout_add_local_once(Duration::from_millis(100), move || {
                        this.dirty.set(false);
                        this.render();
                    });
                }
            }
            if this.run.get() == run {
                this.missing.set_visible(true);
                this.stop();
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

    fn render(self: &Rc<Self>) {
        self.missing.set_visible(false);
        let audio = audio(&self.graph.borrow());
        self.outputs.render(&audio.sinks, audio.default_sink);
        self.inputs.render(&audio.sources, audio.default_source);
        self.cards.render(cards(&self.graph.borrow()));
        let keys: Vec<String> = audio.streams.iter().map(|s| s.id.to_string()).collect();
        let streams: BTreeMap<String, &Stream> = audio
            .streams
            .iter()
            .map(|s| (s.id.to_string(), s))
            .collect();
        let make = |_: &str| {
            let slider = Slider::new(Direction::Sink);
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
            r.slider.render(Some(s.id), s.volume, s.mute);
        };
        self.apps.show(&keys, make, update);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cards_with_a_choice_of_profile() {
        let dump = serde_json::json!([
            {"id": 89, "type": "PipeWire:Interface:Device", "info": {
                "props": {"media.class": "Audio/Device", "device.description": "Built-in Audio"},
                "params": {
                    "EnumProfile": [
                        {"index": 0, "name": "off", "description": "Off", "available": "yes"},
                        {"index": 1, "name": "output:analog-stereo", "description": "Analog Stereo Output", "available": "yes"},
                        {"index": 4, "name": "output:hdmi-stereo", "description": "Digital Stereo (HDMI) Output", "available": "no"}
                    ],
                    "Profile": [{"index": 1, "name": "output:analog-stereo", "save": false}]
                }
            }},
            {"id": 90, "type": "PipeWire:Interface:Device", "info": {
                "props": {"media.class": "Audio/Device", "device.description": "One way"},
                "params": {"EnumProfile": [{"index": 0, "name": "on", "description": "On"}], "Profile": [{"index": 0}]}
            }},
            {"id": 70, "type": "PipeWire:Interface:Device", "info": {"props": {"media.class": "Video/Device", "device.description": "Camera"}, "params": {"EnumProfile": [], "Profile": []}}},
            {"id": 36, "type": "PipeWire:Interface:Node", "info": {"props": {"media.class": "Audio/Sink"}, "params": {}}}
        ]);
        let mut graph = Graph::new();
        apply(&mut graph, dump.as_array().unwrap().clone());
        let cards = cards(&graph);
        assert_eq!(
            cards.len(),
            1,
            "a card with one profile, a camera and a node are no choice: {cards:?}"
        );
        assert_eq!(
            (cards[0].id, cards[0].title.as_str(), cards[0].current),
            (89, "Built-in Audio", Some(1))
        );
        assert_eq!(
            cards[0]
                .profiles
                .iter()
                .map(|p| (p.index, p.available))
                .collect::<Vec<_>>(),
            [(0, true), (1, true), (4, false)]
        );
        assert_eq!(cards[0].profiles[2].title, "Digital Stereo (HDMI) Output");
    }
}
