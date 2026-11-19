use smithay::{
    backend::input::{
        AbsolutePositionEvent, ButtonState, Device, DeviceCapability, Event, InputBackend, InputEvent, InputTime, ProximityState, TabletToolButtonEvent, TabletToolEvent,
        TabletToolProximityEvent, TabletToolTipEvent, TabletToolTipState,
    },
    input::tablet::{
        TabletDescriptor, TabletSeatTrait,
        tool::{AxisFrame, ButtonEvent, DownEvent, MotionEvent, ProximityInEvent, ProximityOutEvent, TabletToolHandle, UpEvent},
    },
    reexports::{
        wayland_server::{Resource, protocol::wl_surface::WlSurface},
    },
    utils::{Logical, Point, SERIAL_COUNTER},
};

use super::pointer::{BTN_LEFT, BTN_RIGHT};
use crate::state::Subline;

const BTN_MIDDLE: u32 = 0x112;
const BTN_TOUCH: u32 = 0x14a;
const BTN_STYLUS: u32 = 0x14b;
const BTN_STYLUS2: u32 = 0x14c;

impl Subline {
    pub(super) fn tablet_added<D: Device>(&mut self, device: &D) {
        if device.has_capability(DeviceCapability::TabletTool) {
            self.seat.tablet_seat().add_wp_tablet(&self.display_handle, &TabletDescriptor::from(device));
        }
    }

    pub(super) fn tablet_removed<D: Device>(&mut self, device: &D) {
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
                        let axis = Some(self.axis_frame(&event));
                        tool.proximity_in(self, target.clone(), tablet, &ProximityInEvent { location: pos, axis, serial: SERIAL_COUNTER.next_serial(), time: event.time() });
                        self.pen_cursor(target.is_some(), pos, event.time());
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
                let axis = self.axis_frame(&event);
                self.pen_moved(&tool, pos, axis, event.time());
                tool.frame(self, event.time());
            }
            InputEvent::TabletToolTip { event } => {
                let Some(tool) = self.seat.tablet_seat().get_tool(&event.tool()) else { return };
                let time = event.time();
                match event.tip_state() {
                    // libinput carries the frame's position and pressure in the tip event itself.
                    TabletToolTipState::Down => {
                        self.rotation.pen_down = true;
                        let Some(pos) = self.pen_position(&event) else { return };
                        let axis = self.axis_frame(&event);
                        if self.pen_moved(&tool, pos, axis, time) {
                            self.compose_flush();
                            if let Some(output) = self.output_at(pos) {
                                self.focus_output(&output);
                            }
                            self.focus_at(pos);
                            tool.down(self, &DownEvent { serial: SERIAL_COUNTER.next_serial(), time });
                        } else {
                            self.pen_press(BTN_TOUCH, BTN_LEFT, time);
                        }
                    }
                    TabletToolTipState::Up => {
                        self.rotation.pen_down = false;
                        if !self.pen_release(BTN_TOUCH, time) {
                            tool.up(self, &UpEvent { serial: SERIAL_COUNTER.next_serial(), time });
                        }
                    }
                }
                tool.frame(self, time);
            }
            // A button goes where the pen is: to the app that takes it as the pen's own, or as
            // the mouse button the settings give it; a release follows its press.
            InputEvent::TabletToolButton { event } => {
                let Some(tool) = self.seat.tablet_seat().get_tool(&event.tool()) else { return };
                let (button, time) = (event.button(), event.time());
                let mouse = match button {
                    BTN_STYLUS => Some(self.settings.choice("pen.button")),
                    BTN_STYLUS2 => Some(self.settings.choice("pen.button2")),
                    _ => None,
                };
                match event.button_state() {
                    ButtonState::Pressed if mouse == Some("none") => return,
                    ButtonState::Released if self.pen_release(button, time) => return,
                    ButtonState::Pressed if self.pen_held.is_empty() && (tool.is_grabbed() || tool.current_location().is_some_and(|pos| self.pen_target(pos, &tool).is_some())) => {}
                    ButtonState::Pressed => {
                        match mouse {
                            Some("middle") => self.pen_press(button, BTN_MIDDLE, time),
                            Some(_) => self.pen_press(button, BTN_RIGHT, time),
                            None => {}
                        }
                        return;
                    }
                    ButtonState::Released => {}
                }
                tool.button(self, &ButtonEvent { serial: SERIAL_COUNTER.next_serial(), button, state: event.button_state(), time });
                tool.frame(self, time);
            }
            _ => {}
        }
    }

    /// Where the pen points, on the built-in display (a pen tablet maps there too) and turned
    /// with it as the touchscreen is.
    fn pen_position<I: InputBackend, E: AbsolutePositionEvent<I>>(&self, event: &E) -> Option<Point<f64, Logical>> {
        let i = self.touch_display_on(false)?;
        let (mut x, mut y) = (event.x_transformed(1), event.y_transformed(1));
        if crate::rotation::turns(i) {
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

    /// Moves the pen; true when it is over (or pressed on) an app that takes it.
    fn pen_moved(&mut self, tool: &TabletToolHandle<Self>, pos: Point<f64, Logical>, axis: AxisFrame, time: InputTime) -> bool {
        let target = if self.pen_held.is_empty() { self.pen_target(pos, tool) } else { None };
        tool.axis(self, axis);
        tool.motion(self, target.clone(), &MotionEvent { location: pos, serial: SERIAL_COUNTER.next_serial(), time });
        let tablet = target.is_some() || tool.is_grabbed();
        if self.perf.on
            && let Some(client) = tool.grab_start_data().and_then(|d| d.focus).or(target).and_then(|(surface, _)| surface.client())
        {
            self.perf.input.sample(client.id(), std::time::Duration::from_micros(time.micros()), self.monotonic());
        }
        self.pen_cursor(tablet, pos, time);
        tablet
    }

    /// Over an app that takes the pen the cursor hides (`pen.hide_cursor`); elsewhere, or when
    /// it shows, the pointer follows the pen.
    fn pen_cursor(&mut self, tablet: bool, pos: Point<f64, Logical>, time: InputTime) {
        if tablet && self.settings.flag("pen.hide_cursor") {
            self.cursor.visible = false;
        } else {
            self.pointer_moved(pos, time);
        }
    }

    fn pen_press(&mut self, pen: u32, mouse: u32, time: InputTime) {
        self.pen_held.push((pen, mouse));
        self.pointer_button(mouse, ButtonState::Pressed, time);
    }

    /// Lets go of the mouse button pen button `pen` holds; false when it holds none.
    fn pen_release(&mut self, pen: u32, time: InputTime) -> bool {
        let Some(i) = self.pen_held.iter().position(|&(p, _)| p == pen) else { return false };
        let (_, mouse) = self.pen_held.remove(i);
        self.pointer_button(mouse, ButtonState::Released, time);
        true
    }

    fn pen_lift(&mut self, time: InputTime) {
        for (_, mouse) in std::mem::take(&mut self.pen_held) {
            self.pointer_button(mouse, ButtonState::Released, time);
        }
    }

    fn axis_frame<I: InputBackend, E: TabletToolEvent<I>>(&self, event: &E) -> AxisFrame {
        let feel = self.settings.number("pen.pressure");
        AxisFrame {
            pressure: event.pressure_has_changed().then(|| pressure_felt(event.pressure(), feel)),
            distance: event.distance_has_changed().then(|| event.distance()),
            tilt: event.tilt_has_changed().then(|| event.tilt()),
            rotation: event.rotation_has_changed().then(|| event.rotation()),
            slider: event.slider_has_changed().then(|| event.slider_position()),
            wheel: event.wheel_has_changed().then(|| (event.wheel_delta(), event.wheel_delta_discrete())),
        }
    }
}

/// `pen.pressure`, from -1 (soft) to 1 (firm), raises the pressure to 3^feel: a quarter press
/// reads 0.63 soft, 0.016 firm. No press and a full press stay as they are.
fn pressure_felt(pressure: f64, feel: f64) -> f64 {
    pressure.clamp(0.0, 1.0).powf(3f64.powf(feel.clamp(-1.0, 1.0)))
}

#[cfg(test)]
mod tests {
    use super::pressure_felt;

    #[test]
    fn pressure_feel_bends_the_curve_between_its_ends() {
        assert_eq!(pressure_felt(0.25, 0.0), 0.25);
        assert!(pressure_felt(0.25, -1.0) > 0.6 && pressure_felt(0.25, 1.0) < 0.02);
        for feel in [-1.0, 0.0, 1.0] {
            assert_eq!((pressure_felt(0.0, feel), pressure_felt(1.0, feel)), (0.0, 1.0));
        }
    }
}
