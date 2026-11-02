use smithay::{
    backend::input::{
        AbsolutePositionEvent, ButtonState, Event, InputBackend, InputEvent, InputTime, ProximityState, TabletToolButtonEvent, TabletToolEvent,
        TabletToolProximityEvent, TabletToolTipEvent, TabletToolTipState,
    },
    input::tablet::{
        TabletDescriptor, TabletSeatTrait,
        tool::{AxisFrame, ButtonEvent, DownEvent, MotionEvent, ProximityInEvent, ProximityOutEvent, TabletToolHandle, UpEvent},
    },
    reexports::{
        input::{Device as LibinputDevice, DeviceCapability},
        wayland_server::{Resource, protocol::wl_surface::WlSurface},
    },
    utils::{Logical, Point, SERIAL_COUNTER},
};

use super::pointer::BTN_LEFT;
use crate::state::Subline;

impl Subline {
    pub(super) fn tablet_added(&mut self, device: &LibinputDevice) {
        if device.has_capability(DeviceCapability::TabletTool) {
            self.seat.tablet_seat().add_wp_tablet(&self.display_handle, &TabletDescriptor::from(device));
        }
    }

    pub(super) fn tablet_removed(&mut self, device: &LibinputDevice) {
        if device.has_capability(DeviceCapability::TabletTool) {
            let tablets = self.seat.tablet_seat();
            tablets.remove_tablet(&TabletDescriptor::from(device));
            if tablets.count_tablets() == 0 {
                tablets.clear_tools();
            }
        }
    }

    /// A pen goes to an app that takes tablet-v2 under it, with pressure and tilt; anywhere else
    /// (the shell, an app without it) it is the pointer and its tip the left button.
    pub(super) fn tablet_tool<I: InputBackend>(&mut self, event: InputEvent<I>) {
        match event {
            InputEvent::TabletToolProximity { event } => {
                let Some(pos) = self.pen_position(&event) else { return };
                let tablets = self.seat.tablet_seat();
                let Some(tablet) = tablets.get_tablet(&TabletDescriptor::from(&event.device())) else { return };
                let tool = match tablets.get_tool(&event.tool()) {
                    Some(tool) => tool,
                    None => {
                        let dh = self.display_handle.clone();
                        tablets.add_wp_tool(self, &dh, &event.tool())
                    }
                };
                match event.state() {
                    ProximityState::In => {
                        let target = self.pen_target(pos, &tool);
                        let axis = Some(axis_frame(&event));
                        tool.proximity_in(self, target.clone(), tablet, &ProximityInEvent { location: pos, axis, serial: SERIAL_COUNTER.next_serial(), time: event.time() });
                        if target.is_some() {
                            self.cursor.visible = false;
                        } else {
                            self.pointer_moved(pos, event.time());
                        }
                    }
                    ProximityState::Out => {
                        tool.proximity_out(self, &ProximityOutEvent { serial: SERIAL_COUNTER.next_serial(), time: event.time() });
                        self.pen_lift(event.time());
                    }
                }
                tool.frame(self, event.time());
            }
            InputEvent::TabletToolAxis { event } => {
                let Some(pos) = self.pen_position(&event) else { return };
                let Some(tool) = self.seat.tablet_seat().get_tool(&event.tool()) else { return };
                self.pen_moved(&tool, pos, axis_frame(&event), event.time());
                tool.frame(self, event.time());
            }
            InputEvent::TabletToolTip { event } => {
                let Some(tool) = self.seat.tablet_seat().get_tool(&event.tool()) else { return };
                let time = event.time();
                match event.tip_state() {
                    // libinput carries the frame's position and pressure in the tip event itself.
                    TabletToolTipState::Down => {
                        let Some(pos) = self.pen_position(&event) else { return };
                        if self.pen_moved(&tool, pos, axis_frame(&event), time) {
                            self.compose_flush();
                            if let Some(output) = self.output_at(pos) {
                                self.focus_output(&output);
                            }
                            self.focus_at(pos);
                            tool.down(self, &DownEvent { serial: SERIAL_COUNTER.next_serial(), time });
                        } else {
                            self.pen_mouse = true;
                            self.pointer_button(BTN_LEFT, ButtonState::Pressed, time);
                        }
                    }
                    TabletToolTipState::Up if self.pen_mouse => self.pen_lift(time),
                    TabletToolTipState::Up => tool.up(self, &UpEvent { serial: SERIAL_COUNTER.next_serial(), time }),
                }
                tool.frame(self, time);
            }
            InputEvent::TabletToolButton { event } => {
                let Some(tool) = self.seat.tablet_seat().get_tool(&event.tool()) else { return };
                tool.button(self, &ButtonEvent { serial: SERIAL_COUNTER.next_serial(), button: event.button(), state: event.button_state(), time: event.time() });
                tool.frame(self, event.time());
            }
            _ => {}
        }
    }

    /// Where the pen points, on the built-in display (a pen tablet maps there too) and turned
    /// with it as the touchscreen is.
    fn pen_position<I: InputBackend, E: AbsolutePositionEvent<I>>(&self, event: &E) -> Option<Point<f64, Logical>> {
        let i = self.touch_display_on(false)?;
        let (mut x, mut y) = (event.x_transformed(1), event.y_transformed(1));
        if i == 0 {
            (x, y) = self.rotation.current.to_screen(x, y);
        }
        let geo = self.space.output_geometry(&self.displays.list[i].output)?;
        Some(geo.loc.to_f64() + Point::from((x * geo.size.w as f64, y * geo.size.h as f64)))
    }

    /// The surface under the pen, if its client bound the tool and the shell does not take a
    /// press there.
    fn pen_target(&self, pos: Point<f64, Logical>, tool: &TabletToolHandle<Self>) -> Option<(WlSurface, Point<f64, Logical>)> {
        if self.press_on_shell(pos) {
            return None;
        }
        self.pointer_under(pos).filter(|(surface, _)| surface.client().is_some_and(|c| tool.client_tools(&c).next().is_some()))
    }

    /// Moves the pen; true when it is over (or pressed on) an app that takes it. There the
    /// pointer stays and its cursor hides; elsewhere the pointer follows the pen.
    fn pen_moved(&mut self, tool: &TabletToolHandle<Self>, pos: Point<f64, Logical>, axis: AxisFrame, time: InputTime) -> bool {
        let target = if self.pen_mouse { None } else { self.pen_target(pos, tool) };
        tool.axis(self, axis);
        tool.motion(self, target.clone(), &MotionEvent { location: pos, serial: SERIAL_COUNTER.next_serial(), time });
        let tablet = target.is_some() || tool.is_grabbed();
        if tablet {
            self.cursor.visible = false;
        } else {
            self.pointer_moved(pos, time);
        }
        tablet
    }

    fn pen_lift(&mut self, time: InputTime) {
        if std::mem::take(&mut self.pen_mouse) {
            self.pointer_button(BTN_LEFT, ButtonState::Released, time);
        }
    }
}

fn axis_frame<I: InputBackend, E: TabletToolEvent<I>>(event: &E) -> AxisFrame {
    AxisFrame {
        pressure: event.pressure_has_changed().then(|| event.pressure()),
        distance: event.distance_has_changed().then(|| event.distance()),
        tilt: event.tilt_has_changed().then(|| event.tilt()),
        rotation: event.rotation_has_changed().then(|| event.rotation()),
        slider: event.slider_has_changed().then(|| event.slider_position()),
        wheel: event.wheel_has_changed().then(|| (event.wheel_delta(), event.wheel_delta_discrete())),
    }
}
