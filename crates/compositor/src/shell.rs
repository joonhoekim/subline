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
    pub strip_peek_until: Option<Instant>,
}

impl Default for Shell {
    fn default() -> Self {
        Self { view: View::Ribbon, dock: false, control_center: false, strip_peek_until: None }
    }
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
            EdgeOutcome::Strip => self.shell.strip_peek_until = Some(Instant::now() + STRIP_PEEK),
            EdgeOutcome::ControlCenter => self.shell.control_center = true,
            EdgeOutcome::Keyboard => self.osk_toggle_manual(true),
        }
        tracing::debug!(?outcome, ?self.shell, "edge");
        self.shell_changed();
    }
}
