//! A pen that comes from no device: IPC's `pen` builds a tablet tool's events, and they take the
//! way libinput's do (`tablet.rs`), so tests and measurements reach it where no tablet is.

use std::path::PathBuf;

use smithay::backend::input::{
    AbsolutePositionEvent, ButtonState, Device, DeviceCapability, Event, InputBackend, InputEvent,
    InputTime, ProximityState, TabletToolAxisEvent, TabletToolButtonEvent, TabletToolCapabilities,
    TabletToolDescriptor, TabletToolEvent, TabletToolProximityEvent, TabletToolTipEvent,
    TabletToolTipState, TabletToolType, UnusedEvent,
};
use subline_ipc::{PenInput, PenKind};

use crate::state::Subline;

pub struct Synthetic;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct PenTablet;

impl Device for PenTablet {
    fn id(&self) -> String {
        "subline-pen".into()
    }

    fn name(&self) -> String {
        "subline pen".into()
    }

    fn has_capability(&self, capability: DeviceCapability) -> bool {
        capability == DeviceCapability::TabletTool
    }

    fn usb_id(&self) -> Option<(u32, u32)> {
        None
    }

    fn syspath(&self) -> Option<PathBuf> {
        None
    }
}

pub struct PenEvent {
    input: PenInput,
    time: InputTime,
    /// Pressure and tilt differ from the event before.
    changed: (bool, bool),
}

impl Event<Synthetic> for PenEvent {
    fn time(&self) -> InputTime {
        self.time
    }

    fn device(&self) -> PenTablet {
        PenTablet
    }
}

impl AbsolutePositionEvent<Synthetic> for PenEvent {
    fn x(&self) -> f64 {
        self.input.at[0]
    }

    fn y(&self) -> f64 {
        self.input.at[1]
    }

    fn x_transformed(&self, width: i32) -> f64 {
        self.input.at[0] * width as f64
    }

    fn y_transformed(&self, height: i32) -> f64 {
        self.input.at[1] * height as f64
    }
}

impl TabletToolEvent<Synthetic> for PenEvent {
    fn tool(&self) -> TabletToolDescriptor {
        TabletToolDescriptor {
            tool_type: if self.input.eraser {
                TabletToolType::Eraser
            } else {
                TabletToolType::Pen
            },
            hardware_serial: 0,
            hardware_id_wacom: 0,
            capabilities: TabletToolCapabilities::PRESSURE | TabletToolCapabilities::TILT,
        }
    }

    fn delta_x(&self) -> f64 {
        0.0
    }

    fn delta_y(&self) -> f64 {
        0.0
    }

    fn distance(&self) -> f64 {
        0.0
    }

    fn distance_has_changed(&self) -> bool {
        false
    }

    fn pressure(&self) -> f64 {
        self.input.pressure
    }

    fn pressure_has_changed(&self) -> bool {
        self.changed.0
    }

    fn slider_position(&self) -> f64 {
        0.0
    }

    fn slider_has_changed(&self) -> bool {
        false
    }

    fn tilt_x(&self) -> f64 {
        self.input.tilt[0]
    }

    fn tilt_x_has_changed(&self) -> bool {
        self.changed.1
    }

    fn tilt_y(&self) -> f64 {
        self.input.tilt[1]
    }

    fn tilt_y_has_changed(&self) -> bool {
        self.changed.1
    }

    fn rotation(&self) -> f64 {
        0.0
    }

    fn rotation_has_changed(&self) -> bool {
        false
    }

    fn wheel_delta(&self) -> f64 {
        0.0
    }

    fn wheel_delta_discrete(&self) -> i32 {
        0
    }

    fn wheel_has_changed(&self) -> bool {
        false
    }
}

impl TabletToolAxisEvent<Synthetic> for PenEvent {}

impl TabletToolProximityEvent<Synthetic> for PenEvent {
    fn state(&self) -> ProximityState {
        if self.input.kind == PenKind::Out {
            ProximityState::Out
        } else {
            ProximityState::In
        }
    }
}

impl TabletToolTipEvent<Synthetic> for PenEvent {
    fn tip_state(&self) -> TabletToolTipState {
        if self.input.kind == PenKind::Up {
            TabletToolTipState::Up
        } else {
            TabletToolTipState::Down
        }
    }
}

impl TabletToolButtonEvent<Synthetic> for PenEvent {
    fn button(&self) -> u32 {
        match self.input.kind {
            PenKind::Button { code, .. } => code,
            _ => 0,
        }
    }

    fn seat_button_count(&self) -> u32 {
        1
    }

    fn button_state(&self) -> ButtonState {
        match self.input.kind {
            PenKind::Button { pressed: false, .. } => ButtonState::Released,
            _ => ButtonState::Pressed,
        }
    }
}

impl InputBackend for Synthetic {
    type Device = PenTablet;
    type KeyboardKeyEvent = UnusedEvent;
    type PointerAxisEvent = UnusedEvent;
    type PointerButtonEvent = UnusedEvent;
    type PointerMotionEvent = UnusedEvent;
    type PointerMotionAbsoluteEvent = UnusedEvent;
    type GestureSwipeBeginEvent = UnusedEvent;
    type GestureSwipeUpdateEvent = UnusedEvent;
    type GestureSwipeEndEvent = UnusedEvent;
    type GesturePinchBeginEvent = UnusedEvent;
    type GesturePinchUpdateEvent = UnusedEvent;
    type GesturePinchEndEvent = UnusedEvent;
    type GestureHoldBeginEvent = UnusedEvent;
    type GestureHoldEndEvent = UnusedEvent;
    type TouchDownEvent = UnusedEvent;
    type TouchUpEvent = UnusedEvent;
    type TouchMotionEvent = UnusedEvent;
    type TouchCancelEvent = UnusedEvent;
    type TouchFrameEvent = UnusedEvent;
    type TabletToolAxisEvent = PenEvent;
    type TabletToolProximityEvent = PenEvent;
    type TabletToolTipEvent = PenEvent;
    type TabletToolButtonEvent = PenEvent;
    type SwitchToggleEvent = UnusedEvent;
    type SpecialEvent = UnusedEvent;
}

/// The synthetic pen: whether its tablet is there, and what it last said.
#[derive(Default)]
pub struct SyntheticPen {
    present: bool,
    last: Option<(f64, [f64; 2])>,
}

impl Subline {
    /// The synthetic tablet comes or goes, as a device does.
    pub fn pen_tablet(&mut self, present: bool) {
        if std::mem::replace(&mut self.input.synthetic_pen.present, present) == present {
            return;
        }
        self.input.synthetic_pen.last = None;
        if present {
            self.tablet_added(&PenTablet);
        } else {
            self.tablet_removed(&PenTablet);
        }
    }

    pub fn pen_input(&mut self, input: PenInput) {
        self.pen_tablet(true);
        let time = InputTime::from_micros(
            input
                .time_us
                .unwrap_or_else(|| self.monotonic().as_micros() as u64),
        );
        let now = (input.pressure, input.tilt);
        let before = self.input.synthetic_pen.last.replace(now);
        let changed = (
            before.is_none_or(|b| b.0 != now.0),
            before.is_none_or(|b| b.1 != now.1),
        );
        let kind = input.kind;
        if kind == PenKind::Out {
            self.input.synthetic_pen.last = None;
        }
        let event = PenEvent {
            input,
            time,
            changed,
        };
        self.process_input_event::<Synthetic>(match kind {
            PenKind::In | PenKind::Out => InputEvent::TabletToolProximity { event },
            PenKind::Motion => InputEvent::TabletToolAxis { event },
            PenKind::Down | PenKind::Up => InputEvent::TabletToolTip { event },
            PenKind::Button { .. } => InputEvent::TabletToolButton { event },
        });
    }
}
