//! Launching: home stays on screen under a card grown from the app's icon until its window has
//! drawn; then the view goes to the ribbon and the card fades.

use std::{
    os::unix::process::CommandExt,
    process::Command,
    time::{Duration, Instant},
};

use smithay::{
    backend::renderer::{
        ImportAll, ImportMem, Renderer,
        element::{
            Kind,
            solid::{SolidColorBuffer, SolidColorRenderElement},
        },
    },
    utils::{Logical, Rectangle},
};
use subline_i18n::tr;
use subline_ipc::View;
use crate::motion::Slide;

use crate::{desktop::on_path, render::ShellElement, state::Subline};
use crate::look::{Role, role_f32};

/// Past this the card gives up.
const LAUNCH_WAIT: Duration = Duration::from_secs(10);
const CARD_ICON: i32 = 96;
/// Faded this near out, the card is gone.
const FADED: f64 = 0.005;
const INITIAL_FONT: f32 = 28.0;

pub struct Launch {
    started: Instant,
    window: Option<u64>,
    /// When it ended: the window drew, or the wait ran out. Nothing pulls to the ribbon after.
    end: Option<Instant>,
    card: Option<Card>,
}

/// A launched command that ended with a failure.
pub struct Exit {
    started: Instant,
    /// The app's name, where it was launched by its card.
    name: Option<String>,
    code: Option<i32>,
}

pub struct Card {
    pub icon: Option<String>,
    pub name: String,
    pub from: Rectangle<i32, Logical>,
    /// Where the window will be, as it was when launched.
    to: Option<Rectangle<i32, Logical>>,
    buffer: Option<SolidColorBuffer>,
    /// Both start on the first frame that shows them.
    grow: Option<Slide>,
    fade: Option<Slide>,
}

impl Card {
    pub fn new(icon: Option<String>, name: String, from: Rectangle<i32, Logical>) -> Self {
        Self { icon, name, from, to: None, buffer: None, grow: None, fade: None }
    }
}

fn rising(now: Instant, omega: f64) -> Slide {
    let mut slide = Slide::at(0.0);
    slide.go(1.0, 0.0, now, omega);
    slide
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

    pub fn launch(&mut self, command: &str, mut card: Option<Card>) {
        tracing::info!(command, "launch");
        if let (Some(card), Some(area)) = (&mut card, self.work_area()) {
            // In a grid cell with windows, the half of the focused tile it will share.
            let t = self.layout().incoming_tile();
            card.to = Some(Rectangle::new((area.loc.x + t.x, area.loc.y + t.y).into(), (t.w, t.h).into()));
        }
        let cursor = self.settings.number("appearance.cursor_size").round().to_string();
        let mut child = Command::new("sh");
        child.arg("-c").arg(command).env("XCURSOR_SIZE", cursor);
        // An app that keeps one window hands the token to its running self, which then comes forward.
        if self.settings.flag("launch.raise") {
            let token = self.protocols.activation.create_external_token(None).0.to_string();
            child.env("XDG_ACTIVATION_TOKEN", &token).env("DESKTOP_STARTUP_ID", &token);
        } else {
            child.env_remove("XDG_ACTIVATION_TOKEN").env_remove("DESKTOP_STARTUP_ID");
        }
        match child.spawn() {
            Ok(mut child) => {
                let started = Instant::now();
                let name = card.as_ref().map(|c| c.name.clone());
                let exits = self.launch_exits.get_or_insert_with(|| crate::state::to_loop(&self.loop_handle, |state, exit| state.launch_exited(exit))).clone();
                // Reaped on its own thread so it does not linger as a zombie.
                drop(std::thread::spawn(move || {
                    if let Ok(status) = child.wait()
                        && !status.success()
                    {
                        let _ = exits.send(Exit { started, name, code: status.code() });
                    }
                }));
                self.launch = Some(Launch { started, window: None, end: None, card });
            }
            Err(err) => tracing::warn!(%err, command, "launch failed"),
        }
    }

    /// The command ended badly. While its window is still waited for, the app did not open:
    /// the card goes at once and the person is told, instead of a card that fades after the wait.
    fn launch_exited(&mut self, exit: Exit) {
        let Some(launch) = self.launch.as_mut().filter(|l| l.started == exit.started && l.window.is_none() && l.end.is_none()) else { return };
        launch.end = Some(Instant::now());
        tracing::warn!(name = exit.name, code = exit.code, "launch: the command failed");
        let Some(name) = exit.name else { return };
        let body = exit.code.map(|code| tr!("launch-failed-code", code = code)).unwrap_or_default();
        self.notes_warn(&name, &tr!("launch-failed"), &body);
        self.request_redraw();
    }

    /// A window was mapped; `first` if there was no other. It takes the launch being waited for,
    /// or, as the first window seen from home, one of its own. Away from home only a launch with
    /// a card (from the dock) waits for its window.
    pub fn launch_window_added(&mut self, id: u64, first: bool) {
        let home = self.desk().shell.view == View::Home;
        match &mut self.launch {
            Some(launch) if launch.window.is_none() && launch.end.is_none() && (home || launch.card.is_some()) => launch.window = Some(id),
            _ if !home => {}
            _ if first => self.launch = Some(Launch { started: Instant::now(), window: Some(id), end: None, card: None }),
            _ => {}
        }
    }

    /// A window already there came forward instead: the launch waits no more.
    pub fn launch_raised(&mut self) {
        if let Some(launch) = &mut self.launch
            && launch.window.is_none()
        {
            launch.end.get_or_insert(Instant::now());
        }
    }

    pub fn launch_window_drew(&mut self, id: u64) {
        let Some(launch) = &mut self.launch else { return };
        if launch.window != Some(id) || launch.end.is_some() {
            return;
        }
        launch.end = Some(Instant::now());
        self.set_view(View::Ribbon);
        self.relayout();
    }

    pub fn launch_window_gone(&mut self, id: u64) {
        if let Some(launch) = &mut self.launch
            && launch.window == Some(id)
        {
            launch.end.get_or_insert(Instant::now());
        }
    }

    pub fn launch_tick(&mut self, now: Instant) {
        let omega = self.recognizer.config.spring_omega;
        let Some(launch) = &mut self.launch else { return };
        if launch.end.is_none() && now.duration_since(launch.started) > LAUNCH_WAIT {
            launch.end = Some(now);
        }
        if launch.end.is_none() {
            return;
        }
        let gone = match &mut launch.card {
            None => true,
            Some(card) => card.fade.get_or_insert_with(|| rising(now, omega)).settled(now, FADED),
        };
        if gone {
            self.launch = None;
        }
    }

    /// Whether window `id` comes under a launch card, which shows it coming.
    pub fn launch_has_card(&self, id: u64) -> bool {
        self.launch.as_ref().is_some_and(|l| l.window == Some(id) && l.card.is_some())
    }

    pub fn launch_animating(&self) -> bool {
        self.launch.as_ref().is_some_and(|l| l.card.is_some())
    }

    /// The launch card on the display `here`, the keyboard's.
    pub fn launch_elements<R>(&mut self, here: &crate::surfaces::Here, renderer: &mut R, scale: f64) -> Vec<ShellElement<R>>
    where
        R: Renderer + ImportAll + ImportMem,
        R::TextureId: Clone + Send + 'static,
    {
        let area = here.work_area();
        let (now, omega) = (here.frame, self.recognizer.config.spring_omega);
        let Some(launch) = &mut self.launch else { return Vec::new() };
        let Some(card) = &mut launch.card else { return Vec::new() };
        let grow = card.grow.get_or_insert_with(|| rising(now, omega)).value(now);
        let alpha = (1.0 - card.fade.map_or(0.0, |fade| fade.value(now))).clamp(0.0, 1.0) as f32;
        let target = card.to.unwrap_or(area);
        let lerp = |a: i32, b: i32| (a as f64 + (b - a) as f64 * grow).round() as i32;
        let rect = Rectangle::<i32, Logical>::new(
            (lerp(card.from.loc.x, target.loc.x), lerp(card.from.loc.y, target.loc.y)).into(),
            (lerp(card.from.size.w, target.size.w), lerp(card.from.size.h, target.size.h)).into(),
        );
        let side = lerp(card.from.size.w, CARD_ICON);
        let icon = Rectangle::<i32, Logical>::new((rect.loc.x + (rect.size.w - side) / 2, rect.loc.y + (rect.size.h - side) / 2).into(), (side, side).into());

        let mut elements = Vec::new();
        let buffer = card.buffer.get_or_insert_with(|| SolidColorBuffer::new((1, 1), role_f32(Role::WindowsLaunch)));
        buffer.update(rect.size, role_f32(Role::WindowsLaunch));
        let backdrop = SolidColorRenderElement::from_buffer(buffer, rect.loc.to_physical_precise_round(scale), scale, alpha, Kind::Unspecified);
        let (icon_name, name) = (card.icon.clone(), card.name.clone());
        let px = (CARD_ICON as f64 * scale).round() as u32;
        let ready = icon_name.as_deref().and_then(|n| self.icons.named(n, px).ready());
        let initial = crate::draw::Initial { name: &name, font: INITIAL_FONT, tile: None };
        elements.extend(crate::draw::app_mark(&mut self.paint, renderer, ready, Some(initial), icon, scale, alpha));
        elements.push(ShellElement::Solid(backdrop));
        elements
    }
}
