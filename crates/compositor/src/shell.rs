use std::time::{Duration, Instant};

use subline_gesture::EdgeOutcome;
use subline_ipc::{Action, View};

use crate::state::Subline;

/// How long a strip pulled out from a hidden state stays before hiding again (5장) [잠정].
const STRIP_PEEK: Duration = Duration::from_secs(3);

#[derive(Debug)]
pub struct Shell {
    pub view: View,
    pub dock: bool,
    pub control_center: bool,
    pub notifications: bool,
    pub strip_peek_until: Option<Instant>,
    /// Where the top-edge drag in progress started (5장).
    pub top_zone: Option<TopZone>,
}

impl Default for Shell {
    fn default() -> Self {
        Self {
            view: View::Ribbon,
            dock: false,
            control_center: false,
            notifications: false,
            strip_peek_until: None,
            top_zone: None,
        }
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
            Action::ControlCenter => shell.control_center = !shell.control_center,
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

    fn shell_changed(&mut self) {
        let omega = self.recognizer.config.spring_omega;
        self.camera.aim(self.camera_target(), Instant::now(), omega);
    }

    pub fn edge_outcome(&mut self, outcome: EdgeOutcome) {
        match outcome {
            EdgeOutcome::Cancel => {}
            EdgeOutcome::Dock => self.shell.dock = true,
            EdgeOutcome::Home => {
                self.shell.view = View::Home;
                self.shell.dock = false;
            }
            EdgeOutcome::Overview => {
                self.shell.view = View::Overview;
                self.shell.dock = true;
            }
            EdgeOutcome::Tap | EdgeOutcome::Strip | EdgeOutcome::ControlCenter => {
                let zone = self.shell.top_zone.take().unwrap_or(TopZone::Right);
                self.top_edge_outcome(zone, outcome);
            }
            EdgeOutcome::Keyboard => self.osk_toggle_manual(true),
        }
        tracing::debug!(?outcome, ?self.shell, "edge");
        self.shell_changed();
    }

    // TODO(P6): focus home's search when it has one (5장).
    fn top_edge_outcome(&mut self, zone: TopZone, outcome: EdgeOutcome) {
        match (zone, outcome) {
            (_, EdgeOutcome::Strip) => self.shell.strip_peek_until = Some(Instant::now() + STRIP_PEEK),
            (TopZone::Left, _) => self.set_view(View::Home),
            (TopZone::Center { x }, EdgeOutcome::Tap) => {
                if let Some(window) = self.strip_window_at(x) {
                    self.ribbon.focus_window(&window);
                    self.set_view(View::Ribbon);
                    self.relayout();
                }
            }
            (TopZone::Center { .. }, _) => self.shell.notifications = true,
            (TopZone::Right, _) => self.shell.control_center = true,
        }
    }
}
