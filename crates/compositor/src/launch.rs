//! Launching (10장): an app started from home keeps home on screen, under a card grown from its
//! icon, until its window has drawn something; then the view goes to the ribbon and the card fades
//! to show the window. The first window of a windowless session goes the same way, card-less.

use std::{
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
    utils::{Logical, Point, Rectangle},
};
use subline_ipc::View;

use crate::{render::ShellElement, state::Subline, strip::STRIP_H};

/// A launch's window counts as launched this long; past it the card gives up [잠정].
const LAUNCH_WAIT: Duration = Duration::from_secs(10);
/// The card's spring, a touch quicker than the shell's [잠정].
const CARD_OMEGA: f64 = 18.0;
const CARD: [f32; 4] = [0.15, 0.16, 0.18, 1.0];
const CARD_ICON: i32 = 96;
const INITIAL_FONT: f32 = 28.0;
const WHITE: [u8; 4] = [235, 235, 235, 255];

pub struct Launch {
    started: Instant,
    /// The window that took the launch, once it is mapped.
    window: Option<u64>,
    /// When it ended: the window drew, or the wait ran out. Nothing pulls to the ribbon after.
    end: Option<Instant>,
    card: Option<Card>,
}

/// The app's icon (or initial) on a card that grows from where the icon was.
pub struct Card {
    pub icon: Option<String>,
    pub name: String,
    pub from: Rectangle<i32, Logical>,
    buffer: Option<SolidColorBuffer>,
}

impl Card {
    pub fn new(icon: Option<String>, name: String, from: Rectangle<i32, Logical>) -> Self {
        Self { icon, name, from, buffer: None }
    }
}

fn spring(since: Instant, now: Instant) -> f64 {
    let t = now.saturating_duration_since(since).as_secs_f64();
    1.0 - (1.0 + CARD_OMEGA * t) * (-CARD_OMEGA * t).exp()
}

impl Subline {
    /// Starts `command`; with a card, home waits for its window. A command that cannot even be
    /// started leaves nothing waiting.
    pub fn launch(&mut self, command: &str, card: Option<Card>) {
        tracing::info!(command, "launch");
        match Command::new("sh").arg("-c").arg(command).spawn() {
            Ok(mut child) => {
                // Reaped on its own thread so it does not linger as a zombie.
                drop(std::thread::spawn(move || child.wait()));
                self.launch = Some(Launch { started: Instant::now(), window: None, end: None, card });
            }
            Err(err) => tracing::warn!(%err, command, "launch failed"),
        }
    }

    /// A window was mapped; `first` if there was no other. It takes the launch being waited for,
    /// or, as the first window seen from home, one of its own.
    pub fn launch_window_added(&mut self, id: u64, first: bool) {
        if self.shell.view != View::Home {
            return;
        }
        match &mut self.launch {
            Some(launch) if launch.window.is_none() && launch.end.is_none() => launch.window = Some(id),
            _ if first => self.launch = Some(Launch { started: Instant::now(), window: Some(id), end: None, card: None }),
            _ => {}
        }
    }

    /// The launched window has drawn: the view goes to it.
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
        let Some(launch) = &mut self.launch else { return };
        if launch.end.is_none() && now.duration_since(launch.started) > LAUNCH_WAIT {
            launch.end = Some(now);
        }
        if launch.end.is_some_and(|end| launch.card.is_none() || spring(end, now) > 0.995) {
            self.launch = None;
        }
    }

    pub fn launch_animating(&self) -> bool {
        self.launch.as_ref().is_some_and(|l| l.card.is_some())
    }

    /// The card, drawn over home and windows and under the strip.
    pub fn launch_elements<R>(&mut self, renderer: &mut R, scale: f64) -> Vec<ShellElement<R>>
    where
        R: Renderer + ImportAll + ImportMem,
        R::TextureId: Clone + Send + 'static,
    {
        let Some(view) = self.view() else { return Vec::new() };
        let now = self.frame;
        let Some(launch) = &mut self.launch else { return Vec::new() };
        let Some(card) = &mut launch.card else { return Vec::new() };
        let grow = spring(launch.started, now);
        let alpha = (1.0 - launch.end.map_or(0.0, |end| spring(end, now))) as f32;
        let target = Rectangle::<i32, Logical>::new((view.loc.x, view.loc.y + STRIP_H).into(), (view.size.w, view.size.h - STRIP_H).into());
        let lerp = |a: i32, b: i32| (a as f64 + (b - a) as f64 * grow).round() as i32;
        let rect = Rectangle::<i32, Logical>::new(
            (lerp(card.from.loc.x, target.loc.x), lerp(card.from.loc.y, target.loc.y)).into(),
            (lerp(card.from.size.w, target.size.w), lerp(card.from.size.h, target.size.h)).into(),
        );
        let side = lerp(card.from.size.w, CARD_ICON);
        let icon = Rectangle::<i32, Logical>::new((rect.loc.x + (rect.size.w - side) / 2, rect.loc.y + (rect.size.h - side) / 2).into(), (side, side).into());

        let mut elements = Vec::new();
        let buffer = card.buffer.get_or_insert_with(|| SolidColorBuffer::new((1, 1), CARD));
        buffer.update(rect.size, CARD);
        let backdrop = SolidColorRenderElement::from_buffer(buffer, rect.loc.to_physical_precise_round(scale), scale, alpha, Kind::Unspecified);
        let (icon_name, name) = (card.icon.clone(), card.name.clone());
        let px = (CARD_ICON as f64 * scale).round() as u32;
        match icon_name.as_deref().and_then(|n| self.icons.named(n, px).ready()) {
            Some(i) => elements.extend(i.element(renderer, icon, scale, alpha).map(ShellElement::Memory)),
            None => {
                let initial: String = name.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default();
                let label = self.paint.label(&initial, INITIAL_FONT, WHITE, scale);
                let loc = icon.loc + Point::from(((side - label.size.w) / 2, (side - label.size.h) / 2));
                elements.extend(label.element(renderer, loc, scale, alpha).map(ShellElement::Memory));
            }
        }
        elements.push(ShellElement::Solid(backdrop));
        elements
    }
}
