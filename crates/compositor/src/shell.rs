use std::time::Instant;

use subline_gesture::EdgeOutcome;
use subline_ipc::{Action, View};

use crate::{
    motion::Slide,
    state::Subline,
};

/// A pull from the top left this long reaches the overview.
const LEFT_PULL_MM: f64 = 30.0;


#[derive(Debug)]
pub struct Shell {
    pub view: View,
    /// The overview zoomed further out to the whole grid.
    pub whole: bool,
    pub dock: bool,
    pub panel: Panel,
    pub top_zone: Option<TopZone>,
}

impl Default for Shell {
    fn default() -> Self {
        Self {
            view: View::Home,
            whole: false,
            dock: false,
            panel: Panel::default(),
            top_zone: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PanelKind {
    ControlCenter,
    Notifications,
}

/// `reveal` 0 is tucked under the strip, 1 fully out. A display's own, with what its pages show.
pub struct Panel {
    pub kind: Option<PanelKind>,
    /// A finger on the open panel: slot, where it landed, the reveal then, and whether it moved.
    pub slot: Option<(u32, smithay::utils::Point<f64, smithay::utils::Logical>, f64, bool)>,
    reveal: Slide,
    pub notes: crate::notify::NotesView,
    pub cc: crate::control_center::CcView,
}

impl std::fmt::Debug for Panel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Panel").field("kind", &self.kind).field("slot", &self.slot).field("reveal", &self.reveal).finish_non_exhaustive()
    }
}

impl Default for Panel {
    fn default() -> Self {
        Self { kind: None, slot: None, reveal: Slide::at(0.0), notes: Default::default(), cc: Default::default() }
    }
}

impl Panel {
    pub fn reveal(&self, now: Instant) -> f64 {
        self.reveal.value(now).max(0.0)
    }

    pub fn is_open(&self, kind: PanelKind) -> bool {
        self.kind == Some(kind) && self.reveal.target == 1.0
    }

    /// Shown at all, open or on its way.
    pub fn shown(&self, kind: PanelKind) -> bool {
        self.kind == Some(kind)
    }

    pub fn is_moving(&self) -> bool {
        self.reveal.motion.is_moving()
    }

    pub fn drag(&mut self, kind: PanelKind, reveal: f64) {
        if self.kind != Some(kind) {
            self.reveal = Slide::at(0.0);
        }
        self.kind = Some(kind);
        self.reveal.hold(reveal);
    }

    pub fn settle(&mut self, kind: PanelKind, open: bool, now: Instant, omega: f64) {
        if self.kind != Some(kind) {
            self.reveal = Slide::at(0.0);
        }
        self.kind = Some(kind);
        self.reveal.go(if open { 1.0 } else { 0.0 }, 0.0, now, omega);
    }

    pub fn tick(&mut self, now: Instant) -> bool {
        let moving = !self.reveal.settled(now, crate::motion::SETTLED);
        if !moving && self.reveal.target == 0.0 {
            self.kind = None;
        }
        moving
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TopZone {
    Left,
    /// `x` (logical) picks the column whose icon a tap goes to.
    Center { x: f64 },
    Right,
}

impl Subline {
    pub fn shell_action(&mut self, action: Action) {
        if action == Action::Overview && self.shell.view == View::Overview && !self.shell.whole && self.whole_zoom().is_some() {
            self.set_whole();
            return;
        }
        if action == Action::Home && self.empty_applies() {
            let up = self.empty.raise.target == 0.0;
            self.empty_raise(up, 0.0);
            return;
        }
        if action == Action::Home && self.shell.view != View::Home {
            self.shell.view = View::Home;
            self.shell.dock = false;
            self.shell_changed();
            self.empty_raise_at_once();
            return;
        }
        let shell = &mut self.shell;
        match action {
            Action::ToggleDock => shell.dock = !shell.dock,
            Action::Home => {
                shell.view = View::Ribbon;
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
        self.shell.whole = false;
        self.shell.dock = view == View::Overview;
        self.shell_changed();
    }

    /// Home called from elsewhere onto an empty place comes as home, not as the place's content.
    pub fn empty_raise_at_once(&mut self) {
        if self.empty_applies() {
            self.empty.raise = crate::motion::Slide::at(1.0);
        }
    }

    pub fn set_whole(&mut self) {
        if !self.shell.whole {
            self.whole_pan_reset();
        }
        self.shell.view = View::Overview;
        self.shell.whole = true;
        self.shell.dock = true;
        self.shell_changed();
    }

    pub fn shell_changed(&mut self) {
        // A ribbon with no windows is home; so is a kept workspace or cell with none on it. The
        // overview stays, empty or not.
        let empty_kept = self.ribbon.kept() && self.ribbon.active_is_empty();
        let ribbon = self.shell.view == View::Ribbon;
        if ribbon && (!self.has_windows() || (empty_kept && self.drag.is_none() && !self.lifting())) {
            self.shell.view = View::Home;
            self.shell.dock = false;
        }
        if self.shell.view != View::Overview || self.whole_zoom().is_none() {
            self.shell.whole = false;
        }
        self.empty_settle();
        if self.shell.view != View::Home {
            self.home_search_end();
        }
        self.osk_aim();
        self.request_redraw();
        let (now, omega) = (Instant::now(), self.recognizer.config.spring_omega);
        // An empty kept workspace on the ribbon shows its home: between the two nothing moves.
        let (zoom, presence) = (self.camera.zoom(now), self.camera.presence(now));
        let alike = empty_kept
            && match self.shell.view {
                View::Home => zoom > 0.99 && presence > 0.99,
                View::Ribbon => presence < 0.01,
                View::Overview => false,
            };
        if alike {
            self.camera.snap(self.camera_target());
        } else {
            self.camera.aim(self.camera_target(), now, omega);
        }
    }

    /// Home shown over an empty cell gives way to the ribbon once the cell at hand has windows:
    /// after going to another workspace or grid, or windows coming to it.
    pub fn home_gives_way(&mut self) {
        if self.shell.view == View::Home && !self.ribbon.active_is_empty() {
            self.shell.view = View::Ribbon;
        }
        self.shell_changed();
    }

    pub fn edge_outcome(&mut self, outcome: EdgeOutcome) {
        let pulled = matches!(self.empty.raise.motion, crate::motion::Motion::Drag { .. });
        if outcome != EdgeOutcome::Home && pulled && self.empty_shown() {
            self.empty_raise(false, 0.0);
        }
        match outcome {
            EdgeOutcome::Cancel if self.shell.top_zone.is_none() => {}
            EdgeOutcome::Dock => self.shell.dock = true,
            EdgeOutcome::Home if self.empty_shown() => self.empty_raise(true, 0.0),
            EdgeOutcome::Home => {
                self.shell.view = View::Home;
                self.shell.dock = false;
            }
            EdgeOutcome::Overview => {
                self.shell.view = View::Overview;
                self.shell.whole = false;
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

    pub fn top_edge_drag(&mut self, progress: f64) {
        let kind = match self.shell.top_zone {
            Some(TopZone::Center { .. }) => PanelKind::Notifications,
            Some(TopZone::Right) => PanelKind::ControlCenter,
            Some(TopZone::Left) if self.shell.view == View::Ribbon && self.has_windows() => {
                let mm = progress * self.recognizer.config.screen_mm.1;
                let pulled = (mm / LEFT_PULL_MM).clamp(0.0, 1.0);
                self.camera.drag(1.0 - pulled * (1.0 - self.overview_zoom()), 1.0);
                return;
            }
            _ => return,
        };
        let finger = progress * self.extent(subline_gesture::Axis::Vertical);
        if let Some(reveal) = self.panel_reveal_at(kind, finger) {
            self.shell.panel.drag(kind, reveal);
        }
    }

    fn top_edge_outcome(&mut self, zone: TopZone, outcome: EdgeOutcome) {
        let (now, omega) = (Instant::now(), self.recognizer.config.spring_omega);
        let kind = match zone {
            TopZone::Center { .. } => PanelKind::Notifications,
            _ => PanelKind::ControlCenter,
        };
        let open = outcome == EdgeOutcome::Tap && !matches!(zone, TopZone::Center { .. })
            || self.shell.panel.shown(kind) && self.shell.panel.reveal(now) > 0.33;
        match (zone, outcome) {
            (TopZone::Left, EdgeOutcome::Tap) if self.empty_shown() => self.empty_raise(true, 0.0),
            (TopZone::Left, EdgeOutcome::Tap) => {
                self.set_view(View::Home);
                self.empty_raise_at_once();
            }
            (TopZone::Left, EdgeOutcome::Cancel) => self.shell_changed(),
            (TopZone::Left, _) => {
                let zoomed = (1.0 - self.camera.zoom(now)) / (1.0 - self.overview_zoom());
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
