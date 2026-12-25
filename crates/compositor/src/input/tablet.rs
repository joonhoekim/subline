use smithay::{
    backend::input::{
        AbsolutePositionEvent, ButtonState, Device, DeviceCapability, Event, InputBackend,
        InputEvent, InputTime, ProximityState, TabletToolButtonEvent, TabletToolDescriptor,
        TabletToolEvent, TabletToolProximityEvent, TabletToolTipEvent, TabletToolTipState,
    },
    input::pointer::CursorImageStatus,
    input::tablet::{
        Tablet, TabletDescriptor, TabletSeatTrait,
        tool::{
            AxisFrame, ButtonEvent, DownEvent, MotionEvent, ProximityInEvent, ProximityOutEvent,
            TabletToolHandle, UpEvent,
        },
    },
    reexports::{
        calloop::timer::{TimeoutAction, Timer},
        wayland_server::{Resource, backend::ClientId, protocol::wl_surface::WlSurface},
    },
    utils::{Logical, Point, SERIAL_COUNTER},
};

use super::pointer::{BTN_LEFT, BTN_RIGHT};
use crate::state::Subline;

/// What the pen keeps between its events.
#[derive(Default)]
pub struct Pen {
    /// The mouse buttons its tip and buttons hold: (the pen's, the mouse's).
    held: Vec<(u32, u32)>,
    /// Its last event changed something the shell draws.
    pub(super) redraw: bool,
    /// The pointer's cursor shows because the pen moved the pointer.
    pub(super) shows_cursor: bool,
    /// The tools seen, each with the tablet it was last near: they go with it.
    tools: Vec<(TabletDescriptor, TabletToolDescriptor)>,
    range: Range,
    /// The tool over an app that takes it: which, whose app, where.
    over: Option<(TabletToolDescriptor, ClientId, Point<f64, Logical>)>,
    /// The cursor an app gave a tool, kept while the tool stays over that app.
    images: Vec<(TabletToolDescriptor, CursorImageStatus)>,
    /// Tablets that went, with their tools, until the clients are told so.
    going: std::collections::VecDeque<(Tablet, Vec<TabletToolDescriptor>)>,
}

/// Whether a tool is in range, and its tip on the glass.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub enum Range {
    /// None has come yet.
    #[default]
    Never,
    In {
        tip: bool,
    },
    /// The last one left then.
    Left(std::time::Instant),
}

/// A tablet that went is taken from the clients this long after its tools left it. A toolkit
/// that hears of both at once drops the tools' last events (GTK queues them, and by the time it
/// reads the queue their device has no seat).
const GONE_AFTER: std::time::Duration = std::time::Duration::from_millis(250);

/// `display.vrr_pen` keeps the refresh variable this long after the pen left range: a pen lifted
/// between strokes comes back sooner, and the panel is not switched each time.
const VRR_LINGERS: std::time::Duration = std::time::Duration::from_secs(2);

/// Whether a display's refresh varies: always (`display.vrr`), or with `display.vrr_pen` on the
/// pen's display while the pen is in range and `VRR_LINGERS` after.
pub fn vrr_wanted(
    always: bool,
    with_pen: bool,
    pens: bool,
    range: Range,
    now: std::time::Instant,
) -> bool {
    let near = match range {
        Range::Never => false,
        Range::In { .. } => true,
        Range::Left(at) => now.saturating_duration_since(at) < VRR_LINGERS,
    };
    always || (with_pen && pens && near)
}

const BTN_MIDDLE: u32 = 0x112;
const BTN_TOUCH: u32 = 0x14a;
const BTN_STYLUS: u32 = 0x14b;
const BTN_STYLUS2: u32 = 0x14c;

impl Subline {
    pub(super) fn tablet_added<D: Device>(&mut self, device: &D) {
        if device.has_capability(DeviceCapability::TabletTool) {
            self.seat
                .tablet_seat()
                .add_wp_tablet(&self.display_handle, &TabletDescriptor::from(device));
        }
    }

    /// A tablet goes, as when the input daemon that made it starts over: its tools leave it
    /// (out of range, whatever they held let go) and, a moment later, are taken away before it
    /// is, so a client keeps nothing of them. The one that comes back is a new tablet; a tool
    /// seen on it by then stays.
    pub(super) fn tablet_removed<D: Device>(&mut self, device: &D) {
        if !device.has_capability(DeviceCapability::TabletTool) {
            return;
        }
        let gone = TabletDescriptor::from(device);
        let tablets = self.seat.tablet_seat();
        let Some(tablet) = tablets.get_tablet(&gone) else {
            return;
        };
        let time = InputTime::from_micros(self.input_now());
        let (its, others): (Vec<_>, Vec<_>) = std::mem::take(&mut self.input.pen.tools)
            .into_iter()
            .partition(|(t, _)| *t == gone);
        self.input.pen.tools = others;
        let its: Vec<TabletToolDescriptor> = its.into_iter().map(|(_, tool)| tool).collect();
        for tool in its
            .iter()
            .filter_map(|described| tablets.get_tool(described))
        {
            if tool.current_tablet().as_ref() == Some(&tablet) {
                tool.proximity_out(
                    self,
                    &ProximityOutEvent {
                        serial: SERIAL_COUNTER.next_serial(),
                        time,
                    },
                );
                tool.frame(self, time);
                self.pen_near(false);
                self.pen_lift(time);
            }
        }
        self.input.pen.going.push_back((tablet, its));
        self.frames.input_heard();
        let _ = self
            .loop_handle
            .insert_source(Timer::from_duration(GONE_AFTER), |_, _, state| {
                state.sub.tablet_gone();
                TimeoutAction::Drop
            });
    }

    /// The clients hear that the tablet longest gone is, its tools first.
    fn tablet_gone(&mut self) {
        let Some((tablet, tools)) = self.input.pen.going.pop_front() else {
            return;
        };
        let tablets = self.seat.tablet_seat();
        for described in tools {
            if !self.input.pen.tools.iter().any(|(_, t)| *t == described) {
                tablets.remove_tool(&described);
            }
        }
        if tablets.get_tablet(tablet.descriptor()).as_ref() == Some(&tablet) {
            tablets.remove_tablet(tablet.descriptor());
        }
        drop(tablet);
        self.flush_clients();
    }

    /// A pen goes to an app that takes tablet-v2 under it, with pressure and tilt; anywhere else
    /// (the shell, an app without it) it is the pointer and its tip the left button.
    pub(super) fn tablet_tool<I: InputBackend>(&mut self, event: InputEvent<I>) {
        match event {
            InputEvent::TabletToolProximity { event } => {
                let Some(pos) = self.pen_position(&event) else {
                    return;
                };
                let tablets = self.seat.tablet_seat();
                let Some(tablet) = tablets.get_tablet(&TabletDescriptor::from(&event.device()))
                else {
                    return;
                };
                let tool = match tablets.get_tool(&event.tool()) {
                    Some(tool) => tool,
                    None => {
                        let dh = self.display_handle.clone();
                        tablets.add_wp_tool(self, &dh, &event.tool())
                    }
                };
                self.input.pen.redraw = true;
                self.pen_near(event.state() == ProximityState::In);
                match event.state() {
                    ProximityState::In => {
                        let seen = (tablet.descriptor().clone(), event.tool());
                        self.input.pen.tools.retain(|(_, t)| *t != seen.1);
                        self.input.pen.tools.push(seen);
                        let target = self.pen_target(pos, &tool);
                        let app = target.as_ref().and_then(|(surface, _)| surface.client());
                        self.pen_over(tool.descriptor(), app.map(|client| (client.id(), pos)));
                        let axis = Some(self.axis_frame(&event));
                        tool.proximity_in(
                            self,
                            target.clone(),
                            tablet,
                            &ProximityInEvent {
                                location: pos,
                                axis,
                                serial: SERIAL_COUNTER.next_serial(),
                                time: event.time(),
                            },
                        );
                        self.pen_cursor(target.is_some(), pos, event.time());
                    }
                    ProximityState::Out => {
                        tool.proximity_out(
                            self,
                            &ProximityOutEvent {
                                serial: SERIAL_COUNTER.next_serial(),
                                time: event.time(),
                            },
                        );
                        self.pen_lift(event.time());
                    }
                }
                tool.frame(self, event.time());
            }
            InputEvent::TabletToolAxis { event } => {
                let Some(pos) = self.pen_position(&event) else {
                    return;
                };
                let Some(tool) = self.seat.tablet_seat().get_tool(&event.tool()) else {
                    return;
                };
                let axis = self.axis_frame(&event);
                self.pen_moved(&tool, pos, axis, event.time(), false);
                tool.frame(self, event.time());
            }
            InputEvent::TabletToolTip { event } => {
                let Some(tool) = self.seat.tablet_seat().get_tool(&event.tool()) else {
                    return;
                };
                let time = event.time();
                let Range::In { tip } = &mut self.input.pen.range else {
                    return;
                };
                *tip = event.tip_state() == TabletToolTipState::Down;
                self.input.pen.redraw = true;
                match event.tip_state() {
                    // libinput carries the frame's position and pressure in the tip event itself.
                    TabletToolTipState::Down => {
                        let Some(pos) = self.pen_position(&event) else {
                            return;
                        };
                        let axis = self.axis_frame(&event);
                        if self.pen_moved(&tool, pos, axis, time, false) {
                            self.compose_flush();
                            if let Some(output) = self.output_at(pos) {
                                self.focus_output(&output);
                            }
                            self.focus_at(pos);
                            self.field_untold();
                            tool.down(
                                self,
                                &DownEvent {
                                    serial: SERIAL_COUNTER.next_serial(),
                                    time,
                                },
                            );
                        } else {
                            self.pen_press(BTN_TOUCH, BTN_LEFT, time);
                        }
                    }
                    // Lifted, the tool is over whatever is under it by now.
                    TabletToolTipState::Up => {
                        if let Some(pos) = self.pen_position(&event) {
                            let axis = self.axis_frame(&event);
                            self.pen_moved(&tool, pos, axis, time, true);
                        }
                        if !self.pen_release(BTN_TOUCH, time) {
                            tool.up(
                                self,
                                &UpEvent {
                                    serial: SERIAL_COUNTER.next_serial(),
                                    time,
                                },
                            );
                        }
                    }
                }
                tool.frame(self, time);
            }
            // A button goes where the pen is: to the app that takes it as the pen's own, or as
            // the mouse button the settings give it; a release follows its press.
            InputEvent::TabletToolButton { event } => {
                let Some(tool) = self.seat.tablet_seat().get_tool(&event.tool()) else {
                    return;
                };
                let (button, time) = (event.button(), event.time());
                self.input.pen.redraw = true;
                let mouse = match button {
                    BTN_STYLUS => Some(self.settings.choice("pen.button")),
                    BTN_STYLUS2 => Some(self.settings.choice("pen.button2")),
                    _ => None,
                };
                match event.button_state() {
                    ButtonState::Pressed if mouse == Some("none") => return,
                    ButtonState::Released if self.pen_release(button, time) => return,
                    ButtonState::Pressed
                        if self.input.pen.held.is_empty()
                            && (tool.is_grabbed()
                                || tool
                                    .current_location()
                                    .is_some_and(|pos| self.pen_target(pos, &tool).is_some())) => {}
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
                tool.button(
                    self,
                    &ButtonEvent {
                        serial: SERIAL_COUNTER.next_serial(),
                        button,
                        state: event.button_state(),
                        time,
                    },
                );
                tool.frame(self, time);
            }
            _ => {}
        }
    }

    /// Where the pen points, on the built-in display (a pen tablet maps there too) and turned
    /// with it as the touchscreen is.
    fn pen_position<I: InputBackend, E: AbsolutePositionEvent<I>>(
        &self,
        event: &E,
    ) -> Option<Point<f64, Logical>> {
        let i = self.touch_display_on(false)?;
        let (mut x, mut y) = (event.x_transformed(1), event.y_transformed(1));
        if self.turns(i) {
            (x, y) = self.rotation.current.to_screen(x, y);
        }
        let geo = self.space.output_geometry(&self.displays.list[i].output)?;
        Some(crate::geom::across(geo, x, y))
    }

    /// The surface under the pen, if its client bound the tool and the shell does not take a
    /// press there.
    fn pen_target(
        &mut self,
        pos: Point<f64, Logical>,
        tool: &TabletToolHandle<Self>,
    ) -> Option<(WlSurface, Point<f64, Logical>)> {
        if self.press_on_shell(pos) {
            return None;
        }
        self.pointer_under(pos).filter(|(surface, _)| {
            surface
                .client()
                .is_some_and(|c| tool.client_tools(&c).next().is_some())
        })
    }

    /// Moves the pen; true when it is over (or pressed on) an app that takes it. Pressed on an
    /// app it stays that app's until lifted (`lifting`): nothing is looked up under it.
    fn pen_moved(
        &mut self,
        tool: &TabletToolHandle<Self>,
        pos: Point<f64, Logical>,
        axis: AxisFrame,
        time: InputTime,
        lifting: bool,
    ) -> bool {
        let pressed_on = tool
            .grab_start_data()
            .and_then(|d| d.focus)
            .filter(|_| !lifting);
        let target = match pressed_on {
            Some(target) => Some(target),
            None if self.input.pen.held.is_empty() => self.pen_target(pos, tool),
            None => None,
        };
        tool.axis(self, axis);
        tool.motion(
            self,
            target.clone(),
            &MotionEvent {
                location: pos,
                serial: SERIAL_COUNTER.next_serial(),
                time,
            },
        );
        let tablet = target.is_some() || tool.is_grabbed();
        let app = tool
            .grab_start_data()
            .and_then(|d| d.focus)
            .or(target.clone())
            .and_then(|(surface, _)| surface.client());
        self.pen_over(
            tool.descriptor(),
            app.filter(|_| tablet).map(|client| (client.id(), pos)),
        );
        if self.perf.on
            && let Some(client) = tool
                .grab_start_data()
                .and_then(|d| d.focus)
                .or(target.clone())
                .and_then(|(surface, _)| surface.client())
        {
            self.perf.input.sample(
                client.id(),
                std::time::Duration::from_micros(time.micros()),
                self.monotonic(),
            );
        }
        self.pen_cursor(tablet, pos, time);
        tablet
    }

    /// Over an app that takes the pen the pointer's cursor hides and the tool's own shows, if any
    /// does (`pen_cursor_shown`); elsewhere the pointer follows the pen.
    fn pen_cursor(&mut self, tablet: bool, pos: Point<f64, Logical>, time: InputTime) {
        if tablet {
            self.input.pen.redraw |= std::mem::replace(&mut self.cursor.visible, false)
                || self.pen_cursor_shown().is_some();
        } else {
            self.pointer_moved(pos, time);
            self.input.pen.shows_cursor = true;
            self.input.pen.redraw = true;
        }
    }

    fn pen_press(&mut self, pen: u32, mouse: u32, time: InputTime) {
        self.input.pen.held.push((pen, mouse));
        self.pointer_button(mouse, ButtonState::Pressed, time);
    }

    /// Lets go of the mouse button pen button `pen` holds; false when it holds none.
    fn pen_release(&mut self, pen: u32, time: InputTime) -> bool {
        let Some(i) = self.input.pen.held.iter().position(|&(p, _)| p == pen) else {
            return false;
        };
        let (_, mouse) = self.input.pen.held.remove(i);
        self.pointer_button(mouse, ButtonState::Released, time);
        true
    }

    /// The pen went out of range: what it held is let go, and the cursor it made show hides
    /// until a mouse moves.
    fn pen_lift(&mut self, time: InputTime) {
        for (_, mouse) in std::mem::take(&mut self.input.pen.held) {
            self.pointer_button(mouse, ButtonState::Released, time);
        }
        if std::mem::take(&mut self.input.pen.shows_cursor) {
            self.cursor.visible = false;
        }
        self.input.pen.over = None;
        self.input.pen.images.clear();
        self.input.pen.redraw = true;
    }

    /// The pen came into range or left it. With `display.vrr_pen` its display draws again when
    /// the refresh is to go back to fixed, as nothing else may ask it to.
    fn pen_near(&mut self, near: bool) {
        self.input.pen.range = if near {
            Range::In { tip: false }
        } else {
            Range::Left(std::time::Instant::now())
        };
        if !near && self.settings.flag("display.vrr_pen") {
            let _ = self.loop_handle.insert_source(
                Timer::from_duration(VRR_LINGERS + std::time::Duration::from_millis(20)),
                |_, _, state| {
                    if let Some(output) = state
                        .sub
                        .touch_display_on(false)
                        .map(|i| state.sub.displays.list[i].output.clone())
                    {
                        state.sub.queue_redraw(&output);
                    }
                    TimeoutAction::Drop
                },
            );
        }
    }

    pub fn pen_on_glass(&self) -> bool {
        self.input.pen.range == Range::In { tip: true }
    }

    /// Whether `output`'s refresh is to vary now.
    pub fn vrr_now(&self, output: &smithay::output::Output) -> bool {
        let pens = self
            .touch_display_on(false)
            .is_some_and(|i| &self.displays.list[i].output == output);
        vrr_wanted(
            self.settings.flag("display.vrr"),
            self.settings.flag("display.vrr_pen"),
            pens,
            self.input.pen.range,
            std::time::Instant::now(),
        )
    }

    /// `tool` is over `app` at a point, or over none that takes it. The cursor an app gave it
    /// goes when it leaves that app: the next one says its own.
    fn pen_over(
        &mut self,
        tool: &TabletToolDescriptor,
        app: Option<(ClientId, Point<f64, Logical>)>,
    ) {
        let was = self
            .input
            .pen
            .over
            .take()
            .filter(|(t, ..)| t == tool)
            .map(|(_, client, _)| client);
        if was != app.as_ref().map(|(client, _)| client.clone()) {
            self.input.pen.images.retain(|(t, _)| t != tool);
            self.input.pen.redraw = true;
        }
        self.input.pen.over = app.map(|(client, at)| (tool.clone(), client, at));
    }

    /// An app asked for `tool`'s cursor to be `image` (Smithay lets only the app under the tool).
    pub fn pen_tool_image(&mut self, tool: &TabletToolDescriptor, image: CursorImageStatus) {
        if !self
            .input
            .pen
            .over
            .as_ref()
            .is_some_and(|(t, ..)| t == tool)
        {
            return;
        }
        self.input.pen.images.retain(|(t, _)| t != tool);
        self.input.pen.images.push((tool.clone(), image));
        self.request_redraw();
    }

    /// The tool's cursor and where it is drawn: over an app that takes the pen, unless
    /// `pen.hide_cursor` (then none shows); the app's for that tool, or the arrow if it gave none.
    pub fn pen_cursor_shown(&self) -> Option<(Point<f64, Logical>, CursorImageStatus)> {
        let (tool, _, at) = self.input.pen.over.as_ref()?;
        if self.settings.flag("pen.hide_cursor") {
            return None;
        }
        let image = self
            .input
            .pen
            .images
            .iter()
            .find(|(t, _)| t == tool)
            .map_or_else(CursorImageStatus::default_named, |(_, image)| image.clone());
        Some((*at, image))
    }

    /// The tablet's tilt (degrees along its x and y) as the screen has it: the pen maps to the
    /// built-in display, which may be turned.
    fn pen_turn(&self) -> crate::rotation::Rotation {
        self.touch_display_on(false)
            .filter(|&i| self.turns(i))
            .map_or(crate::rotation::Rotation::Normal, |_| self.rotation.current)
    }

    fn axis_frame<I: InputBackend, E: TabletToolEvent<I>>(&self, event: &E) -> AxisFrame {
        let feel = self.settings.number("pen.pressure");
        AxisFrame {
            pressure: event
                .pressure_has_changed()
                .then(|| pressure_felt(event.pressure(), feel)),
            distance: event.distance_has_changed().then(|| event.distance()),
            tilt: event
                .tilt_has_changed()
                .then(|| tilt_turned(self.pen_turn(), event.tilt())),
            rotation: event
                .rotation_has_changed()
                .then(|| (event.rotation() + self.pen_turn().degrees() as f64).rem_euclid(360.0)),
            slider: event.slider_has_changed().then(|| event.slider_position()),
            wheel: event
                .wheel_has_changed()
                .then(|| (event.wheel_delta(), event.wheel_delta_discrete())),
        }
    }
}

/// A tilt on the tablet as it is mounted, on the screen turned `turn`: the two angles turn as a
/// vector does.
fn tilt_turned(turn: crate::rotation::Rotation, (x, y): (f64, f64)) -> (f64, f64) {
    let (tx, ty) = turn.to_screen(0.5 + x / 360.0, 0.5 + y / 360.0);
    ((tx - 0.5) * 360.0, (ty - 0.5) * 360.0)
}

/// `pen.pressure`, from -1 (soft) to 1 (firm), raises the pressure to 3^feel: a quarter press
/// reads 0.63 soft, 0.016 firm. No press and a full press stay as they are.
fn pressure_felt(pressure: f64, feel: f64) -> f64 {
    pressure
        .clamp(0.0, 1.0)
        .powf(3f64.powf(feel.clamp(-1.0, 1.0)))
}

#[cfg(test)]
mod tests {
    use super::{Range, VRR_LINGERS, pressure_felt, tilt_turned, vrr_wanted};
    use crate::rotation::Rotation;

    #[test]
    fn the_refresh_varies_with_the_pen_only_where_asked() {
        let now = std::time::Instant::now();
        let left = Range::Left(now);
        let ms = |n| now + std::time::Duration::from_millis(n);
        assert!(
            vrr_wanted(true, false, false, Range::Never, now),
            "display.vrr: always"
        );
        assert!(
            !vrr_wanted(false, false, true, Range::In { tip: false }, now),
            "neither setting"
        );
        assert!(
            vrr_wanted(false, true, true, Range::In { tip: false }, now),
            "in range"
        );
        assert!(
            vrr_wanted(false, true, true, left, ms(500))
                && !vrr_wanted(false, true, true, left, now + VRR_LINGERS),
            "and a while after"
        );
        assert!(
            !vrr_wanted(false, true, true, Range::Never, now),
            "no pen yet"
        );
        assert!(
            !vrr_wanted(false, true, false, Range::In { tip: false }, now),
            "not a display the pen is not on"
        );
    }

    #[test]
    fn tilt_turns_with_the_screen() {
        let near =
            |a: (f64, f64), b: (f64, f64)| (a.0 - b.0).abs() < 1e-9 && (a.1 - b.1).abs() < 1e-9;
        assert!(near(
            tilt_turned(Rotation::Normal, (30.0, -10.0)),
            (30.0, -10.0)
        ));
        assert!(near(
            tilt_turned(Rotation::Rot90, (30.0, -10.0)),
            (10.0, 30.0)
        ));
        assert!(near(
            tilt_turned(Rotation::Rot180, (30.0, -10.0)),
            (-30.0, 10.0)
        ));
        assert!(near(
            tilt_turned(Rotation::Rot270, (30.0, -10.0)),
            (-10.0, -30.0)
        ));
    }

    #[test]
    fn pressure_feel_bends_the_curve_between_its_ends() {
        assert_eq!(pressure_felt(0.25, 0.0), 0.25);
        assert!(pressure_felt(0.25, -1.0) > 0.6 && pressure_felt(0.25, 1.0) < 0.02);
        for feel in [-1.0, 0.0, 1.0] {
            assert_eq!(
                (pressure_felt(0.0, feel), pressure_felt(1.0, feel)),
                (0.0, 1.0)
            );
        }
    }
}
