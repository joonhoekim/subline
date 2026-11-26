//! The calendars of a vdir, read on a thread of their own while the calendar tab is in sight
//! somewhere: every file once, then those that change, which inotify tells while it is shown.

use std::{
    path::PathBuf,
    sync::{Arc, mpsc},
    time::Duration,
};

use notify::{EventKind, RecursiveMode, Watcher};
use smithay::reexports::calloop::channel;
use subline_calendar::{Calendar, NaiveDate, Occurrence, Tz, Vdir};

use super::Update;

/// Changes that come close together are read once.
const SETTLE: Duration = Duration::from_millis(150);

/// What the calendar tab shows: the calendars and what falls on the days asked for.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Agenda {
    pub calendars: Vec<Calendar>,
    pub occurrences: Vec<Occurrence>,
    /// The days read, `from..to`.
    pub days: Option<(NaiveDate, NaiveDate)>,
}

impl Agenda {
    pub fn on(&self, day: NaiveDate) -> impl Iterator<Item = &Occurrence> {
        self.occurrences.iter().filter(move |o| o.on(day))
    }

    pub fn color(&self, o: &Occurrence) -> [u8; 4] {
        let [r, g, b] = self
            .calendars
            .get(o.calendar)
            .map_or([128, 128, 128], |c| c.color);
        [r, g, b, 255]
    }
}

pub enum Message {
    /// The days in sight, or none while the tab is not.
    Want(Option<(NaiveDate, NaiveDate)>),
    Changed,
}

/// Where calendars are: `$XDG_DATA_HOME/calendars`, as vdirsyncer and khal keep them.
pub fn roots() -> Vec<PathBuf> {
    subline_desktop::data_dirs()
        .into_iter()
        .take(1)
        .map(|d| d.join("calendars"))
        .collect()
}

pub fn start(out: channel::Sender<Update>) -> mpsc::Sender<Message> {
    let (tx, rx) = mpsc::channel();
    let me = tx.clone();
    std::thread::Builder::new()
        .name("calendar".into())
        .spawn(move || run(&rx, &me, &out))
        .expect("calendar thread");
    tx
}

/// Each root there is, watched with all below it.
fn watch(roots: &[PathBuf], me: &mpsc::Sender<Message>) -> Option<notify::RecommendedWatcher> {
    let me = me.clone();
    let mut watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
        if event.is_ok_and(|e| !matches!(e.kind, EventKind::Access(_))) {
            let _ = me.send(Message::Changed);
        }
    })
    .inspect_err(|err| tracing::debug!(%err, "calendar watch"))
    .ok()?;
    for root in roots.iter().filter(|r| r.is_dir()) {
        if let Err(err) = watcher.watch(root, RecursiveMode::Recursive) {
            tracing::debug!(%err, root = %root.display(), "calendar watch");
        }
    }
    Some(watcher)
}

fn run(rx: &mpsc::Receiver<Message>, me: &mpsc::Sender<Message>, out: &channel::Sender<Update>) {
    let mut vdir = Vdir::new(roots());
    let mut want = None;
    let mut watcher = None;
    let mut sent = Agenda::default();
    while let Ok(first) = rx.recv() {
        let mut rescan = false;
        let mut next = Some(first);
        while let Some(message) = next.take() {
            match message {
                Message::Want(days) => {
                    rescan |= want.is_none() && days.is_some();
                    want = days;
                }
                Message::Changed => rescan = true,
            }
            next = match rescan {
                true => rx.recv_timeout(SETTLE).ok(),
                false => rx.try_recv().ok(),
            };
        }
        let Some((from, to)) = want else {
            watcher = None;
            continue;
        };
        if watcher.is_none() {
            watcher = watch(vdir.roots(), me);
        }
        if rescan {
            vdir.scan();
        }
        let agenda = Agenda {
            calendars: vdir.calendars(),
            occurrences: vdir.occurrences(from, to, Tz::LOCAL),
            days: want,
        };
        if agenda != sent {
            sent = agenda.clone();
            if out.send(Update::Calendar(Arc::new(agenda))).is_err() {
                break;
            }
        }
    }
}
