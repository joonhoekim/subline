use std::{
    os::{fd::AsRawFd, unix::net::UnixStream},
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
    thread::JoinHandle,
};

use smithay::input::keyboard::xkb;
use smithay_client_toolkit::{
    activation::{ActivationHandler, ActivationState, RequestData},
    compositor::{CompositorHandler, CompositorState, Region},
    delegate_registry,
    output::{OutputHandler, OutputState},
    registry::{ProvidesRegistryState, RegistryState},
    registry_handlers,
    seat::{Capability, SeatHandler, SeatState, touch::TouchHandler},
    shell::{
        WaylandSurface,
        xdg::{
            XdgPositioner, XdgShell, XdgSurface,
            popup::{Popup, PopupConfigure, PopupHandler},
            window::{Window, WindowConfigure, WindowDecorations, WindowHandler},
        },
    },
    shm::{Shm, ShmHandler, slot::SlotPool},
};
use wayland_client::{
    Connection, QueueHandle,
    globals::registry_queue_init,
    protocol::{
        wl_callback, wl_keyboard, wl_output, wl_pointer, wl_seat, wl_shm, wl_surface, wl_touch,
    },
};
use wayland_protocols::wp::fractional_scale::v1::client::{
    wp_fractional_scale_manager_v1::WpFractionalScaleManagerV1,
    wp_fractional_scale_v1::{self, WpFractionalScaleV1},
};
use wayland_protocols::wp::pointer_gestures::zv1::client::{
    zwp_pointer_gesture_hold_v1::{self, ZwpPointerGestureHoldV1},
    zwp_pointer_gesture_pinch_v1::{self, ZwpPointerGesturePinchV1},
    zwp_pointer_gesture_swipe_v1::{self, ZwpPointerGestureSwipeV1},
    zwp_pointer_gestures_v1::{self, ZwpPointerGesturesV1},
};
use wayland_protocols::wp::presentation_time::client::{
    wp_presentation::WpPresentation,
    wp_presentation_feedback::{self, WpPresentationFeedback},
};
pub use wayland_protocols::wp::text_input::zv3::client::zwp_text_input_v3::{
    ContentHint, ContentPurpose,
};
use wayland_protocols::wp::text_input::zv3::client::{
    zwp_text_input_manager_v3::{self, ZwpTextInputManagerV3},
    zwp_text_input_v3::{self, ChangeCause, ZwpTextInputV3},
};
use wayland_protocols::wp::viewporter::client::{
    wp_viewport::WpViewport, wp_viewporter::WpViewporter,
};
use wayland_protocols::xdg::shell::client::xdg_positioner;

/// What the compositor typed into this window: text-input-v3 text and wl_keyboard keys.
#[derive(Default)]
pub struct TextLog {
    /// Less what it was told to delete (`deleted`) from its end.
    pub committed: std::sync::Mutex<String>,
    pub preedit: std::sync::Mutex<String>,
    pub entered: AtomicBool,
    /// The bytes it was told to delete, before and after its cursor.
    pub deleted: std::sync::Mutex<Vec<(u32, u32)>>,
    /// (evdev code, pressed)
    pub keys: std::sync::Mutex<Vec<(u32, bool)>>,
    /// The depressed modifiers last told.
    pub mods: AtomicU32,
    /// The locked ones, and the layout, with how often a layout was told.
    pub locked: AtomicU32,
    pub group: AtomicU32,
    pub groups_told: AtomicU32,
    /// What the keys gave, read with the keymap and modifiers told.
    pub typed: std::sync::Mutex<String>,
    /// Text and presses in the order they came.
    pub heard: std::sync::Mutex<Vec<Heard>>,
    /// The text input's commits, which its done events count.
    pub states: AtomicU32,
    /// How often it said what `Ask::SayPressed` asked for.
    pub said: AtomicU32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Heard {
    /// Text, and the state of the text input it was sent for.
    Commit(String, u32),
    Preedit(String),
    /// A button or a finger.
    Press,
    /// The keyboard went elsewhere.
    Left,
}

/// What a field says is typed into it.
pub type Content = (ContentHint, ContentPurpose);

/// When a window goes from its field to another.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Moment {
    Now,
    /// A button or a finger lands on it.
    Pressed,
    /// A key reaches it.
    Key,
}

#[derive(Default)]
pub struct TouchLog {
    pub downs: AtomicU32,
    pub motions: AtomicU32,
    /// Each motion's time (ms).
    pub motion_times: std::sync::Mutex<Vec<u32>>,
    pub ups: AtomicU32,
    pub cancels: AtomicU32,
}

/// What the pointer did on this window.
#[derive(Default)]
pub struct PointerLog {
    /// Buttons pressed.
    pub buttons: AtomicU32,
    pub button_events: std::sync::Mutex<Vec<(u32, wl_pointer::ButtonState)>>,
    /// Wheel events.
    pub scrolls: AtomicU32,
    /// How far they scrolled down, all told, in thousandths of a pixel.
    pub scrolled: std::sync::atomic::AtomicI64,
    /// Horizontal deltas in pixels, with None for an axis stop.
    pub horizontal_scrolls: std::sync::Mutex<Vec<Option<f64>>>,
    /// Scroll frames said to be a finger's, and scrolls a finger's lift ended.
    pub finger_scrolls: AtomicU32,
    pub scroll_stops: AtomicU32,
    /// Each frame that scrolled down or stopped that scroll: the time it carries [ms], how far,
    /// and whether it stopped.
    pub scroll_frames: std::sync::Mutex<Vec<(u32, f64, bool)>>,
    scroll_frame: std::sync::Mutex<Option<(u32, f64, bool)>>,
    /// Touchpad gestures begun (pointer-gestures): swipes, pinches, holds.
    pub swipes: AtomicU32,
    pub pinches: AtomicU32,
    pub holds: AtomicU32,
    /// The last pinch scale heard, in thousandths.
    pub pinch_scale: AtomicU32,
    /// Where the pointer was last heard on the window, surface-local.
    pub at: std::sync::Mutex<(f64, f64)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Input {
    First,
    Other,
}

/// Requests to a text input; the test's `states` does not count their commits.
pub type Say = Box<dyn FnOnce(&ZwpTextInputV3) + Send>;

/// What the window asks of the compositor next.
pub enum Ask {
    /// The text input enabled again, as a toolkit does when its focused field is tapped.
    Enable,
    /// The same with its commit left for the next change, as Firefox does when a button is let go.
    EnableUncommitted,
    /// What it says of its text input, or of a second one of its own, made as first asked for.
    Say(Input, Say),
    /// The same as a button or a finger lands on it next.
    SayPressed(Input, Say),
    /// Its text input goes to another field of its own, at that moment.
    Field(Moment, Content),
    /// Fullscreen, on the output of that name if one is given.
    Fullscreen(Option<String>),
    Unfullscreen,
    /// A round trip: the flag is set once the compositor answered it.
    Sync(Arc<AtomicBool>),
    /// A new title, as a page's changes.
    Title(String),
    /// It asks to come forward with this xdg-activation token.
    Activate(String),
    /// A second window of no app_id and no parent, with this title: a browser's video window.
    Second(String),
    /// That second window (or the dialog) goes.
    CloseSecond,
    /// The text input's cursor rectangle: x, y, width, height, surface-local.
    Cursor(i32, i32, i32, i32),
    /// Configures are heard but not drawn until `Draw`, as a slow app's.
    Hold,
    /// The last configure held is drawn, and those after it as they come.
    Draw,
    /// A white popup of the window, as a menu: its corner at `at` in the window, `size` big, down
    /// and to the right of there unless the compositor has it flip up or slide sideways.
    Popup {
        at: (i32, i32),
        size: (i32, i32),
    },
}

/// How a test window differs from a plain one. For a window like a browser's picture in
/// picture: a title from the start, the app's size limits, and a press on it (a finger or the
/// left button) asking to move the window.
#[derive(Clone, Default)]
pub struct Spec {
    /// Like weston-terminal: the buffer extends this far (px) beyond the window geometry on every
    /// side and the default input region covers all of it.
    pub shadow: i32,
    /// It takes text input (text-input-v3).
    pub typing: Option<Typing>,
    /// Once it is up, a dialog of its own (set_parent) drawn at this size until told one.
    pub dialog: Option<(u32, u32)>,
    /// Asks to hear when each of its buffers is shown.
    pub feedback: bool,
    pub title: Option<String>,
    pub min: Option<(i32, i32)>,
    pub max: Option<(i32, i32)>,
    pub moves: bool,
    /// Asks for the next frame each time it hears of one, as a video does.
    pub framed: bool,
    /// It says nothing is seen through it (an opaque region over all it draws).
    pub opaque: bool,
    /// Columns three pixels wide, its colour and black by turns: what a filter softens first.
    pub striped: bool,
    /// Asks to be maximized before its first commit, as GTK does for a window it last saw so.
    pub maximized: bool,
    /// It hears the preferred fractional scale and, below 1, draws at it so; at 1 and above it
    /// draws at 1. Its popups hear the scale too, and draw at 1 whatever it is.
    pub fractional: Option<Fractional>,
}

/// What a window that takes text input says of its text.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Typing {
    /// Nothing, as a terminal.
    Silent,
    /// All of it and what changed it, as GTK.
    Telling,
    /// All of it as it was before the last change, as Chrome.
    Late,
    /// That it is a password.
    Password,
    /// Says nothing as the focus comes back to it.
    Once,
}

/// How a window that hears the preferred fractional scale draws below 1. Either way it declares
/// its geometry, the logical size.
#[derive(Clone, Copy)]
pub enum Fractional {
    /// Its buffer in physical pixels, the viewport's destination its logical size, as GTK.
    Viewport,
    /// Its buffer in physical pixels and no viewport destination, as Electron: the surface comes
    /// out smaller than the window it declares.
    NoDestination,
}

/// What hears the preferred scale of a `wp_fractional_scale_v1`.
#[derive(Clone, Copy)]
enum ScaleFor {
    Window,
    Popup,
}

/// A window that hears the preferred fractional scale: how it draws, its viewport, and the
/// manager its popups ask with.
struct Scaled {
    kind: Fractional,
    viewport: WpViewport,
    manager: WpFractionalScaleManagerV1,
}

/// A solid-color xdg toplevel on its own thread; it redraws at every configured size.
pub struct TestWindow {
    /// The last configure: width, height, fullscreen.
    pub configured: Arc<std::sync::Mutex<(u32, u32, bool)>>,
    ask: Arc<std::sync::Mutex<Option<Ask>>>,
    /// The width of the last buffer the compositor has taken in: set once it answered a sync sent
    /// after the commit, so a screenshot asked for afterwards shows it.
    pub drawn_width: Arc<AtomicU32>,
    /// The configure (width, height, fullscreen) of that buffer.
    pub drawn: Arc<std::sync::Mutex<(u32, u32, bool)>>,
    /// The compositor asked it to close; it does, like an app with nothing to save.
    pub closed: Arc<AtomicBool>,
    pub touch: Arc<TouchLog>,
    pub text: Arc<TextLog>,
    /// Frame callbacks heard, for a window that asks for one after each.
    pub frames: Arc<AtomicU32>,
    /// The last configure said it is suspended.
    pub suspended: Arc<AtomicBool>,
    /// Every configure heard, whether it said so.
    pub configures: Arc<std::sync::Mutex<Vec<bool>>>,
    /// Buffers the compositor said were shown (wp_presentation), for a window that asks.
    pub presented: Arc<AtomicU32>,
    pub pointer: Arc<PointerLog>,
    /// The preferred scale last heard, in 120ths; 0 before one.
    pub scale: Arc<AtomicU32>,
    /// The preferred scale its last popup heard, in 120ths; 0 before one.
    pub popup_scale: Arc<AtomicU32>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl TestWindow {
    pub fn open(wayland_socket: &Path, app_id: &str, color: u32) -> Self {
        Self::open_spec(wayland_socket, app_id, color, Spec::default())
    }

    pub fn open_typing(wayland_socket: &Path, app_id: &str, color: u32) -> Self {
        Self::open_typing_as(wayland_socket, app_id, color, Typing::Silent)
    }

    pub fn open_typing_as(wayland_socket: &Path, app_id: &str, color: u32, typing: Typing) -> Self {
        Self::open_spec(
            wayland_socket,
            app_id,
            color,
            Spec {
                typing: Some(typing),
                ..Spec::default()
            },
        )
    }

    /// A window and, once it is up, a 300x200 dialog of its own.
    pub fn open_with_dialog(wayland_socket: &Path, app_id: &str, color: u32) -> Self {
        Self::open_spec(
            wayland_socket,
            app_id,
            color,
            Spec {
                dialog: Some((300, 200)),
                ..Spec::default()
            },
        )
    }

    /// A window that, like a video player, asks for the next frame each time it hears of one and
    /// commits again with nothing new.
    pub fn open_framed(wayland_socket: &Path, app_id: &str, color: u32) -> Self {
        Self::open_spec(
            wayland_socket,
            app_id,
            color,
            Spec {
                framed: true,
                ..Spec::default()
            },
        )
    }

    pub fn open_spec(wayland_socket: &Path, app_id: &str, color: u32, spec: Spec) -> Self {
        let stream = UnixStream::connect(wayland_socket).expect("connect to subline");
        let logs = Logs::default();
        let stop = Arc::new(AtomicBool::new(false));
        let thread = {
            let (app_id, logs, stop) = (app_id.to_owned(), logs.clone(), stop.clone());
            std::thread::spawn(move || run(stream, &app_id, color, spec, logs, stop))
        };
        let Logs {
            configured,
            ask,
            drawn_width,
            drawn,
            closed,
            touch,
            text,
            frames,
            suspended,
            configures,
            presented,
            pointer,
            scale,
            popup_scale,
        } = logs;
        Self {
            configured,
            ask,
            drawn_width,
            drawn,
            closed,
            touch,
            text,
            frames,
            suspended,
            configures,
            presented,
            pointer,
            scale,
            popup_scale,
            stop,
            thread: Some(thread),
        }
    }

    pub fn ask(&self, ask: Ask) {
        *self.ask.lock().unwrap() = Some(ask);
    }

    /// Asks, and waits until the window has taken the ask up (one waits at a time).
    pub fn ask_now(&self, ask: Ask) {
        self.ask(ask);
        super::wait_for("the ask taken", || {
            self.ask.lock().unwrap().is_none().then_some(())
        });
    }

    pub fn configured(&self) -> (u32, u32, bool) {
        *self.configured.lock().unwrap()
    }

    pub fn drawn(&self) -> (u32, u32, bool) {
        *self.drawn.lock().unwrap()
    }

    /// Has heard every configure the compositor sent so far and drawn the last one, and the
    /// compositor has that buffer.
    pub fn caught_up(&self) {
        let done = Arc::new(AtomicBool::new(false));
        self.ask(Ask::Sync(done.clone()));
        super::wait_for("a round trip", || {
            done.load(Ordering::Relaxed).then_some(())
        });
        super::wait_for("the last configure drawn", || {
            (self.drawn() == self.configured()).then_some(())
        });
    }
}

/// What the window's thread tells the test, shared with it.
#[derive(Clone, Default)]
struct Logs {
    configured: Arc<std::sync::Mutex<(u32, u32, bool)>>,
    ask: Arc<std::sync::Mutex<Option<Ask>>>,
    drawn_width: Arc<AtomicU32>,
    drawn: Arc<std::sync::Mutex<(u32, u32, bool)>>,
    closed: Arc<AtomicBool>,
    touch: Arc<TouchLog>,
    text: Arc<TextLog>,
    frames: Arc<AtomicU32>,
    suspended: Arc<AtomicBool>,
    configures: Arc<std::sync::Mutex<Vec<bool>>>,
    presented: Arc<AtomicU32>,
    pointer: Arc<PointerLog>,
    scale: Arc<AtomicU32>,
    popup_scale: Arc<AtomicU32>,
}

impl Drop for TestWindow {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

#[derive(Default)]
struct PendingText {
    commit: String,
    preedit: String,
    delete: Option<(u32, u32)>,
}

struct State {
    registry: RegistryState,
    output: OutputState,
    seat: SeatState,
    wl_touch: Option<wl_touch::WlTouch>,
    wl_keyboard: Option<wl_keyboard::WlKeyboard>,
    xkb: Option<xkb::State>,
    wl_pointer: Option<wl_pointer::WlPointer>,
    gestures: Option<ZwpPointerGesturesV1>,
    pointer: Arc<PointerLog>,
    touch: Arc<TouchLog>,
    text: Arc<TextLog>,
    text_input: Option<ZwpTextInputV3>,
    other_input: Option<ZwpTextInputV3>,
    say_next: Option<(Input, Say)>,
    field_next: Option<(Moment, Content)>,
    typing: Option<Typing>,
    /// Its text when it last told it.
    told: String,
    pending_text: PendingText,
    shm: Shm,
    pool: SlotPool,
    window: Window,
    dialog: Option<Window>,
    popup: Option<Popup>,
    /// The size the dialog (or second window) draws at while the compositor gives none.
    dialog_size: (u32, u32),
    color: u32,
    shadow: i32,
    drawn_width: Arc<AtomicU32>,
    drawn: Arc<std::sync::Mutex<(u32, u32, bool)>>,
    closed: Arc<AtomicBool>,
    frames: Option<Arc<AtomicU32>>,
    framing: bool,
    suspended: Arc<AtomicBool>,
    configures: Arc<std::sync::Mutex<Vec<bool>>>,
    presentation: Option<(WpPresentation, Arc<AtomicU32>)>,
    configured: Arc<std::sync::Mutex<(u32, u32, bool)>>,
    /// A press asks to move the window.
    moves: bool,
    striped: bool,
    /// The size to draw at while the compositor gives none.
    natural: (u32, u32),
    /// The app's minimum size: it draws no smaller, whatever it is told, as a toolkit does.
    min: (u32, u32),
    /// Configures are not drawn; the last one heard waits here.
    held: Option<Option<(u32, u32)>>,
    fractional: Option<Scaled>,
    /// The preferred scale heard, in 120ths.
    scale: Arc<AtomicU32>,
    /// The preferred scale the popup heard, in 120ths.
    popup_scale: Arc<AtomicU32>,
    /// The size last drawn, drawn again at a new scale.
    last: Option<(u32, u32)>,
}

fn run(
    stream: UnixStream,
    app_id: &str,
    color: u32,
    spec: Spec,
    logs: Logs,
    stop: Arc<AtomicBool>,
) {
    let Spec {
        shadow,
        typing,
        dialog,
        feedback,
        ..
    } = spec;
    let Logs {
        configured,
        ask,
        drawn_width,
        drawn,
        closed,
        touch,
        text,
        frames,
        suspended,
        configures,
        presented,
        pointer,
        scale,
        popup_scale,
    } = logs;
    let frames = spec.framed.then_some(frames);
    let presented = feedback.then_some(presented);
    let conn = Connection::from_socket(stream).unwrap();
    let (globals, mut queue) = registry_queue_init::<State>(&conn).unwrap();
    let qh = queue.handle();
    let compositor = CompositorState::bind(&globals, &qh).unwrap();
    let xdg = XdgShell::bind(&globals, &qh).unwrap();
    let shm = Shm::bind(&globals, &qh).unwrap();
    let window = xdg.create_window(compositor.create_surface(&qh), WindowDecorations::None, &qh);
    let fractional = spec.fractional.map(|kind| {
        let manager: WpFractionalScaleManagerV1 = globals
            .bind(&qh, 1..=1, ())
            .expect("wp_fractional_scale_manager_v1");
        manager.get_fractional_scale(window.wl_surface(), &qh, ScaleFor::Window);
        let viewporter: WpViewporter = globals.bind(&qh, 1..=1, ()).expect("wp_viewporter");
        Scaled {
            kind,
            viewport: viewporter.get_viewport(window.wl_surface(), &qh, ()),
            manager,
        }
    });
    window.set_app_id(app_id);
    if let Some(title) = &spec.title {
        window.set_title(title.clone());
    }
    if let Some(min) = spec.min {
        window.set_min_size(Some((min.0 as u32, min.1 as u32)));
    }
    if let Some(max) = spec.max {
        window.set_max_size(Some((max.0 as u32, max.1 as u32)));
    }
    if spec.maximized {
        window.set_maximized();
    }
    if spec.opaque {
        let region = Region::new(&compositor).unwrap();
        region.add(0, 0, i32::MAX, i32::MAX);
        window
            .wl_surface()
            .set_opaque_region(Some(region.wl_region()));
    }
    window.commit();
    let dialog_size = dialog.unwrap_or((300, 200));
    let dialog = dialog.map(|_| {
        let d = xdg.create_window(compositor.create_surface(&qh), WindowDecorations::None, &qh);
        d.set_parent(Some(&window));
        d.set_app_id(app_id);
        d.commit();
        d
    });
    let mut state = State {
        registry: RegistryState::new(&globals),
        output: OutputState::new(&globals, &qh),
        seat: SeatState::new(&globals, &qh),
        wl_touch: None,
        wl_keyboard: None,
        xkb: None,
        wl_pointer: None,
        gestures: globals.bind(&qh, 1..=3, ()).ok(),
        pointer,
        touch,
        text,
        text_input: None,
        other_input: None,
        say_next: None,
        field_next: None,
        typing,
        told: String::new(),
        pending_text: Default::default(),
        pool: SlotPool::new(64 * 64 * 4, &shm).unwrap(),
        shm,
        window,
        dialog,
        popup: None,
        dialog_size,
        color,
        shadow,
        drawn_width,
        drawn,
        closed,
        frames,
        framing: false,
        suspended,
        configures,
        presentation: None,
        configured,
        moves: spec.moves,
        striped: spec.striped,
        natural: if spec.min.is_some() {
            (480, 270)
        } else {
            (256, 256)
        },
        min: spec.min.map_or((0, 0), |(w, h)| (w as u32, h as u32)),
        held: None,
        fractional,
        scale,
        popup_scale,
        last: None,
    };
    if let Some(presented) = presented {
        state.presentation = Some((
            globals.bind(&qh, 1..=2, ()).expect("wp_presentation"),
            presented,
        ));
    }
    let manager: Option<ZwpTextInputManagerV3> = globals.bind(&qh, 1..=1, TextInputData).ok();
    if let (Some(_), Some(manager), Some(seat)) = (typing, manager, state.seat.seats().next()) {
        state.text_input = Some(manager.get_text_input(&seat, &qh, TextInputData));
    }
    while !stop.load(Ordering::Relaxed) && !state.closed.load(Ordering::Relaxed) {
        match ask.lock().unwrap().take() {
            Some(Ask::Fullscreen(name)) => {
                let output = name.and_then(|n| {
                    state
                        .output
                        .outputs()
                        .find(|o| state.output.info(o).and_then(|i| i.name).as_deref() == Some(&n))
                });
                state.window.set_fullscreen(output.as_ref());
            }
            Some(Ask::Unfullscreen) => state.window.unset_fullscreen(),
            Some(Ask::Sync(done)) => {
                Synced::then(&conn, &qh, move || done.store(true, Ordering::Relaxed))
            }
            Some(Ask::Activate(token)) => ActivationState::bind(&globals, &qh)
                .expect("xdg_activation_v1")
                .activate::<State>(state.window.wl_surface(), token),
            Some(Ask::Title(title)) => state.window.set_title(title),
            Some(Ask::Enable) => {
                if let Some(input) = &state.text_input {
                    input.enable();
                    state.text_commit(input);
                }
            }
            Some(Ask::EnableUncommitted) => {
                if let Some(input) = &state.text_input {
                    input.enable();
                }
            }
            Some(Ask::Say(input, say)) => {
                if input == Input::Other && state.other_input.is_none() {
                    let manager: ZwpTextInputManagerV3 =
                        globals.bind(&qh, 1..=1, TextInputData).unwrap();
                    let seat = state.seat.seats().next().unwrap();
                    state.other_input = Some(manager.get_text_input(&seat, &qh, TextInputData));
                }
                state.say(input, say);
            }
            Some(Ask::SayPressed(input, say)) => state.say_next = Some((input, say)),
            Some(Ask::Field(moment, content)) => {
                state.field_next = Some((moment, content));
                state.field_go(Moment::Now);
            }
            Some(Ask::Cursor(x, y, w, h)) => {
                if let Some(input) = &state.text_input {
                    input.set_cursor_rectangle(x, y, w, h);
                    state.text_commit(input);
                }
            }
            Some(Ask::Second(title)) => {
                let second =
                    xdg.create_window(compositor.create_surface(&qh), WindowDecorations::None, &qh);
                second.set_app_id("");
                second.set_title(title);
                second.commit();
                state.dialog = Some(second);
            }
            Some(Ask::CloseSecond) => state.dialog = None,
            Some(Ask::Popup { at, size }) => {
                let positioner = XdgPositioner::new(&xdg).unwrap();
                positioner.set_size(size.0, size.1);
                positioner.set_anchor_rect(at.0, at.1, 1, 1);
                positioner.set_anchor(xdg_positioner::Anchor::TopLeft);
                positioner.set_gravity(xdg_positioner::Gravity::BottomRight);
                positioner.set_constraint_adjustment(
                    xdg_positioner::ConstraintAdjustment::FlipY
                        | xdg_positioner::ConstraintAdjustment::SlideX,
                );
                let surface = compositor.create_surface(&qh);
                if let Some(scaled) = &state.fractional {
                    state.popup_scale.store(0, Ordering::Relaxed);
                    scaled
                        .manager
                        .get_fractional_scale(&surface, &qh, ScaleFor::Popup);
                }
                state.popup = Popup::from_surface(
                    Some(state.window.xdg_surface()),
                    &positioner,
                    &qh,
                    surface,
                    &xdg,
                )
                .ok();
                if let Some(popup) = &state.popup {
                    popup.wl_surface().commit();
                }
            }
            Some(Ask::Hold) => state.held = Some(None),
            Some(Ask::Draw) => {
                if let Some(Some((w, h))) = state.held.take() {
                    state.draw(&conn, &qh, w, h);
                }
            }
            None => {}
        }
        queue.flush().unwrap();
        if let Some(guard) = queue.prepare_read() {
            let mut pfd = libc::pollfd {
                fd: guard.connection_fd().as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            };
            // Safety: one valid pollfd for the duration of the call.
            if unsafe { libc::poll(&mut pfd, 1, 20) } > 0 {
                let _ = guard.read();
            }
        }
        if queue.dispatch_pending(&mut state).is_err() {
            break;
        }
    }
    // Asked to close, it takes its window down first, as an app does; stopped, it is gone at once.
    if state.closed.load(Ordering::Relaxed) {
        state.window.xdg_toplevel().destroy();
        let _ = conn.flush();
    }
    // The client's objects keep the connection alive among themselves; hang up like a client
    // that exits, so the compositor sees the window go.
    // Safety: shutting down a socket we own; it is not used afterwards.
    unsafe { libc::shutdown(conn.backend().poll_fd().as_raw_fd(), libc::SHUT_RDWR) };
}

impl State {
    /// Like a browser's picture in picture: whatever pressed it moves the window.
    fn move_from(&self, serial: u32) {
        if let (true, Some(seat)) = (self.moves, self.seat.seats().next()) {
            self.window.move_(&seat, serial);
        }
    }

    fn draw(&mut self, conn: &Connection, qh: &QueueHandle<Self>, width: u32, height: u32) {
        self.last = Some((width, height));
        let m = self.shadow;
        let scale = match self.scale.load(Ordering::Relaxed) {
            n @ 1..120 if self.fractional.is_some() => n as f64 / 120.0,
            _ => 1.0,
        };
        let px = |v: u32| (v as f64 * scale).round() as i32;
        let (bw, bh) = (px(width) + 2 * m, px(height) + 2 * m);
        let (buffer, canvas) = self
            .pool
            .create_buffer(bw, bh, bw * 4, wl_shm::Format::Argb8888)
            .unwrap();
        for (i, px) in canvas.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let black = self.striped && (i as i32 % bw) / 3 % 2 == 1;
            px.copy_from_slice(&if black { 0xff000000 } else { self.color }.to_le_bytes());
        }
        let surface = self.window.wl_surface();
        buffer.attach_to(surface).unwrap();
        surface.damage_buffer(0, 0, bw, bh);
        if let Some(scaled) = &self.fractional {
            match scaled.kind {
                Fractional::Viewport if scale < 1.0 => scaled
                    .viewport
                    .set_destination(width as i32 + 2 * m, height as i32 + 2 * m),
                Fractional::Viewport => scaled.viewport.set_destination(-1, -1),
                Fractional::NoDestination => {}
            }
        }
        if m > 0 || self.fractional.is_some() {
            self.window
                .set_window_geometry(m as u32, m as u32, width, height);
        }
        self.window.commit();
        let (configured, drawn, drawn_width) = (
            *self.configured.lock().unwrap(),
            self.drawn.clone(),
            self.drawn_width.clone(),
        );
        Synced::then(conn, qh, move || {
            *drawn.lock().unwrap() = configured;
            drawn_width.store(configured.0, Ordering::Relaxed);
        });
    }
}

impl WindowHandler for State {
    fn request_close(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &Window) {
        self.closed.store(true, Ordering::Relaxed);
    }

    fn configure(
        &mut self,
        conn: &Connection,
        qh: &QueueHandle<Self>,
        window: &Window,
        configure: WindowConfigure,
        _: u32,
    ) {
        if self.dialog.as_ref() == Some(window) {
            let (w, h) = (
                configure.new_size.0.map_or(self.dialog_size.0, |v| v.get()),
                configure.new_size.1.map_or(self.dialog_size.1, |v| v.get()),
            );
            let (buffer, canvas) = self
                .pool
                .create_buffer(w as i32, h as i32, w as i32 * 4, wl_shm::Format::Argb8888)
                .unwrap();
            canvas.fill(0xff);
            // A red edge two pixels wide, so where the dialog ends can be seen.
            for (i, px) in canvas.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let (x, y) = (i as u32 % w, i as u32 / w);
                if x < 2 || y < 2 || x >= w - 2 || y >= h - 2 {
                    px.copy_from_slice(&[0, 0, 0xff, 0xff]);
                }
            }
            buffer.attach_to(window.wl_surface()).unwrap();
            window.wl_surface().damage_buffer(0, 0, w as i32, h as i32);
            window.commit();
            return;
        }
        let width = configure.new_size.0.map_or(self.natural.0, |v| v.get());
        let height = configure.new_size.1.map_or(self.natural.1, |v| v.get());
        *self.configured.lock().unwrap() = (width, height, configure.is_fullscreen());
        let (width, height) = (width.max(self.min.0), height.max(self.min.1));
        let suspended = configure
            .state
            .contains(smithay_client_toolkit::reexports::csd_frame::WindowState::SUSPENDED);
        self.configures.lock().unwrap().push(suspended);
        self.suspended.store(suspended, Ordering::Relaxed);
        if self.frames.is_some() && !std::mem::replace(&mut self.framing, true) {
            let surface = self.window.wl_surface();
            surface.frame(
                qh,
                smithay_client_toolkit::compositor::FrameCallbackData(surface.clone()),
            );
        }
        if let Some(held) = &mut self.held {
            *held = Some((width, height));
            return;
        }
        if let Some((presentation, presented)) = &self.presentation {
            presentation.feedback(self.window.wl_surface(), qh, presented.clone());
        }
        self.draw(conn, qh, width, height);
    }
}

impl PopupHandler for State {
    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        popup: &Popup,
        config: PopupConfigure,
    ) {
        let (w, h) = (config.width.max(1), config.height.max(1));
        let (buffer, canvas) = self
            .pool
            .create_buffer(w, h, w * 4, wl_shm::Format::Argb8888)
            .unwrap();
        canvas.fill(0xff);
        buffer.attach_to(popup.wl_surface()).unwrap();
        popup.wl_surface().damage_buffer(0, 0, w, h);
        popup.wl_surface().commit();
    }

    fn done(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &Popup) {
        self.popup = None;
    }
}

impl CompositorHandler for State {
    fn scale_factor_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: i32,
    ) {
    }
    fn transform_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: wl_output::Transform,
    ) {
    }
    fn frame(
        &mut self,
        _: &Connection,
        qh: &QueueHandle<Self>,
        surface: &wl_surface::WlSurface,
        _: u32,
    ) {
        if let Some(frames) = &self.frames {
            frames.fetch_add(1, Ordering::Relaxed);
            surface.frame(
                qh,
                smithay_client_toolkit::compositor::FrameCallbackData(surface.clone()),
            );
            surface.commit();
        }
    }
    fn surface_enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: &wl_output::WlOutput,
    ) {
    }
    fn surface_leave(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: &wl_output::WlOutput,
    ) {
    }
}

impl OutputHandler for State {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.output
    }
    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
}

impl ShmHandler for State {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.shm
    }
}

impl ProvidesRegistryState for State {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry
    }
    registry_handlers![OutputState, SeatState];
}

impl SeatHandler for State {
    fn seat_state(&mut self) -> &mut SeatState {
        &mut self.seat
    }
    fn new_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}
    fn new_capability(
        &mut self,
        _: &Connection,
        qh: &QueueHandle<Self>,
        seat: wl_seat::WlSeat,
        capability: Capability,
    ) {
        if capability == Capability::Touch && self.wl_touch.is_none() {
            self.wl_touch = self.seat.get_touch(qh, &seat).ok();
        }
        if capability == Capability::Keyboard && self.wl_keyboard.is_none() {
            self.wl_keyboard = Some(seat.get_keyboard(qh, KeyboardData));
        }
        if capability == Capability::Pointer && self.wl_pointer.is_none() {
            let pointer = seat.get_pointer(qh, PointerData);
            if let Some(gestures) = &self.gestures {
                gestures.get_swipe_gesture(&pointer, qh, ());
                gestures.get_pinch_gesture(&pointer, qh, ());
                if wayland_client::Proxy::version(gestures) >= 3 {
                    gestures.get_hold_gesture(&pointer, qh, ());
                }
            }
            self.wl_pointer = Some(pointer);
        }
    }
    fn remove_capability(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: wl_seat::WlSeat,
        _: Capability,
    ) {
    }
    fn remove_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}
}

impl TouchHandler for State {
    fn down(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_touch::WlTouch,
        serial: u32,
        _: u32,
        _: wl_surface::WlSurface,
        _: i32,
        _: (f64, f64),
    ) {
        self.touch.downs.fetch_add(1, Ordering::Relaxed);
        self.pressed();
        self.move_from(serial);
    }
    fn up(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_touch::WlTouch,
        _: u32,
        _: u32,
        _: i32,
    ) {
        self.touch.ups.fetch_add(1, Ordering::Relaxed);
    }
    fn motion(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_touch::WlTouch,
        time: u32,
        _: i32,
        _: (f64, f64),
    ) {
        self.touch.motions.fetch_add(1, Ordering::Relaxed);
        self.touch.motion_times.lock().unwrap().push(time);
    }
    fn shape(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_touch::WlTouch,
        _: i32,
        _: f64,
        _: f64,
    ) {
    }
    fn orientation(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_touch::WlTouch,
        _: i32,
        _: f64,
    ) {
    }
    fn cancel(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_touch::WlTouch) {
        self.touch.cancels.fetch_add(1, Ordering::Relaxed);
    }
}

struct KeyboardData;

impl wayland_client::Dispatch<wl_keyboard::WlKeyboard, KeyboardData> for State {
    fn event(
        state: &mut Self,
        _: &wl_keyboard::WlKeyboard,
        event: wl_keyboard::Event,
        _: &KeyboardData,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_keyboard::Event::Key {
                key,
                state: key_state,
                ..
            } => {
                let pressed =
                    key_state == wayland_client::WEnum::Value(wl_keyboard::KeyState::Pressed);
                state.text.keys.lock().unwrap().push((key, pressed));
                if pressed {
                    state.field_go(Moment::Key);
                }
                if let Some(xkb) = state.xkb.as_ref().filter(|_| pressed) {
                    let text = xkb.key_get_utf8((key + 8).into());
                    state.text.typed.lock().unwrap().push_str(&text);
                }
            }
            wl_keyboard::Event::Modifiers {
                mods_depressed,
                mods_latched,
                mods_locked,
                group,
                ..
            } => {
                state.text.mods.store(mods_depressed, Ordering::Relaxed);
                state.text.locked.store(mods_locked, Ordering::Relaxed);
                if state.text.group.swap(group, Ordering::Relaxed) != group {
                    state.text.groups_told.fetch_add(1, Ordering::Relaxed);
                }
                if let Some(xkb) = &mut state.xkb {
                    xkb.update_mask(mods_depressed, mods_latched, mods_locked, 0, 0, group);
                }
            }
            wl_keyboard::Event::Keymap { fd, size, .. } => {
                let context = xkb::Context::new(xkb::CONTEXT_NO_FLAGS);
                // Safety: the compositor's keymap is sealed; nothing changes it while it is read.
                let keymap = unsafe {
                    xkb::Keymap::new_from_fd(
                        &context,
                        fd,
                        size as usize,
                        xkb::KEYMAP_FORMAT_TEXT_V1,
                        xkb::KEYMAP_COMPILE_NO_FLAGS,
                    )
                };
                state.xkb = keymap.ok().flatten().map(|k| xkb::State::new(&k));
            }
            wl_keyboard::Event::Leave { .. } => {
                state.text.heard.lock().unwrap().push(Heard::Left);
            }
            _ => {}
        }
    }
}

struct PointerData;

impl wayland_client::Dispatch<wl_pointer::WlPointer, PointerData> for State {
    fn event(
        state: &mut Self,
        _: &wl_pointer::WlPointer,
        event: wl_pointer::Event,
        _: &PointerData,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_pointer::Event::Button {
                state: wayland_client::WEnum::Value(action),
                button,
                serial,
                ..
            } => {
                state
                    .pointer
                    .button_events
                    .lock()
                    .unwrap()
                    .push((button, action));
                if action == wl_pointer::ButtonState::Pressed {
                    state.pointer.buttons.fetch_add(1, Ordering::Relaxed);
                    state.pressed();
                    state.move_from(serial);
                }
            }
            wl_pointer::Event::Enter {
                surface_x,
                surface_y,
                ..
            }
            | wl_pointer::Event::Motion {
                surface_x,
                surface_y,
                ..
            } => {
                *state.pointer.at.lock().unwrap() = (surface_x, surface_y);
            }
            wl_pointer::Event::Axis { time, axis, value } => {
                state.pointer.scrolls.fetch_add(1, Ordering::Relaxed);
                if axis == wayland_client::WEnum::Value(wl_pointer::Axis::VerticalScroll) {
                    state
                        .pointer
                        .scrolled
                        .fetch_add((value * 1000.0).round() as i64, Ordering::Relaxed);
                    let mut frame = state.pointer.scroll_frame.lock().unwrap();
                    *frame = Some((
                        time,
                        frame.map_or(0.0, |f| f.1) + value,
                        frame.is_some_and(|f| f.2),
                    ));
                } else if axis == wayland_client::WEnum::Value(wl_pointer::Axis::HorizontalScroll) {
                    state
                        .pointer
                        .horizontal_scrolls
                        .lock()
                        .unwrap()
                        .push(Some(value));
                }
            }
            wl_pointer::Event::Frame => {
                if let Some(frame) = state.pointer.scroll_frame.lock().unwrap().take() {
                    state.pointer.scroll_frames.lock().unwrap().push(frame);
                }
            }
            wl_pointer::Event::AxisSource {
                axis_source: wayland_client::WEnum::Value(wl_pointer::AxisSource::Finger),
            } => {
                state.pointer.finger_scrolls.fetch_add(1, Ordering::Relaxed);
            }
            wl_pointer::Event::AxisStop {
                axis: wayland_client::WEnum::Value(wl_pointer::Axis::HorizontalScroll),
                ..
            } => {
                state.pointer.horizontal_scrolls.lock().unwrap().push(None);
            }
            wl_pointer::Event::AxisStop {
                time,
                axis: wayland_client::WEnum::Value(wl_pointer::Axis::VerticalScroll),
            } => {
                state.pointer.scroll_stops.fetch_add(1, Ordering::Relaxed);
                let mut frame = state.pointer.scroll_frame.lock().unwrap();
                *frame = Some((time, frame.map_or(0.0, |f| f.1), true));
            }
            _ => {}
        }
    }
}

impl wayland_client::Dispatch<ZwpPointerGesturesV1, ()> for State {
    fn event(
        _: &mut Self,
        _: &ZwpPointerGesturesV1,
        _: zwp_pointer_gestures_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl wayland_client::Dispatch<ZwpPointerGestureSwipeV1, ()> for State {
    fn event(
        state: &mut Self,
        _: &ZwpPointerGestureSwipeV1,
        event: zwp_pointer_gesture_swipe_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let zwp_pointer_gesture_swipe_v1::Event::Begin { .. } = event {
            state.pointer.swipes.fetch_add(1, Ordering::Relaxed);
        }
    }
}

impl wayland_client::Dispatch<ZwpPointerGesturePinchV1, ()> for State {
    fn event(
        state: &mut Self,
        _: &ZwpPointerGesturePinchV1,
        event: zwp_pointer_gesture_pinch_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            zwp_pointer_gesture_pinch_v1::Event::Begin { .. } => {
                state.pointer.pinches.fetch_add(1, Ordering::Relaxed);
            }
            zwp_pointer_gesture_pinch_v1::Event::Update { scale, .. } => state
                .pointer
                .pinch_scale
                .store((scale * 1000.0).round() as u32, Ordering::Relaxed),
            _ => {}
        }
    }
}

impl wayland_client::Dispatch<ZwpPointerGestureHoldV1, ()> for State {
    fn event(
        state: &mut Self,
        _: &ZwpPointerGestureHoldV1,
        event: zwp_pointer_gesture_hold_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let zwp_pointer_gesture_hold_v1::Event::Begin { .. } = event {
            state.pointer.holds.fetch_add(1, Ordering::Relaxed);
        }
    }
}

struct TextInputData;

impl wayland_client::Dispatch<ZwpTextInputManagerV3, TextInputData> for State {
    fn event(
        _: &mut Self,
        _: &ZwpTextInputManagerV3,
        _: zwp_text_input_manager_v3::Event,
        _: &TextInputData,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl State {
    fn text_commit(&self, ti: &ZwpTextInputV3) {
        self.text.states.fetch_add(1, Ordering::Relaxed);
        ti.commit();
    }

    fn field_go(&mut self, at: Moment) {
        let Some((_, (hint, purpose))) = self.field_next.take_if(|(moment, _)| *moment == at)
        else {
            return;
        };
        if let Some(ti) = &self.text_input {
            ti.enable();
            ti.set_content_type(hint, purpose);
            self.text_commit(ti);
        }
    }

    fn say(&self, input: Input, say: Say) {
        let input = match input {
            Input::First => &self.text_input,
            Input::Other => &self.other_input,
        };
        say(input.as_ref().expect("a text input"));
    }

    fn pressed(&mut self) {
        if let Some((input, say)) = self.say_next.take() {
            self.say(input, say);
            self.text.said.fetch_add(1, Ordering::Relaxed);
        }
        self.text.heard.lock().unwrap().push(Heard::Press);
        self.field_go(Moment::Pressed);
    }

    fn text_tell(&mut self, ti: &ZwpTextInputV3) {
        match self.typing {
            Some(typing @ (Typing::Telling | Typing::Late)) => {
                let now = self.text.committed.lock().unwrap().clone();
                let before = std::mem::replace(&mut self.told, now.clone());
                let text = if typing == Typing::Late { before } else { now };
                let end = text.len() as i32;
                ti.set_surrounding_text(text, end, end);
                if typing == Typing::Telling {
                    ti.set_text_change_cause(ChangeCause::InputMethod);
                }
            }
            Some(Typing::Password) => {
                ti.set_content_type(ContentHint::None, ContentPurpose::Password)
            }
            Some(Typing::Silent | Typing::Once) | None => {}
        }
    }
}

impl wayland_client::Dispatch<ZwpTextInputV3, TextInputData> for State {
    fn event(
        state: &mut Self,
        ti: &ZwpTextInputV3,
        event: zwp_text_input_v3::Event,
        _: &TextInputData,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            // The second one is only told what to say; and one enables once alone that way.
            zwp_text_input_v3::Event::Enter { .. }
                if state.text_input.as_ref() != Some(ti)
                    || state.typing == Some(Typing::Once)
                        && state.text.entered.load(Ordering::Relaxed) => {}
            zwp_text_input_v3::Event::Enter { .. } => {
                ti.enable();
                state.text_tell(ti);
                state.text_commit(ti);
                state.text.entered.store(true, Ordering::Relaxed);
            }
            zwp_text_input_v3::Event::PreeditString { text, .. } => {
                state.pending_text.preedit = text.unwrap_or_default()
            }
            zwp_text_input_v3::Event::CommitString { text } => {
                state.pending_text.commit += &text.unwrap_or_default()
            }
            zwp_text_input_v3::Event::DeleteSurroundingText {
                before_length,
                after_length,
            } => state.pending_text.delete = Some((before_length, after_length)),
            zwp_text_input_v3::Event::Done { serial } => {
                let PendingText {
                    commit,
                    preedit,
                    delete,
                } = std::mem::take(&mut state.pending_text);
                {
                    let mut committed = state.text.committed.lock().unwrap();
                    if let Some((before, after)) = delete {
                        let left = committed.len().saturating_sub(before as usize);
                        committed.truncate(left);
                        state.text.deleted.lock().unwrap().push((before, after));
                    }
                    committed.push_str(&commit);
                }
                {
                    let mut heard = state.text.heard.lock().unwrap();
                    if !commit.is_empty() {
                        heard.push(Heard::Commit(commit, serial));
                    }
                    if !preedit.is_empty() {
                        heard.push(Heard::Preedit(preedit.clone()));
                    }
                }
                *state.text.preedit.lock().unwrap() = preedit;
                if let Some(Typing::Telling | Typing::Late) = state.typing {
                    state.text_tell(ti);
                    state.text_commit(ti);
                }
            }
            _ => {}
        }
    }
}

/// What a client tells the test once the compositor has taken in everything sent before: a
/// wl_display.sync answers after the requests ahead of it, so a screenshot asked for afterwards
/// sees the buffer committed.
pub struct Synced(Box<dyn Fn() + Send + Sync>);

impl Synced {
    pub fn then<D>(conn: &Connection, qh: &QueueHandle<D>, f: impl Fn() + Send + Sync + 'static)
    where
        D: wayland_client::Dispatch<wl_callback::WlCallback, Synced> + 'static,
    {
        conn.display().sync(qh, Synced(Box::new(f)));
    }

    pub fn done(&self, event: wl_callback::Event) {
        if let wl_callback::Event::Done { .. } = event {
            (self.0)();
        }
    }
}

impl wayland_client::Dispatch<wl_callback::WlCallback, Synced> for State {
    fn event(
        _: &mut Self,
        _: &wl_callback::WlCallback,
        event: wl_callback::Event,
        synced: &Synced,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        synced.done(event);
    }
}

impl wayland_client::Dispatch<WpPresentation, ()> for State {
    fn event(
        _: &mut Self,
        _: &WpPresentation,
        _: <WpPresentation as wayland_client::Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl wayland_client::Dispatch<WpPresentationFeedback, Arc<AtomicU32>> for State {
    fn event(
        _: &mut Self,
        _: &WpPresentationFeedback,
        event: wp_presentation_feedback::Event,
        presented: &Arc<AtomicU32>,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wp_presentation_feedback::Event::Presented { .. } = event {
            presented.fetch_add(1, Ordering::Relaxed);
        }
    }
}

impl wayland_client::Dispatch<WpFractionalScaleV1, ScaleFor> for State {
    fn event(
        state: &mut Self,
        _: &WpFractionalScaleV1,
        event: wp_fractional_scale_v1::Event,
        heard: &ScaleFor,
        conn: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        let wp_fractional_scale_v1::Event::PreferredScale { scale } = event else {
            return;
        };
        match heard {
            ScaleFor::Popup => state.popup_scale.store(scale, Ordering::Relaxed),
            ScaleFor::Window => {
                if state.scale.swap(scale, Ordering::Relaxed) != scale
                    && state.held.is_none()
                    && let Some((w, h)) = state.last
                {
                    state.draw(conn, qh, w, h);
                }
            }
        }
    }
}

impl wayland_client::Dispatch<WpFractionalScaleManagerV1, ()> for State {
    fn event(
        _: &mut Self,
        _: &WpFractionalScaleManagerV1,
        _: <WpFractionalScaleManagerV1 as wayland_client::Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl wayland_client::Dispatch<WpViewporter, ()> for State {
    fn event(
        _: &mut Self,
        _: &WpViewporter,
        _: <WpViewporter as wayland_client::Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl wayland_client::Dispatch<WpViewport, ()> for State {
    fn event(
        _: &mut Self,
        _: &WpViewport,
        _: <WpViewport as wayland_client::Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl ActivationHandler for State {
    type RequestUdata = ();

    fn new_token(&mut self, _: String, _: &RequestData<()>) {}
}

delegate_registry!(State);
smithay_client_toolkit::delegate_dispatch2!(State);
