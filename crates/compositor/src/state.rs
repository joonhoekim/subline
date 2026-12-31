use std::{
    ffi::OsString,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Instant,
};

use smithay::{
    desktop::{Space, Window, WindowSurfaceType},
    input::{Seat, keyboard::KeyboardHandle},
    reexports::{
        calloop::{
            EventLoop, Interest, LoopHandle, LoopSignal, Mode, PostAction,
            generic::Generic,
            timer::{TimeoutAction, Timer},
        },
        wayland_protocols::xdg::shell::server::xdg_toplevel,
        wayland_server::{Display, DisplayHandle, protocol::wl_surface::WlSurface},
    },
    utils::{Logical, Point, Rectangle, Size},
    wayland::shell::wlr_layer::Layer,
};

use subline_gesture::Recognizer;

use crate::{bsp::Rect, geom::ToSmithay, ipc::IpcServer, listening::Listening};

pub use subline_geom::Insets;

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
    /// The Wayland display's socket; a restart takes it to pass it on.
    pub listening: Option<Listening>,
    pub display_handle: DisplayHandle,
    pub loop_signal: LoopSignal,
    pub loop_handle: LoopHandle<'static, State>,
    pub vt_request: Option<i32>,
    /// The loop stopped to exec the binary again.
    pub restart_requested: bool,
    /// What the backend can do, set once when it starts.
    pub caps: crate::backend::BackendCaps,
    /// What Smithay keeps of each protocol served.
    pub protocols: crate::protocols::Protocols,

    pub space: Space<Window>,
    pub displays: crate::displays::Displays,
    /// Connected monitors, how each is set up and the arrangements remembered.
    pub outputs: crate::outputs::Outputs,
    /// Toplevels before their first commit, with their client's process: where each goes is
    /// decided then, when its app id is known (`window_first_commit`).
    pub unplaced: Vec<(Window, Option<u32>)>,
    /// Windows with a parent (dialogs): over their parent's column, not columns of their own.
    pub dialogs: Vec<Window>,
    /// Windows covering their whole display wherever their cell shows in the cell view; their
    /// tiles stay as they were underneath.
    pub fullscreen: Vec<Window>,
    /// Windows floating in a corner of their display, out of the grids.
    pub pip: crate::pip::Pip,
    pub drawers: crate::drawer::Drawers,
    pub preset_saves: crate::preset::Saves,
    /// Every grid by number, each display's shown one among them.
    pub grids: crate::grids::Grids,
    pub floating: crate::floating::Floating,
    pub input: crate::input::Input,
    pub ipc: Option<IpcServer>,
    last_focus: Option<(usize, Option<u64>)>,
    /// Each window's title and place as `events` last told them.
    pub told: std::collections::HashMap<u64, crate::open::Told>,

    pub recognizer: Recognizer,
    pub gestures: crate::gesture::Gestures,
    pub rotation: crate::rotation::Turning,
    pub settings: subline_config::Settings,
    pub feedback: crate::feedback::Feedback,
    /// Settings files read with a change, for a test to wait on instead of a clock.
    pub settings_reads: u64,
    pub shell_touch: Option<crate::overview::ShellTouch>,
    /// When the wheel last stepped the volume over the top bar.
    pub top_bar_wheeled: Option<std::time::Instant>,
    /// What the edge zones bound to something done once do, by edge and zone.
    pub edge_bounds: [[Option<crate::action::Bound>; 3]; 4],
    pub accent: crate::accent::Accent,
    /// Night light and the colour filters, and where each display shows them.
    pub color: crate::color::Color,
    pub brightness: crate::brightness::AutoBrightness,
    /// Text size, cursor size and reduced motion.
    pub access: crate::access::Access,
    pub fonts: crate::fonts::Fonts,
    /// What the shell shows of the system.
    pub providers: crate::providers::Providers,
    pub paint: crate::text::Paint,
    pub home: crate::home::Home,
    pub found_sources: crate::found::FoundSources,
    pub perf: crate::perf::Perf,
    pub icons: crate::icons::Icons,
    pub text_inputs: crate::protocols::text_input::TextInputs,
    pub input_method: crate::protocols::input_method::InputMethod,
    pub osk: crate::osk::Osk,
    pub languages: crate::languages::Languages,
    /// How far the view was last lifted for the focused text input's cursor, while there was a
    /// window and a cursor to lift for (IPC tells it).
    pub text_lift: Option<i32>,
    /// The window last tapped or clicked, and how far down its surface: where an app that tells
    /// no cursor is taken to be typing, to lift the view for.
    pub pressed_in: Option<(Window, i32)>,
    pub field: Option<crate::field::Field>,
    pub clipboard: crate::clipboard::Clipboard,
    pub symbols: crate::symbols::Symbols,
    pub hanja: crate::hanja::Hanja,
    pub candidates: crate::candidates::Candidates,
    pub greeter: Option<crate::greeter::Greeter>,
    /// The session as a lock client holds it.
    pub lock: crate::lock::Lock,
    pub looks: crate::looks::Looks,
    pub key_focus: crate::keyboard_focus::KeyFocus,
    /// Fingers held by layer surfaces.
    pub layer_touches: Vec<u32>,
    pub launched: crate::launch::Launched,
    pub notes: crate::notify::Notes,
    /// Windows that asked to come forward and may not, newest first.
    pub attention: Vec<Window>,
    /// The xdg-desktop-portal backend: what apps asked of it, and the way to tell them.
    pub portal: crate::portal::Portal,
    pub session: crate::session::Session,
    pub power: crate::power::Power,
    /// The timers and the stopwatch.
    pub countdowns: crate::countdowns::Countdowns,
    /// The redraw asked for when a time under way next reads differently.
    pub ongoing_wake: crate::ongoing::Wake,
    pub osd: crate::osd::Osd,
    pub cursor: crate::cursor::Cursor,
    /// `--scale`: the built-in panel's scale over `display.scale` and its density.
    pub scale_given: Option<f64>,
    pub input_pad: crate::input_pad::InputPad,
    pub cc_seen: crate::control_center::Seen,
    pub switcher: crate::switcher::Switcher,
    pub window_fades: crate::window_fades::WindowFades,
    /// The screen sharing picker, while it is up or going down.
    pub chooser: crate::chooser::Chooser,
    pub join: crate::control_center::Join,
    pub capture_mode: crate::capture_mode::CaptureMode,
    /// The colour picker, while it is up.
    pub picker: crate::picker::Picker,
    pub edge_mode: crate::edge_mode::EdgeMode,
    /// The tour's card, while a tour is under way.
    pub tour: crate::tour::Tour,
    /// A client's drag and drop under way.
    pub dnd: Option<crate::dnd::AppDrag>,
    pub screencast: crate::screencast::Screencast,
    pub shots: crate::screenshot::Shots,
    /// Copies of displays and windows clients asked for, made at a display's frame.
    pub captures: crate::capture::Captures,
    pub shader: crate::shader::ScreenShader,
    /// Every animation in a frame is read at this one time.
    pub frame: Instant,
    pub frames: crate::frame::Frames,
    pub seat: Seat<Self>,
}

impl Subline {
    pub fn new(
        event_loop: &mut EventLoop<'static, State>,
        display: Display<Self>,
        listening: Listening,
    ) -> Self {
        let dh = display.handle();

        let mut protocols = crate::protocols::Protocols::new(&dh);
        let mut seat = protocols.seat.new_wl_seat(&dh, "seat0");
        // What `Languages` starts from.
        let xkb = smithay::input::keyboard::XkbConfig {
            layout: "us",
            ..Default::default()
        };
        // Key repeat after 500 ms at 30 per second, GNOME's defaults; quick OSK taps on arrows
        // must not reach the delay.
        seat.add_keyboard(xkb, 500, 30).unwrap();
        seat.add_pointer();
        seat.add_touch();

        let socket_name = Self::init_wayland_listener(display, &listening, event_loop);

        let mut state = Self {
            start_time: Instant::now(),
            socket_name,
            listening: Some(listening),
            display_handle: dh,
            loop_signal: event_loop.get_signal(),
            loop_handle: event_loop.handle(),
            vt_request: None,
            restart_requested: false,
            caps: Default::default(),
            protocols,
            space: Space::default(),
            displays: Default::default(),
            outputs: crate::outputs::Outputs::load(),
            unplaced: Vec::new(),
            dialogs: Vec::new(),
            fullscreen: Vec::new(),
            pip: Default::default(),
            drawers: Default::default(),
            preset_saves: Default::default(),
            grids: Default::default(),
            floating: Default::default(),
            input: Default::default(),
            ipc: None,
            last_focus: None,
            told: Default::default(),
            recognizer: Recognizer::new(Default::default()),
            gestures: Default::default(),
            rotation: Default::default(),
            settings: Default::default(),
            feedback: Default::default(),
            settings_reads: 0,
            shell_touch: None,
            top_bar_wheeled: None,
            edge_bounds: Default::default(),
            accent: Default::default(),
            color: Default::default(),
            brightness: Default::default(),
            access: Default::default(),
            fonts: Default::default(),
            providers: Default::default(),
            paint: Default::default(),
            home: Default::default(),
            found_sources: Default::default(),
            perf: Default::default(),
            icons: Default::default(),
            text_inputs: Default::default(),
            text_lift: None,
            pressed_in: None,
            input_method: Default::default(),
            osk: Default::default(),
            languages: Default::default(),
            field: None,
            clipboard: Default::default(),
            symbols: Default::default(),
            hanja: Default::default(),
            candidates: Default::default(),
            greeter: None,
            lock: Default::default(),
            looks: Default::default(),
            key_focus: Default::default(),
            layer_touches: Vec::new(),
            launched: Default::default(),
            notes: Default::default(),
            attention: Vec::new(),
            portal: Default::default(),
            session: Default::default(),
            power: Default::default(),
            countdowns: Default::default(),
            ongoing_wake: Default::default(),
            osd: Default::default(),
            cursor: Default::default(),
            scale_given: None,
            input_pad: Default::default(),
            cc_seen: Default::default(),
            switcher: Default::default(),
            window_fades: Default::default(),
            chooser: Default::default(),
            join: Default::default(),
            capture_mode: Default::default(),
            picker: Default::default(),
            edge_mode: Default::default(),
            tour: Default::default(),
            dnd: None,
            screencast: Default::default(),
            shots: Default::default(),
            captures: Default::default(),
            shader: Default::default(),
            frame: Instant::now(),
            frames: Default::default(),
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

    /// The Wayland display's socket, listening before anything runs so its name can go in the
    /// environment. A restart takes the name back, on the socket the image before passed on
    /// if it did, so the session's environment still holds; the error is why it could not.
    pub fn listen() -> std::io::Result<(Listening, Option<String>)> {
        let again = crate::restart::restarted().map(|name| {
            Listening::display_named(&name, crate::restart::passed_display())
                .map_err(|err| format!("restart: the display name {name} is taken: {err}"))
        });
        match again {
            Some(Ok(listening)) => Ok((listening, None)),
            again => Ok((Listening::display_auto()?, again.and_then(Result::err))),
        }
    }

    fn init_wayland_listener(
        display: Display<Self>,
        listening: &Listening,
        event_loop: &mut EventLoop<State>,
    ) -> OsString {
        let socket_name = listening.name().to_os_string();
        let handle = event_loop.handle();

        handle
            .insert_source(
                listening.source().expect("wayland listening socket"),
                |_, listener, state| {
                    loop {
                        match listener.accept() {
                            Ok((stream, _)) => {
                                match state.display_handle.insert_client(
                                    stream,
                                    Arc::new(crate::protocols::ClientState::default()),
                                ) {
                                    Ok(client) => {
                                        if let Ok(of) =
                                            client.get_credentials(&state.display_handle)
                                        {
                                            state.coming_connected(of.pid as u32);
                                        }
                                    }
                                    Err(err) => tracing::warn!(%err, "a client not taken"),
                                }
                            }
                            Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => break,
                            Err(err) => {
                                tracing::warn!(%err, "wayland accept");
                                break;
                            }
                        }
                    }
                    Ok(PostAction::Continue)
                },
            )
            .expect("wayland listening socket");

        handle
            .insert_source(
                Generic::new(display, Interest::READ, Mode::Level),
                |_, display, state| {
                    // Safety: the display is never dropped while the source is alive.
                    unsafe {
                        display.get_mut().dispatch_clients(&mut state.sub).unwrap();
                    }
                    state.dnd_check();
                    state.lock_check_client();
                    state.clipboard_check();
                    // Replies (a roundtrip's callback) must go out even when no frame is drawn.
                    state.flush_clients();
                    Ok(PostAction::Continue)
                },
            )
            .unwrap();

        socket_name
    }

    /// The display at hand's viewport: the rectangle of the space it shows.
    pub fn viewport(&self) -> Option<Rectangle<i32, Logical>> {
        let output = self.current_output().or(self.main_output())?;
        self.space.output_geometry(output)
    }

    /// What the shell keeps of each side of the display at hand.
    pub fn insets(&self) -> Insets {
        self.current_output().or(self.main_output()).map_or(
            Insets {
                top: self.top_bar_reserve(),
                ..Default::default()
            },
            |o| self.insets_of(o),
        )
    }

    /// The bottom edge's band on the display at hand.
    pub fn band(&self) -> i32 {
        self.current_output()
            .or(self.main_output())
            .map_or(0, |o| self.bottom_band(o))
    }

    /// What the shell keeps of each side of display `output`.
    pub fn insets_of(&self, output: &smithay::output::Output) -> Insets {
        let layers = self.layer_insets_of(output);
        Insets {
            top: self.top_bar_reserve() + layers.top,
            bottom: layers.bottom.max(self.osk_room_of(output)),
            ..layers
        }
    }

    /// Logical pixels for `mm` on the display at hand.
    pub fn mm(&self, mm: f64) -> f64 {
        let Some(output) = self.current_output().or(self.main_output()) else {
            return 0.0;
        };
        mm * self.px_per_mm(output)
    }

    /// Logical pixels in a millimetre on display `output`.
    pub fn px_per_mm(&self, output: &smithay::output::Output) -> f64 {
        self.space.output_geometry(output).map_or(0.0, |v| {
            let (long, short) = crate::displays::size_mm(output);
            let across = if v.size.w >= v.size.h {
                long.max(short)
            } else {
                long.min(short)
            };
            v.size.w as f64 / across
        })
    }

    /// How far up from the bottom of display `output` a touch is the bottom edge's, in whole
    /// logical px, as the recognizer measures it there; none where no touchscreen lies.
    pub fn bottom_band(&self, output: &smithay::output::Output) -> i32 {
        let config = &self.recognizer.config;
        let touch = self
            .displays
            .index(output)
            .is_some_and(|i| self.touch_displays().contains(&i));
        match self.space.output_geometry(output) {
            Some(v) if config.edges && touch => {
                let (long, short) = crate::displays::size_mm(output);
                let tall = if v.size.w >= v.size.h {
                    long.min(short)
                } else {
                    long.max(short)
                };
                (config.edge_mm * v.size.h as f64 / tall).ceil() as i32
            }
            _ => 0,
        }
    }

    pub fn wake_at(&self, at: Instant) {
        let _ = self
            .loop_handle
            .insert_source(Timer::from_deadline(at), |_, _, state| {
                state.request_redraw();
                TimeoutAction::Drop
            });
    }

    /// Whether the grid at hand has a tile, with its window or waiting for it.
    pub fn has_windows(&self) -> bool {
        self.layout().tiles().next().is_some()
    }

    /// A turn counts from its request, before the frame that starts it.
    pub fn is_animating(&self) -> bool {
        self.displays_animating()
            || self.surfaces_animating()
            || self.color_fading()
            || self.rotation.turning
            || self.rotation.request.is_some()
    }

    pub fn keyboard(&self) -> KeyboardHandle<Self> {
        self.seat.get_keyboard().unwrap()
    }

    /// Where `window` was last pressed, as a cursor there: for an app that tells none.
    fn pressed_cursor(&self, window: &Window) -> Option<Rectangle<i32, Logical>> {
        let (pressed, y) = self.pressed_in.as_ref().filter(|(w, _)| w == window)?;
        let line = PRESSED_LINE.min(pressed.geometry().size.h);
        Some(Rectangle::new((0, y - line / 2).into(), (1, line).into()))
    }

    /// Where `window`'s surface begins in the space, including any client-drawn shadow.
    pub fn surface_origin(&self, window: &Window) -> Option<Point<i32, Logical>> {
        crate::render::tile_view(&self.space, window).map(|tile| tile.origin.to_i32_round())
    }

    /// Client-drawn shadows reach into neighboring columns and some clients take input there,
    /// so only the content geometry counts.
    pub fn window_at(&self, pos: Point<f64, Logical>) -> Option<Window> {
        self.space
            .elements()
            .rev()
            .filter(|w| !self.pip.has(w) && !self.drawer_owns(w))
            .find(|w| tile_geometry(&self.space, w).is_some_and(|g| g.to_f64().contains(pos)))
            .cloned()
    }

    /// Where the topmost window at `pos` shows: no further than its tile.
    pub fn window_rect_at(&self, pos: Point<f64, Logical>) -> Option<Rectangle<i32, Logical>> {
        self.space
            .elements()
            .rev()
            .filter_map(|w| tile_geometry(&self.space, w))
            .find(|g| g.to_f64().contains(pos))
    }

    /// The client surface at `pos` as drawn in the cell view: the overlay layer, picture in
    /// picture, the top layer, the windows (popups first), layer surfaces under them; while
    /// locked only lock surfaces.
    pub fn surface_under(
        &self,
        pos: Point<f64, Logical>,
    ) -> Option<(WlSurface, Point<f64, Logical>)> {
        if self.lock.locked() {
            return self.lock_surface_under(pos);
        }
        let top: &[Layer] = if self.layers_over(pos).contains(&Layer::Top) {
            &[Layer::Top]
        } else {
            &[]
        };
        let over = self
            .layer_surface_under(pos, &[Layer::Overlay])
            .or_else(|| self.pip_surface_under(pos));
        if over.is_none() && self.drawer_at(pos).is_some() {
            return self.drawer_surface_under(pos);
        }
        over.or_else(|| self.layer_surface_under(pos, top))
            .or_else(|| self.window_surface_under(pos))
            .or_else(|| self.layer_surface_under(pos, crate::layers::UNDER_WINDOWS))
    }

    /// Where the pointer is over a client: in the cell view whatever is drawn there, in home and
    /// the overview only layer surfaces above the shell and picture in picture; nothing over
    /// the greeter.
    pub fn pointer_under(
        &self,
        pos: Point<f64, Logical>,
    ) -> Option<(WlSurface, Point<f64, Logical>)> {
        match self.modal() {
            Some(crate::surfaces::ModalKind::Greeter) => None,
            Some(crate::surfaces::ModalKind::Lock) => self.lock_surface_under(pos),
            None if self.desk_at(pos).shell.view == subline_ipc::View::Cell => {
                self.surface_under(pos)
            }
            None => {
                let over = self
                    .layer_surface_under(pos, &[Layer::Overlay])
                    .or_else(|| self.pip_surface_under(pos));
                if over.is_none() && self.drawer_at(pos).is_some() {
                    return self.drawer_surface_under(pos);
                }
                over.or_else(|| self.layer_surface_under(pos, self.layers_over(pos)))
            }
        }
    }

    fn window_surface_under(
        &self,
        pos: Point<f64, Logical>,
    ) -> Option<(WlSurface, Point<f64, Logical>)> {
        let under = |w: &Window, surfaces| {
            let tile = crate::render::tile_view(&self.space, w)?;
            if tile.scale == 1.0 {
                let (surface, at) = w.surface_under(pos - tile.origin, surfaces)?;
                return Some((surface, tile.origin + at.to_f64()));
            }
            let local = (pos - tile.origin).downscale(tile.scale);
            let (surface, at) = w.surface_under(local, surfaces)?;
            // Smithay subtracts this origin from the pointer's position at each event.
            Some((surface, pos - (local - at.to_f64())))
        };
        // Popups may lie outside their window's tile.
        let popup = self
            .space
            .elements()
            .rev()
            .filter(|w| !self.pip.has(w) && !self.drawer_owns(w))
            .find_map(|w| under(w, WindowSurfaceType::POPUP));
        popup.or_else(|| {
            let window = self.window_at(pos)?;
            under(
                &window,
                WindowSurfaceType::TOPLEVEL | WindowSurfaceType::SUBSURFACE,
            )
        })
    }

    pub fn window_for_surface(&self, surface: &WlSurface) -> Option<Window> {
        self.all_windows()
            .chain(self.unplaced.iter().map(|(w, _)| w))
            .chain(&self.dialogs)
            .chain(self.pip.windows())
            .chain(self.drawers.windows())
            .find(|w| w.toplevel().unwrap().wl_surface() == surface)
            .cloned()
    }

    /// Lays out every display's grid around its view, then gives the keyboard to the focused
    /// window of the display at hand.
    pub fn relayout(&mut self) {
        self.request_redraw();
        self.home_drawer_check();
        self.fullscreen_settle();
        self.floating.retain_tiles(&self.grids);
        self.arrange_displays();
        self.mirrors_follow();
        self.layers_arrange();
        self.lock_configure();
        self.output_management_changed();
        if self.displays.list.is_empty() {
            self.verify_invariants();
            return;
        }
        let current = self.current_output().cloned();
        // Windows tell their scale apart only while there are several displays, and once after.
        let several = self.displays.list.len() > 1;
        let rescale = std::mem::replace(&mut self.displays.several, several) || several;
        let mut mapped: Vec<Window> = Vec::new();
        let mut focus = None;
        let mut moved = Vec::new();
        for output in self.displays.outputs() {
            let here = current.as_ref() == Some(&output);
            let Some(Laid::Done(Done {
                mapped: laid,
                active,
                went,
            })) = self.with_display(&output, |s| s.layout_here(here, rescale, true))
            else {
                continue;
            };
            mapped.extend(laid);
            if here {
                focus = active;
            }
            if went {
                moved.push(output);
            }
        }
        mapped.extend(self.pip.windows().cloned());
        mapped.extend(self.drawers_place());
        // A window that was a tile and is one no more (a dialog once its parent is known, one
        // taken into a drawer, shown or not, or a picture in picture) is cut to no tile.
        for window in mapped.iter().chain(self.drawers.windows()) {
            if self.grid_of_window(window).is_none() {
                set_tile_cut(window, None);
            }
        }
        let stale: Vec<_> = self
            .space
            .elements()
            .filter(|e| !mapped.contains(e))
            .cloned()
            .collect();
        for window in stale {
            self.space.unmap_elem(&window);
        }
        self.pip_place();
        self.layouts_changed();

        let focus_key = (self.layout().current_cell(), focus.as_ref().map(window_id));
        if self.last_focus != Some(focus_key) {
            self.last_focus = Some(focus_key);
            self.pip_take_keys(None);
            self.drawer_take_keys(None);
            self.home_to(None);
            self.emit(subline_ipc::Event::FocusChanged {
                cell: subline_ipc::CellAt::of(focus_key.0, self.layout().grid()),
                window: focus_key.1,
            });
        }

        self.windows_told(None);
        self.switcher.focused(focus.as_ref());
        self.key_focus.window = focus.map(|w| w.toplevel().unwrap().wl_surface().clone());
        self.keyboard_focus_update();
        self.session_changed();
        for output in moved {
            self.with_display(&output, |s| s.home_gives_way());
        }
        self.verify_invariants();
    }

    /// Moves every display's windows to where its motion has them this frame. What windows are
    /// told and what is told about them (sizes, focus, scale, IPC, the session) follow the
    /// model in `relayout`; a model changed without one gets one here.
    pub fn reposition(&mut self) {
        let current = self.current_output().cloned();
        for output in self.displays.outputs() {
            let here = current.as_ref() == Some(&output);
            if let Some(Laid::RestMoved) =
                self.with_display(&output, |s| s.layout_here(here, false, false))
            {
                self.relayout();
                return;
            }
        }
        self.layouts_changed();
        self.verify_invariants();
    }

    /// How the cells go home after a move that no finger threw: `moves.easing`.
    fn cell_settle(&self) -> crate::motion::Settle {
        let spring = crate::motion::Settle::Spring(self.recognizer.config.spring_omega);
        match crate::motion::named_curve(
            self.settings.choice("moves.easing"),
            self.settings.text("moves.curve"),
        ) {
            Some(curve) => crate::motion::Settle::Ease(crate::motion::Ease {
                curve,
                seconds: self.settings.number("moves.duration_ms") / 1000.0,
            }),
            None => spring,
        }
    }

    /// The display at hand's grid laid out around its view. Only the display with the keyboard
    /// (`here`) shows a window active. Without `commit` only the windows move.
    fn layout_here(&mut self, here: bool, rescale: bool, commit: bool) -> Laid {
        let Some(view) = self.viewport() else {
            return Laid::Done(Done::default());
        };
        let insets = self.insets();
        let cell_view = self.desk().shell.view == subline_ipc::View::Cell;
        let covered = cell_view
            && self
                .layout()
                .active_window()
                .is_some_and(|a| self.fullscreen.contains(a));
        if commit {
            self.recognizer_follow(here, view, covered);
        }
        let area = insets.area(view.size.w, view.size.h);
        let gaps = crate::layout::Gaps {
            tile: self.mm(self.settings.number("tiles.gap_mm")).round() as i32,
            edge: self.mm(self.settings.number("tiles.edge_gap_mm")).round() as i32,
        };
        self.layout_mut().set_gaps(gaps);
        let grid = self.grid_at_hand();
        let layout = self.grids.get_mut(grid);
        self.floating.place(layout, area);
        let tiles: Vec<_> = layout
            .arrange_with(view.size.w, view.size.h, area, |t| self.floating.rect(t))
            .into_iter()
            .map(|(t, p)| (t.clone(), p))
            .collect();
        let mut placements: Vec<_> = tiles
            .iter()
            .filter_map(|(t, p)| Some((t.window()?.clone(), *p)))
            .collect();
        self.desk_mut().fullscreen_laid = cell_view;
        let keys = self
            .current_output()
            .cloned()
            .map_or(0, |o| self.osk_room_of(&o));
        for (_, p) in placements
            .iter_mut()
            .filter(|(w, _)| cell_view && self.fullscreen.contains(w))
        {
            // Its cell's whole view, over the top bar and what layers keep clear, down to the
            // keyboard typed into it.
            (p.x, p.y, p.width, p.height) = (
                p.cell.x - area.x,
                p.cell.y - area.y,
                view.size.w,
                view.size.h - keys,
            );
        }
        let active = self.layout().active_window().cloned();
        let cell = self.layout().current_cell();

        let now = Instant::now();
        let Some(Rested { moved, follow }) = self.rest_follow(view, now, commit) else {
            return Laid::RestMoved;
        };
        self.dock_fade_tick(now);
        let mut offset = Point::from((
            self.desk().scene.motion.0.value(now).round() as i32,
            self.desk().scene.motion.1.value(now).round() as i32,
        ));
        let slide = offset.y;
        offset.y -= self.text_lift_for(&placements, view, offset);
        if commit {
            tracing::debug!(
                grid = self.grid_at_hand(),
                cell,
                cells = self.layout().cells().len(),
                tiles = self.layout().cells()[cell].windows().len(),
                placements = ?placements.iter().map(|(_, p)| (p.x, p.width)).collect::<Vec<_>>(),
                "relayout"
            );
        }

        let dialogs = self.dialog_placements(&placements, view, insets, slide);
        self.desk_mut().scene.cells = placements
            .iter()
            .map(|(w, p)| (w.clone(), place(p.cell, view.loc + offset)))
            .collect();
        let carded = tiles
            .iter()
            .filter_map(|(t, p)| Some((t, p, &self.coming(t.id())?.card)))
            .map(|(t, p, card)| crate::launch::Carded {
                id: t.id(),
                floating: self.floating.rect(t).is_some(),
                app: card.app.trim_end_matches(".desktop").to_owned(),
                name: card.name.clone(),
                rect: Rectangle::new(
                    view.loc + offset + Point::from((p.x, p.y)),
                    (p.width, p.height).into(),
                ),
                cell: place(p.cell, view.loc + offset),
                waiting: t.window().is_none(),
            })
            .collect();
        self.desk_mut().scene.comings = carded;
        let (rows, columns) = self.layout().grid();
        let (ar, ac) = self.layout().cell_of(cell);
        self.desk_mut().scene.grid_cells = (0..rows * columns)
            .map(|i| {
                let (r, c) = self.layout().cell_of(i);
                let loc = (
                    (c as i32 - ac as i32) * view.size.w + area.x,
                    (r as i32 - ar as i32) * view.size.h + area.y,
                );
                Rectangle::new(
                    view.loc + offset + Point::from(loc),
                    (area.w, area.h).into(),
                )
            })
            .collect();
        match follow {
            Some(jump) => {
                let rest = Rectangle::new(
                    view.loc + Point::from((area.x, area.y)),
                    (area.w, area.h).into(),
                );
                self.overview_follow(jump, rest.to_f64());
            }
            None if commit => self.desk_mut().scene.overview.landing = false,
            None => {}
        }

        if commit {
            self.configure_tiles(
                &placements,
                here.then_some(active.as_ref()).flatten(),
                cell_view,
                rescale,
            );
        }
        for (window, p) in &placements {
            self.space.map_element(
                window.clone(),
                view.loc + offset + Point::from((p.x, p.y)),
                false,
            );
        }
        for window in self
            .layout()
            .maximized_windows()
            .cloned()
            .collect::<Vec<_>>()
        {
            self.space.raise_element(&window, false);
        }
        for window in self.floating.windows() {
            if placements.iter().any(|(w, _)| w == window) {
                self.space.raise_element(window, false);
            }
        }
        for (window, _) in placements
            .iter()
            .filter(|(w, _)| cell_view && self.fullscreen.contains(w))
        {
            self.space.raise_element(window, false);
        }
        if commit {
            configure_dialogs(&dialogs, area);
        }
        for (dialog, loc) in &dialogs {
            self.space.map_element(dialog.clone(), *loc, true);
        }
        let active = dialogs
            .iter()
            .rev()
            .map(|(d, _)| d)
            .find(|d| {
                active.as_ref().is_some_and(|a| {
                    parent_of(d).as_ref() == Some(a.toplevel().unwrap().wl_surface())
                })
            })
            .cloned()
            .or(active);

        let screen = Rect::new(0, 0, view.size.w, view.size.h);
        let visible = match covered {
            true => 1,
            false => tiles
                .iter()
                .filter(|(_, p)| p.rect().overlaps(&screen))
                .count(),
        };
        self.highlight_update(visible);

        let emptied = self.desk().shell.view == subline_ipc::View::Cell
            && self.layout().active_is_empty()
            && self.gestures.drag.is_none()
            && !self.lifting();
        let mapped = placements
            .into_iter()
            .map(|(w, _)| w)
            .chain(dialogs.into_iter().map(|(d, _)| d))
            .collect();
        Laid::Done(Done {
            mapped,
            active,
            went: moved || emptied,
        })
    }

    /// The recognizer told this display's size and how far down its top edge reaches: the touch
    /// display's, or with the keyboard on none of them, the one laid out for the keyboard.
    fn recognizer_follow(&mut self, here: bool, view: Rectangle<i32, Logical>, covered: bool) {
        let keyboard_touch = self
            .keyboard_index()
            .is_some_and(|k| self.touch_displays().contains(&k));
        if !self.on_touch_display() || !(here || !keyboard_touch) {
            return;
        }
        let (long, short) = self.current_output().map_or(
            subline_gesture::Config::default().screen_mm,
            crate::displays::size_mm,
        );
        let (long, short) = (long.max(short), long.min(short));
        let screen = if view.size.w >= view.size.h {
            (long, short)
        } else {
            (short, long)
        };
        // A tap anywhere on the top bar is the shell's, with a millimetre to spare; over a
        // fullscreen window there is no top bar to tap.
        let top_bar = if covered { 0 } else { self.top_bar_reserve() };
        let top_edge = self
            .recognizer
            .config
            .edge_mm
            .max(top_bar as f64 * screen.1 / view.size.h as f64 + 1.0);
        self.recognizer.set_screen(screen, top_edge);
    }

    /// Where the view rests now against where it last did: a different place moves the view's
    /// motion by the jump, so the windows go there from where they were drawn. None without
    /// `commit` when the place changed, which only a relayout may take up.
    fn rest_follow(
        &mut self,
        view: Rectangle<i32, Logical>,
        now: Instant,
        commit: bool,
    ) -> Option<Rested> {
        let cell = self.layout().current_cell();
        let (row, column) = self.layout().cell_of(cell);
        let rest = crate::displays::Rest {
            column,
            row,
            cell,
            grid: self.layout().grid(),
        };
        if !commit && self.desk().last_rest != Some(rest) {
            return None;
        }
        let last = self.desk_mut().last_rest.replace(rest);
        let mut moved = false;
        let mut jump = None;
        if let Some(old) = last
            && old.grid == rest.grid
        {
            moved = old.cell != cell;
            let x = (column as f64 - old.column as f64) * view.size.w as f64;
            let y = (row as f64 - old.row as f64) * view.size.h as f64;
            if x != 0.0 || y != 0.0 {
                let settle = self.cell_settle();
                self.desk_mut().scene.motion.0.shift_by(x, now, settle);
                self.desk_mut().scene.motion.1.shift_by(y, now, settle);
            }
            jump = Some((x, y));
        }
        let follow = match jump {
            _ if !commit => None,
            Some(jump) if last != Some(rest) => Some(Some(jump)),
            Some(_) => None,
            None => Some(None),
        };
        Some(Rested { moved, follow })
    }

    /// How far (px) the windows rise so the focused text cursor clears the on-screen keyboard,
    /// with `keyboard.adjust` at pan; laid out display by display, only the keyboard's (or any,
    /// while it shows on none) says.
    fn text_lift_for(
        &mut self,
        placements: &[(Window, crate::layout::Placement)],
        view: Rectangle<i32, Logical>,
        offset: Point<i32, Logical>,
    ) -> i32 {
        if self.on_osk_display() || self.osk_shown().is_none() {
            self.text_lift = None;
        }
        if self.on_osk_display()
            && self
                .settings
                .chosen::<subline_config::KeyboardAdjust>("keyboard.adjust")
                == subline_config::KeyboardAdjust::Pan
            && let (Some(focus), Some((_, told))) =
                (self.text_inputs.focus().cloned(), self.text_inputs.active())
            && let Some((window, p)) = placements
                .iter()
                .find(|(w, _)| w.toplevel().unwrap().wl_surface() == &focus)
            && let Some(cursor) = told.or_else(|| self.pressed_cursor(window))
        {
            let origin_y = view.loc.y + offset.y + p.y - window.geometry().loc.y;
            // A cursor outside the window (a terminal looking back in its history) is lifted no
            // further than the window's own bottom: more would not bring it into sight.
            let geometry = window.geometry();
            let bottom = (cursor.loc.y + cursor.size.h)
                .clamp(geometry.loc.y, geometry.loc.y + geometry.size.h);
            let lift = self.osk_shift(origin_y + bottom).round() as i32;
            self.text_lift = Some(lift);
            return lift;
        }
        0
    }

    /// Each tile told its size and states (tiled on every side, or fullscreen; activated for
    /// `active`), and the scale to draw at when windows tell displays apart.
    fn configure_tiles(
        &mut self,
        placements: &[(Window, crate::layout::Placement)],
        active: Option<&Window>,
        cell_view: bool,
        rescale: bool,
    ) {
        for (window, p) in placements {
            let toplevel = window.toplevel().unwrap();
            let full = cell_view && self.fullscreen.contains(window);
            let tile: Size<i32, Logical> = (p.width, p.height).into();
            // An app drawing no smaller than its minimum is asked for that and cut to its tile.
            let (min, _) = crate::pip::limits(window);
            let laid = if full {
                tile
            } else {
                (tile.w.max(min.0), tile.h.max(min.1)).into()
            };
            set_tile_cut(window, (!full).then_some(tile));
            let suspended = self.suspended_placed(window);
            let size = Some(laid);
            let resized = toplevel.is_initial_configure_sent()
                && toplevel.with_pending_state(|s| s.size) != size;
            toplevel.with_pending_state(|state| {
                state.size = size;
                let tiled = [
                    xdg_toplevel::State::TiledLeft,
                    xdg_toplevel::State::TiledRight,
                    xdg_toplevel::State::TiledTop,
                    xdg_toplevel::State::TiledBottom,
                ];
                let shown = tiled.map(|s| (s, !full)).into_iter().chain([
                    (xdg_toplevel::State::Fullscreen, full),
                    (xdg_toplevel::State::Activated, active == Some(window)),
                ]);
                for (s, on) in shown {
                    if on {
                        state.states.set(s);
                    } else {
                        state.states.unset(s);
                    }
                }
                crate::suspended::set_suspended(window, state, suspended);
            });
            if toplevel.is_initial_configure_sent() {
                toplevel.send_pending_configure();
            }
            if resized && !full && !crate::floating::is_floating(window) {
                self.window_resized(window);
            }
            if rescale && let Some(output) = self.current_output().cloned() {
                crate::protocols::fractional_scale::tell_scale(
                    window,
                    output.current_scale().fractional_scale(),
                );
            }
        }
    }
}

/// What laying out a display's grid gave.
enum Laid {
    /// Only moving the windows, the view's resting place was found changed: the model wants a
    /// relayout.
    RestMoved,
    Done(Done),
}

#[derive(Default)]
struct Done {
    mapped: Vec<Window>,
    /// The window that would have the keyboard.
    active: Option<Window>,
    /// The current cell changed or emptied.
    went: bool,
}

/// What the view's rest changed: whether it went to another cell, and what the overview follows
/// (the jump since the last rest, or None to land fresh); none to follow without `commit`.
struct Rested {
    moved: bool,
    follow: Option<Option<(f64, f64)>>,
}

/// Dialogs told the work area as their bounds, and to shrink to it when theirs is bigger (a file
/// chooser remembering a bigger screen's); bounds alone only shape the first configure.
fn configure_dialogs(dialogs: &[(Window, Point<i32, Logical>)], area: Rect) {
    for (dialog, _) in dialogs {
        let toplevel = dialog.toplevel().unwrap();
        let size = dialog.geometry().size;
        toplevel.with_pending_state(|state| {
            state.bounds = Some((area.w, area.h).into());
            if size.w > area.w || size.h > area.h {
                state.size = Some((size.w.min(area.w), size.h.min(area.h)).into());
            }
        });
        if toplevel.is_initial_configure_sent() {
            toplevel.send_pending_configure();
        }
    }
}

struct WindowId(u64);

/// A sender from any thread whose messages `f` takes on the event loop. Should the loop not take
/// the channel, what is sent is dropped.
pub fn to_loop<T: 'static>(
    handle: &LoopHandle<'static, State>,
    mut f: impl FnMut(&mut State, T) + 'static,
) -> smithay::reexports::calloop::channel::Sender<T> {
    use smithay::reexports::calloop::channel;
    let (tx, rx) = channel::channel();
    let inserted = handle.insert_source(rx, move |event, _, state| {
        if let channel::Event::Msg(message) = event {
            f(state, message);
        }
    });
    if let Err(err) = inserted {
        tracing::warn!(err = %err.error, "a channel the loop did not take");
    }
    tx
}

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

pub fn window_id(window: &Window) -> u64 {
    window
        .user_data()
        .get_or_insert_threadsafe(|| WindowId(NEXT_ID.fetch_add(1, Ordering::Relaxed)))
        .0
}

/// The window's id if it has been given one; asking does not give it one.
pub fn window_id_given(window: &Window) -> Option<u64> {
    window.user_data().get::<WindowId>().map(|id| id.0)
}

/// An id for a tile with no window yet; the window that comes into it takes it
/// (`window_id_take`).
pub fn tile_id() -> u64 {
    NEXT_ID.fetch_add(1, Ordering::Relaxed)
}

/// `window` is known by `id` from now on, if it has not been asked its id before.
pub fn window_id_take(window: &Window, id: u64) -> bool {
    window
        .user_data()
        .get_or_insert_threadsafe(|| WindowId(id))
        .0
        == id
}

/// The app id the window's client gave, if it gave one.
pub fn window_app_id(window: &Window) -> Option<String> {
    toplevel_data(window, |data| data.app_id.clone())
}

pub fn window_title(window: &Window) -> Option<String> {
    toplevel_data(window, |data| data.title.clone())
}

fn toplevel_data<T>(
    window: &Window,
    f: impl FnOnce(&smithay::wayland::shell::xdg::XdgToplevelSurfaceRoleAttributes) -> T,
) -> T {
    let toplevel = window.toplevel().expect("windows here are xdg toplevels");
    smithay::wayland::compositor::with_states(toplevel.wl_surface(), |states| {
        f(&states
            .data_map
            .get::<smithay::wayland::shell::xdg::XdgToplevelSurfaceData>()
            .expect("a toplevel's role data")
            .lock()
            .unwrap())
    })
}

fn place(rect: Rect, at: Point<i32, Logical>) -> Rectangle<i32, Logical> {
    let rect = rect.to_smithay();
    Rectangle::new(at + rect.loc, rect.size)
}

struct TileCut(std::cell::Cell<Option<Size<i32, Logical>>>);

fn set_tile_cut(window: &Window, cut: Option<Size<i32, Logical>>) {
    window
        .user_data()
        .insert_if_missing(|| TileCut(std::cell::Cell::new(None)));
    window.user_data().get::<TileCut>().unwrap().0.set(cut);
}

/// The tile `window` is laid out in, which it is cut to; none for one that is no tile or
/// covers its display.
pub fn tile_cut(window: &Window) -> Option<Size<i32, Logical>> {
    window.user_data().get::<TileCut>().and_then(|c| c.0.get())
}

/// A line's height around where an app that tells no cursor was pressed.
const PRESSED_LINE: i32 = 24;

/// Where `window` shows in the space after clipping or scaling to its tile.
pub fn tile_geometry(space: &Space<Window>, window: &Window) -> Option<Rectangle<i32, Logical>> {
    crate::render::tile_view(space, window).map(|tile| tile.geometry)
}

struct MinSize(std::cell::Cell<(i32, i32)>);

/// Whether `window`'s app asked for another minimum size since last seen: its tile may have to grow.
pub fn min_size_changed(window: &Window) -> bool {
    let (min, _) = crate::pip::limits(window);
    window
        .user_data()
        .insert_if_missing(|| MinSize(std::cell::Cell::new((0, 0))));
    window.user_data().get::<MinSize>().unwrap().0.replace(min) != min
}

struct DialogSize(std::cell::Cell<Size<i32, Logical>>);

/// Whether `dialog` drew at another size than when last asked: it is placed by its size.
pub fn dialog_resized(dialog: &Window) -> bool {
    let size = dialog.geometry().size;
    dialog
        .user_data()
        .insert_if_missing(|| DialogSize(std::cell::Cell::new(Size::default())));
    dialog
        .user_data()
        .get::<DialogSize>()
        .unwrap()
        .0
        .replace(size)
        != size
}

pub fn parent_of(window: &Window) -> Option<WlSurface> {
    window.toplevel().and_then(|t| t.parent())
}

impl Subline {
    /// In the middle of what the shell leaves of the display (and above the keyboard while it is
    /// up), whatever tile its parent has; one too big for it shows its top left. A dialog whose
    /// parent is not laid out (another cell) is not shown. `slide`: the cells' slide.
    fn dialog_placements(
        &self,
        placements: &[(Window, crate::layout::Placement)],
        view: Rectangle<i32, Logical>,
        insets: Insets,
        slide: i32,
    ) -> Vec<(Window, Point<i32, Logical>)> {
        let area = insets.area(view.size.w, view.size.h);
        let keys = self
            .on_osk_display()
            .then(|| self.osk_rect())
            .flatten()
            .map(|(_, keys)| keys.loc.y - view.loc.y - 8);
        let bottom = keys.map_or(area.bottom(), |k| k.min(area.bottom()));
        self.dialogs
            .iter()
            .filter_map(|dialog| {
                let parent = parent_of(dialog)?;
                placements
                    .iter()
                    .find(|(w, _)| w.toplevel().unwrap().wl_surface() == &parent)?;
                let size = dialog.geometry().size;
                let x = area.x + ((area.w - size.w) / 2).max(0);
                let y = area.y + ((bottom - area.y - size.h) / 2).max(0);
                Some((dialog.clone(), view.loc + Point::from((x, y + slide))))
            })
            .collect()
    }

    /// The window `window` sits over, if it is a dialog: where it is drawn follows that one's.
    pub fn dialog_parent(&self, window: &Window) -> Option<Window> {
        let parent = parent_of(window).filter(|_| self.dialogs.contains(window))?;
        self.all_windows()
            .find(|w| w.toplevel().unwrap().wl_surface() == &parent)
            .cloned()
    }

    /// The grid `window` is drawn with: its own, or its dialog parent's.
    pub fn drawn_grid(&self, window: &Window) -> Option<usize> {
        self.grid_of_window(window)
            .or_else(|| self.grid_of_window(&self.dialog_parent(window)?))
    }

    pub fn dialog_parent_changed(&mut self, window: &Window) {
        let is_dialog = parent_of(window).is_some();
        if is_dialog && (self.remove_window_anywhere(window) || self.drawer_drop(window)) {
            // A tile's size may already be pending for it; a dialog picks its own.
            let toplevel = window.toplevel().unwrap();
            toplevel.with_pending_state(|state| state.size = None);
            if toplevel.is_initial_configure_sent() {
                toplevel.send_pending_configure();
            }
            self.dialogs.push(window.clone());
        } else if !is_dialog && let Some(i) = self.dialogs.iter().position(|d| d == window) {
            self.dialogs.remove(i);
            self.layout_mut().add_window(window.clone());
        }
        self.shell_changed();
        self.relayout();
    }

    /// Takes `window` out of whichever grid it is in and lays out anew; the display showing that
    /// grid, if any, sees it go and its other windows spring to their places.
    pub fn remove_window_anywhere(&mut self, window: &Window) -> bool {
        let Some(grid) = self.grid_of_window(window) else {
            return false;
        };
        self.tiles_change(grid, |s| {
            s.grids.get_mut(grid).remove_window(window);
            if let Some(i) = s.display_of_grid(grid) {
                s.with_display_at(i, |s| s.shell_changed());
            }
            s.grids_prune();
            s.relayout();
        });
        true
    }
}
