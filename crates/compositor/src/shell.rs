use std::time::Instant;

use subline_gesture::{EdgeAction, Ladder};
use subline_ipc::{Action, EdgeOutcome, View};

use crate::{
    panel::{Panel, PanelKind},
    state::Subline,
};

#[derive(Debug)]
pub struct Shell {
    pub view: View,
    /// The overview zoomed further out to the whole grid.
    pub whole: bool,
    pub dock: bool,
    pub panel: Panel,
    /// The overview's stage when the shell last changed (Some(whole) while open), to see it
    /// open, close or change stage.
    pub overview_was: Option<bool>,
    /// What this display showed before another display's overview opened its own.
    pub overview_from: Option<View>,
}

impl Default for Shell {
    fn default() -> Self {
        Self {
            view: View::Home,
            whole: false,
            dock: false,
            panel: Panel::default(),
            overview_was: None,
            overview_from: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TopZone {
    /// `x` (logical) picks what of the left a tap is on.
    Left { x: f64 },
    /// `x` (logical) picks the column whose icon a tap goes to.
    Center { x: f64 },
    /// `x` (logical) tells the SSH mark from the rest, which is all control center's.
    Right { x: f64 },
}

impl Subline {
    pub fn shell_action(&mut self, action: Action) {
        let shell = &self.desk().shell;
        let further = action == Action::OverviewWhole
            || (action == Action::Overview && shell.view == View::Overview);
        if further && !shell.whole && self.whole_stage() {
            self.set_whole();
            return;
        }
        if action == Action::Home && self.empty_applies() {
            let up = self.desk().empty.raise.target() == 0.0;
            self.empty_raise(up, 0.0);
            return;
        }
        if action == Action::Home && self.desk().shell.view != View::Home {
            self.desk_mut().shell.view = View::Home;
            self.desk_mut().shell.dock = false;
            self.shell_changed();
            self.empty_raise_at_once();
            return;
        }
        let shell = &mut self.displays.desk_mut().shell;
        match action {
            Action::ToggleDock => shell.dock = !shell.dock,
            Action::Home => {
                shell.view = View::Cell;
                shell.dock = false;
            }
            Action::Overview | Action::OverviewWhole => {
                shell.view = if shell.view == View::Overview {
                    View::Cell
                } else {
                    View::Overview
                };
                shell.dock = shell.view == View::Overview;
            }
            Action::ControlCenter => {
                let open = !shell.panel.is_open(PanelKind::ControlCenter);
                shell.panel.settle(
                    PanelKind::ControlCenter,
                    open,
                    Instant::now(),
                    self.recognizer.config.spring_omega,
                );
            }
            Action::PowerMenu => {
                let open = !(shell.panel.is_open(PanelKind::ControlCenter)
                    && shell.panel.cc.power_menu_shown());
                if open {
                    shell.panel.cc.power_menu_by_keys();
                }
                shell.panel.settle(
                    PanelKind::ControlCenter,
                    open,
                    Instant::now(),
                    self.recognizer.config.spring_omega,
                );
            }
            Action::Notifications => {
                let open = !shell.panel.is_open(PanelKind::Notifications);
                shell.panel.settle(
                    PanelKind::Notifications,
                    open,
                    Instant::now(),
                    self.recognizer.config.spring_omega,
                );
            }
            _ => return,
        }
        tracing::debug!(shell = ?self.desk().shell, "shell");
        self.shell_changed();
    }

    pub fn set_view(&mut self, view: View) {
        self.desk_mut().shell.view = view;
        self.desk_mut().shell.whole = false;
        self.desk_mut().shell.dock = view == View::Overview;
        self.shell_changed();
    }

    /// Home called from elsewhere onto an empty place comes as home, not as the place's content.
    pub fn empty_raise_at_once(&mut self) {
        if self.empty_applies() {
            self.desk_mut().empty.raise = crate::motion::Reveal::at(1.0);
        }
    }

    pub fn set_whole(&mut self) {
        if !self.desk().shell.whole {
            self.whole_pan_reset();
        }
        self.desk_mut().shell.view = View::Overview;
        self.desk_mut().shell.whole = true;
        self.desk_mut().shell.dock = true;
        self.shell_changed();
    }

    pub fn shell_changed(&mut self) {
        // A cell view with no windows is home; so is a cell with none on it, once the cells have
        // come to rest so that what leaves slides away. The overview stays, empty or not.
        let empty = self.layout().active_is_empty();
        let cell_view = self.desk().shell.view == View::Cell;
        let (x, y) = &self.desk().scene.motion;
        let still = !x.is_moving() && !y.is_moving();
        if cell_view
            && (!self.has_windows()
                || (empty && still && self.gestures.drag.is_none() && !self.lifting()))
        {
            self.desk_mut().shell.view = View::Home;
            self.desk_mut().shell.dock = false;
        }
        if self.desk().shell.view != View::Overview || self.whole_zoom().is_none() {
            self.desk_mut().shell.whole = false;
        } else if self.overview_fits() && !self.desk().shell.whole {
            self.whole_pan_reset();
            self.desk_mut().shell.whole = true;
        }
        self.compose_view();
        self.overview_together();
        self.follow_release();
        self.empty_settle();
        self.highlight_view_changed();
        self.home_drawer_check();
        if self.desk().shell.view != View::Home && self.home.drawer().is_none() {
            self.home_search_end();
            self.home.forget_chosen();
            self.home_menu_close();
        }
        if self.desk().shell.view != View::Overview
            && self.desk().scene.overview.menu.open.is_some()
        {
            self.overview_menu_close();
        }
        self.osk_aim();
        self.fullscreen_view_changed();
        self.request_redraw();
        let (now, omega) = (Instant::now(), self.recognizer.config.spring_omega);
        // An empty cell on the cell view shows its home: between the two nothing moves.
        let (zoom, presence) = (
            self.desk().scene.camera.view_zoom(now),
            self.desk().scene.camera.presence(now),
        );
        let alike = empty
            && match self.desk().shell.view {
                View::Home => zoom > 0.99 && presence > 0.99,
                View::Cell => presence < 0.01,
                View::Overview => false,
            };
        if alike {
            let target = self.camera_target();
            self.desk_mut().scene.camera.snap(target);
        } else {
            let target = self.camera_target();
            self.desk_mut().scene.camera.aim(target, now, omega);
        }
    }

    /// With `overview.all_displays`, the overview opening, closing or changing stage on one
    /// display does the same on the others; on closing each goes back to what it showed before.
    fn overview_together(&mut self) {
        let shell = &self.desk().shell;
        let now = (shell.view == View::Overview).then_some(shell.whole);
        if shell.overview_was == now {
            return;
        }
        self.desk_mut().shell.overview_was = now;
        if now.is_none() {
            self.desk_mut().shell.overview_from = None;
        }
        if self.displays.overview_following || !self.settings.flag("overview.all_displays") {
            return;
        }
        self.displays.overview_following = true;
        let here = self.current_index();
        for i in (0..self.displays.list.len()).filter(|&i| Some(i) != here) {
            self.with_display_at(i, |s| s.overview_follow_stage(now));
        }
        self.displays.overview_following = false;
    }

    fn overview_follow_stage(&mut self, stage: Option<bool>) {
        let shell = &mut self.desk_mut().shell;
        let (view, was_whole) = (shell.view, shell.whole);
        match stage {
            Some(whole) => {
                if view != View::Overview {
                    shell.overview_from = Some(view);
                }
                if whole && self.whole_zoom().is_some() {
                    self.set_whole();
                } else if view != View::Overview || was_whole != whole {
                    self.set_view(View::Overview);
                }
            }
            None if view == View::Overview => {
                let back = shell.overview_from.take().unwrap_or(View::Cell);
                self.set_view(back);
                if back == View::Home {
                    self.empty_raise_at_once();
                }
            }
            None => {}
        }
    }

    /// Home shown over an empty cell gives way to the cell view once the cell at hand has windows:
    /// after going to another cell or grid, or windows coming to it.
    pub fn home_gives_way(&mut self) {
        if self.desk().shell.view == View::Home && !self.layout().active_is_empty() {
            self.desk_mut().shell.view = View::Cell;
        }
        self.shell_changed();
    }

    /// `action`: what the zone pulled from does; none for a click on the top bar, which is a tap
    /// where `top_zone` says. `progress` and `velocity` (progress/s): where the finger lifted and
    /// how fast it went.
    pub fn edge_outcome(
        &mut self,
        action: Option<EdgeAction>,
        outcome: EdgeOutcome,
        progress: f64,
        velocity: f64,
    ) {
        let pulled = self.desk().empty.raise.is_held();
        let raise_velocity =
            crate::gesture::carried(|p| Some(p.clamp(0.0, 1.0)), progress, velocity);
        if outcome != EdgeOutcome::Home && pulled && self.empty_shown() {
            self.empty_raise(false, raise_velocity);
        }
        let zone = self.gestures.top_zone.take();
        let outcome = if outcome == EdgeOutcome::Tap && zone.is_some() && self.gestures.top_unseen {
            EdgeOutcome::Cancel
        } else {
            outcome
        };
        let action = action.or(zone.map(|zone| match zone {
            TopZone::Left { .. } => EdgeAction::Zoom,
            TopZone::Center { .. } => EdgeAction::Notifications,
            TopZone::Right { .. } => EdgeAction::ControlCenter,
        }));
        match (outcome, zone, action) {
            (EdgeOutcome::Tap, Some(zone), _) => self.top_tap(zone, action),
            (_, _, Some(EdgeAction::Zoom)) => match outcome {
                EdgeOutcome::Overview => self.set_view(View::Overview),
                EdgeOutcome::Whole => self.set_whole(),
                _ => {}
            },
            (_, _, Some(EdgeAction::Notifications | EdgeAction::ControlCenter)) => {
                let Some(kind) = action.and_then(panel_of) else {
                    unreachable!()
                };
                let (now, omega) = (Instant::now(), self.recognizer.config.spring_omega);
                if self.desk().shell.panel.shown(kind) {
                    let height = self.extent(subline_gesture::Axis::Vertical);
                    let reveal_velocity = crate::gesture::carried(
                        |p| self.panel_reveal_at(kind, p * height),
                        progress,
                        velocity,
                    );
                    let decel = self.recognizer.config.projection_decel_s;
                    self.desk_mut()
                        .shell
                        .panel
                        .release(kind, reveal_velocity, now, decel, omega);
                } else {
                    self.desk_mut().shell.panel.settle(kind, false, now, omega);
                }
            }
            _ => match outcome {
                EdgeOutcome::Dock => self.desk_mut().shell.dock = true,
                EdgeOutcome::Home if self.empty_shown() => self.empty_raise(true, raise_velocity),
                EdgeOutcome::Home => {
                    self.desk_mut().shell.view = View::Home;
                    self.desk_mut().shell.dock = false;
                }
                EdgeOutcome::Overview => {
                    self.desk_mut().shell.view = View::Overview;
                    self.desk_mut().shell.whole = false;
                    self.desk_mut().shell.dock = true;
                }
                EdgeOutcome::Keyboard => self.osk_toggle_manual(true),
                EdgeOutcome::Cancel
                | EdgeOutcome::Tap
                | EdgeOutcome::Whole
                | EdgeOutcome::TopBar
                | EdgeOutcome::Notifications
                | EdgeOutcome::ControlCenter
                | EdgeOutcome::Action
                | EdgeOutcome::Drawer => {}
            },
        }
        tracing::debug!(?outcome, shell = ?self.desk().shell, "edge");
        self.shell_changed();
    }

    /// A zoom or a panel following the finger of the pull that brings it.
    pub fn top_edge_drag(&mut self, action: EdgeAction, progress: f64) {
        let Some(kind) = panel_of(action) else {
            if let Some(zoom) = self
                .left_pull_zoom(progress)
                .filter(|_| action == EdgeAction::Zoom)
            {
                self.desk_mut().scene.camera.drag(zoom, 1.0);
            }
            return;
        };
        let finger = progress * self.extent(subline_gesture::Axis::Vertical);
        if let Some(reveal) = self.panel_reveal_at(kind, finger) {
            self.desk_mut().shell.panel.drag(kind, reveal);
        }
    }

    /// The camera backs off with the finger from where it rested, never nearer: from the cell view
    /// to the overview, then on to the whole grid. None where it stays put.
    pub fn left_pull_zoom(&self, progress: f64) -> Option<f64> {
        let shell = &self.desk().shell;
        let rest = match shell.view {
            View::Cell if self.has_windows() => 1.0,
            View::Overview if !shell.whole => self.overview_zoom(),
            _ => return None,
        };
        let config = &self.recognizer.config;
        let depth = Ladder::zoom(config, self.whole_stage()).depth(progress * config.screen_mm.1);
        let overview = self.overview_rest();
        let zoom = match self.whole_zoom() {
            Some(whole) if depth > 1.0 => overview - (depth - 1.0) * (overview - whole),
            _ => 1.0 - depth.min(1.0) * (1.0 - overview),
        };
        Some(zoom.min(rest))
    }

    /// A tap on the top edge goes to what the top bar shows there. `pulled`: what the zone it
    /// landed in does, a panel of which the touch may have drawn out a little.
    fn top_tap(&mut self, zone: TopZone, pulled: Option<EdgeAction>) {
        let (now, omega) = (Instant::now(), self.recognizer.config.spring_omega);
        // The touch that began on the top bar closed the SSH menu: that is all it does.
        let closed_menu = std::mem::take(&mut self.gestures.top_closed_menu);
        let ssh = !closed_menu && matches!(zone, TopZone::Right { x } if self.top_bar_ssh_at(x));
        // Two marks as near as this share the finger: the login's is the more pressing.
        let language = !closed_menu
            && !ssh
            && matches!(zone, TopZone::Right { x } if self.top_bar_language_at(x));
        let kind = match zone {
            _ if closed_menu || ssh || language => None,
            TopZone::Left { .. } => None,
            TopZone::Center { .. } => Some(PanelKind::Notifications),
            TopZone::Right { .. } => Some(PanelKind::ControlCenter),
        };
        let panel = &self.desk().shell.panel;
        if let Some(drawn) = pulled
            .and_then(panel_of)
            .filter(|&drawn| Some(drawn) != kind && panel.shown(drawn) && !panel.is_open(drawn))
        {
            self.desk_mut().shell.panel.settle(drawn, false, now, omega);
        }
        if closed_menu {
            return;
        }
        match zone {
            TopZone::Left { x } => match self.top_bar_target_at(x) {
                Some(crate::top_bar::TopBarTarget::Home) if self.empty_shown() => {
                    self.empty_raise(true, 0.0)
                }
                Some(crate::top_bar::TopBarTarget::Home) => {
                    self.set_view(View::Home);
                    self.empty_raise_at_once();
                }
                Some(target) => self.top_bar_open(target),
                None => {}
            },
            TopZone::Center { x } => {
                let kind = PanelKind::Notifications;
                // The tap itself may have drawn the panel out a little.
                if !self.desk().shell.panel.is_open(kind) && self.top_bar_count_at(x) {
                    self.panel_open_notifications();
                    return;
                }
                if !self.desk().shell.panel.is_open(kind) && self.top_bar_tray_at(x) {
                    self.panel_open_dot();
                    return;
                }
                if !self.desk().shell.panel.is_open(kind) && self.top_bar_chip_at(x) {
                    self.desk_mut().shell.panel.settle(kind, true, now, omega);
                    return;
                }
                if self.desk().shell.panel.shown(kind) {
                    self.desk_mut().shell.panel.settle(kind, false, now, omega);
                }
                if let Some(tile) = self.top_bar_tile_at(x) {
                    self.layout_mut().focus_tile(&tile);
                    self.set_view(View::Cell);
                    self.relayout();
                }
            }
            TopZone::Right { .. } if ssh => {
                if let Some(display) = self.current_index() {
                    self.ssh_menu_toggle(display);
                }
            }
            TopZone::Right { .. } if language => self.languages_next(),
            TopZone::Right { .. } => {
                self.desk_mut()
                    .shell
                    .panel
                    .settle(PanelKind::ControlCenter, true, now, omega)
            }
        }
    }
}

/// The panel a pull brings down.
fn panel_of(action: EdgeAction) -> Option<PanelKind> {
    match action {
        EdgeAction::Notifications => Some(PanelKind::Notifications),
        EdgeAction::ControlCenter => Some(PanelKind::ControlCenter),
        EdgeAction::Zoom
        | EdgeAction::DockHome
        | EdgeAction::Keyboard
        | EdgeAction::Drawer
        | EdgeAction::Once => None,
    }
}
