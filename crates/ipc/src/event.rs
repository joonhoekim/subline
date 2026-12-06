use serde::{Deserialize, Serialize};

use crate::Window;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Event {
    WindowOpened {
        window: Window,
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
