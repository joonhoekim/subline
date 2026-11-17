//! Launching. An app opened by its icon gets a tile at once, where its window will be: the
//! view goes to the ribbon, and the tile shows the app's icon on a card until the window that
//! comes into it has drawn. A command with no icon to show (a shortcut's, the session's) is only
//! waited for: home stays until its window has drawn.

use std::{
    os::unix::process::CommandExt,
    process::Command,
    time::{Duration, Instant},
};

use smithay::{
    reexports::calloop::timer::{TimeoutAction, Timer},
    backend::renderer::{
        ImportAll, ImportMem, Renderer,
        element::{
            Kind,
            solid::{SolidColorBuffer, SolidColorRenderElement},
        },
    },
    desktop::Window,
    utils::{Logical, Point, Rectangle},
};
use subline_i18n::tr;
use subline_ipc::View;
use crate::motion::Slide;

use crate::{desktop::on_path, render::ShellElement, state::Subline, tile::Tile};
use crate::look::{Role, role_f32};

/// Past this a window not come is given up on, and its tile goes.
const LAUNCH_WAIT: Duration = Duration::from_secs(10);
const CARD_ICON: i32 = 96;
/// Faded this near out, the card is gone.
const FADED: f64 = 0.005;
const INITIAL_FONT: f32 = 28.0;

/// A command with no card, waited for from home.
pub struct Launch {
    started: Instant,
    window: Option<u64>,
    /// When it ended: the window drew, or the wait ran out. Nothing pulls to the ribbon after.
    end: Option<Instant>,
}

/// A launched command that ended with a failure.
pub struct Exit {
    started: Instant,
    /// The tile kept for its window, where it was launched by its icon.
    coming: Option<u64>,
    code: Option<i32>,
}

/// What a launch by an app's icon shows: the icon and name, grown from where it was tapped.
pub struct Card {
    pub app: String,
    pub icon: Option<String>,
    pub name: String,
    pub from: Rectangle<i32, Logical>,
}

/// A tile kept for a window to come (`Tile::Coming`), and its card, which stays over the window
/// that came until it has drawn.
pub struct Coming {
    pub id: u64,
    started: Instant,
    /// The command's process: a window of its own or of a child's is the one waited for.
    pid: u32,
    /// The activation token given to the command: an app that hands it to its running self
    /// brings that window forward and opens none.
    token: Option<String>,
    pub card: Card,
    filled: bool,
    /// The window drew, or never did: the card fades from then.
    end: Option<Instant>,
    buffer: Option<SolidColorBuffer>,
    /// Both start on the first frame that shows them.
    grow: Option<Slide>,
    fade: Option<Slide>,
}

fn rising(now: Instant, omega: f64) -> Slide {
    let mut slide = Slide::at(0.0);
    slide.go(1.0, 0.0, now, omega);
    slide
}

/// Whether process `pid` is `ancestor` or comes of it.
fn comes_of(mut pid: u32, ancestor: u32) -> bool {
    for _ in 0..32 {
        if pid == ancestor {
            return true;
        }
        // The fourth field, after the name in parentheses, which may hold anything.
        let Ok(stat) = std::fs::read_to_string(format!("/proc/{pid}/stat")) else { return false };
        let Some(parent) = stat.rsplit_once(')').and_then(|(_, rest)| rest.split_whitespace().nth(1)).and_then(|p| p.parse().ok()) else { return false };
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
            let _ = std::fs::write(&path, format!("version = 1\n# {}\n", tr!("launch-config-hint")));
        }
        self.launch(&format!("xdg-open '{}'", path.display()), None);
    }

    pub fn launch(&mut self, command: &str, card: Option<Card>) {
        tracing::info!(command, "launch");
        let cursor = self.settings.number("appearance.cursor_size").round().to_string();
        let mut child = Command::new("sh");
        child.arg("-c").arg(command).env("XCURSOR_SIZE", cursor);
        // An app that keeps one window hands the token to its running self, which then comes forward.
        let token = self.settings.flag("launch.raise").then(|| self.protocols.activation.create_external_token(None).0.to_string());
        match &token {
            Some(token) => child.env("XDG_ACTIVATION_TOKEN", token).env("DESKTOP_STARTUP_ID", token),
            None => child.env_remove("XDG_ACTIVATION_TOKEN").env_remove("DESKTOP_STARTUP_ID"),
        };
        match child.spawn() {
            Ok(mut child) => {
                let (started, pid) = (Instant::now(), child.id());
                let coming = card.is_some().then(crate::state::tile_id);
                let exits = self.launch_exits.get_or_insert_with(|| crate::state::to_loop(&self.loop_handle, |state, exit| state.launch_exited(exit))).clone();
                // Reaped on its own thread so it does not linger as a zombie.
                drop(std::thread::spawn(move || {
                    if let Ok(status) = child.wait()
                        && !status.success()
                    {
                        let _ = exits.send(Exit { started, coming, code: status.code() });
                    }
                }));
                match (coming, card) {
                    (Some(id), Some(card)) => {
                        self.comings.push(Coming { id, started, pid, token, card, filled: false, end: None, buffer: None, grow: None, fade: None });
                        // The wait's end comes with no frame to bring it.
                        let _ = self.loop_handle.insert_source(Timer::from_duration(LAUNCH_WAIT + Duration::from_millis(20)), |_, _, state| {
                            state.launch_tick(Instant::now());
                            state.request_redraw();
                            TimeoutAction::Drop
                        });
                        let grid = self.grid_at_hand();
                        self.tiles_change(grid, |s| s.layout_mut().add_coming(id));
                        if self.desk().shell.view == View::Home {
                            self.set_view(View::Ribbon);
                        }
                        self.relayout();
                    }
                    _ => self.launch = Some(Launch { started, window: None, end: None }),
                }
            }
            Err(err) => tracing::warn!(%err, command, "launch failed"),
        }
    }

    /// The command ended badly. While its window is still waited for, the app did not open:
    /// its tile goes at once and the person is told, instead of a tile that goes after the wait.
    fn launch_exited(&mut self, exit: Exit) {
        match exit.coming {
            Some(id) => {
                let Some(coming) = self.comings.iter().find(|c| c.id == id && !c.filled) else { return };
                let name = coming.card.name.clone();
                tracing::warn!(name, code = exit.code, "launch: the command failed");
                self.coming_remove(id);
                let body = exit.code.map(|code| tr!("launch-failed-code", code = code)).unwrap_or_default();
                self.notes_warn(&name, &tr!("launch-failed"), &body);
            }
            None => {
                let Some(launch) = self.launch.as_mut().filter(|l| l.started == exit.started && l.window.is_none() && l.end.is_none()) else { return };
                launch.end = Some(Instant::now());
                tracing::warn!(code = exit.code, "launch: the command failed");
            }
        }
        self.request_redraw();
    }

    /// The tile kept for a window that `client_pid` opens now: the one whose command it comes
    /// of, else the one waiting longest (an app may be started by another process than the
    /// command's: D-Bus activation, a single instance).
    pub fn coming_for(&self, client_pid: Option<u32>) -> Option<u64> {
        let waiting = || self.comings.iter().filter(|c| !c.filled);
        waiting().find(|c| client_pid.is_some_and(|pid| comes_of(pid, c.pid))).or_else(|| waiting().next()).map(|c| c.id)
    }

    /// `window` comes into the tile kept as `id`, wherever that was moved to since, and is known
    /// by the tile's id. False when the tile is gone or the window has an id already.
    pub fn coming_fill(&mut self, id: u64, window: &Window) -> bool {
        let Some(grid) = (0..self.grids.len()).find(|&g| self.grids.get(g).tiles().any(|t| *t == Tile::Coming(id))) else { return false };
        if !crate::state::window_id_take(window, id) {
            return false;
        }
        self.grids.get_mut(grid).fill(id, window.clone());
        if let Some(coming) = self.comings.iter_mut().find(|c| c.id == id) {
            coming.filled = true;
        }
        self.relayout();
        true
    }

    /// The tile kept as `id` goes, with its card: its window did not come, or the person closed it.
    pub fn coming_remove(&mut self, id: u64) {
        self.comings.retain(|c| c.id != id);
        let Some(grid) = (0..self.grids.len()).find(|&g| self.grids.get(g).tiles().any(|t| *t == Tile::Coming(id))) else { return };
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

    /// Whether a tile waits for its window: the arrangement is not saved meanwhile.
    pub fn comings_wait(&self) -> bool {
        self.comings.iter().any(|c| !c.filled)
    }

    /// The card of tile `id`, while it has one.
    pub fn coming(&self, id: u64) -> Option<&Coming> {
        self.comings.iter().find(|c| c.id == id)
    }

    /// A window was mapped that no tile was kept for; `first` if there was no other. It takes
    /// the launch being waited for from home, or, as the first window seen from home, one of its own.
    pub fn launch_window_added(&mut self, id: u64, first: bool) {
        let home = self.desk().shell.view == View::Home;
        match &mut self.launch {
            Some(launch) if launch.window.is_none() && launch.end.is_none() && home => launch.window = Some(id),
            _ if !home => {}
            _ if first => self.launch = Some(Launch { started: Instant::now(), window: Some(id), end: None }),
            _ => {}
        }
    }

    /// A window already there came forward by `token` instead: the launch that gave it waits no
    /// more, and the tile kept for its window goes.
    pub fn launch_raised(&mut self, token: &str) {
        if let Some(launch) = &mut self.launch
            && launch.window.is_none()
        {
            launch.end.get_or_insert(Instant::now());
        }
        if let Some(id) = self.comings.iter().find(|c| !c.filled && c.token.as_deref() == Some(token)).map(|c| c.id) {
            self.coming_remove(id);
        }
    }

    pub fn launch_window_drew(&mut self, id: u64) {
        if let Some(coming) = self.comings.iter_mut().find(|c| c.id == id && c.filled) {
            coming.end.get_or_insert(Instant::now());
            self.request_redraw();
            return;
        }
        let Some(launch) = &mut self.launch else { return };
        if launch.window != Some(id) || launch.end.is_some() {
            return;
        }
        launch.end = Some(Instant::now());
        self.set_view(View::Ribbon);
        self.relayout();
    }

    pub fn launch_window_gone(&mut self, id: u64) {
        self.comings.retain(|c| c.id != id);
        if let Some(launch) = &mut self.launch
            && launch.window == Some(id)
        {
            launch.end.get_or_insert(Instant::now());
        }
    }

    pub fn launch_tick(&mut self, now: Instant) {
        let omega = self.recognizer.config.spring_omega;
        if self.launch.as_ref().is_some_and(|l| l.end.is_some() || now.duration_since(l.started) > LAUNCH_WAIT) {
            self.launch = None;
        }
        let late: Vec<u64> = self.comings.iter().filter(|c| !c.filled && now.duration_since(c.started) > LAUNCH_WAIT).map(|c| c.id).collect();
        for id in late {
            tracing::info!(id, "launch: no window came");
            self.coming_remove(id);
        }
        for coming in &mut self.comings {
            if coming.filled && coming.end.is_none() && now.duration_since(coming.started) > LAUNCH_WAIT {
                coming.end = Some(now);
            }
        }
        self.comings.retain_mut(|c| c.end.is_none() || !c.fade.get_or_insert_with(|| rising(now, omega)).settled(now, FADED));
    }

    /// Whether window `id` came into a tile whose card still covers it, which shows it coming.
    pub fn launch_has_card(&self, id: u64) -> bool {
        self.comings.iter().any(|c| c.id == id)
    }

    /// A card growing or fading; one that only waits draws nothing new.
    pub fn launch_animating(&self) -> bool {
        let now = Instant::now();
        self.comings.iter().any(|c| c.end.is_some() || c.grow.is_none_or(|grow| !grow.clone().settled(now, FADED)))
    }

    /// The cards of the tiles on the display `here`: each over its tile, grown from the icon it
    /// was opened by, moving and scaling with the windows.
    pub fn coming_elements<R>(&mut self, here: &crate::surfaces::Here, renderer: &mut R, scale: f64) -> Vec<ShellElement<R>>
    where
        R: Renderer + ImportAll + ImportMem,
        R::TextureId: Clone + Send + 'static,
    {
        let (now, omega) = (here.frame, self.recognizer.config.spring_omega);
        let desk = &self.displays.list[here.display].desk;
        let (zoom, presence) = (desk.camera.zoom(now), desk.camera.presence(now) as f32);
        let view = here.viewport;
        let center = view.loc.to_f64() + view.size.to_f64().to_point().downscale(2.0);
        let placed: Vec<(u64, Rectangle<i32, Logical>)> = desk.comings.clone();
        let mut elements = Vec::new();
        for (id, tile) in placed {
            let Some(coming) = self.comings.iter_mut().find(|c| c.id == id) else { continue };
            let grow = coming.grow.get_or_insert_with(|| rising(now, omega)).value(now);
            let alpha = presence * (1.0 - coming.fade.map_or(0.0, |fade| fade.value(now))).clamp(0.0, 1.0) as f32;
            let loc: Point<f64, Logical> = center + (tile.loc.to_f64() - center).upscale(zoom);
            let to = Rectangle::<i32, Logical>::new(loc.to_i32_round(), tile.size.to_f64().upscale(zoom).to_i32_round());
            let from = coming.card.from;
            let lerp = |a: i32, b: i32| (a as f64 + (b - a) as f64 * grow).round() as i32;
            let rect = Rectangle::<i32, Logical>::new((lerp(from.loc.x, to.loc.x), lerp(from.loc.y, to.loc.y)).into(), (lerp(from.size.w, to.size.w), lerp(from.size.h, to.size.h)).into());
            let side = lerp(from.size.w, ((CARD_ICON as f64 * zoom).round() as i32).min(to.size.w).min(to.size.h));
            let icon = Rectangle::<i32, Logical>::new((rect.loc.x + (rect.size.w - side) / 2, rect.loc.y + (rect.size.h - side) / 2).into(), (side, side).into());
            let buffer = coming.buffer.get_or_insert_with(|| SolidColorBuffer::new((1, 1), role_f32(Role::WindowsLaunch)));
            buffer.update(rect.size, role_f32(Role::WindowsLaunch));
            let backdrop = SolidColorRenderElement::from_buffer(buffer, rect.loc.to_physical_precise_round(scale), scale, alpha, Kind::Unspecified);
            let (icon_name, name) = (coming.card.icon.clone(), coming.card.name.clone());
            let px = (CARD_ICON as f64 * scale).round() as u32;
            let ready = icon_name.as_deref().and_then(|n| self.icons.named(n, px).ready());
            let initial = crate::draw::Initial { name: &name, font: INITIAL_FONT, tile: None };
            elements.extend(crate::draw::app_mark(&mut self.paint, renderer, ready, Some(initial), icon, scale, alpha));
            elements.push(ShellElement::Solid(backdrop));
        }
        elements
    }
}
