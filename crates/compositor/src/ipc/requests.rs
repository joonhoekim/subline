//! What each request does: the backend's first, then the shell's, sorted by what it does to the screen and past a lock.

use super::*;

impl State {
    /// Requests the backend carries out; the rest are the shell's.
    pub(super) fn handle_request(&mut self, request: Request) -> Reply {
        match request {
            Request::OutputAdd { size, scale } => {
                self.request_redraw();
                self.headless_add(size, scale)
                    .map(|()| Response::Outputs(self.outputs_state()))
            }
            Request::OutputAddTwin { of, mst } => {
                self.request_redraw();
                self.headless_add_twin(&of, mst)
                    .map(|()| Response::Outputs(self.outputs_state()))
            }
            Request::OutputRemove { name } => {
                self.request_redraw();
                self.headless_remove(&name)
                    .map(|()| Response::Outputs(self.outputs_state()))
            }
            Request::OutputSet(changes) => {
                self.request_redraw();
                self.outputs_set(&changes, false)
                    .map(|()| Response::Outputs(self.outputs_state()))
            }
            // Drawn by the backend's renderer, as the screen is: windows' dmabufs show too.
            Request::Screenshot {
                path,
                output,
                rendition,
            } => {
                self.request_redraw();
                let output = match output {
                    Some(name) => self
                        .displays
                        .named(&name)
                        .ok_or_else(|| format!("no display {name}"))?,
                    None => self.main_output().ok_or("no output")?.clone(),
                };
                let State { backend, sub } = self;
                match rendition {
                    subline_ipc::Rendition::AsShown => backend.shown(sub, &output, &path),
                    subline_ipc::Rendition::Clean { .. } => backend
                        .shot(sub, &crate::screenshot::Shot::Display(output), rendition)
                        .and_then(|(rgba, size)| crate::screenshot::save_png(&path, &rgba, size)),
                }
                .map(|()| Response::Handled)
            }
            Request::Shot { target, path } => {
                self.request_redraw();
                let shot = self.sub.shot_target(&target)?;
                let path = path.unwrap_or_else(crate::screenshot::screenshot_path);
                let State { backend, sub } = self;
                let (rgba, size) =
                    backend.shot(sub, &shot, subline_ipc::Rendition::Clean { cursor: false })?;
                crate::screenshot::save_png(&path, &rgba, size)?;
                Ok(Response::Shot {
                    path,
                    size: [size.0, size.1],
                })
            }
            request => self.sub.handle_request(request),
        }
    }
}

/// What a request does: a question changes nothing on screen (a bar polling the state keeps
/// no display drawing); the shell is not worked from outside past a lock, its input goes to the
/// lock surfaces. Every request is named here, so a new one is sorted when it is added.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Question,
    Shell,
    /// A pen's event: as from a tablet, it says itself what draws again.
    Pen,
    Other,
}

pub(super) fn kind(request: &Request) -> Kind {
    match request {
        Request::Version
        | Request::State
        | Request::Bindings
        | Request::EventStream
        | Request::Outputs
        | Request::Inputs
        | Request::HomeApps
        | Request::HomeMenu
        | Request::HomeButtons
        | Request::HomeFound
        | Request::AppShortcuts
        | Request::Shaders
        | Request::ClipboardList
        | Request::Mem
        | Request::Layout { .. } => Kind::Question,
        Request::Perf(PerfCommand::Status | PerfCommand::Dump { .. }) => Kind::Question,
        Request::Backlight(None) => Kind::Question,
        Request::Backlight(Some(_)) => Kind::Other,
        Request::KeyboardBacklight(None) => Kind::Question,
        Request::KeyboardBacklight(Some(_)) => Kind::Other,
        Request::PadLog(_) => Kind::Question,
        Request::Preset(PresetCommand::List) => Kind::Question,
        Request::Preset(PresetCommand::Load { .. }) => Kind::Shell,
        Request::Preset(_) => Kind::Other,
        Request::Pen { .. } => Kind::Pen,
        Request::Perform(binding)
            if matches!(
                crate::action::Bound::parse(binding),
                Some(crate::action::Bound::Action(Action::Lock | Action::Suspend))
            ) =>
        {
            Kind::Other
        }
        Request::Drawer(_)
        | Request::Perform(_)
        | Request::Arrange(_)
        | Request::Open { .. }
        | Request::MoveWindow { .. }
        | Request::Attention(_)
        | Request::RenumberGrid { .. }
        | Request::DrawerButton { .. }
        | Request::Language(_)
        | Request::Countdown(_) => Kind::Shell,
        Request::Perf(_)
        | Request::Screenshot { .. }
        | Request::Shot { .. }
        | Request::Replay { .. }
        | Request::OutputAdd { .. }
        | Request::OutputAddTwin { .. }
        | Request::OutputRemove { .. }
        | Request::OutputSet { .. }
        | Request::InputPad { .. }
        | Request::PointerMotion { .. }
        | Request::PointerButton { .. }
        | Request::PointerAxis { .. }
        | Request::PenTablet { .. }
        | Request::Candidates(_)
        | Request::DeviceKey { .. }
        | Request::Key { .. }
        | Request::KeyTap { .. }
        | Request::Sensor { .. }
        | Request::RotationLock { .. }
        | Request::Light { .. }
        | Request::Touchpad { .. }
        | Request::PadScroll { .. }
        | Request::PadContacts { .. }
        | Request::Switch { .. }
        | Request::ScreenPower { .. }
        | Request::Power { .. }
        | Request::CloseWindow { .. }
        | Request::FocusWindow { .. }
        | Request::Restart
        | Request::RestartInto { .. }
        | Request::ChooseShare { .. }
        | Request::PickColor
        | Request::Tutorial { .. }
        | Request::AppShortcutRemove { .. }
        | Request::ClipboardClear
        | Request::ForgetTyping
        | Request::ClipboardPick { .. }
        | Request::SettingsWritten => Kind::Other,
    }
}

impl Subline {
    pub(super) fn handle_request(&mut self, request: Request) -> Reply {
        let kind = kind(&request);
        if !matches!(kind, Kind::Question | Kind::Pen) {
            self.request_redraw();
        }
        if self.lock.locked() && kind == Kind::Shell {
            return Err("the session is locked".into());
        }
        match request {
            Request::Version => Ok(Response::Version {
                schema: SCHEMA_VERSION,
                compositor: env!("CARGO_PKG_VERSION").into(),
                protocols: crate::protocols::GLOBALS
                    .iter()
                    .copied()
                    .chain(self.caps.dmabuf.then_some("zwp_linux_dmabuf_v1"))
                    .map(str::to_owned)
                    .collect(),
            }),
            Request::State => {
                let mut state = self.shell_state();
                // Out on the input pad, control center is told from there: the keyboard is elsewhere.
                state.control = match self.input_pad_display() {
                    Some(pad)
                        if self.displays.list[pad]
                            .desk
                            .shell
                            .panel
                            .is_open(crate::panel::PanelKind::ControlCenter) =>
                    {
                        self.with_display_at(pad, |s| s.cc_state())
                    }
                    _ => self.cc_state(),
                };
                state.tutorial = self.tour_state();
                state.join = self.join_state();
                state.tray = self.tray_state();
                state.panel_tabs = self.panel_tabs_state();
                state.panel_ongoing = self.panel_ongoing_state();
                state.panel_timer = self.panel_timer_state();
                state.panel_rect = self.panel_rect_state();
                state.top_bar_ongoing = self.top_bar_ongoing_state();
                state.clipboard = self.clipboard_state();
                state.symbols = self.symbols_state();
                let (listed, drop) = self.dock_drawers_state();
                for drawer in &mut state.drawers {
                    drawer.dock = listed
                        .iter()
                        .find(|(i, _)| i + 1 == drawer.drawer)
                        .map(|(_, r)| *r);
                }
                state.drawer_drop = drop;
                Ok(Response::State(state))
            }
            Request::Bindings => Ok(Response::Bindings(
                self.input
                    .keys
                    .bindings
                    .iter()
                    .map(|b| subline_ipc::KeyBinding {
                        combo: b.combo.clone(),
                        action: b.action.clone(),
                    })
                    .collect(),
            )),
            Request::Drawer(n) | Request::DrawerButton { drawer: n, .. } if !self.drawers.is(n) => {
                Err(format!("no drawer {n}"))
            }
            Request::Drawer(n) => {
                self.drawer_toggle(n - 1);
                Ok(Response::Handled)
            }
            Request::Perform(binding) => match crate::action::Bound::parse(&binding) {
                Some(crate::action::Bound::Unbind) | None => {
                    Err(format!("nothing a key is bound to: {binding}"))
                }
                Some(bound) => {
                    self.perform_bound(bound);
                    Ok(Response::Handled)
                }
            },
            Request::DrawerButton { drawer, button } => {
                let button = crate::drawer::DrawerButton::named(&button)
                    .ok_or_else(|| format!("no drawer button {button}"))?;
                if self.drawer_button(drawer - 1, button) {
                    Ok(Response::Handled)
                } else {
                    Err(format!("drawer {drawer} is not out"))
                }
            }
            Request::Outputs => Ok(Response::Outputs(self.outputs_state())),
            Request::AppShortcuts => Ok(Response::AppShortcuts(self.app_shortcuts_state())),
            Request::Shaders => Ok(Response::Shaders(self.shader_states())),
            Request::AppShortcutRemove { app_id, id } => self
                .app_shortcut_remove(&app_id, &id)
                .map(|()| Response::Handled),
            Request::ClipboardList => Ok(Response::Clipboard(self.clipboard_list())),
            Request::ClipboardClear => {
                self.clipboard_clear();
                Ok(Response::Handled)
            }
            Request::ClipboardPick(n) => self.clipboard_pick(n).map(|()| Response::Handled),
            Request::OutputAdd { .. }
            | Request::OutputAddTwin { .. }
            | Request::OutputRemove { .. }
            | Request::OutputSet(_)
            | Request::Screenshot { .. }
            | Request::Shot { .. } => unreachable!("the backend's"),
            Request::ChooseShare { .. } | Request::PickColor | Request::ForgetTyping => {
                unreachable!("answered later")
            }
            Request::Tutorial(command) => {
                match command {
                    subline_ipc::TutorialCommand::Start(None) => self.tour_start(),
                    subline_ipc::TutorialCommand::Start(Some(id)) => {
                        let (chapter, step) = subline_tutorial::place(&id)
                            .ok_or_else(|| format!("no chapter or step {id}"))?;
                        self.tour_start_at(chapter, step);
                    }
                    subline_ipc::TutorialCommand::Next => self.tour_next(),
                    subline_ipc::TutorialCommand::Stop => self.tour_stop(),
                }
                Ok(Response::Handled)
            }
            Request::InputPad(on) => {
                self.input_pad_set(on);
                Ok(Response::Handled)
            }
            Request::PointerMotion { dx, dy } => {
                // As a mouse of no name.
                self.cursor_of_mouse("");
                let time = smithay::backend::input::InputTime::from_micros(self.input_now());
                self.power_input();
                self.pointer_by((dx, dy).into(), (dx, dy).into(), time);
                Ok(Response::Handled)
            }
            Request::PointerButton { pressed, secondary } => {
                let time = smithay::backend::input::InputTime::from_micros(self.input_now());
                let state = if pressed {
                    smithay::backend::input::ButtonState::Pressed
                } else {
                    smithay::backend::input::ButtonState::Released
                };
                self.pointer_button(if secondary { 0x111 } else { 0x110 }, state, time);
                Ok(Response::Handled)
            }
            Request::PointerAxis { dx, dy } => {
                use smithay::backend::input::{Axis, AxisSource};
                let time = smithay::backend::input::InputTime::from_micros(self.input_now());
                let mut frame =
                    smithay::input::pointer::AxisFrame::new(time).source(AxisSource::Wheel);
                let factor = crate::input::scroll_factor(&self.settings, AxisSource::Wheel);
                let (dx, dy) = (dx * factor, dy * factor);
                for (axis, amount) in [(Axis::Horizontal, dx), (Axis::Vertical, dy)] {
                    if amount != 0.0 {
                        frame = frame.value(axis, amount);
                    }
                }
                self.pointer_axis(frame, (dx, dy).into());
                Ok(Response::Handled)
            }
            Request::Pen(input) => {
                self.pen_input(input);
                Ok(Response::Handled)
            }
            Request::PenTablet(present) => {
                self.pen_tablet(present);
                Ok(Response::Handled)
            }
            Request::DeviceKey { code } => {
                if !self.device_key(code, true) {
                    return Err(format!("{code} is no device button"));
                }
                self.device_key(code, false);
                Ok(Response::Handled)
            }
            Request::Key { code, pressed } if self.device_key(code, pressed) => {
                Ok(Response::Handled)
            }
            Request::Key { code, .. } | Request::KeyTap { code } => {
                use smithay::backend::input::KeyState;
                let time = smithay::backend::input::InputTime::from_micros(self.input_now());
                let states: &[KeyState] = match request {
                    Request::Key { pressed: true, .. } => &[KeyState::Pressed],
                    Request::Key { .. } => &[KeyState::Released],
                    _ => &[KeyState::Pressed, KeyState::Released],
                };
                for &state in states {
                    self.key_input((code + 8).into(), state, time, true);
                }
                Ok(Response::Handled)
            }
            Request::Sensor(name) => {
                let rotation = crate::rotation::Rotation::from_sensor(&name).ok_or_else(|| {
                    format!("{name} is no orientation: normal, left-up, bottom-up or right-up")
                })?;
                self.sensor_rotation(rotation);
                Ok(Response::Handled)
            }
            Request::RotationLock(lock) => {
                self.rotation_lock_set(lock.unwrap_or(!self.rotation.lock));
                Ok(Response::Handled)
            }
            Request::Light(lux) => {
                self.brightness_light(lux);
                Ok(Response::Handled)
            }
            Request::Backlight(set) => self
                .backlight_exact(set)
                .ok_or_else(|| "no backlight".into()),
            Request::KeyboardBacklight(set) => self
                .keyboard_backlight(set)
                .ok_or_else(|| "no keyboard backlight".into()),
            Request::Touchpad { gesture, time_us } => {
                let time = time_us.unwrap_or_else(|| self.input_now());
                self.power_input();
                self.pad_gesture(
                    smithay::backend::input::InputTime::from_micros(time),
                    gesture,
                );
                Ok(Response::Handled)
            }
            Request::PadScroll { dx, dy } => {
                use smithay::backend::input::{Axis, AxisSource};
                let time = smithay::backend::input::InputTime::from_micros(self.input_now());
                let mut frame =
                    smithay::input::pointer::AxisFrame::new(time).source(AxisSource::Finger);
                let factor = crate::input::scroll_factor(&self.settings, AxisSource::Finger);
                let (dx, dy) = (dx * factor, dy * factor);
                let stopped = dx == 0.0 && dy == 0.0;
                for (axis, amount) in [(Axis::Horizontal, dx), (Axis::Vertical, dy)] {
                    frame = if stopped {
                        frame.stop(axis)
                    } else if amount != 0.0 {
                        frame.value(axis, amount)
                    } else {
                        frame
                    };
                }
                self.power_input();
                self.finger_axis(frame, (dx, dy).into(), [stopped; 2]);
                Ok(Response::Handled)
            }
            Request::PadContacts { .. } if !self.caps.simulated => {
                Err("touchpad contacts are headless only".into())
            }
            Request::PadContacts { size, at } => {
                self.edge_continue_contacts((size[0], size[1]), &at)?;
                Ok(Response::Handled)
            }
            Request::Switch { switch, on } => {
                self.switch_set(switch, on);
                Ok(Response::Handled)
            }
            Request::ScreenPower(on) => {
                self.power_event(subline_power::Event::Screen(on));
                Ok(Response::Handled)
            }
            Request::Power(_) if !self.caps.simulated => {
                Err("power hooks are headless only".into())
            }
            Request::Power(hook) => {
                self.power_hook(hook);
                Ok(Response::Handled)
            }
            Request::Candidates(_) if !self.caps.simulated => {
                Err("made-up candidates are headless only".into())
            }
            Request::Candidates(hook) => {
                self.candidates_hook(hook)?;
                Ok(Response::Handled)
            }
            Request::Inputs => Ok(Response::Inputs(self.inputs_state())),
            Request::HomeApps => Ok(Response::HomeApps(self.home_targets())),
            Request::HomeMenu => Ok(Response::HomeMenu(self.home_menu_targets())),
            Request::HomeButtons => Ok(Response::HomeButtons(self.home_buttons())),
            Request::SettingsWritten => {
                self.settings_load(false);
                self.look_poll();
                Ok(Response::Handled)
            }
            Request::Language(name) => {
                self.languages_named(&name)?;
                Ok(Response::Handled)
            }
            Request::HomeFound => Ok(Response::HomeFound(self.home_found_targets())),
            Request::Open { opens, place } => self.open(&opens, place).map(Response::Opened),
            Request::MoveWindow { id, place } => {
                self.move_window(id, place).map(|()| Response::Handled)
            }
            Request::RenumberGrid { grid, to } => {
                let (Some(grid), Some(to)) = (grid.checked_sub(1), to.checked_sub(1)) else {
                    return Err("grids count from 1".into());
                };
                self.renumber_grid(grid, to).map(|()| Response::Handled)
            }
            Request::Attention(id) => {
                let window = self
                    .grids
                    .windows()
                    .chain(self.drawers.windows())
                    .find(|w| window_id(w) == id)
                    .cloned()
                    .ok_or_else(|| format!("no window {id}"))?;
                self.attention_ask(window);
                Ok(Response::Handled)
            }
            Request::CloseWindow(id) if self.coming(id).is_some_and(|c| !c.filled()) => {
                self.coming_remove(id, subline_ipc::LaunchOutcome::Closed);
                Ok(Response::Handled)
            }
            Request::CloseWindow(id) => {
                let window = self
                    .grids
                    .windows()
                    .chain(self.pip.windows())
                    .chain(self.drawers.windows())
                    .find(|w| window_id(w) == id)
                    .cloned()
                    .ok_or_else(|| format!("no window {id}"))?;
                window.toplevel().unwrap().send_close();
                Ok(Response::Handled)
            }
            Request::FocusWindow(id) => {
                let window = self
                    .grids
                    .windows()
                    .find(|w| window_id(w) == id)
                    .cloned()
                    .ok_or_else(|| format!("no window {id}"))?;
                self.go_to_window(&window);
                Ok(Response::Handled)
            }
            Request::Replay { path } => {
                let trace = subline_gesture::Trace::read(&path)
                    .map_err(|e| format!("{}: {e}", path.display()))?;
                for timed in trace.events {
                    self.on_touch(timed.t_us, timed.event);
                }
                Ok(Response::Handled)
            }
            Request::Perf(command) => self.perf_request(command).map(Response::Perf),
            Request::Mem => Ok(Response::Mem(self.mem_status())),
            Request::Countdown(command) => self
                .countdown_command(command)
                .map(|id| id.map_or(Response::Handled, Response::Timer)),
            Request::PadLog(command) => self.pad_log_request(command).map(Response::PadLog),
            Request::Preset(command) => self.preset_request(command).map(Response::Presets),
            Request::Layout { grid } => self.layout_doc(grid).map(Response::Layout),
            Request::Arrange(doc) => self.arrange(doc).map(Response::Layout),
            Request::Restart => {
                self.restart();
                Ok(Response::Handled)
            }
            Request::RestartInto { binary } => {
                self.restart_into(&binary).map(|()| Response::Handled)
            }
            Request::EventStream => unreachable!("handled by the connection"),
        }
    }
}
