use std::{
    ffi::OsString,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Instant,
};

use smithay::{
    desktop::{PopupManager, Space, Window, WindowSurfaceType},
    input::{Seat, SeatState, keyboard::KeyboardHandle},
    reexports::{
        calloop::{
            EventLoop, Interest, LoopHandle, LoopSignal, Mode, PostAction,
            generic::Generic,
            timer::{TimeoutAction, Timer},
        },
        wayland_protocols::xdg::shell::server::xdg_toplevel,
        wayland_server::{
            Display, DisplayHandle,
            backend::{ClientData, ClientId, DisconnectReason},
            protocol::wl_surface::WlSurface,
        },
    },
    utils::{Logical, Point, Rectangle, SERIAL_COUNTER},
    wayland::{
        compositor::{CompositorClientState, CompositorState},
        output::OutputManagerState,
        selection::data_device::DataDeviceState,
        shell::xdg::XdgShellState,
        shm::ShmState,
        socket::ListeningSocketSource,
    },
};

use subline_gesture::Recognizer;

use crate::{
    bsp::Rect,
    gesture::{ActionSwipe, Drag, ZoomSwipe},
    indicator::Indicator,
    shell::Shell,
    ipc::IpcServer,
    motion::Motion,
    render::Camera,
};

/// Logical px kept clear along each side of a display, by the strip today.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Insets {
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
    pub left: i32,
}

impl Insets {
    pub fn shrink(self, r: Rectangle<i32, Logical>) -> Rectangle<i32, Logical> {
        Rectangle::new((r.loc.x + self.left, r.loc.y + self.top).into(), (r.size.w - self.left - self.right, r.size.h - self.top - self.bottom).into())
    }

    /// The area inside a `w` × `h` view, from the view's corner.
    pub fn area(self, w: i32, h: i32) -> Rect {
        Rect { x: self.left, y: self.top, w: w - self.left - self.right, h: h - self.top - self.bottom }
    }

    pub fn vertical(self) -> i32 {
        self.top + self.bottom
    }

    pub fn horizontal(self) -> i32 {
        self.left + self.right
    }
}

/// The compositor: the backend beside everything else, so what the event loop calls can hand
/// the one to the other.
pub struct State {
    pub backend: crate::backend::Backend,
    pub sub: Subline,
}

impl std::ops::Deref for State {
    type Target = Subline;

    fn deref(&self) -> &Subline {
        &self.sub
    }
}

impl std::ops::DerefMut for State {
    fn deref_mut(&mut self) -> &mut Subline {
        &mut self.sub
    }
}

pub struct Subline {
    pub start_time: Instant,
    pub socket_name: OsString,
    pub display_handle: DisplayHandle,
    pub loop_signal: LoopSignal,
    pub loop_handle: LoopHandle<'static, State>,
    pub vt_request: Option<i32>,
    /// What the backend can do, set once when it starts.
    pub caps: crate::backend::BackendCaps,
    pub dmabuf_state: smithay::wayland::dmabuf::DmabufState,
    _presentation_state: smithay::wayland::presentation::PresentationState,

    pub space: Space<Window>,
    pub displays: crate::displays::Displays,
    /// Connected monitors, how each is set up and the arrangements remembered.
    pub outputs: crate::outputs::Outputs,
    /// Windows with a parent (dialogs): over their parent's column, not columns of their own.
    pub dialogs: Vec<Window>,
    /// Every grid by number, each display's shown one among them.
    pub grids: crate::grids::Grids,
    pub popups: PopupManager,
    pub keys: crate::input::Keys,
    pub ipc: Option<IpcServer>,
    last_focus: Option<(usize, Option<u64>)>,

    pub recognizer: Recognizer,
    pub rotation: crate::rotation::Turning,
    pub settings: subline_config::Settings,
    /// Touches lifted in the nested window, whose pointer-leave smithay turns into a cancel.
    pub winit_lifted: Vec<u32>,
    pub drag: Option<Drag>,
    pub zoom_swipe: Option<ZoomSwipe>,
    pub action_swipe: Option<ActionSwipe>,
    pub indicator: Indicator,
    /// Opened where the backend may have motors, so headless tests stay still.
    pub haptics: crate::haptics::Haptics,
    pub shell: Shell,
    pub camera: Camera,
    pub shell_touch: Option<crate::overview::ShellTouch>,
    /// Where on the strip a pull from the top began.
    pub top_zone: Option<crate::shell::TopZone>,
    pub shell_pointer: bool,
    pub overview: crate::overview::Overview,
    pub tiles: crate::tiles::Tiles,
    pub highlight: crate::focus::Highlight,
    pub accent: crate::accent::Accent,
    pub dock: crate::dock::Dock,
    pub strip: crate::strip::Strip,
    /// What the shell shows of the system.
    pub providers: crate::providers::Providers,
    pub paint: crate::text::Paint,
    pub home: crate::home::Home,
    pub empty: crate::empty::Empty,
    pub wallpaper: crate::wallpaper::Wallpaper,
    pub perf: crate::perf::Perf,
    pub icons: crate::icons::Icons,
    pub text_inputs: crate::text_input::TextInputs,
    pub osk: crate::osk::Osk,
    pub field: Option<crate::field::Field>,
    pub greeter: Option<crate::greeter::Greeter>,
    pub launch: Option<crate::launch::Launch>,
    pub notes: crate::notify::Notes,
    pub session: crate::session::Session,
    pub power: crate::power::Power,
    pub osd: crate::osd::Osd,
    pub cursor: crate::cursor::Cursor,
    /// Input devices on the device; pointers are configured from the settings as they come and change.
    pub input_devices: Vec<smithay::reexports::input::Device>,
    /// A keyboard with letter keys is connected (not the tablet's own buttons).
    pub keyboard_attached: bool,
    /// The touchscreen of the touch going down now.
    pub touch_device: Option<smithay::reexports::input::Device>,
    /// Touches on a display not shown, let go by.
    pub touch_dropped: Vec<smithay::backend::input::TouchSlot>,
    pub cc: crate::control_center::ControlCenter,
    /// A screenshot for the frame of a display to take.
    pub screenshot_request: Option<(smithay::output::Output, std::path::PathBuf)>,
    pub edge: Option<(subline_gesture::Edge, f64)>,
    pub motion: (Motion, Motion),
    /// Every animation in a frame is read at this one time.
    pub frame: Instant,
    pub frames: crate::frame::Frames,
    /// Where the view last rested: along the row, the row, the workspace, and the mode then.
    pub settled: Option<(i32, usize, usize, crate::ribbon::Mode)>,
    /// Each window's cell (or column) as laid out in the space, what the overview spreads apart.
    pub cells: Vec<(Window, Rectangle<i32, Logical>)>,
    /// In grid mode, every cell as laid out in the space, empty or not.
    pub grid_cells: Vec<Rectangle<i32, Logical>>,

    pub compositor_state: CompositorState,
    pub xdg_shell_state: XdgShellState,
    pub shm_state: ShmState,
    pub _output_manager_state: OutputManagerState,
    pub seat_state: SeatState<Self>,
    pub data_device_state: DataDeviceState,
    pub activation_state: smithay::wayland::xdg_activation::XdgActivationState,
    pub seat: Seat<Self>,
}

impl Subline {
    pub fn new(event_loop: &mut EventLoop<'static, State>, display: Display<Self>) -> Self {
        let dh = display.handle();

        let compositor_state = CompositorState::new::<Self>(&dh);
        let xdg_shell_state = XdgShellState::new::<Self>(&dh);
        let shm_state = ShmState::new::<Self>(&dh, vec![]);
        let output_manager_state = OutputManagerState::new_with_xdg_output::<Self>(&dh);
        let data_device_state = DataDeviceState::new::<Self>(&dh);
        smithay::wayland::idle_inhibit::IdleInhibitManagerState::new::<Self>(&dh);
        smithay::wayland::viewporter::ViewporterState::new::<Self>(&dh);
        let activation_state = smithay::wayland::xdg_activation::XdgActivationState::new::<Self>(&dh);
        let presentation_state = smithay::wayland::presentation::PresentationState::new::<Self>(&dh, <smithay::utils::Monotonic as smithay::utils::ClockSource>::ID as u32);
        Self::output_management_init(&dh);
        smithay::wayland::fractional_scale::FractionalScaleManagerState::new::<Self>(&dh);
        dh.create_global::<Self, smithay::reexports::wayland_protocols::wp::text_input::zv3::server::zwp_text_input_manager_v3::ZwpTextInputManagerV3, _>(
            1,
            crate::text_input::TextInputGlobal,
        );

        let mut seat_state = SeatState::new();
        let mut seat = seat_state.new_wl_seat(&dh, "seat0");
        // Right Alt is 한/영, as on Korean keyboards.
        let xkb = smithay::input::keyboard::XkbConfig { options: Some("korean:ralt_hangul".into()), ..Default::default() };
        // Key repeat after 500 ms at 30 per second, GNOME's defaults; quick OSK taps on arrows
        // must not reach the delay.
        seat.add_keyboard(xkb, 500, 30).unwrap();
        seat.add_pointer();
        seat.add_touch();

        let socket_name = Self::init_wayland_listener(display, event_loop);

        let mut state = Self {
            start_time: Instant::now(),
            socket_name,
            display_handle: dh,
            loop_signal: event_loop.get_signal(),
            loop_handle: event_loop.handle(),
            vt_request: None,
            caps: Default::default(),
            dmabuf_state: smithay::wayland::dmabuf::DmabufState::new(),
            _presentation_state: presentation_state,
            space: Space::default(),
            displays: Default::default(),
            outputs: crate::outputs::Outputs::load(),
            dialogs: Vec::new(),
            grids: Default::default(),
            popups: PopupManager::default(),
            keys: Default::default(),
            ipc: None,
            last_focus: None,
            recognizer: Recognizer::new(Default::default()),
            rotation: Default::default(),
            settings: Default::default(),
            winit_lifted: Vec::new(),
            drag: None,
            zoom_swipe: None,
            action_swipe: None,
            indicator: Indicator::default(),
            haptics: Default::default(),
            shell: Shell::default(),
            camera: Camera::default(),
            shell_touch: None,
            top_zone: None,
            shell_pointer: false,
            overview: Default::default(),
            tiles: Default::default(),
            highlight: Default::default(),
            accent: Default::default(),
            dock: Default::default(),
            strip: Default::default(),
            providers: Default::default(),
            paint: Default::default(),
            home: Default::default(),
            empty: Default::default(),
            wallpaper: Default::default(),
            perf: Default::default(),
            icons: Default::default(),
            text_inputs: Default::default(),
            osk: Default::default(),
            field: None,
            greeter: None,
            launch: None,
            notes: Default::default(),
            session: Default::default(),
            power: Default::default(),
            osd: Default::default(),
            cursor: Default::default(),
            input_devices: Vec::new(),
            keyboard_attached: false,
            touch_device: None,
            touch_dropped: Vec::new(),
            cc: Default::default(),
            screenshot_request: None,
            edge: None,
            motion: (Motion::Still, Motion::Still),
            frame: Instant::now(),
            frames: Default::default(),
            settled: None,
            cells: Vec::new(),
            grid_cells: Vec::new(),
            compositor_state,
            xdg_shell_state,
            shm_state,
            _output_manager_state: output_manager_state,
            seat_state,
            data_device_state,
            activation_state,
            seat,
        };
        let handle = state.loop_handle.clone();
        state.icons.start(&handle);
        // Only wakes the loop: once round, it draws the displays queued.
        let (ping, wake) = smithay::reexports::calloop::ping::make_ping().expect("ping");
        handle.insert_source(wake, |(), _, _| {}).expect("wake");
        state.frames.set_wake(ping);
        state
    }

    fn init_wayland_listener(display: Display<Self>, event_loop: &mut EventLoop<State>) -> OsString {
        let listening_socket = ListeningSocketSource::new_auto().unwrap();
        let socket_name = listening_socket.socket_name().to_os_string();
        let handle = event_loop.handle();

        handle
            .insert_source(listening_socket, |stream, _, state| {
                state
                    .display_handle
                    .insert_client(stream, Arc::new(ClientState::default()))
                    .unwrap();
            })
            .expect("wayland listening socket");

        handle
            .insert_source(Generic::new(display, Interest::READ, Mode::Level), |_, display, state| {
                // Safety: the display is never dropped while the source is alive.
                unsafe {
                    display.get_mut().dispatch_clients(&mut state.sub).unwrap();
                }
                // Replies (a roundtrip's callback) must go out even when no frame is drawn.
                let _ = state.display_handle.flush_clients();
                Ok(PostAction::Continue)
            })
            .unwrap();

        socket_name
    }

    /// The display at hand's viewport: the rectangle of the space it shows.
    pub fn viewport(&self) -> Option<Rectangle<i32, Logical>> {
        let output = self.current_output().or(self.primary_output())?;
        self.space.output_geometry(output)
    }

    /// What the shell keeps of each side of the display at hand.
    pub fn insets(&self) -> Insets {
        Insets { top: self.strip_reserve(), ..Default::default() }
    }

    /// The display at hand's view less its insets: where windows go.
    pub fn work_area(&self) -> Option<Rectangle<i32, Logical>> {
        Some(self.insets().shrink(self.viewport()?))
    }

    /// Logical pixels for `mm` on the display at hand.
    pub fn mm(&self, mm: f64) -> f64 {
        let Some(output) = self.current_output().or(self.primary_output()) else { return 0.0 };
        self.space.output_geometry(output).map_or(0.0, |v| {
            let (long, short) = crate::displays::size_mm(output);
            let across = if v.size.w >= v.size.h { long.max(short) } else { long.min(short) };
            mm * v.size.w as f64 / across
        })
    }

    pub fn mm_per_s(&self, px_per_s: f64) -> f64 {
        px_per_s.abs() / self.mm(1.0)
    }

    pub fn wake_at(&self, at: Instant) {
        let _ = self.loop_handle.insert_source(Timer::from_deadline(at), |_, _, state| {
            state.request_redraw();
            TimeoutAction::Drop
        });
    }

    pub fn has_windows(&self) -> bool {
        self.layout().windows().next().is_some()
    }

    pub fn is_animating(&self) -> bool {
        self.desks_animating()
            || self.osk.is_moving()

            || self.home.is_moving()
            || self.launch_animating()
            || self.pages_animating()
            || self.osd_animating()
    }

    /// The display at hand's own motion.
    pub fn desk_animating(&self) -> bool {
        self.motion.0.is_moving()
            || self.motion.1.is_moving()
            || self.camera.is_moving()
            || self.shell.panel.is_moving()
            || self.empty_animating()
            || self.overview_animating()
            || self.dock_animating()
            || self.highlight_animating()
            || self.tiles_animating()
    }

    pub fn keyboard(&self) -> KeyboardHandle<Self> {
        self.seat.get_keyboard().unwrap()
    }

    /// Client-drawn shadows reach into neighboring columns and some clients take input there,
    /// so only the content geometry counts.
    pub fn window_at(&self, pos: Point<f64, Logical>) -> Option<Window> {
        self.space
            .elements()
            .rev()
            .find(|w| self.space.element_geometry(w).is_some_and(|g| g.to_f64().contains(pos)))
            .cloned()
    }

    pub fn surface_under(&self, pos: Point<f64, Logical>) -> Option<(WlSurface, Point<f64, Logical>)> {
        let origin = |w: &Window| self.space.element_location(w).map(|l| l - w.geometry().loc);
        // Popups may lie outside their window's column.
        let popup = self.space.elements().rev().find_map(|w| {
            let o = origin(w)?;
            w.surface_under(pos - o.to_f64(), WindowSurfaceType::POPUP).map(|(s, p)| (s, (p + o).to_f64()))
        });
        popup.or_else(|| {
            let window = self.window_at(pos)?;
            let o = origin(&window)?;
            window
                .surface_under(pos - o.to_f64(), WindowSurfaceType::TOPLEVEL | WindowSurfaceType::SUBSURFACE)
                .map(|(s, p)| (s, (p + o).to_f64()))
        })
    }

    pub fn window_for_surface(&self, surface: &WlSurface) -> Option<Window> {
        self.all_windows()
            .chain(&self.dialogs)
            .find(|w| w.toplevel().unwrap().wl_surface() == surface)
            .cloned()
    }

    /// Lays out every display's grid around its view, then gives the keyboard to the focused
    /// window of the display at hand.
    pub fn relayout(&mut self) {
        self.request_redraw();
        self.arrange_screens();
        self.mirrors_follow();
        self.output_management_changed();
        if self.displays.list.is_empty() {
            self.verify_invariants();
            return;
        }
        let current = self.current_index();
        // Windows tell their scale apart only while there are several displays, and once after.
        let several = self.displays.list.len() > 1;
        let rescale = std::mem::replace(&mut self.displays.several, several) || several;
        let mut mapped: Vec<Window> = Vec::new();
        let mut focus = None;
        let mut moved = Vec::new();
        for i in 0..self.displays.list.len() {
            let here = Some(i) == current;
            let (laid, active, went) = self.with_screen(i, |s| s.layout_here(here, rescale, true)).unwrap_or_default();
            mapped.extend(laid);
            if here {
                focus = active;
            }
            if went {
                moved.push(self.displays.list[i].output.clone());
            }
        }
        let stale: Vec<_> = self.space.elements().filter(|e| !mapped.contains(e)).cloned().collect();
        for window in stale {
            self.space.unmap_elem(&window);
        }

        let focus_key = (self.layout().active_workspace(), focus.as_ref().map(window_id));
        if self.last_focus != Some(focus_key) {
            self.last_focus = Some(focus_key);
            self.emit(subline_ipc::Event::FocusChanged { workspace: focus_key.0, window: focus_key.1 });
        }

        let focus = focus.map(|w| w.toplevel().unwrap().wl_surface().clone());
        let keyboard = self.keyboard();
        if keyboard.current_focus() != focus {
            keyboard.set_focus(self, focus, SERIAL_COUNTER.next_serial());
        }
        self.session_changed();
        for output in moved {
            if let Some(i) = self.displays.list.iter().position(|s| s.output == output) {
                self.with_screen(i, |s| s.home_gives_way());
            }
        }
    }

    /// Moves every display's windows to where its motion has them this frame. What windows are
    /// told and what is told about them (sizes, focus, scale, IPC, the session) follow the
    /// model in `relayout`; a model changed without one gets one here.
    pub fn reposition(&mut self) {
        let current = self.current_index();
        for i in 0..self.displays.list.len() {
            let here = Some(i) == current;
            if self.with_screen(i, |s| s.layout_here(here, false, false)).is_none() {
                self.relayout();
                return;
            }
        }
        self.verify_invariants();
    }

    /// The display at hand's grid laid out around its view: what it mapped, the window that
    /// would have the keyboard, and whether its kept workspace changed or emptied. Only the
    /// display with the keyboard (`here`) shows a window active. Without `commit` only the
    /// windows move, and None says the view's resting place changed.
    fn layout_here(&mut self, here: bool, rescale: bool, commit: bool) -> Option<(Vec<Window>, Option<Window>, bool)> {
        let Some(view) = self.viewport() else { return Some(Default::default()) };
        let insets = self.insets();
        let top = insets.top;
        let keyboard_touch = commit && self.keyboard_index().is_some_and(|k| self.touch_screens().contains(&k));
        if commit && self.on_touch_display() && (here || !keyboard_touch) {
            let (long, short) = self.current_output().map_or(subline_gesture::Config::default().screen_mm, crate::displays::size_mm);
            let (long, short) = (long.max(short), long.min(short));
            let screen = if view.size.w >= view.size.h { (long, short) } else { (short, long) };
            // A tap anywhere on the strip is the shell's, with a millimetre to spare.
            let top_edge = self.recognizer.config.edge_mm.max(top as f64 * screen.1 / view.size.h as f64 + 1.0);
            self.recognizer.set_screen(screen, top_edge);
        }
        let placements: Vec<_> = self.layout_mut().arrange(view.size.w, view.size.h, insets.area(view.size.w, view.size.h)).into_iter().map(|(w, p)| (w.clone(), p)).collect();
        let active = self.layout().active_window().cloned();
        let ws = self.layout().active_workspace();

        let now = Instant::now();
        let (along, row) = self.layout().rest(view.size.w);
        let mode = self.layout().mode();
        let mut moved = false;
        if !commit && self.settled != Some((along, row, ws, mode)) {
            return None;
        }
        if let Some((old_along, old_row, old_ws, old_mode)) = self.settled.replace((along, row, ws, mode))
            && old_mode == mode
        {
            moved = old_ws != ws;
            let omega = self.recognizer.config.spring_omega;
            // Another ribbon's scroll is not a horizontal move; a grid's rows share theirs.
            if old_row == row || self.layout().grid().is_some() {
                self.motion.0.shift((along - old_along) as f64, now, omega);
            }
            self.motion.1.shift((row as f64 - old_row as f64) * view.size.h as f64, now, omega);
        }
        self.dock_fade_tick(now);
        let mut offset = Point::from((self.motion.0.value(now).round() as i32, self.motion.1.value(now).round() as i32));
        if self.on_osk_display()
            && let (Some(focus), Some((_, Some(cursor)))) = (self.text_inputs.focus().cloned(), self.text_inputs.active())
            && let Some((window, p)) = placements.iter().find(|(w, _)| w.toplevel().unwrap().wl_surface() == &focus)
        {
            let origin_y = view.loc.y + offset.y + p.y - window.geometry().loc.y;
            offset.y -= self.osk_shift(origin_y + cursor.loc.y + cursor.size.h).round() as i32;
        }
        if commit {
            tracing::debug!(
                grid = self.grid_at_hand(),
                workspace = ws,
                workspaces = self.layout().workspaces().len(),
                columns = self.layout().workspaces()[ws].columns().len(),
                placements = ?placements.iter().map(|(_, p)| (p.x, p.width)).collect::<Vec<_>>(),
                "relayout"
            );
        }

        let dialogs = self.dialog_placements(&placements, view, offset);
        self.cells = placements.iter().map(|(w, p)| (w.clone(), place(p.cell, view.loc + slid(p, offset)))).collect();
        self.grid_cells = match self.layout().grid() {
            Some((rows, columns)) => {
                let (ar, ac) = self.layout().cell_of(ws);
                let area = insets.area(view.size.w, view.size.h);
                (0..rows * columns)
                    .map(|i| {
                        let (r, c) = self.layout().cell_of(i);
                        let loc = ((c as i32 - ac as i32) * view.size.w + area.x, (r as i32 - ar as i32) * view.size.h + area.y);
                        Rectangle::new(view.loc + offset + Point::from(loc), (area.w, area.h).into())
                    })
                    .collect()
            }
            None => Vec::new(),
        };

        for (window, p) in placements.iter().filter(|_| commit) {
            let toplevel = window.toplevel().unwrap();
            let is_active = here && Some(window) == active.as_ref();
            toplevel.with_pending_state(|state| {
                state.size = Some((p.width, p.height).into());
                for s in [
                    xdg_toplevel::State::TiledLeft,
                    xdg_toplevel::State::TiledRight,
                    xdg_toplevel::State::TiledTop,
                    xdg_toplevel::State::TiledBottom,
                ] {
                    state.states.set(s);
                }
                if is_active {
                    state.states.set(xdg_toplevel::State::Activated);
                } else {
                    state.states.unset(xdg_toplevel::State::Activated);
                }
            });
            if toplevel.is_initial_configure_sent() {
                toplevel.send_pending_configure();
            }
            if rescale && let Some(output) = self.current_output().cloned() {
                let scale = output.current_scale().fractional_scale();
                window.with_surfaces(|_, states| smithay::wayland::fractional_scale::with_fractional_scale(states, |f| f.set_preferred_scale(scale)));
            }
        }
        for (window, p) in &placements {
            self.space.map_element(window.clone(), view.loc + slid(p, offset) + Point::from((p.x, p.y)), false);
        }

        for window in self.layout().maximized_windows().cloned().collect::<Vec<_>>() {
            self.space.raise_element(&window, false);
        }
        for (dialog, loc) in &dialogs {
            self.space.map_element(dialog.clone(), *loc, true);
        }
        let active = dialogs.iter().rev().map(|(d, _)| d).find(|d| active.as_ref().is_some_and(|a| parent_of(d).as_ref() == Some(a.toplevel().unwrap().wl_surface()))).cloned().or(active);

        let screen = crate::bsp::Rect { x: 0, y: 0, w: view.size.w, h: view.size.h };
        let visible = placements.iter().filter(|(_, p)| overlap(&crate::bsp::Rect { x: p.x, y: p.y, w: p.width, h: p.height }, &screen)).count();
        self.highlight_update(visible);

        let emptied = self.shell.view == subline_ipc::View::Ribbon && self.layout().active_is_empty() && self.drag.is_none() && !self.lifting();
        let mapped = placements.into_iter().map(|(w, _)| w).chain(dialogs.into_iter().map(|(d, _)| d)).collect();
        Some((mapped, active, self.layout().kept() && (moved || emptied)))
    }
}

struct WindowId(u64);

pub fn window_id(window: &Window) -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    window
        .user_data()
        .get_or_insert_threadsafe(|| WindowId(NEXT.fetch_add(1, Ordering::Relaxed)))
        .0
}

#[derive(Default)]
pub struct ClientState {
    pub compositor_state: CompositorClientState,
}

impl ClientData for ClientState {
    fn initialized(&self, _client_id: ClientId) {}
    fn disconnected(&self, _client_id: ClientId, _reason: DisconnectReason) {}
}

fn place(rect: crate::bsp::Rect, at: Point<i32, Logical>) -> Rectangle<i32, Logical> {
    Rectangle::new(at + Point::from((rect.x, rect.y)), (rect.w, rect.h).into())
}

fn overlap(a: &crate::bsp::Rect, b: &crate::bsp::Rect) -> bool {
    a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h
}

/// The ribbon's motion where `p` is: rows other than the current one do not slide sideways.
fn slid(p: &crate::ribbon::Placement, offset: Point<i32, Logical>) -> Point<i32, Logical> {
    Point::from((if p.scrolls { offset.x } else { 0 }, offset.y))
}

pub fn parent_of(window: &Window) -> Option<WlSurface> {
    window.toplevel().and_then(|t| t.parent())
}

impl Subline {
    /// A dialog whose parent is not laid out (another workspace) is not shown.
    fn dialog_placements(&self, placements: &[(Window, crate::ribbon::Placement)], view: Rectangle<i32, Logical>, offset: Point<i32, Logical>) -> Vec<(Window, Point<i32, Logical>)> {
        self.dialogs
            .iter()
            .filter_map(|dialog| {
                let parent = parent_of(dialog)?;
                let (_, p) = placements.iter().find(|(w, _)| w.toplevel().unwrap().wl_surface() == &parent)?;
                let size = dialog.geometry().size;
                let x = (p.x + (p.width - size.w) / 2).clamp(0, (view.size.w - size.w).max(0));
                let mut y = (p.y + (p.height - size.h) / 2).clamp(0, (view.size.h - size.h).max(0));
                // Above the keyboard while it is up, so a dialog's own fields stay in sight.
                if self.on_osk_display()
                    && let Some((_, keys)) = self.osk_rect()
                {
                    y =y.min(keys.loc.y - view.loc.y - offset.y - size.h - 8).max(-offset.y);
                }
                Some((dialog.clone(), view.loc + slid(p, offset) + Point::from((x, y)) - dialog.geometry().loc))
            })
            .collect()
    }

    pub fn dialog_parent_changed(&mut self, window: &Window) {
        let is_dialog = parent_of(window).is_some();
        if is_dialog && self.remove_window_anywhere(window) {
            // A column's size may already be pending for it; a dialog picks its own.
            let toplevel = window.toplevel().unwrap();
            toplevel.with_pending_state(|state| state.size = None);
            if toplevel.is_initial_configure_sent() {
                toplevel.send_pending_configure();
            }
            self.dialogs.push(window.clone());
        } else if !is_dialog && let Some(i) = self.dialogs.iter().position(|d| d == window) {
            self.dialogs.remove(i);
            self.layout_mut().add_window(window.clone(), crate::ribbon::ColumnWidth::Full);
        }
        self.shell_changed();
        self.relayout();
    }

    /// Takes `window` out of whichever grid it is in; the display showing that grid, if any,
    /// sees it go.
    pub fn remove_window_anywhere(&mut self, window: &Window) -> bool {
        let Some(grid) = self.grid_of_window(window) else { return false };
        self.grids.get_mut(grid).remove_window(window);
        if let Some(i) = self.screen_of_grid(grid) {
            self.with_screen(i, |s| s.shell_changed());
        }
        self.grids_prune();
        true
    }
}
