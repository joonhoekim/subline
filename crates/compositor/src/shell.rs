use std::time::{Duration, Instant};

use subline_gesture::EdgeOutcome;
use subline_ipc::{Action, View};

use crate::{motion::Motion, state::Subline};

/// A pull from the top left this long reaches the overview (5장) [잠정].
const LEFT_PULL_MM: f64 = 30.0;

/// How long a strip pulled out from a hidden state stays before hiding again (5장) [잠정].
const STRIP_PEEK: Duration = Duration::from_secs(3);

#[derive(Debug)]
pub struct Shell {
    pub view: View,
    pub dock: bool,
    pub panel: Panel,
    pub strip_peek_until: Option<Instant>,
    /// Where the top-edge drag in progress started (5장).
    pub top_zone: Option<TopZone>,
}

impl Default for Shell {
    fn default() -> Self {
        Self {
            view: View::Home,
            dock: false,
            panel: Panel::default(),
            strip_peek_until: None,
            top_zone: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PanelKind {
    ControlCenter,
    Notifications,
}

/// Control center or notifications, pulled down like paper (5장, 원칙 2): `reveal` 0 is tucked
/// under the strip, 1 fully out. The finger holds it while dragging; let go, it springs to the
/// nearer end.
#[derive(Debug)]
pub struct Panel {
    pub kind: Option<PanelKind>,
    target: f64,
    motion: Motion,
}

impl Default for Panel {
    fn default() -> Self {
        Self { kind: None, target: 0.0, motion: Motion::Still }
    }
}

impl Panel {
    pub fn reveal(&self, now: Instant) -> f64 {
        (self.target + self.motion.value(now)).max(0.0)
    }

    pub fn is_open(&self, kind: PanelKind) -> bool {
        self.kind == Some(kind) && self.target == 1.0
    }

    /// Shown at all, open or on its way.
    pub fn shown(&self, kind: PanelKind) -> bool {
        self.kind == Some(kind)
    }

    pub fn is_moving(&self) -> bool {
        self.motion.is_moving()
    }

    pub fn drag(&mut self, kind: PanelKind, reveal: f64) {
        if self.kind != Some(kind) {
            self.target = 0.0;
        }
        self.kind = Some(kind);
        self.motion = Motion::Drag { offset: reveal - self.target };
    }

    pub fn settle(&mut self, kind: PanelKind, open: bool, now: Instant, omega: f64) {
        let reveal = if self.kind == Some(kind) { self.reveal(now) } else { 0.0 };
        self.kind = Some(kind);
        self.target = if open { 1.0 } else { 0.0 };
        self.motion = Motion::Drag { offset: reveal - self.target };
        self.motion.release(0.0, now, omega);
    }

    pub fn tick(&mut self, now: Instant) -> bool {
        let moving = self.motion.tick(now, 0.001);
        if !moving && self.target == 0.0 {
            self.kind = None;
        }
        moving
    }
}

/// The strip's three groups, each opening its own thing from the top edge (5장).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TopZone {
    /// Home.
    Left,
    /// Notifications; a tap goes to the column whose icon is under `x` (logical).
    Center { x: f64 },
    /// Control center.
    Right,
}

impl Subline {
    pub fn shell_action(&mut self, action: Action) {
        let shell = &mut self.shell;
        match action {
            Action::ToggleDock => shell.dock = !shell.dock,
            Action::Home => {
                shell.view = if shell.view == View::Home { View::Ribbon } else { View::Home };
                shell.dock = false;
            }
            Action::Overview => {
                shell.view = if shell.view == View::Overview { View::Ribbon } else { View::Overview };
                shell.dock = shell.view == View::Overview;
            }
            Action::ControlCenter => {
                let open = !shell.panel.is_open(PanelKind::ControlCenter);
                shell.panel.settle(PanelKind::ControlCenter, open, Instant::now(), self.recognizer.config.spring_omega);
            }
            Action::Notifications => {
                let open = !shell.panel.is_open(PanelKind::Notifications);
                shell.panel.settle(PanelKind::Notifications, open, Instant::now(), self.recognizer.config.spring_omega);
            }
            _ => return,
        }
        tracing::debug!(?self.shell, "shell");
        self.shell_changed();
    }

    pub fn set_view(&mut self, view: View) {
        self.shell.view = view;
        self.shell.dock = view == View::Overview;
        self.shell_changed();
    }

    pub fn shell_changed(&mut self) {
        // With no windows anywhere, the ribbon and the overview have nothing to show: home it is
        // (10장, 7장).
        if !self.has_windows() {
            self.shell.view = View::Home;
            self.shell.dock = false;
        }
        if self.shell.view != View::Home {
            self.home_search_end();
        }
        self.request_redraw();
        let omega = self.recognizer.config.spring_omega;
        self.camera.aim(self.camera_target(), Instant::now(), omega);
    }

    pub fn edge_outcome(&mut self, outcome: EdgeOutcome) {
        match outcome {
            EdgeOutcome::Cancel if self.shell.top_zone.is_none() => {}
            EdgeOutcome::Dock => self.shell.dock = true,
            EdgeOutcome::Home => {
                self.shell.view = View::Home;
                self.shell.dock = false;
            }
            EdgeOutcome::Overview => {
                self.shell.view = View::Overview;
                self.shell.dock = true;
            }
            EdgeOutcome::Tap | EdgeOutcome::Strip | EdgeOutcome::ControlCenter | EdgeOutcome::Cancel
                if self.shell.top_zone.is_some() =>
            {
                let zone = self.shell.top_zone.take().unwrap();
                self.top_edge_outcome(zone, outcome);
            }
            EdgeOutcome::Tap | EdgeOutcome::Strip | EdgeOutcome::ControlCenter | EdgeOutcome::Cancel => {}
            EdgeOutcome::Keyboard => self.osk_toggle_manual(true),
        }
        tracing::debug!(?outcome, ?self.shell, "edge");
        self.shell_changed();
    }

    /// A top-edge drag over a panel's zone: the panel's bottom edge follows the finger.
    pub fn top_edge_drag(&mut self, progress: f64) {
        let kind = match self.shell.top_zone {
            Some(TopZone::Center { .. }) => PanelKind::Notifications,
            Some(TopZone::Right) => PanelKind::ControlCenter,
            // Pulled from the left the ribbon draws back under the finger toward the overview.
            Some(TopZone::Left) if self.shell.view == View::Ribbon && self.has_windows() => {
                let mm = progress * self.recognizer.config.screen_mm.1;
                let pulled = (mm / LEFT_PULL_MM).clamp(0.0, 1.0);
                self.camera.drag(1.0 - pulled * (1.0 - crate::render::OVERVIEW_ZOOM), 1.0);
                return;
            }
            _ => return,
        };
        let finger = progress * self.extent(subline_gesture::Axis::Vertical);
        if let Some(reveal) = self.panel_reveal_at(kind, finger) {
            self.shell.panel.drag(kind, reveal);
        }
    }

    // TODO(P6): focus home's search when it has one (5장).
    fn top_edge_outcome(&mut self, zone: TopZone, outcome: EdgeOutcome) {
        let (now, omega) = (Instant::now(), self.recognizer.config.spring_omega);
        let kind = match zone {
            TopZone::Center { .. } => PanelKind::Notifications,
            _ => PanelKind::ControlCenter,
        };
        // Pulled a third of the way out, or tapped, it comes out the rest of the way.
        let open = outcome == EdgeOutcome::Tap && !matches!(zone, TopZone::Center { .. })
            || self.shell.panel.shown(kind) && self.shell.panel.reveal(now) > 0.33;
        if outcome == EdgeOutcome::Strip {
            self.shell.strip_peek_until = Some(now + STRIP_PEEK);
        }
        match (zone, outcome) {
            (TopZone::Left, EdgeOutcome::Tap) => self.set_view(View::Home),
            (TopZone::Left, EdgeOutcome::Cancel) => self.shell_changed(),
            // A pull a third of the way to the overview goes on there; less springs back.
            (TopZone::Left, _) => {
                let zoomed = (1.0 - self.camera.zoom(now)) / (1.0 - crate::render::OVERVIEW_ZOOM);
                let view = if self.shell.view != View::Ribbon || zoomed > 0.33 { View::Overview } else { View::Ribbon };
                self.set_view(view);
            }
            (TopZone::Center { x }, EdgeOutcome::Tap) => {
                // The tap itself may have drawn the panel out a little.
                if !self.shell.panel.is_open(kind) && self.strip_count_at(x) {
                    self.shell.panel.settle(kind, true, now, omega);
                    return;
                }
                if self.shell.panel.shown(kind) {
                    self.shell.panel.settle(kind, false, now, omega);
                }
                if let Some(window) = self.strip_window_at(x) {
                    self.ribbon.focus_window(&window);
                    self.set_view(View::Ribbon);
                    self.relayout();
                }
            }
            _ => self.shell.panel.settle(kind, open, now, omega),
        }
    }
}
