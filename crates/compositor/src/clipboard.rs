//! The clipboard's history: the text apps copy, kept in memory to choose again from the
//! clipboard panel, and put back on the clipboard when the app that held it goes.

use std::io::Read;
use std::os::fd::AsRawFd;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use smithay::wayland::selection::{
    SelectionSource, SelectionTarget,
    data_device::{current_data_device_selection_userdata, request_data_device_client_selection},
};

use crate::panel::PanelKind;
use crate::state::Subline;

/// Set by any client going: the clipboard it held went with it.
pub static CLIENT_GONE: AtomicBool = AtomicBool::new(false);

const TEXT: [&str; 5] = [
    "text/plain;charset=utf-8",
    "UTF8_STRING",
    "text/plain",
    "STRING",
    "TEXT",
];
const SECRET_HINT: &str = "x-kde-passwordManagerHint";
const READ_LIMIT: Duration = Duration::from_secs(2);
const PREVIEW_CHARS: usize = 200;

#[derive(Debug, Clone)]
pub struct Entry {
    pub text: String,
    /// Its first two lines, short, for the panel.
    pub preview: String,
    pub at: Instant,
    pub app: Option<String>,
    lower: Option<String>,
}

impl Entry {
    fn new(text: String, app: Option<String>, at: Instant) -> Self {
        let preview = preview(&text);
        Self {
            text,
            preview,
            at,
            app,
            lower: None,
        }
    }

    /// Every word of `filter` is in it, without case.
    fn matches(&mut self, words: &[String]) -> bool {
        let lower = self.lower.get_or_insert_with(|| self.text.to_lowercase());
        words.iter().all(|w| lower.contains(w.as_str()))
    }
}

fn preview(text: &str) -> String {
    let lines: Vec<String> = text
        .lines()
        .map(str::trim_end)
        .skip_while(|l| l.trim().is_empty())
        .take(2)
        .map(|l| {
            l.replace('\t', "    ")
                .chars()
                .take(PREVIEW_CHARS)
                .collect()
        })
        .collect();
    lines.join("\n")
}

#[derive(Debug, Default)]
pub struct Clipboard {
    /// Newest first.
    pub entries: Vec<Entry>,
    /// Counts the selections apps set: a read that finishes after a newer one is dropped.
    serial: u64,
    /// The clipboard is an app's, holding the newest entry: if the app goes, it is put back.
    held: bool,
    /// The filter last matched, and the entries it matched; none once the entries change.
    shown: Option<(String, Vec<usize>)>,
}

/// The history as a restart carries it to the image after it.
#[derive(Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Carried {
    /// Newest first.
    entries: Vec<CarriedEntry>,
    /// The newest entry is what the clipboard holds.
    on: bool,
}

#[derive(Debug, serde::Serialize, serde::Deserialize)]
struct CarriedEntry {
    text: String,
    app: Option<String>,
    /// Seconds since it was copied.
    age: f64,
}

/// What the panel shows of the history.
#[derive(Debug, Clone, Default)]
pub struct ClipFacts {
    pub rows: Vec<ClipRow>,
    pub filter: String,
    pub total: usize,
}

#[derive(Debug, Clone)]
pub struct ClipRow {
    pub entry: usize,
    pub preview: String,
    pub app: Option<String>,
    pub ago: Duration,
}

impl Clipboard {
    fn changed(&mut self) {
        self.shown = None;
    }

    fn record(&mut self, text: String, app: Option<String>, cap: usize, now: Instant) {
        let app = match self.entries.iter().position(|e| e.text == text) {
            Some(i) => {
                let old = self.entries.remove(i);
                app.or(old.app)
            }
            None => app,
        };
        self.entries.insert(0, Entry::new(text, app, now));
        self.entries.truncate(cap);
        self.changed();
    }

    fn raise(&mut self, index: usize, now: Instant) {
        let mut entry = self.entries.remove(index);
        entry.at = now;
        self.entries.insert(0, entry);
        self.changed();
    }

    /// The entries `filter` matches, newest first.
    pub fn shown(&mut self, filter: &str) -> &[usize] {
        if self.shown.as_ref().is_none_or(|(f, _)| f != filter) {
            let words: Vec<String> = filter.split_whitespace().map(str::to_lowercase).collect();
            let shown = (0..self.entries.len())
                .filter(|&i| words.is_empty() || self.entries[i].matches(&words))
                .collect();
            self.shown = Some((filter.to_owned(), shown));
        }
        &self.shown.as_ref().unwrap().1
    }
}

impl Subline {
    fn clipboard_cap(&self) -> usize {
        self.settings.number("clipboard.history").max(0.0) as usize
    }

    fn clipboard_ignored(&self, app: &str) -> bool {
        self.settings
            .text("clipboard.ignore")
            .split([',', ' '])
            .filter(|p| !p.is_empty())
            .any(|p| subline_config::pip::glob(p, app))
    }

    /// An app set the selection; Smithay calls before the seat holds it, so the text is asked
    /// for once it does.
    pub fn clipboard_new_selection(
        &mut self,
        ty: SelectionTarget,
        source: Option<SelectionSource>,
    ) {
        if ty != SelectionTarget::Clipboard {
            return;
        }
        self.clipboard.serial += 1;
        self.clipboard.held = false;
        let Some(source) = source else { return };
        if self.clipboard_cap() == 0 || self.lock.locked() || self.greeter.is_some() {
            return;
        }
        let mimes = source.mime_types();
        let Some(mime) = TEXT.iter().find(|t| mimes.iter().any(|m| m == *t)) else {
            return;
        };
        let hint = mimes.iter().any(|m| m == SECRET_HINT);
        // Only a window's own data device needs the keyboard; data-control tools have no window.
        let window = format!("{source:?}").contains("DataDevice(");
        let app = window
            .then(|| {
                self.key_focus
                    .window
                    .as_ref()
                    .and_then(|s| self.window_for_surface(s))
            })
            .flatten()
            .and_then(|w| crate::state::window_app_id(&w))
            .filter(|a| !a.is_empty());
        if app.as_deref().is_some_and(|a| self.clipboard_ignored(a)) {
            return;
        }
        let serial = self.clipboard.serial;
        let mime = mime.to_string();
        self.loop_handle
            .insert_idle(move |state| state.clipboard_read(serial, mime, hint, app));
    }

    fn clipboard_read(&mut self, serial: u64, mime: String, hint: bool, app: Option<String>) {
        if serial != self.clipboard.serial {
            return;
        }
        let pipe = || std::io::pipe().ok();
        let ask = |mime: &str, write: std::io::PipeWriter| {
            request_data_device_client_selection(&self.seat, mime.to_owned(), write.into()).is_ok()
        };
        let secret = match hint.then(pipe).flatten() {
            Some((read, write)) => ask(SECRET_HINT, write).then_some(read),
            None => None,
        };
        let Some((read, write)) = pipe() else { return };
        if !ask(&mime, write) {
            return;
        }
        // An idle callback runs after the clients were flushed, and no frame may follow.
        self.flush_clients();
        let max = self.settings.number("clipboard.max_kb").max(1.0) as usize * 1024;
        let tx = crate::state::to_loop(&self.loop_handle, move |state, text| {
            state.clipboard_got(serial, text, app.clone());
        });
        std::thread::spawn(move || {
            if let Some(hint) = secret
                && read_within(hint, 64).is_some_and(|h| h.trim_ascii() == b"secret")
            {
                return;
            }
            if let Some(text) = read_within(read, max).and_then(|t| String::from_utf8(t).ok()) {
                let _ = tx.send(text);
            }
        });
    }

    /// The shell's own copy (the colour picker's), kept in the history as an app's is.
    pub fn clipboard_remember(&mut self, text: String) {
        let cap = self.clipboard_cap();
        if cap == 0 || self.lock.locked() || text.trim().is_empty() {
            return;
        }
        self.clipboard.record(text, None, cap, Instant::now());
        self.request_redraw();
    }

    fn clipboard_got(&mut self, serial: u64, text: String, app: Option<String>) {
        if serial != self.clipboard.serial || text.trim().is_empty() || self.lock.locked() {
            return;
        }
        let cap = self.clipboard_cap();
        if cap == 0 {
            return;
        }
        self.clipboard.record(text, app, cap, Instant::now());
        self.clipboard.held = true;
        self.request_redraw();
    }

    /// After the clients were heard: if one that went held the clipboard, the newest entry
    /// is put back on it.
    pub fn clipboard_check(&mut self) {
        if !CLIENT_GONE.swap(false, Ordering::Relaxed)
            || !self.clipboard.held
            || !self.settings.flag("clipboard.keep")
        {
            return;
        }
        let Ok((_, write)) = std::io::pipe() else {
            return;
        };
        let empty = matches!(
            request_data_device_client_selection(
                &self.seat,
                "x-subline-none".to_owned(),
                write.into()
            ),
            Err(smithay::wayland::selection::data_device::SelectionRequestError::NoSelection)
        );
        if !empty || current_data_device_selection_userdata(&self.seat).is_some() {
            return;
        }
        self.clipboard.held = false;
        if let Some(entry) = self.clipboard.entries.first() {
            tracing::debug!("clipboard: its app went, the text is put back");
            self.clipboard_set(entry.text.clone());
        }
    }

    /// The entry on the clipboard, at the top of the history.
    pub fn clipboard_pick(&mut self, index: usize) -> Result<(), String> {
        let Some(entry) = self.clipboard.entries.get(index) else {
            return Err(format!("no entry {index}"));
        };
        let text = entry.text.clone();
        self.clipboard.raise(index, Instant::now());
        self.clipboard.held = false;
        self.clipboard_set(text);
        self.clipboard_close();
        Ok(())
    }

    /// The history for the image after a restart, and whether its newest entry is on the
    /// clipboard to be put back: the shell's own, or an app's where `clipboard.keep` puts back
    /// what an app that goes held.
    pub fn clipboard_carry(&self) -> Carried {
        let now = Instant::now();
        let top = self.clipboard.entries.first().map(|e| e.text.as_str());
        let own = match current_data_device_selection_userdata(&self.seat).map(|t| t.clone()) {
            Some(crate::field::ShellSelection::Text(text)) => Some(text.as_str()) == top,
            Some(crate::field::ShellSelection::Png(_) | crate::field::ShellSelection::Files(_))
            | None => false,
        };
        Carried {
            entries: self
                .clipboard
                .entries
                .iter()
                .map(|e| CarriedEntry {
                    text: e.text.clone(),
                    app: e.app.clone(),
                    age: now.saturating_duration_since(e.at).as_secs_f64(),
                })
                .collect(),
            on: top.is_some()
                && (own || self.clipboard.held && self.settings.flag("clipboard.keep")),
        }
    }

    /// The history the image before a restart had; its newest entry back on the clipboard if
    /// it was there: every app that held anything went with the restart.
    pub fn clipboard_carried(&mut self, carried: Carried) {
        let now = Instant::now();
        self.clipboard.entries = carried
            .entries
            .into_iter()
            .take(self.clipboard_cap())
            .map(|e| {
                let at = Duration::try_from_secs_f64(e.age)
                    .ok()
                    .and_then(|age| now.checked_sub(age))
                    .unwrap_or(now);
                Entry::new(e.text, e.app, at)
            })
            .collect();
        self.clipboard.changed();
        if carried.on
            && let Some(entry) = self.clipboard.entries.first()
        {
            self.clipboard_set(entry.text.clone());
        }
    }

    pub fn clipboard_clear(&mut self) {
        self.clipboard.entries.clear();
        self.clipboard.held = false;
        self.clipboard.changed();
        self.request_redraw();
    }

    pub fn clipboard_list(&self) -> Vec<subline_ipc::ClipboardEntry> {
        let now = Instant::now();
        self.clipboard
            .entries
            .iter()
            .map(|e| subline_ipc::ClipboardEntry {
                text: e.text.clone(),
                app_id: e.app.clone(),
                age_ms: now.duration_since(e.at).as_millis() as u64,
            })
            .collect()
    }

    /// The history and the panel on the display at hand, for IPC.
    pub fn clipboard_state(&mut self) -> Option<subline_ipc::ClipboardState> {
        let here = self.here_at_hand()?;
        let open = self.desk().shell.panel.is_open(PanelKind::Clipboard)
            && !self.desk().shell.panel.is_moving();
        let (rows, clear) = match open {
            true => self.with_panel(&here, false, |panel, cx, kit, paint, _| {
                panel.clip_rows(cx, kit, paint)
            }),
            false => Default::default(),
        };
        let top = self
            .clipboard
            .entries
            .first()
            .map(|e| e.text.chars().take(40).collect())
            .unwrap_or_default();
        Some(subline_ipc::ClipboardState {
            count: self.clipboard.entries.len(),
            top,
            open,
            filter: self.clipboard_filter().unwrap_or_default(),
            rows,
            clear,
        })
    }

    /// The panel's filter as typed, the letter being composed too.
    pub fn clipboard_filter(&self) -> Option<String> {
        self.field
            .as_ref()
            .filter(|f| f.purpose == crate::field::Purpose::Filter)
            .map(|f| f.shown())
    }

    pub fn clip_facts(&mut self) -> ClipFacts {
        let filter = self.clipboard_filter().unwrap_or_default();
        let now = Instant::now();
        let shown = self.clipboard.shown(&filter).to_vec();
        let entries = &self.clipboard.entries;
        let rows = shown
            .into_iter()
            .map(|i| ClipRow {
                entry: i,
                preview: entries[i].preview.clone(),
                app: entries[i].app.clone(),
                ago: now.duration_since(entries[i].at),
            })
            .collect();
        ClipFacts {
            rows,
            filter,
            total: entries.len(),
        }
    }

    pub fn clipboard_toggle(&mut self) {
        let open = !self.desk().shell.panel.wants(PanelKind::Clipboard);
        self.clipboard_settle(open);
    }

    pub fn clipboard_open(&mut self) {
        if !self.desk().shell.panel.wants(PanelKind::Clipboard) {
            self.clipboard_settle(true);
        }
    }

    fn clipboard_settle(&mut self, open: bool) {
        let (now, omega) = (Instant::now(), self.recognizer.config.spring_omega);
        let panel = &mut self.desk_mut().shell.panel;
        if open {
            panel.clips = Default::default();
        }
        panel.settle(PanelKind::Clipboard, open, now, omega);
        self.clipboard_follow();
    }

    pub fn clipboard_close(&mut self) {
        let (now, omega) = (Instant::now(), self.recognizer.config.spring_omega);
        for panel in self.panels_mut() {
            if panel.wants(PanelKind::Clipboard) {
                panel.settle(PanelKind::Clipboard, false, now, omega);
            }
        }
        self.clipboard_follow();
    }

    /// The filter field is there exactly while a clipboard panel is out or on its way.
    pub fn clipboard_follow(&mut self) {
        let wanted = self.panels().any(|p| p.wants(PanelKind::Clipboard));
        let ours = self
            .field
            .as_ref()
            .is_some_and(|f| f.purpose == crate::field::Purpose::Filter);
        if wanted && !ours {
            self.compose_flush();
            self.field = Some(crate::field::Field::new(crate::field::Purpose::Filter));
        } else if !wanted && ours {
            self.compose_flush();
            self.field = None;
        } else {
            return;
        }
        self.keyboard_focus_update();
        self.request_redraw();
    }
}

/// All of it, unless it is longer than `max` or not written and closed within the time allowed.
fn read_within(read: std::io::PipeReader, max: usize) -> Option<Vec<u8>> {
    let end = Instant::now() + READ_LIMIT;
    let mut out = Vec::new();
    let mut buf = [0u8; 16 * 1024];
    let mut read = read;
    loop {
        let left = end.checked_duration_since(Instant::now())?;
        let mut fd = libc::pollfd {
            fd: read.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        };
        // SAFETY: one pollfd, alive for the call.
        let n = unsafe {
            libc::poll(
                &mut fd,
                1,
                left.as_millis().clamp(1, i32::MAX as u128) as i32,
            )
        };
        if n < 0 {
            if std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted {
                continue;
            }
            return None;
        }
        if n == 0 {
            return None;
        }
        match read.read(&mut buf) {
            Ok(0) => return Some(out),
            Ok(k) => {
                out.extend_from_slice(&buf[..k]);
                if out.len() > max {
                    return None;
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => return None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_same_text_again_rises_and_the_oldest_goes() {
        let (mut c, now) = (Clipboard::default(), Instant::now());
        for t in ["a", "b", "c"] {
            c.record(t.into(), None, 3, now);
        }
        c.record("a".into(), None, 3, now);
        assert_eq!(
            c.entries
                .iter()
                .map(|e| e.text.as_str())
                .collect::<Vec<_>>(),
            ["a", "c", "b"]
        );
        c.record("d".into(), None, 3, now);
        assert_eq!(
            c.entries
                .iter()
                .map(|e| e.text.as_str())
                .collect::<Vec<_>>(),
            ["d", "a", "c"]
        );
    }

    #[test]
    fn a_filter_keeps_what_has_every_word() {
        let (mut c, now) = (Clipboard::default(), Instant::now());
        for t in ["Hello World", "hello there", "다른 글"] {
            c.record(t.into(), None, 10, now);
        }
        assert_eq!(c.shown(""), [0, 1, 2]);
        assert_eq!(c.shown("HELLO"), [1, 2]);
        assert_eq!(c.shown("world hello"), [2]);
        assert_eq!(c.shown("글"), [0]);
        c.record("world".into(), None, 10, now);
        assert_eq!(
            c.shown("world hello"),
            [3],
            "the entries changed under the filter"
        );
    }

    #[test]
    fn the_preview_is_the_first_two_lines() {
        assert_eq!(preview("\n\n  one\ntwo\nthree"), "  one\ntwo");
        assert_eq!(preview(&"x".repeat(500)).chars().count(), PREVIEW_CHARS);
    }
}
