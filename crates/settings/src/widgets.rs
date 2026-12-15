//! Small pieces the pages build with, so the same thing looks and acts the same everywhere.

use adw::prelude::*;
use gtk::gio;

/// A number or a slider that the wheel (and two fingers on a touchpad) leaves alone: scrolling
/// the page over it changed its value by mistake. The scroll goes on to the page.
pub fn no_scroll<W: IsA<gtk::Widget>>(widget: W) -> W {
    let mut stack = vec![widget.clone().upcast::<gtk::Widget>()];
    while let Some(w) = stack.pop() {
        if w.is::<gtk::SpinButton>() || w.is::<gtk::Range>() {
            for controller in w.observe_controllers().into_iter().flatten() {
                if let Ok(scroll) = controller.downcast::<gtk::EventControllerScroll>() {
                    scroll.set_propagation_phase(gtk::PropagationPhase::None);
                }
            }
        }
        let mut child = w.first_child();
        while let Some(c) = child {
            child = c.next_sibling();
            stack.push(c);
        }
    }
    widget
}

pub fn rgba(c: [u8; 4]) -> gtk::gdk::RGBA {
    let [r, g, b, a] = c.map(|v| f32::from(v) / 255.0);
    gtk::gdk::RGBA::new(r, g, b, a)
}

pub fn bytes(c: &gtk::gdk::RGBA) -> [u8; 4] {
    [c.red(), c.green(), c.blue(), c.alpha()].map(|v| (v * 255.0).round().clamp(0.0, 255.0) as u8)
}

/// A round, flat button with an icon, big enough for a finger.
pub fn icon_button(icon: &str, tip: &str) -> gtk::Button {
    let button = gtk::Button::from_icon_name(icon);
    button.set_valign(gtk::Align::Center);
    button.add_css_class("flat");
    button.add_css_class("circular");
    button.add_css_class("touch");
    button.set_tooltip_text(Some(tip));
    button
}

/// A radio's on-off row (Wi-Fi, Bluetooth). A switch moves its knob at once, but its colour
/// stays with the radio, and a spinner turns, until the page says the radio is there: GTK's
/// delayed state, so the wait shows on the switch itself.
pub struct RadioRow {
    pub row: adw::ActionRow,
    switch: gtk::Switch,
    spinner: gtk::Spinner,
    showing: std::rc::Rc<std::cell::Cell<bool>>,
}

impl RadioRow {
    pub fn new(title: &str) -> Self {
        let row = adw::ActionRow::new();
        row.set_title(title);
        let spinner = gtk::Spinner::new();
        spinner.set_visible(false);
        row.add_suffix(&spinner);
        let switch = gtk::Switch::new();
        switch.set_valign(gtk::Align::Center);
        row.add_suffix(&switch);
        row.set_activatable_widget(Some(&switch));
        Self {
            row,
            switch,
            spinner,
            showing: Default::default(),
        }
    }

    /// `f` gets each switch the user makes; the state stays until `show` moves it.
    pub fn connect_switched(&self, f: impl Fn(bool) + 'static) {
        let showing = self.showing.clone();
        self.switch.connect_state_set(move |_, on| {
            if !showing.get() {
                f(on);
            }
            gtk::glib::Propagation::Stop
        });
    }

    /// The radio `on` or not, on its way to `turning`, or there; `busy` keeps the spinner after
    /// the radio is there (Wi-Fi looking for a network), and `line` is under the title.
    pub fn show(&self, on: bool, turning: Option<bool>, busy: bool, line: &str) {
        self.showing.set(true);
        self.switch.set_active(turning.unwrap_or(on));
        self.switch.set_state(on);
        self.showing.set(false);
        self.switch.set_sensitive(turning.is_none());
        self.spinner.set_visible(turning.is_some() || busy);
        self.spinner.set_spinning(turning.is_some() || busy);
        self.row.set_subtitle(line);
    }
}

/// Ends a row with an arrow and makes it tappable: it opens something.
pub fn navigable(row: &adw::ActionRow) {
    row.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
    row.set_activatable(true);
}

/// A row that opens something.
pub fn nav_row(title: &str) -> adw::ActionRow {
    let row = adw::ActionRow::new();
    row.set_title(title);
    navigable(&row);
    row
}

/// A row with a value at its end.
pub fn value_row(title: &str) -> (adw::ActionRow, gtk::Label) {
    let row = adw::ActionRow::new();
    row.set_title(title);
    let label = gtk::Label::new(None);
    label.add_css_class("dim-label");
    label.set_ellipsize(gtk::pango::EllipsizeMode::End);
    row.add_suffix(&label);
    (row, label)
}

/// A row to pick one of `labels`; its model is a `gtk::StringList`.
pub fn combo_row(
    title: &str,
    labels: &[impl AsRef<str>],
    selected: Option<usize>,
) -> adw::ComboRow {
    let row = adw::ComboRow::new();
    row.set_title(title);
    let labels: Vec<&str> = labels.iter().map(AsRef::as_ref).collect();
    row.set_model(Some(&gtk::StringList::new(&labels)));
    if let Some(i) = selected {
        row.set_selected(i as u32);
    }
    row
}

/// The combo row's list, to change in place.
pub fn combo_list(row: &adw::ComboRow) -> gtk::StringList {
    row.model()
        .and_downcast()
        .expect("combo_row's model is a StringList")
}

/// An app's icon: its own, the named one if the theme has it, else a generic one.
pub fn set_app_icon(image: &gtk::Image, gicon: Option<&gio::Icon>, name: Option<&str>) {
    if let Some(gicon) = gicon {
        image.set_from_gicon(gicon);
        return;
    }
    let theme = gtk::IconTheme::for_display(&image.display());
    image.set_icon_name(Some(
        name.filter(|n| !n.is_empty() && theme.has_icon(n))
            .unwrap_or("application-x-executable"),
    ));
}

/// An image for an app's icon, at the size app rows show it.
pub fn app_icon(gicon: Option<&gio::Icon>, name: Option<&str>) -> gtk::Image {
    let image = gtk::Image::new();
    image.set_pixel_size(32);
    set_app_icon(&image, gicon, name);
    image
}

/// A page that only says why it cannot show anything.
pub fn no_bus_page(text: &str) -> adw::PreferencesPage {
    let page = adw::PreferencesPage::new();
    let group = adw::PreferencesGroup::new();
    let row = adw::ActionRow::new();
    row.set_title(text);
    group.add(&row);
    page.add(&group);
    page
}

/// A query's words, lower case.
pub fn words(query: &str) -> Vec<String> {
    query.split_whitespace().map(str::to_lowercase).collect()
}

/// Every word is in one of the fields.
pub fn has_words(words: &[String], fields: &[&str]) -> bool {
    let fields: Vec<String> = fields.iter().map(|f| f.to_lowercase()).collect();
    words
        .iter()
        .all(|w| fields.iter().any(|f| f.contains(w.as_str())))
}

/// The rows a list's query shows, by index.
pub type ListFilter = Box<dyn Fn(&str) -> Vec<usize>>;

/// A list's filter: the indices of the texts that have every word of the query.
pub fn words_filter(texts: Vec<String>) -> ListFilter {
    Box::new(move |query| {
        let words = words(query);
        texts
            .iter()
            .enumerate()
            .filter(|(_, t)| has_words(&words, &[t]))
            .map(|(i, _)| i)
            .collect()
    })
}

/// `word`'s letters are in `text` in their order, with others between: "ovw" in "overview".
pub fn has_letters(text: &str, word: &str) -> bool {
    let mut letters = text.chars();
    word.chars().all(|c| letters.any(|t| t == c))
}

/// A list's filter that forgives typing: the texts that have every word of the query whole come
/// first, then those that have each word's letters in order.
pub fn fuzzy_filter(texts: Vec<String>) -> ListFilter {
    let texts: Vec<String> = texts.iter().map(|t| t.to_lowercase()).collect();
    Box::new(move |query| {
        let words = words(query);
        let whole = |t: &String| words.iter().all(|w| t.contains(w.as_str()));
        let loose = |t: &String| {
            words
                .iter()
                .all(|w| t.contains(w.as_str()) || (w.chars().count() >= 2 && has_letters(t, w)))
        };
        let found = |by: &dyn Fn(&String) -> bool| -> Vec<usize> {
            texts
                .iter()
                .enumerate()
                .filter(|(_, t)| by(t))
                .map(|(i, _)| i)
                .collect()
        };
        let mut hits = found(&whole);
        hits.extend(
            found(&loose)
                .into_iter()
                .filter(|i| !texts.get(*i).is_some_and(whole)),
        );
        hits
    })
}

/// The widget or something in it has the keyboard focus: someone is typing into it.
pub fn is_editing(widget: &impl IsA<gtk::Widget>) -> bool {
    widget
        .root()
        .and_then(|w| w.focus())
        .is_some_and(|f| f.is_ancestor(widget) || &f == widget.upcast_ref())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fuzzy_filter_finds_letters_in_order_after_whole_words() {
        let filter = fuzzy_filter(vec![
            "Overview".into(),
            "Move window left".into(),
            "Open Thunar".into(),
            "화면 끄기".into(),
        ]);
        assert_eq!(filter("over"), [0]);
        assert_eq!(
            filter("ovw"),
            [0, 1],
            "o-v-w in overview, and in mOVe Window"
        );
        assert_eq!(filter("thnr"), [2]);
        assert_eq!(filter("win left"), [1]);
        assert_eq!(filter("화끄"), [3]);
        assert!(filter("xyz").is_empty());
    }

    #[test]
    fn filtering_by_words() {
        let filter = words_filter(vec![
            "Firefox Web Browser".into(),
            "Files".into(),
            "Text Editor".into(),
        ]);
        assert_eq!(filter("fi"), [0, 1]);
        assert_eq!(filter("WEB fire"), [0]);
        assert_eq!(filter("  "), [0, 1, 2]);
        assert!(has_words(
            &words("los ang"),
            &["America/Los_Angeles", "Los Angeles"]
        ));
        assert!(!has_words(&words("seoul"), &["Tokyo"]));
    }
}

#[cfg(test)]
mod scroll_tests {
    use super::*;

    fn scrolls(widget: &gtk::Widget) -> usize {
        let mut count = 0;
        let mut stack = vec![widget.clone()];
        while let Some(w) = stack.pop() {
            count += w
                .observe_controllers()
                .into_iter()
                .flatten()
                .filter(|c| {
                    c.is::<gtk::EventControllerScroll>()
                        && c.downcast_ref::<gtk::EventController>()
                            .is_some_and(|c| c.propagation_phase() != gtk::PropagationPhase::None)
                })
                .count();
            let mut child = w.first_child();
            while let Some(c) = child {
                child = c.next_sibling();
                stack.push(c);
            }
        }
        count
    }

    /// Needs a display; without one it checks nothing.
    #[test]
    fn numbers_and_sliders_leave_the_wheel_to_the_page() {
        if gtk::init().is_err() || adw::init().is_err() {
            return;
        }
        let made: [gtk::Widget; 2] = [
            gtk::SpinButton::with_range(0.0, 9.0, 1.0).upcast(),
            gtk::Scale::with_range(gtk::Orientation::Horizontal, 0.0, 1.0, 0.1).upcast(),
        ];
        for widget in made {
            assert!(
                scrolls(&widget) > 0,
                "{} takes the wheel as GTK makes it",
                widget.type_().name()
            );
            assert_eq!(
                scrolls(&no_scroll(widget.clone())),
                0,
                "{}",
                widget.type_().name()
            );
        }
    }
}
