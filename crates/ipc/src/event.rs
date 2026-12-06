use serde::{Deserialize, Serialize};

use crate::{Place, Window};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Event {
    /// `place`: its grid's cell, or the edge zone of the drawer holding it; none for a dialog,
    /// a picture in picture, or a drawer of no zone.
    WindowOpened {
        window: Window,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        place: Option<Place>,
    },
    /// A window's title or place changed.
    WindowChanged {
        window: Window,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        place: Option<Place>,
    },
    /// The tile `id` waited for its window and stopped without one.
    LaunchEnded {
        id: u64,
        outcome: LaunchOutcome,
    },
    WindowClosed {
        id: u64,
    },
    /// `cell`: the focused display's current cell's number, from 1.
    FocusChanged {
        cell: usize,
        window: Option<u64>,
    },
    SwipeEnded {
        axis: SwipeAxis,
        committed: bool,
    },
    /// `zone`: where it began, as `top.left` or `right.bottom`.
    EdgeEnded {
        edge: EdgeKind,
        zone: String,
        outcome: EdgeOutcome,
    },
    /// A feedback sound or haptic pattern was due; `on` says whether the settings let it play.
    Feedback {
        kind: FeedbackKind,
        name: String,
        on: bool,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LaunchOutcome {
    /// No window came in its wait.
    TimedOut,
    /// Its command failed.
    Failed,
    /// It was closed.
    Closed,
    /// The app brought a window it had already forward instead.
    Raised,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum FeedbackKind {
    Sound,
    Haptic,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum EdgeKind {
    Top,
    Bottom,
    Left,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum EdgeOutcome {
    Cancel,
    Tap,
    Dock,
    Home,
    Overview,
    Whole,
    TopBar,
    Notifications,
    ControlCenter,
    Keyboard,
    /// The action the zone is bound to was done.
    Action,
    /// The drawer the zone is bound to came out with the pull.
    Drawer,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SwipeAxis {
    Horizontal,
    Vertical,
}
