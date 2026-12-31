//! Launching. An app opened by its icon, and the terminal opened by its shortcut, gets a tile at
//! once, where its window will be: the view goes to the cell view, and the tile shows the app's
//! icon on a card until the window that comes into it has drawn. The windows of the last session
//! and of a preset get theirs where they were, laid out by the session. A command with no icon to
//! show (another shortcut's) is only waited for: home stays until its window has drawn.

use std::{
    os::unix::process::CommandExt,
    process::Command,
    time::{Duration, Instant},
};

use crate::motion::Slide;
use smithay::{
    backend::renderer::element::solid::SolidColorBuffer,
    desktop::Window,
    reexports::calloop::{
        Interest, Mode, PostAction,
        generic::Generic,
        timer::{TimeoutAction, Timer},
    },
    utils::{Logical, Rectangle},
};
use subline_i18n::tr;
use subline_ipc::{LaunchOutcome, View};

use crate::look::{Role, role_f32};
use crate::{
    desktop::on_path, displays::Desk, render::ShellElement, scene::Scene, state::Subline,
    tile::Tile,
};

/// Past this a window not come is given up on, and its tile goes.
const LAUNCH_WAIT: Duration = Duration::from_secs(10);
const CARD_ICON: i32 = 96;
/// Faded this near out, the card is gone.
const FADED: f64 = 0.005;
const INITIAL_FONT: f32 = 28.0;

/// A tile's card where the camera shows it: `shown` is its alpha, and a `lined` one is drawn with
/// the focus line and dimming its window would have.
struct Placed {
    id: u64,
    to: Rectangle<i32, Logical>,
    shown: f32,
    lined: bool,
}

/// The commands launched whose windows are still waited for.
#[derive(Default)]
pub struct Launched {
    cardless: Option<Launch>,
    /// The tiles kept for windows to come, and their cards.
    pub comings: Vec<Coming>,
    /// Where launched commands that failed are told from their threads.
    exits: Option<smithay::reexports::calloop::channel::Sender<Exit>>,
    /// Per program with tiles still to start, the timer that starts them once its windows stop
    /// coming.
    reopening: std::collections::HashMap<String, smithay::reexports::calloop::RegistrationToken>,
    /// After a restart, until the clients that waited for it are let in: whose windows are
    /// started again and whose come back by themselves is not known before.
    returning: Option<Returning>,
    pub output: Output,
}

/// Where what subline starts writes its output.
#[derive(Default, Clone, Copy)]
pub enum Output {
    /// Where subline's own goes: a test reads it beside the test's.
    #[default]
    Ours,
    /// The journal, which bounds how fast and how much an app writes. The session's log is a
    /// file with no bound: an app that writes without end would fill the disk.
    Journal,
}

/// journald's stream socket: a connection's lines are logged under the name sent first.
const JOURNAL: &str = "/run/systemd/journal/stdout";

impl Output {
    /// `command`'s output goes there, as `name`'s; nowhere when the journal is not there.
    pub fn of<'a>(self, command: &'a mut Command, name: &str) -> &'a mut Command {
        match self {
            Output::Ours => command,
            Output::Journal => match journal_stream(JOURNAL.as_ref(), name) {
                Ok((out, err)) => command.stdout(out).stderr(err),
                Err(err) => {
                    tracing::debug!(%err, "no journal: the output is dropped");
                    command
                        .stdout(std::process::Stdio::null())
                        .stderr(std::process::Stdio::null())
                }
            },
        }
    }

    /// `command` through the shell, its output there as its program's.
    pub fn shell(self, command: &str) -> Command {
        let mut child = Command::new("sh");
        child.arg("-c").arg(command);
        self.of(&mut child, subline_layout::session::program(command));
        child
    }
}

/// A connection to the journal's socket at `path` for a process's stdout and stderr, its lines
/// logged as `name`'s.
fn journal_stream(
    path: &std::path::Path,
    name: &str,
) -> std::io::Result<(std::os::fd::OwnedFd, std::os::fd::OwnedFd)> {
    use std::io::Write;
    let mut journal = std::os::unix::net::UnixStream::connect(path)?;
    let name = name.replace('\n', " ");
    // After the name: the unit (none), the level (info), levels read from the lines (no), and
    // forwarding to syslog, kmsg and the console (no).
    journal.write_all(format!("{name}\n\n6\n0\n0\n0\n0\n").as_bytes())?;
    let out = std::os::fd::OwnedFd::from(journal);
    Ok((out.try_clone()?, out))
}

/// The windows the image before a restart had, and the processes connected to this one so far.
struct Returning {
    windows: Vec<crate::restart::CarriedWindow>,
    connected: std::collections::HashSet<u32>,
}

/// A command with no card, waited for from home.
pub struct Launch {
    started: Instant,
    wait: Wait,
    /// The empty drawer out as it was launched, which its window goes into.
    drawer: Option<usize>,
    /// The app's name, for telling that it failed.
    name: Option<String>,
    token: Option<String>,
}

enum Wait {
    /// For a window.
    Window,
    /// For window `id` to draw.
    Draw(u64),
    /// The window drew, or it will not come: nothing pulls to the cell view after.
    Over,
}

/// A command started: when, its process, and the activation token it was given.
struct Spawned {
    started: Instant,
    pid: u32,
    token: Option<String>,
}

/// Where a tile's command is.
enum Start {
    /// Started as this process: a window of its own or of a child's is the one waited for.
    Process(u32),
    /// Not started: process `pid` had its window before the restart and connected again. Its
    /// window is waited for as `Process`'s; `command` starts if the process ends first.
    Returned { pid: u32, command: String },
    /// To start once a window of its program has come.
    Later(String),
    /// To start unless the process that had its window before the restart connected again.
    Held(String),
    /// It did not start; the tile waits out its wait for a window all the same.
    Failed,
}

impl Start {
    fn opened(&self, client_pid: Option<u32>) -> bool {
        match (self, client_pid) {
            (Start::Process(ancestor) | Start::Returned { pid: ancestor, .. }, Some(pid)) => {
                comes_of(pid, *ancestor)
            }
            _ => false,
        }
    }

    /// The command still to start, when it is of `program`.
    fn later_of(&self, program: &str) -> Option<&str> {
        match self {
            Start::Later(command) if subline_layout::session::program(command) == program => {
                Some(command)
            }
            Start::Later(_)
            | Start::Held(_)
            | Start::Process(_)
            | Start::Returned { .. }
            | Start::Failed => None,
        }
    }
}

/// A window awaited back: its app, the title it had, and what starts it.
pub type Awaited = subline_layout::session::Awaited;

/// A launched command that ended with a failure.
pub struct Exit {
    started: Instant,
    /// The tile kept for its window, where it was launched by its icon.
    coming: Option<u64>,
    code: Option<i32>,
}

/// What a launch by an app's icon shows: the icon and name, grown from where it was tapped, or
/// the whole tile from the start where nothing was.
pub struct Card {
    pub app: String,
    pub icon: Option<String>,
    pub name: String,
    pub from: Option<Rectangle<i32, Logical>>,
}

/// A tile kept for a window to come (`Tile::Coming`), and its card, which stays over the window
/// that came until it has drawn.
pub struct Coming {
    pub id: u64,
    started: Instant,
    /// How long its window is waited for.
    wait: Duration,
    start: Start,
    /// The activation token given to the command: an app that hands it to its running self
    /// brings that window forward and opens none.
    token: Option<String>,
    /// The app whose window it waits for, when it is one in particular (the last session's, a
    /// preset's): a window of that app fills it.
    awaited: Option<Awaited>,
    pub card: Card,
    arrival: Arrival,
    buffer: Option<SolidColorBuffer>,
    /// It starts on the first frame that shows it.
    grow: Option<Slide>,
}

enum Arrival {
    Waiting,
    /// Its window came and has not drawn.
    Filled,
    /// The window drew, or never did: the card fades from the next frame.
    Ended,
    Fading(Slide),
}

/// A tile with a card as laid out in the space: the tile, its cell, and whether its window is
/// still to come.
#[derive(Debug, Clone, PartialEq)]
pub struct Carded {
    pub id: u64,
    pub floating: bool,
    /// The app, as its window will be told of: its id and name.
    pub app: String,
    pub name: String,
    pub rect: Rectangle<i32, Logical>,
    pub cell: Rectangle<i32, Logical>,
    pub waiting: bool,
}

impl Coming {
    /// Its window came.
    pub fn filled(&self) -> bool {
        match self.arrival {
            Arrival::Waiting => false,
            Arrival::Filled | Arrival::Ended | Arrival::Fading(_) => true,
        }
    }

    fn ended(&self) -> bool {
        match self.arrival {
            Arrival::Waiting | Arrival::Filled => false,
            Arrival::Ended | Arrival::Fading(_) => true,
        }
    }
}

fn rising(now: Instant, omega: f64) -> Slide {
    let mut slide = Slide::at(0.0);
    slide.go(1.0, 0.0, now, omega);
    slide
}

/// Whether process `pid` is `ancestor` or comes of it.
pub fn comes_of(mut pid: u32, ancestor: u32) -> bool {
    for _ in 0..32 {
        if pid == ancestor {
            return true;
        }
        // The fourth field, after the name in parentheses, which may hold anything.
        let Ok(stat) = std::fs::read_to_string(format!("/proc/{pid}/stat")) else {
            return false;
        };
        let Some(parent) = stat
            .rsplit_once(')')
            .and_then(|(_, rest)| rest.split_whitespace().nth(1))
            .and_then(|p| p.parse().ok())
        else {
            return false;
        };
        if parent <= 1 {
            return false;
        }
        pid = parent;
    }
    false
}

/// `command`'s process gets SIGTERM when subline goes, instead of lingering under init.
pub fn dies_with_us(command: &mut Command) -> &mut Command {
    // Safety: prctl only marks the child itself, and is async-signal-safe.
    unsafe {
        command.pre_exec(|| {
            libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM);
            Ok(())
        })
    }
}

/// Whether a launched app is handed an activation token for its window to come forward with.
#[derive(Clone, Copy)]
enum Raise {
    /// As `launch.raise` says.
    AsSet,
    Never,
}

/// Where `open` lays what it starts: grids and cells from 0, drawers by index.
pub enum Target {
    /// The cell at hand, as a binding opens it.
    AtHand,
    /// Above the tiles of the cell at hand.
    Floating,
    /// A grid's cell, else the cell the grid is on.
    Cell {
        grid: usize,
        cell: Option<usize>,
    },
    Drawer(usize),
}

impl Subline {
    pub fn open_settings(&mut self, page: Option<&str>) {
        self.open_settings_at(page, None);
    }

    /// The settings app on `page`, `key`'s row picked out there.
    pub fn open_settings_at(&mut self, page: Option<&str>, key: Option<&str>) {
        if on_path("subline-settings") {
            let command = match (page, key) {
                (Some(page), Some(key)) => format!("subline-settings --page {page} --key {key}"),
                (Some(page), None) => format!("subline-settings --page {page}"),
                _ => "subline-settings".to_owned(),
            };
            self.launch(&command, None);
            return;
        }
        let path = crate::settings::path();
        if !path.exists() {
            let _ = path.parent().map(std::fs::create_dir_all);
            let _ = std::fs::write(
                &path,
                format!("version = 1\n# {}\n", tr!("launch-config-hint")),
            );
        }
        self.launch_program("xdg-open", &[path.as_os_str()]);
    }

    /// The id of the tile kept for the command's window, when it is launched with a card.
    pub fn launch(&mut self, command: &str, card: Option<Card>) -> Option<u64> {
        tracing::info!(command, "launch");
        let child = self.launched.output.shell(command);
        self.launch_command(child, card, Raise::AsSet)
    }

    /// Start `command` for `open` and return the id its window will have. A grid or drawer
    /// target gets no activation token so the window cannot use it to take focus.
    pub fn launch_into(&mut self, command: &str, target: Target) -> Option<u64> {
        tracing::info!(command, "launch: open");
        let child = self.launched.output.shell(command);
        let id = crate::state::tile_id();
        let raise = match target {
            Target::AtHand | Target::Floating => Raise::AsSet,
            Target::Cell { .. } | Target::Drawer(_) => Raise::Never,
        };
        let coming = match target {
            Target::AtHand | Target::Floating | Target::Cell { .. } => Some(id),
            Target::Drawer(_) => None,
        };
        let Spawned {
            started,
            pid,
            token,
        } = self.spawn(child, coming, raise)?;
        let (grid, cell) = match target {
            Target::Drawer(i) => {
                self.drawer_await(i, id, pid, LAUNCH_WAIT);
                return Some(id);
            }
            Target::AtHand | Target::Floating => (self.grid_at_hand(), None),
            Target::Cell { grid, cell } => (grid, cell),
        };
        let card = self.app_card(subline_layout::session::program(command));
        self.launched.comings.push(Coming {
            id,
            started,
            wait: LAUNCH_WAIT,
            start: Start::Process(pid),
            token,
            awaited: None,
            card,
            arrival: Arrival::Waiting,
            buffer: None,
            grow: None,
        });
        self.coming_timer(LAUNCH_WAIT);
        if matches!(target, Target::Floating) {
            self.floating.start(id);
        }
        self.tile_place(Tile::Coming(id), grid, cell);
        let layout = self.layout();
        let shown = grid == self.grid_at_hand()
            && layout.cells()[layout.current_cell()]
                .windows()
                .contains(&Tile::Coming(id));
        if shown && self.desk().shell.view == View::Home {
            self.set_view(View::Cell);
            self.relayout();
        }
        Some(id)
    }

    /// An app the last session had in a drawer, started again. It gets no token: with one, its
    /// window would ask to come forward and be gone to, bringing its drawer out.
    pub fn launch_restored(&mut self, command: &str) {
        tracing::info!(command, "launch: restore");
        let child = self.launched.output.shell(command);
        self.launch_command(child, None, Raise::Never);
    }

    /// `program` with `args` as they are, through no shell: a file's name may hold anything.
    pub fn launch_program(&mut self, program: &str, args: &[&std::ffi::OsStr]) {
        tracing::info!(program, ?args, "launch");
        let mut child = Command::new(program);
        child.args(args);
        self.launched.output.of(&mut child, program);
        self.launch_command(child, None, Raise::AsSet);
    }

    fn launch_command(&mut self, child: Command, card: Option<Card>, raise: Raise) -> Option<u64> {
        // The window goes into the empty drawer out here: no tile is kept for it.
        let drawer = self.drawer_waiting();
        let name = card.as_ref().map(|c| c.name.clone());
        let card = card.filter(|_| drawer.is_none());
        let coming = card.is_some().then(crate::state::tile_id);
        let Spawned {
            started,
            pid,
            token,
        } = self.spawn(child, coming, raise)?;
        match (coming, card) {
            (Some(id), Some(card)) => {
                self.launched.comings.push(Coming {
                    id,
                    started,
                    wait: LAUNCH_WAIT,
                    start: Start::Process(pid),
                    token,
                    awaited: None,
                    card,
                    arrival: Arrival::Waiting,
                    buffer: None,
                    grow: None,
                });
                self.coming_timer(LAUNCH_WAIT);
                let grid = self.grid_at_hand();
                self.tiles_change(grid, |s| s.layout_mut().add_coming(id));
                if self.desk().shell.view == View::Home {
                    self.set_view(View::Cell);
                }
                self.relayout();
                Some(id)
            }
            _ => {
                self.launched.cardless = Some(Launch {
                    started,
                    wait: Wait::Window,
                    drawer,
                    name,
                    token,
                });
                None
            }
        }
    }

    /// The end of a wait comes with no frame to bring it.
    fn coming_timer(&mut self, wait: Duration) {
        let _ = self.loop_handle.insert_source(
            Timer::from_duration(wait + Duration::from_millis(20)),
            |_, _, state| {
                state.launch_tick(Instant::now());
                state.request_redraw();
                TimeoutAction::Drop
            },
        );
    }

    /// `child` started, its failure told for the tile kept as `coming`.
    fn spawn(&mut self, mut child: Command, coming: Option<u64>, raise: Raise) -> Option<Spawned> {
        let cursor = self
            .settings
            .number("appearance.cursor_size")
            .round()
            .to_string();
        child.env("XCURSOR_SIZE", cursor);
        if let Some(theme) = self.cursor_theme_for_apps() {
            child.env("XCURSOR_THEME", theme);
        }
        // An app that keeps one window hands the token to its running self, which then comes forward.
        let raises = match raise {
            Raise::AsSet => self.settings.flag("launch.raise"),
            Raise::Never => false,
        };
        let token = raises.then(|| {
            self.protocols
                .activation
                .create_external_token(None)
                .0
                .to_string()
        });
        match &token {
            Some(token) => child
                .env("XDG_ACTIVATION_TOKEN", token)
                .env("DESKTOP_STARTUP_ID", token),
            None => child
                .env_remove("XDG_ACTIVATION_TOKEN")
                .env_remove("DESKTOP_STARTUP_ID"),
        };
        match child.spawn() {
            Ok(mut child) => {
                let (started, pid) = (Instant::now(), child.id());
                let exits = self
                    .launched
                    .exits
                    .get_or_insert_with(|| {
                        crate::state::to_loop(&self.loop_handle, |state, exit| {
                            state.launch_exited(exit)
                        })
                    })
                    .clone();
                // Reaped on its own thread so it does not linger as a zombie.
                drop(std::thread::spawn(move || {
                    if let Ok(status) = child.wait()
                        && !status.success()
                    {
                        let _ = exits.send(Exit {
                            started,
                            coming,
                            code: status.code(),
                        });
                    }
                }));
                Some(Spawned {
                    started,
                    pid,
                    token,
                })
            }
            Err(err) => {
                tracing::warn!(%err, ?child, "launch failed");
                None
            }
        }
    }

    /// Tiles laid out already for `awaited` windows (`Tile::Coming(id)`) wait `wait` for them.
    /// The apps get no activation token: with one, a window would ask to come forward and be
    /// gone to. Each command starts now, or, after the first of its program, once a window of
    /// that program has come. Right after a restart they are held until the clients that
    /// waited for it are let in (`comings_returned`).
    pub fn comings_keep(&mut self, awaited: Vec<(u64, Awaited)>, wait: Duration) {
        if awaited.is_empty() {
            return;
        }
        self.session_returning(wait);
        let now = Instant::now();
        let mut held = Vec::new();
        for (id, awaited) in awaited {
            let card = self.app_card(&awaited.app_id);
            held.push((id, awaited.command.clone()));
            self.launched.comings.push(Coming {
                id,
                started: now,
                wait,
                start: Start::Held(awaited.command.clone()),
                token: None,
                awaited: Some(awaited),
                card,
                arrival: Arrival::Waiting,
                buffer: None,
                grow: None,
            });
        }
        if self.launched.returning.is_none() {
            self.comings_start(held);
        }
        self.coming_timer(wait);
    }

    /// The tiles `held`, each with its command: the first of each program starts now, the
    /// others once a window of their program has come.
    fn comings_start(&mut self, held: Vec<(u64, String)>) {
        let commands: Vec<&str> = held.iter().map(|(_, c)| c.as_str()).collect();
        let first = subline_layout::session::first_starts(&commands);
        for ((id, command), first) in held.into_iter().zip(first) {
            if first {
                self.coming_start(id, &command);
            } else if let Some(coming) = self.launched.comings.iter_mut().find(|c| c.id == id) {
                coming.start = Start::Later(command);
            }
        }
    }

    /// The windows the image before a restart had: until `comings_returned`, the tiles kept
    /// for windows to come are held, and the processes that connect are noted.
    pub fn comings_carried(&mut self, windows: Vec<crate::restart::CarriedWindow>) {
        if crate::restart::restarted().is_none() {
            return;
        }
        self.launched.returning = Some(Returning {
            windows,
            connected: std::collections::HashSet::new(),
        });
        self.loop_handle
            .insert_idle(|state| state.comings_returned());
    }

    /// A client connected, as process `pid`.
    pub fn coming_connected(&mut self, pid: u32) {
        if let Some(returning) = &mut self.launched.returning {
            tracing::debug!(pid, "restore: connected during the restart");
            returning.connected.insert(pid);
        }
    }

    /// The clients that waited for the restart are let in. A process that had windows and is
    /// among them connected again by itself and brings its windows back: the tiles of its app,
    /// as many as it had windows, wait for it and start nothing until it ends
    /// (`comings_returned_ended`). The other tiles start.
    fn comings_returned(&mut self) {
        let Some(returning) = self.launched.returning.take() else {
            return;
        };
        let back = returning
            .windows
            .into_iter()
            .filter(|w| returning.connected.contains(&w.pid));
        let mut watched = std::collections::HashSet::new();
        for window in back {
            // The tile saved with the title the window had: a process that did not come back
            // may have had windows of the same app.
            let tile = self
                .launched
                .comings
                .iter_mut()
                .filter(|c| !c.filled() && matches!(c.start, Start::Held(_)))
                .filter(|c| {
                    c.awaited
                        .as_ref()
                        .is_some_and(|a| a.app_id == window.app_id)
                })
                .rev()
                .max_by_key(|c| {
                    let saved = c.awaited.as_ref().and_then(|a| a.title.as_deref());
                    saved
                        .zip(window.title.as_deref())
                        .map_or(0, |(saved, had)| {
                            subline_layout::session::likeness(had, saved)
                        })
                });
            if let Some(coming) = tile
                && let Start::Held(command) = &coming.start
            {
                tracing::info!(
                    app_id = window.app_id,
                    pid = window.pid,
                    "restore: its process came back"
                );
                coming.start = Start::Returned {
                    pid: window.pid,
                    command: command.clone(),
                };
                watched.insert(window.pid);
            }
        }
        let held = self
            .launched
            .comings
            .iter()
            .filter_map(|c| match &c.start {
                Start::Held(command) => Some((c.id, command.clone())),
                Start::Later(_) | Start::Process(_) | Start::Returned { .. } | Start::Failed => {
                    None
                }
            })
            .collect();
        self.comings_start(held);
        for pid in watched {
            self.coming_watch_end(pid);
        }
    }

    /// Process `pid`, come back after a restart, is watched to its end. One already ended
    /// ends now.
    fn coming_watch_end(&mut self, pid: u32) {
        let watched = pidfd_open(pid).and_then(|fd| {
            let source = Generic::new(fd, Interest::READ, Mode::Level);
            self.loop_handle
                .insert_source(source, move |_, _, state| {
                    state.comings_returned_ended(pid);
                    Ok(PostAction::Remove)
                })
                .map_err(|e| std::io::Error::other(e.to_string()))
        });
        if let Err(err) = watched {
            tracing::debug!(pid, %err, "restore: its process is not watched: taken as ended");
            self.comings_returned_ended(pid);
        }
    }

    /// Process `pid`, come back after a restart, ended: the tiles its windows did not come to
    /// start as at login.
    fn comings_returned_ended(&mut self, pid: u32) {
        let held: Vec<(u64, String)> = self
            .launched
            .comings
            .iter()
            .filter(|c| !c.filled())
            .filter_map(|c| match &c.start {
                Start::Returned { pid: p, command } if *p == pid => Some((c.id, command.clone())),
                Start::Returned { .. }
                | Start::Process(_)
                | Start::Later(_)
                | Start::Held(_)
                | Start::Failed => None,
            })
            .collect();
        if held.is_empty() {
            return;
        }
        tracing::info!(
            pid,
            tiles = held.len(),
            "restore: its process ended before its windows came"
        );
        self.comings_start(held);
        self.request_redraw();
    }

    /// The card of app `app_id`: its icon and name where it is one of the apps.
    fn app_card(&mut self, app_id: &str) -> Card {
        let app = match self.home.find(app_id) {
            Some(i) => self.home.app(i),
            None => None,
        };
        Card {
            app: app.map_or_else(|| app_id.to_owned(), |a| a.id.clone()),
            icon: app.and_then(|a| a.icon.clone()),
            name: app.map_or_else(|| app_id.to_owned(), |a| a.name.clone()),
            from: None,
        }
    }

    /// The command of the tile kept as `id` starts, and the tile's wait with it.
    fn coming_start(&mut self, id: u64, command: &str) {
        tracing::info!(command, "launch: awaited");
        let child = self.launched.output.shell(command);
        let start = match self.spawn(child, Some(id), Raise::Never) {
            Some(Spawned { pid, .. }) => Start::Process(pid),
            None => Start::Failed,
        };
        if let Some(coming) = self.launched.comings.iter_mut().find(|c| c.id == id) {
            coming.start = start;
            coming.started = Instant::now();
            let wait = coming.wait;
            self.coming_timer(wait);
        }
    }

    /// A window came into the tile kept for app `awaited`'s. Once no window of its program has
    /// come for `session.reopen_wait`, the program has brought back what it brings back itself,
    /// and every window of it still awaited starts at once: the program runs, so each start
    /// goes to it and none races another for its profile.
    fn coming_came(&mut self, awaited: &Awaited) {
        let program = subline_layout::session::program(&awaited.command).to_owned();
        if let Some(token) = self.launched.reopening.remove(&program) {
            self.loop_handle.remove(token);
        }
        if !self
            .launched
            .comings
            .iter()
            .any(|c| !c.filled() && c.start.later_of(&program).is_some())
        {
            return;
        }
        let wait = Duration::from_secs_f64(self.settings.number("session.reopen_wait"));
        let key = program.clone();
        let token =
            self.loop_handle
                .insert_source(Timer::from_duration(wait), move |_, _, state| {
                    state.launched.reopening.remove(&program);
                    let later: Vec<(u64, String)> = state
                        .launched
                        .comings
                        .iter()
                        .filter_map(|c| {
                            let command = c.start.later_of(&program).filter(|_| !c.filled())?;
                            Some((c.id, command.to_owned()))
                        })
                        .collect();
                    for (id, command) in later {
                        state.coming_start(id, &command);
                    }
                    TimeoutAction::Drop
                });
        if let Ok(token) = token {
            self.launched.reopening.insert(key, token);
        }
    }

    /// The tile kept as `id` stops waiting without its window: the next tile of its program
    /// waiting for its turn starts now.
    fn coming_gone(&mut self, id: u64, outcome: LaunchOutcome) {
        let program = self
            .launched
            .comings
            .iter()
            .find(|c| c.id == id)
            .and_then(|c| c.awaited.as_ref())
            .map(|a| subline_layout::session::program(&a.command).to_owned());
        self.coming_remove(id, outcome);
        let next = program.and_then(|program| {
            self.launched.comings.iter().find_map(|c| {
                let command = c.start.later_of(&program).filter(|_| !c.filled())?;
                Some((c.id, command.to_owned()))
            })
        });
        if let Some((id, command)) = next {
            self.coming_start(id, &command);
        }
    }

    /// The command ended badly. While its window is still waited for, the app did not open:
    /// its tile goes at once and the person is told, instead of a tile that goes after the wait.
    fn launch_exited(&mut self, exit: Exit) {
        match exit.coming {
            Some(id) => {
                let Some(coming) = self
                    .launched
                    .comings
                    .iter()
                    .find(|c| c.id == id && !c.filled())
                else {
                    return;
                };
                let name = coming.card.name.clone();
                tracing::warn!(name, code = exit.code, "launch: the command failed");
                self.coming_gone(id, LaunchOutcome::Failed);
                self.launch_failed_note(&name, exit.code);
            }
            None => {
                let Some(launch) = self
                    .launched
                    .cardless
                    .as_mut()
                    .filter(|l| l.started == exit.started && matches!(l.wait, Wait::Window))
                else {
                    return;
                };
                launch.wait = Wait::Over;
                let (drawer, name) = (launch.drawer, launch.name.take());
                tracing::warn!(code = exit.code, "launch: the command failed");
                if let Some(i) = drawer {
                    self.drawer_unasked(i);
                }
                if let Some(name) = name {
                    self.launch_failed_note(&name, exit.code);
                }
            }
        }
        self.request_redraw();
    }

    fn launch_failed_note(&mut self, name: &str, code: Option<i32>) {
        let body = code
            .map(|code| tr!("launch-failed-code", code = code))
            .unwrap_or_default();
        self.notes_warn(name, &tr!("launch-failed"), &body);
    }

    /// The tile kept for a window of `app_id` titled `title` that `client_pid` opens now, which
    /// awaits it in particular: one whose command it comes of, else the one saved with the
    /// likest title, else the one waiting longest.
    pub fn coming_awaiting(
        &self,
        client_pid: Option<u32>,
        app_id: &str,
        title: Option<&str>,
    ) -> Option<u64> {
        let theirs = || {
            self.launched
                .comings
                .iter()
                .filter(|c| !c.filled() && c.awaited.as_ref().is_some_and(|a| a.app_id == app_id))
        };
        let like = |c: &Coming| {
            title
                .zip(c.awaited.as_ref().and_then(|a| a.title.as_deref()))
                .map_or(0, |(t, saved)| subline_layout::session::likeness(t, saved))
        };
        theirs()
            .find(|c| c.start.opened(client_pid))
            .or_else(|| theirs().rev().max_by_key(|c| like(c)))
            .map(|c| c.id)
    }

    /// The tile kept for a window that `client_pid` opens now, of no app in particular: the one
    /// whose command it comes of, else the one waiting longest (an app may be started by another
    /// process than the command's: D-Bus activation, a single instance).
    pub fn coming_for(&self, client_pid: Option<u32>) -> Option<u64> {
        let waiting = || {
            self.launched
                .comings
                .iter()
                .filter(|c| !c.filled() && c.awaited.is_none())
        };
        waiting()
            .find(|c| c.start.opened(client_pid))
            .or_else(|| waiting().next())
            .map(|c| c.id)
    }

    /// `window` comes into the tile kept as `id`, wherever that was moved to since, and is known
    /// by the tile's id. False when the tile is gone or the window has an id already.
    pub fn coming_fill(&mut self, id: u64, window: &Window) -> bool {
        let Some(grid) = (0..self.grids.len())
            .find(|&g| self.grids.get(g).tiles().any(|t| *t == Tile::Coming(id)))
        else {
            return false;
        };
        if !crate::state::window_id_take(window, id) {
            return false;
        }
        self.grids.get_mut(grid).fill(id, window.clone());
        let mut awaited = None;
        if let Some(coming) = self.launched.comings.iter_mut().find(|c| c.id == id) {
            coming.arrival = Arrival::Filled;
            awaited = coming.awaited.clone();
        }
        if let Some(awaited) = awaited {
            tracing::info!(app_id = awaited.app_id, grid, "restore: back");
            self.coming_came(&awaited);
            self.session
                .came(window.into(), awaited.app_id, awaited.title);
            self.session_retitled(window);
            self.session_changed();
        }
        self.relayout();
        true
    }

    /// The tile kept as `id` goes, with its card: its window did not come, or the person closed it.
    /// The tile kept as `id` goes without its window, for `outcome`.
    pub fn coming_remove(&mut self, id: u64, outcome: LaunchOutcome) {
        if self
            .launched
            .comings
            .iter()
            .any(|c| c.id == id && !c.filled())
            || self
                .grids
                .numbers()
                .any(|g| self.grids.get(g).tiles().any(|t| *t == Tile::Coming(id)))
        {
            self.emit(subline_ipc::Event::LaunchEnded { id, outcome });
        }
        self.launched.comings.retain(|c| c.id != id);
        let Some(grid) = (0..self.grids.len())
            .find(|&g| self.grids.get(g).tiles().any(|t| *t == Tile::Coming(id)))
        else {
            return;
        };
        self.tiles_change(grid, |s| {
            s.grids.get_mut(grid).remove_coming(id);
            if let Some(i) = s.display_of_grid(grid) {
                s.with_display_at(i, |s| s.shell_changed());
            }
            s.grids_prune();
            s.relayout();
        });
        self.session_changed();
    }

    /// The tile kept for app `app`'s window, if one waits.
    pub fn coming_of_app(&self, app: &str) -> Option<u64> {
        self.launched
            .comings
            .iter()
            .find(|c| !c.filled() && c.card.app == app)
            .map(|c| c.id)
    }

    /// To the tile kept as `id`: its grid shown, the tile focused, on the cell view.
    pub fn go_to_coming(&mut self, id: u64) {
        let Some(grid) = (0..self.grids.len())
            .find(|&g| self.grids.get(g).tiles().any(|t| *t == Tile::Coming(id)))
        else {
            return;
        };
        self.show_grid(grid);
        self.layout_mut().focus_tile(&Tile::Coming(id));
        self.set_view(View::Cell);
        self.relayout();
    }

    /// Whether a tile waits for its window: the arrangement is not saved meanwhile.
    pub fn comings_wait(&self) -> bool {
        self.launched.comings.iter().any(|c| !c.filled())
    }

    /// The app tile `id` waits for, and what starts it when it awaits one in particular.
    pub fn coming_app(&self, id: u64) -> Option<(String, Option<String>)> {
        let coming = self.coming(id)?;
        Some(match &coming.awaited {
            Some(awaited) => (awaited.app_id.clone(), Some(awaited.command.clone())),
            None => (coming.card.app.clone(), None),
        })
    }

    /// The card of tile `id`, while it has one.
    pub fn coming(&self, id: u64) -> Option<&Coming> {
        self.launched.comings.iter().find(|c| c.id == id)
    }

    /// A window was mapped that no tile was kept for; `first` if there was no other. It takes
    /// the launch being waited for from home, or, as the first window seen from home, one of its own.
    pub fn launch_window_added(&mut self, id: u64, first: bool) {
        let home = self.desk().shell.view == View::Home;
        match &mut self.launched.cardless {
            Some(Launch {
                wait: wait @ Wait::Window,
                ..
            }) if home => *wait = Wait::Draw(id),
            _ if !home => {}
            _ if first => {
                self.launched.cardless = Some(Launch {
                    started: Instant::now(),
                    wait: Wait::Draw(id),
                    drawer: None,
                    name: None,
                    token: None,
                })
            }
            _ => {}
        }
    }

    /// A window already there came forward by `token` instead: the launch that gave it waits no
    /// more, and the tile kept for its window goes. The drawer it was launched for, if one was.
    pub fn launch_raised(&mut self, token: &str) -> Option<usize> {
        let mut drawer = None;
        if let Some(launch) = &mut self.launched.cardless
            && matches!(launch.wait, Wait::Window)
        {
            launch.wait = Wait::Over;
            drawer = launch
                .drawer
                .filter(|_| launch.token.as_deref() == Some(token));
        }
        if let Some(id) = self
            .launched
            .comings
            .iter()
            .find(|c| !c.filled() && c.token.as_deref() == Some(token))
            .map(|c| c.id)
        {
            self.coming_remove(id, LaunchOutcome::Raised);
        }
        drawer
    }

    pub fn launch_window_drew(&mut self, id: u64) {
        if let Some(coming) = self
            .launched
            .comings
            .iter_mut()
            .find(|c| c.id == id && c.filled())
        {
            if !coming.ended() {
                coming.arrival = Arrival::Ended;
            }
            self.request_redraw();
            return;
        }
        let Some(launch) = &mut self.launched.cardless else {
            return;
        };
        if !matches!(launch.wait, Wait::Draw(drew) if drew == id) {
            return;
        }
        launch.wait = Wait::Over;
        self.set_view(View::Cell);
        self.relayout();
    }

    pub fn launch_window_gone(&mut self, id: u64) {
        self.launched.comings.retain(|c| c.id != id);
        if let Some(launch) = &mut self.launched.cardless
            && matches!(launch.wait, Wait::Draw(gone) if gone == id)
        {
            launch.wait = Wait::Over;
        }
    }

    pub fn launch_tick(&mut self, now: Instant) {
        let omega = self.recognizer.config.spring_omega;
        if self.launched.cardless.as_ref().is_some_and(|l| {
            matches!(l.wait, Wait::Over) || now.duration_since(l.started) > LAUNCH_WAIT
        }) {
            self.launched.cardless = None;
        }
        // A tile whose command waits for its turn has not begun waiting.
        let late: Vec<u64> = self
            .launched
            .comings
            .iter()
            .filter(|c| {
                !c.filled()
                    && !matches!(c.start, Start::Later(_) | Start::Held(_))
                    && now.duration_since(c.started) > c.wait
            })
            .map(|c| c.id)
            .collect();
        for id in late {
            tracing::info!(id, "launch: no window came");
            self.coming_gone(id, LaunchOutcome::TimedOut);
        }
        for coming in &mut self.launched.comings {
            if matches!(coming.arrival, Arrival::Filled)
                && now.duration_since(coming.started) > coming.wait
            {
                coming.arrival = Arrival::Ended;
            }
            if matches!(coming.arrival, Arrival::Ended) {
                coming.arrival = Arrival::Fading(rising(now, omega));
            }
        }
        self.launched.comings.retain_mut(|c| match &mut c.arrival {
            Arrival::Waiting | Arrival::Filled | Arrival::Ended => true,
            Arrival::Fading(fade) => !fade.settled(now, FADED),
        });
    }

    /// Whether window `id` came into a tile whose card still covers it, which shows it coming.
    pub fn launch_has_card(&self, id: u64) -> bool {
        self.launched.comings.iter().any(|c| c.id == id)
    }

    /// A card growing or fading; one that only waits draws nothing new.
    pub fn launch_animating(&self) -> bool {
        let now = Instant::now();
        self.launched
            .comings
            .iter()
            .any(|c| c.ended() || c.grow.is_none_or(|grow| !grow.clone().settled(now, FADED)))
    }

    /// The cards of the tiles on the display `here`: each over its tile, grown from the icon it
    /// was opened by, moving and scaling with the windows. `held`: the one a finger holds up,
    /// which goes over everything a lifted window does; else the others, under the overview's
    /// labels as the windows are.
    pub fn coming_elements<R>(
        &mut self,
        here: &crate::surfaces::Here,
        renderer: &mut R,
        scale: f64,
        held: bool,
    ) -> Vec<ShellElement<R>>
    where
        R: crate::bake::Bake,
    {
        let (now, omega) = (here.frame, self.recognizer.config.spring_omega);
        // Each card where the camera shows its tile: sprung from where the tile was put from,
        // or under the finger that holds it up.
        if self.launched.comings.is_empty() {
            return Vec::new();
        }
        let (zoom, placed): (f64, Vec<Placed>) = self.parts(here, |p| {
            let Desk {
                tiles,
                shell,
                scene: scenery,
                ..
            } = &mut *p.desk;
            let scene = Scene::of(&p.cx, shell, scenery, p.drag, p.space, p.dialogs);
            let lifted = tiles.lifted_rect(now);
            let presence = scenery.camera.presence(now) as f32;
            let placed = scenery
                .comings
                .iter()
                .filter(|c| lifted.is_some_and(|(id, ..)| id == c.id) == held)
                .map(|c| match lifted {
                    Some((id, rect, s)) if id == c.id => Placed {
                        id: c.id,
                        to: rect.to_i32_round(),
                        shown: crate::tiles::lifted_alpha(s),
                        lined: false,
                    },
                    _ => {
                        let (rect, k) = (scene.carded_rect(c), tiles.scale(c.id, now));
                        Placed {
                            id: c.id,
                            to: Rectangle::new(
                                rect.loc + tiles.shift(c.id, now),
                                rect.size.upscale(k),
                            )
                            .to_i32_round(),
                            shown: presence * crate::tiles::lifted_alpha(k),
                            lined: c.waiting,
                        }
                    }
                })
                .collect();
            (scenery.camera.zoom(now), placed)
        });
        let mut elements = Vec::new();
        for Placed {
            id,
            to,
            shown,
            lined,
        } in placed
        {
            // A tile with no window yet has the focus line and the dimming a window's would.
            if lined {
                let Subline {
                    displays, settings, ..
                } = self;
                let (line, dim) = displays.list[here.display].desk.highlight.elements(
                    renderer,
                    settings,
                    now,
                    id,
                    to.to_f64(),
                    zoom,
                    shown,
                    scale,
                );
                elements.extend(line);
                elements.extend(dim);
            }
            let Some(coming) = self.launched.comings.iter_mut().find(|c| c.id == id) else {
                continue;
            };
            let grow = coming
                .grow
                .get_or_insert_with(|| rising(now, omega))
                .value(now);
            let faded = match &coming.arrival {
                Arrival::Waiting | Arrival::Filled | Arrival::Ended => 0.0,
                Arrival::Fading(fade) => fade.value(now),
            };
            let alpha = shown * (1.0 - faded).clamp(0.0, 1.0) as f32;
            let from = coming.card.from.unwrap_or(to);
            let lerp = |a: i32, b: i32| (a as f64 + (b - a) as f64 * grow).round() as i32;
            let rect = Rectangle::<i32, Logical>::new(
                (lerp(from.loc.x, to.loc.x), lerp(from.loc.y, to.loc.y)).into(),
                (lerp(from.size.w, to.size.w), lerp(from.size.h, to.size.h)).into(),
            );
            let full = CARD_ICON.min(to.size.w / 2).min(to.size.h / 2);
            let side = match coming.card.from {
                Some(from) => lerp(from.size.w, full),
                None => full,
            };
            let icon = Rectangle::<i32, Logical>::new(
                (
                    rect.loc.x + (rect.size.w - side) / 2,
                    rect.loc.y + (rect.size.h - side) / 2,
                )
                    .into(),
                (side, side).into(),
            );
            let buffer = coming.buffer.get_or_insert_with(|| {
                SolidColorBuffer::new((1, 1), role_f32(Role::WindowsLaunch))
            });
            let backdrop =
                crate::draw::solid(buffer, rect, role_f32(Role::WindowsLaunch), scale, alpha);
            let (icon_name, name) = (coming.card.icon.clone(), coming.card.name.clone());
            let px = (CARD_ICON as f64 * scale).round() as u32;
            let ready = icon_name
                .as_deref()
                .and_then(|n| self.icons.named(n, px).ready());
            let initial = crate::draw::Initial {
                name: &name,
                font: INITIAL_FONT,
                tile: None,
            };
            elements.extend(crate::draw::app_mark(
                &mut self.paint,
                renderer,
                ready,
                Some(initial),
                icon,
                scale,
                alpha,
            ));
            elements.push(ShellElement::Solid(backdrop));
        }
        elements
    }
}

/// A descriptor of process `pid` that reads ready once the process ends.
fn pidfd_open(pid: u32) -> std::io::Result<std::os::fd::OwnedFd> {
    use std::os::fd::FromRawFd;
    let pid = libc::pid_t::try_from(pid).map_err(std::io::Error::other)?;
    // Safety: pidfd_open takes a pid and flags and returns a new descriptor or -1.
    let fd = unsafe { libc::syscall(libc::SYS_pidfd_open, pid, 0) };
    if fd < 0 {
        return Err(std::io::Error::last_os_error());
    }
    // Safety: `fd` is the new descriptor pidfd_open returned, owned by no one else.
    Ok(unsafe { std::os::fd::OwnedFd::from_raw_fd(fd as std::os::fd::RawFd) })
}

#[cfg(test)]
mod tests {
    use super::journal_stream;
    use std::{io::Read, os::unix::net::UnixListener, process::Command};

    #[test]
    fn what_an_app_writes_reaches_the_journal_under_its_name() {
        let path = std::env::temp_dir().join(format!("subline-journal-{}", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let journal = UnixListener::bind(&path).unwrap();
        let (out, err) = journal_stream(&path, "an-app").unwrap();
        let status = Command::new("sh")
            .args(["-c", "echo out; echo err >&2"])
            .stdout(out)
            .stderr(err)
            .status()
            .unwrap();
        assert!(status.success());
        let mut heard = String::new();
        journal
            .accept()
            .unwrap()
            .0
            .read_to_string(&mut heard)
            .unwrap();
        let _ = std::fs::remove_file(&path);
        assert_eq!(heard, "an-app\n\n6\n0\n0\n0\n0\nout\nerr\n");
    }
}
