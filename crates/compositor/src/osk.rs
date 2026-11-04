//! The built-in on-screen keyboard: drawn by the compositor, which is also the input method.

use std::time::{Duration, Instant};

use smithay::{
    backend::{
        input::{InputTime, KeyState},
        renderer::{
            ImportAll, ImportMem, Renderer,
            element::{
                Kind,
                solid::{SolidColorBuffer, SolidColorRenderElement},
            },
        },
    },
    input::keyboard::{Keycode, Keysym, ModifiersState, xkb},
    reexports::calloop::timer::{TimeoutAction, Timer},
    utils::{Logical, Point, Rectangle, Size},
};
use subline_gesture::{TouchEvent, VelocityTracker};
use subline_hangul::Automaton;
use subline_config::{
    file::Chosen,
    osk_shape,
    sound_pack::{Class, KeyId},
};
use subline_osk_layout::{Action, Arrangement, Board, Form, Key, Keymap, Latch, Layer, Style, alternates, code, hints, hit, layout, us_char};

use crate::{theme::{FONT_SMALL, OSK_LONG_PRESS}, look::pal, input::POINTER_SLOT, status::Glyph};
use crate::{
    bake::{Bake, Textures, bake_into},
    motion::Slide,
    render::ShellElement,
    state::Subline,
    text::Hold,
};
use crate::look::{
    Role,
    skin::{KeyStyle, Skin},
};

/// A keyboard colour: the skin's if it gives one, else the look's.
fn skinned(skin: Option<&Skin>, role: Role) -> [u8; 4] {
    skin.and_then(|s| s.color(role)).unwrap_or_else(|| crate::look::role(role))
}

/// What a key's sound is for.
fn class_of(action: Action) -> Class {
    match action {
        Action::Char(_) => Class::Letter,
        Action::Space => Class::Space,
        Action::Enter => Class::Enter,
        Action::Backspace => Class::Backspace,
        Action::Shift | Action::Mod(_) => Class::Modifier,
        Action::Language | Action::Symbols | Action::Function | Action::Page(_) => Class::Layer,
        Action::Key(_) => Class::Other,
    }
}

/// A key as a sound pack names it: the character it shows, or its action's word.
fn key_id(key: &Key) -> Option<KeyId> {
    let mut label = key.label.chars();
    match (key.action, label.next(), label.next()) {
        (Action::Char(_), Some(c), None) => Some(KeyId::Char(c)),
        (Action::Char(c), ..) => Some(KeyId::Char(c)),
        (action, ..) => subline_osk_layout::action_word(action).map(KeyId::Word),
    }
}

fn layer_of(action: Action) -> Layer {
    if action == Action::Function { Layer::Function } else { Layer::Symbols }
}

const ROW_H: f64 = 50.0;
const ROWS: f64 = 5.0;
/// Half the space between two keys, as a share of the row height.
const GAP: f64 = 0.06;
/// Corner radius of a key, as a share of its height.
const RADIUS: f64 = 0.14;
/// Extra room between the lowest keys and the bottom-edge zone.
const EDGE_GAP: i32 = 6;
/// Space kept between the cursor and the keyboard when the ribbon shifts up.
const MARGIN: i32 = 12;
const FONT: f32 = 20.0;
/// 한/영, sent to an outside input method.
const KEY_HANGEUL: u32 = 122;
/// Words on keys (Ctrl, Tab, 한/영) are set smaller than the characters.
const WORD_FONT: f32 = 14.0;
/// Arrows and symbols like ⌫ ⏎ ⇧ are drawn small by the font; they get more room.
const GLYPH_FONT: f32 = 24.0;
const PREVIEW_FONT: f32 = 38.0;
/// The least a key's label shrinks to on a narrow keyboard.
const MIN_FONT: f32 = 6.0;
/// What a long press gives, in a key's top right corner.
const HINT_FONT: f32 = 11.0;
/// The lock's keyboard: black, its Enter white.
const DARK_PANEL: [f32; 4] = [0.043, 0.043, 0.043, 1.0];
const DARK_KEY: [u8; 4] = [29, 29, 29, 255];
const DARK_SPECIAL: [u8; 4] = [20, 20, 20, 255];
const DARK_ENTER: [u8; 4] = [242, 242, 242, 255];
const DARK_PANEL_INK: [u8; 4] = [11, 11, 11, 255];
/// A pressed key fades back over this long once let go; its preview a little faster.
const PRESS_FADE: Duration = Duration::from_millis(140);
const PREVIEW_FADE: Duration = Duration::from_millis(110);
/// Held this long without leaving its key, a character offers its alternates.

struct Touch {
    slot: u32,
    start: Point<f64, Logical>,
    at: Point<f64, Logical>,
    since: Instant,
    /// Keys pressed when it landed, released when it lifts (repeating keys).
    held: Vec<u32>,
    /// Already used: a swipe, or a key handled when it landed.
    done: bool,
    /// Swiped: no key is pressed under it any more.
    swiped: bool,
    /// Pushing the keyboard away, right or down, from where it set out; its speed in reveal.
    away: Option<Away>,
    /// The alternates of a long-pressed character, and the one under the finger.
    popup: Option<Popup>,
    /// On the keyboard's menu: whether this finger opened it.
    menu: Option<bool>,
}

struct Away {
    right: bool,
    from: Point<f64, Logical>,
    /// How far in it was when the finger took it.
    reveal: f64,
    speed: VelocityTracker,
}

struct Popup {
    cells: Vec<Key>,
    /// Keyboard-local, as `Key::rect`.
    rect: Rectangle<f64, Logical>,
    picked: Option<usize>,
}

/// A key let go, fading back; the character it typed rising off its preview.
struct Fade {
    key: (f64, f64, f64, f64),
    preview: Option<(String, Rectangle<f64, Logical>, [u8; 4])>,
    at: Instant,
}

pub struct Osk {
    board: Board,
    automaton: Automaton,
    /// Called up by hand (control center); stays until put away.
    pub manual: bool,
    /// Swiped away; stays down until a text input is enabled again.
    pub dismissed: bool,
    /// Slides in and out sideways, having been called from the right edge.
    from_side: bool,
    /// 0 hidden, 1 fully up.
    slide: Slide,
    touches: Vec<Touch>,
    fades: Vec<Fade>,
    solids: Vec<SolidColorBuffer>,
    solids_baked: Vec<SolidColorBuffer>,
    pub baked: OskBaked,
    /// The keymap the Latin keys follow and the shape of one's own.
    arrangement: Arrangement,
    /// Counts changes of `arrangement`.
    rearranged: u64,
    /// `keyboard.osk_layout` as last chosen, and its file.
    shape: Chosen,
    pub menu: crate::osk_menu::Menu,
    /// `keyboard.skin` as last chosen, and the skin it read, if any.
    skin_file: Chosen,
    skin: Option<Skin>,
    /// The skin's shaders, prepared, and what they are told.
    shaders: Shading,
}

/// The skin's shaders and their clock: time runs while the keyboard moves and a moment after a
/// touch (or all the while, as the skin says), and stands still otherwise, so a still keyboard
/// with a shader draws no frames.
#[derive(Default)]
struct Shading {
    background: Option<crate::osk_shader::Shader>,
    keys: Option<crate::osk_shader::Shader>,
    always: bool,
    /// Seconds run while awake before now, and since when it has been awake.
    run: f32,
    since: Option<Instant>,
    last_touch: Option<Instant>,
    /// Touches on the panel, latest first: 0..1 across it, y up.
    presses: std::collections::VecDeque<((f32, f32), Instant)>,
    commit: smithay::backend::renderer::utils::CommitCounter,
    time: f32,
    fill: Option<smithay::backend::renderer::element::Id>,
}

/// The shaders a frame of the keyboard is drawn with, by their programs' keys, and their inputs.
struct Shades {
    background: Option<u64>,
    keys: Option<u64>,
    inputs: crate::osk_shader::Inputs,
}

/// After a touch, a keyboard shader's time runs this long.
const SHADER_AWAKE: Duration = Duration::from_secs(1);

impl Shading {
    fn any(&self) -> bool {
        self.background.is_some() || self.keys.is_some()
    }

    fn animated(&self) -> bool {
        [&self.background, &self.keys].into_iter().flatten().any(|s| s.prepared.animated)
    }

    /// Whether time runs now, for a keyboard up and `moving` or not.
    fn awake(&self, now: Instant, up: bool, moving: bool) -> bool {
        self.animated() && up && (self.always || moving || self.last_touch.is_some_and(|t| now.saturating_duration_since(t) < SHADER_AWAKE))
    }

    /// The time the shaders see now; the elements are drawn again whenever it moves.
    fn tick(&mut self, now: Instant, awake: bool) -> f32 {
        match (awake, self.since) {
            (true, None) => self.since = Some(now),
            (false, Some(since)) => {
                self.run += now.saturating_duration_since(since).as_secs_f32();
                self.since = None;
            }
            _ => {}
        }
        let time = self.run + self.since.map_or(0.0, |s| now.saturating_duration_since(s).as_secs_f32());
        if time != self.time {
            self.time = time;
            self.commit.increment();
        }
        time
    }
}

impl Default for Osk {
    fn default() -> Self {
        Self {
            board: Board::default(),
            automaton: Automaton::new(),
            manual: false,
            dismissed: false,
            from_side: false,
            slide: Slide::at(0.0),
            touches: Vec::new(),
            fades: Vec::new(),
            solids: Vec::new(),
            solids_baked: Vec::new(),
            baked: OskBaked::default(),
            arrangement: Arrangement::default(),
            rearranged: 0,
            shape: Chosen::default(),
            menu: Default::default(),
            skin_file: Chosen::default(),
            skin: None,
            shaders: Shading::default(),
        }
    }
}

impl Osk {
    /// 0 hidden, 1 fully up.
    pub fn reveal(&self, now: Instant) -> f64 {
        self.slide.value(now).clamp(0.0, 1.0)
    }

    pub fn is_moving(&self) -> bool {
        let moving = self.slide.motion.is_moving() || !self.fades.is_empty();
        moving || self.menu.is_moving() || self.shaders.awake(Instant::now(), self.is_up(), moving)
    }

    pub fn tick(&mut self, now: Instant) -> bool {
        let pace = crate::motion::pace();
        self.fades.retain(|f| now.saturating_duration_since(f.at).as_secs_f64() * pace < PRESS_FADE.max(PREVIEW_FADE).as_secs_f64());
        self.menu.tick(now);
        !self.slide.settled(now, crate::motion::SETTLED) || !self.fades.is_empty() || self.menu.is_moving()
    }

    pub fn is_up(&self) -> bool {
        self.slide.target > 0.5
    }

    fn touch(&mut self, slot: u32) -> &mut Touch {
        self.touches.iter_mut().find(|t| t.slot == slot).unwrap()
    }
}

impl Subline {
    /// The key area. It stops short of the bottom-edge zone, which stays the shell's.
    fn osk_form(&self) -> Option<(Form, Rectangle<i32, Logical>)> {
        Some(self.osk_form_in(self.osk_view()?))
    }

    /// On the input pad it is whole and down to the bottom, held sideways as high as
    /// `input_pad.keys_share` of the pad.
    pub fn osk_form_in(&self, view: Rectangle<i32, Logical>) -> (Form, Rectangle<i32, Logical>) {
        let pad = self.input_pad_display().and_then(|i| self.space.output_geometry(&self.displays.list[i].output));
        if pad == Some(view) {
            let h = if view.size.w > view.size.h { (view.size.h as f64 * self.settings.number("input_pad.keys_share")) as i32 } else { self.osk_height(Form::Full, view) };
            return (Form::Full, Rectangle::new((view.loc.x, view.loc.y + view.size.h - h).into(), (view.size.w, h).into()));
        }
        let form = if view.size.w > view.size.h { Form::Split } else { Form::Full };
        let config = &self.recognizer.config;
        let edge = (config.edge_mm * view.size.h as f64 / config.screen_mm.1).ceil() as i32 + EDGE_GAP;
        let h = self.osk_height(form, view);
        let y = view.loc.y + view.size.h - edge - h;
        (form, Rectangle::new((view.loc.x, y).into(), (view.size.w, h).into()))
    }

    /// Five rows of the 60% board, times `keyboard.height_portrait` or `_landscape`, and never
    /// more than 45% of the view.
    fn osk_height(&self, form: Form, view: Rectangle<i32, Logical>) -> i32 {
        let times = self.settings.number(if form == Form::Full { "keyboard.height_portrait" } else { "keyboard.height_landscape" });
        (ROW_H * ROWS * times).min(view.size.h as f64 * 0.45) as i32
    }

    fn osk_panel(&self, keys: Rectangle<i32, Logical>) -> Rectangle<i32, Logical> {
        let view = self.osk_view().unwrap_or(keys);
        let bottom = view.loc.y + view.size.h + (keys.loc.y - self.osk_form().map_or(keys.loc.y, |f| f.1.loc.y));
        Rectangle::new(keys.loc, (keys.size.w, bottom - keys.loc.y).into())
    }

    pub fn osk_rect(&self) -> Option<(Form, Rectangle<i32, Logical>)> {
        let reveal = self.osk.reveal(self.frame);
        if reveal <= 0.0 {
            return None;
        }
        let (form, mut rect) = self.osk_form()?;
        let view = self.osk_view()?;
        // It comes from where it was called: the right edge, or below.
        if self.osk.from_side {
            rect.loc.x += ((1.0 - reveal) * view.size.w as f64).round() as i32;
        } else {
            let travel = view.loc.y + view.size.h - rect.loc.y;
            rect.loc.y += ((1.0 - reveal) * travel as f64).round() as i32;
        }
        Some((form, rect))
    }

    /// The top of the keyboard as it stands when up, on its display.
    pub fn osk_top(&self) -> Option<i32> {
        self.osk_form().map(|(_, r)| r.loc.y)
    }

    fn osk_keys(&self, form: Form, rect: Rectangle<i32, Logical>) -> Vec<Key> {
        layout(&self.osk.arrangement, form, self.osk.board.shown_layer(), (rect.size.w as f64, rect.size.h as f64))
    }

    /// How far the ribbon rises so a cursor of `cursor_bottom` (logical y) clears the keyboard.
    pub fn osk_shift(&self, cursor_bottom: i32) -> f64 {
        let Some((_, full)) = self.osk_form() else { return 0.0 };
        let reveal = self.osk.reveal(self.frame);
        let limit = full.loc.y - MARGIN;
        (cursor_bottom - limit).max(0) as f64 * reveal
    }

    /// Whether the keyboard is to be up. An app's text input is behind the overview and home: the
    /// keyboard waits for the ribbon. A shell field there types with it; the lock's panel calls
    /// it up when it follows.
    fn osk_wanted(&self) -> bool {
        if self.input_pad_display().is_some() {
            return self.input_pad.keys;
        }
        let display = self.osk_display();
        let on_ribbon = display.is_some_and(|i| self.view_of_display(i) == subline_ipc::View::Ribbon);
        let typing = self.field.is_some() || (on_ribbon && self.text_inputs.active().is_some() && !self.lock.locked);
        let lock = self.lock_wants_keys() && !self.osk.dismissed;
        display.is_some() && self.settings.flag("shell.osk") && ((typing && !self.osk.dismissed && self.osk_auto()) || self.osk.manual || lock)
    }

    pub fn osk_aim(&mut self) {
        // A finger holds it where a pull has it.
        if self.osk.slide.is_held() {
            return;
        }
        let display = self.osk_display();
        let wanted = self.osk_wanted();
        if wanted && let Some(i) = display {
            let output = self.displays.list[i].output.clone();
            if self.displays.osk.as_ref() != Some(&output) && self.osk.is_up() {
                self.osk.slide = Slide::at(0.0);
            }
            self.displays.osk = Some(output);
        }
        let target = if wanted { 1.0 } else { 0.0 };
        if target != self.osk.slide.target {
            self.providers.key_sounds_hold(wanted && self.settings.flag("keyboard.sound"));
            self.osk.slide.aim(target, Instant::now(), self.recognizer.config.spring_omega);
            if !wanted {
                self.osk_release_held();
                self.osk_menu_close();
            }
        }
    }

    /// The keyboard held at `value` (0..1) on the display at hand, by a finger pulling it up.
    pub fn osk_follow(&mut self, value: f64) {
        self.osk_hold(value, false);
    }

    /// `from_side`: held coming in from the right edge rather than from below.
    fn osk_hold(&mut self, value: f64, from_side: bool) {
        if let Some(output) = self.current_output().cloned() {
            if self.displays.osk.as_ref() != Some(&output) && !self.osk.slide.is_held() {
                self.osk.slide = Slide::at(0.0);
            }
            self.displays.osk = Some(output);
        }
        self.osk.from_side = from_side;
        self.osk.slide.hold(value);
        self.relayout();
        self.request_redraw();
    }

    /// The keyboard's reveal per unit of the edge's progress (screen heights) coming in from the side.
    fn osk_side_per_progress(&self) -> f64 {
        self.extent(subline_gesture::Axis::Vertical) / self.extent(subline_gesture::Axis::Horizontal)
    }

    /// The right edge pulled `progress` inward: a keyboard that is down comes in with the finger.
    pub fn osk_edge_drag(&mut self, progress: f64) {
        if self.osk.is_up() || !self.settings.flag("shell.osk") || self.input_pad_display().is_some() {
            return;
        }
        let value = (progress * self.osk_side_per_progress()).min(1.0);
        self.osk_hold(value, true);
    }

    /// The right edge let go of at `velocity` (progress/s). Whether the keyboard came in, if the
    /// pull held it: it stays when the finger would have carried it `gesture.keyboard_mm` in.
    /// Half the screen's width would be too far for a thumb at the edge.
    pub fn osk_edge_let_go(&mut self, progress: f64, velocity: f64) -> Option<bool> {
        if !(self.osk.slide.is_held() && self.osk.from_side) {
            return None;
        }
        let config = &self.recognizer.config;
        let mm = config.screen_mm.1;
        let open = subline_gesture::projected(progress * mm, velocity * mm, config.projection_decel_s) >= config.keyboard_mm;
        let velocity = velocity * self.osk_side_per_progress();
        if open {
            self.osk.manual = true;
            self.osk.dismissed = false;
        }
        self.osk_let_go(velocity);
        Some(open)
    }

    /// Let go of by the finger: on to where it is wanted, at the finger's speed.
    pub fn osk_let_go(&mut self, velocity: f64) {
        if !self.osk.slide.is_held() {
            self.osk_aim();
            return;
        }
        let target = if self.osk_wanted() { 1.0 } else { 0.0 };
        self.osk.slide.go(target, velocity, Instant::now(), self.recognizer.config.spring_omega);
        if target == 0.0 {
            self.osk_release_held();
        }
        self.relayout();
    }

    /// Whether the keyboard comes up by itself for something to type into.
    pub fn osk_auto(&self) -> bool {
        match self.settings.choice("keyboard.show") {
            "auto" => !self.keyboard_attached,
            "typing" => true,
            _ => false,
        }
    }

    /// A physical keyboard came or went. Pulled out while typing, the on-screen one comes back
    /// even if it was put away.
    pub fn osk_keyboard_changed(&mut self) {
        if !self.keyboard_attached && self.settings.choice("keyboard.show") == "auto" {
            self.osk_wake();
        } else {
            self.osk_aim();
            self.relayout();
        }
        self.request_redraw();
    }

    fn osk_release_held(&mut self) {
        let held: Vec<u32> = self.osk.touches.iter_mut().flat_map(|t| std::mem::take(&mut t.held)).collect();
        for code in held.into_iter().rev() {
            self.osk_send(code, KeyState::Released);
        }
    }

    pub fn text_input_changed(&mut self, was: bool, now: bool) {
        if now && !was {
            self.osk.dismissed = false;
            if !self.osk.is_up() {
                self.osk.from_side = false;
            }
        }
        if !now {
            self.osk.automaton = Automaton::new();
        }
        self.input_method_sync();
        self.osk_aim();
        self.relayout();
    }

    /// Keyboard focus moved: finish the syllable being composed where it was typed.
    pub fn text_input_focus(&mut self, surface: Option<smithay::reexports::wayland_server::protocol::wl_surface::WlSurface>) {
        if self.text_inputs.focus() != surface.as_ref() {
            self.compose_flush();
        }
        self.text_inputs.set_focus(surface);
        self.input_method_sync();
        self.osk_aim();
    }

    /// Something to type into came or went: the keyboard follows, unless put away by hand.
    pub fn osk_wake(&mut self) {
        self.osk.dismissed = false;
        self.osk_aim();
        self.relayout();
    }

    /// A physical keyboard is typing: the on-screen one stays down.
    pub fn osk_put_away(&mut self) {
        self.osk.dismissed = true;
        self.osk.manual = false;
        self.osk_aim();
        self.relayout();
    }

    pub fn osk_show(&mut self) {
        self.osk.dismissed = false;
        self.osk.manual = true;
        self.osk_aim();
        self.relayout();
    }

    /// Latin keys, or Hangul back.
    pub fn osk_latin(&mut self, latin: bool) {
        self.compose_flush();
        self.osk.board.set_hangul(!latin);
    }

    pub fn osk_hangul(&self) -> bool {
        self.osk.board.hangul
    }

    /// Finishes the syllable being composed where it was typed: before focus moves, and before a
    /// click or tap that may move the cursor.
    pub fn compose_flush(&mut self) {
        let rest = self.osk.automaton.flush();
        if !rest.is_empty() {
            self.type_text(&rest, "");
        }
    }

    /// A physical key on its way to the app: the OSK's Hangul state and automaton serve the
    /// physical keyboard too, by key position. Returns whether the key was taken.
    pub fn compose_key(&mut self, evdev: u32, mods: &ModifiersState, sym: Keysym) -> bool {
        if sym == Keysym::Hangul && (self.lock.locked || self.field.as_ref().is_some_and(|f| f.secret())) {
            return true;
        }
        if sym == Keysym::Hangul {
            self.compose_flush();
            let hangul = !self.osk.board.hangul;
            self.osk.board.set_hangul(hangul);
            return true;
        }
        const MODIFIERS: [u32; 9] = [29, 42, 54, 56, 58, 97, 100, 125, 126];
        if MODIFIERS.contains(&evdev) || !self.typing() {
            return false;
        }
        let letter = us_char(evdev, mods.shift).filter(|c| c.is_ascii_alphabetic());
        match letter {
            Some(c) if self.composing() && !(mods.ctrl || mods.alt || mods.logo) => {
                let step = self.osk.automaton.key(c);
                let mut commit = step.commit;
                if !step.consumed {
                    commit.push(c);
                }
                self.type_text(&commit, &step.preedit);
                true
            }
            _ if evdev == code::BACKSPACE && !self.osk.automaton.is_empty() && !(mods.ctrl || mods.alt) => {
                let preedit = self.osk.automaton.backspace().preedit;
                self.type_text("", &preedit);
                true
            }
            _ => {
                self.compose_flush();
                false
            }
        }
    }

    /// What the keyboard keeps of display `output`'s bottom, from its top down, while windows make
    /// room by resizing (`keyboard.adjust`): only while it is up there for an app, not for a
    /// shell field nor behind the lock.
    pub fn osk_room_of(&self, output: &smithay::output::Output) -> i32 {
        if self.settings.choice("keyboard.adjust") != "resize" || !self.osk.is_up() || self.lock.locked || self.field.is_some() {
            return 0;
        }
        let Some(i) = self.osk_shown() else { return 0 };
        if &self.displays.list[i].output != output {
            return 0;
        }
        let (Some(view), Some(top)) = (self.space.output_geometry(output), self.osk_top()) else { return 0 };
        (view.loc.y + view.size.h - top).max(0)
    }

    /// Whether `pos` is on the keyboard, up.
    pub fn osk_under(&self, pos: Point<f64, Logical>) -> bool {
        self.osk.is_up() && self.osk_rect().is_some_and(|(_, rect)| rect.to_f64().contains(pos))
    }

    /// `from_side`: called by the right-edge swipe, so it slides in and out sideways.
    pub fn osk_toggle_manual(&mut self, from_side: bool) {
        self.osk.from_side = from_side;
        self.osk.manual = !(self.osk.manual || self.osk.is_up());
        if !self.osk.manual {
            self.osk.dismissed = true;
        }
        self.osk_aim();
        self.relayout();
    }

    pub fn osk_claims(&mut self, event: TouchEvent) -> bool {
        match event {
            TouchEvent::Down { slot, x, y } => {
                let Some(pos) = self.denormalized(x, y) else { return false };
                // An open menu takes every touch: its rows, or a tap anywhere to close it.
                if self.osk.menu.is_open() {
                    let now = Instant::now();
                    self.osk.touches.push(Touch { slot, start: pos, at: pos, since: now, held: Vec::new(), done: true, swiped: false, away: None, popup: None, menu: Some(false) });
                    self.osk_menu_touch(pos);
                    return true;
                }
                if !self.osk_under(pos) {
                    return false;
                }
                self.osk.touches.push(Touch {
                    slot,
                    start: pos,
                    at: pos,
                    since: Instant::now(),
                    held: Vec::new(),
                    done: false,
                    swiped: false,
                    away: None,
                    popup: None,
                    menu: None,
                });
                self.osk_land(slot);
                true
            }
            TouchEvent::Motion { slot, .. } | TouchEvent::Up { slot } => self.osk.touches.iter().any(|t| t.slot == slot),
            TouchEvent::Frame | TouchEvent::Cancel => !self.osk.touches.is_empty(),
        }
    }

    fn osk_key_at(&self, pos: Point<f64, Logical>) -> Option<Key> {
        let (form, rect) = self.osk_rect()?;
        let local = pos - rect.loc.to_f64();
        hit(&self.osk_keys(form, rect), local.x, local.y).cloned()
    }

    /// Repeating keys, modifiers and layer keys act when the finger lands; everything else waits
    /// for the lift.
    fn osk_land(&mut self, slot: u32) {
        let Some(t) = self.osk.touches.iter().find(|t| t.slot == slot) else { return };
        let (since, at) = (t.since, t.at);
        self.osk_shader_press(at);
        let key = self.osk_key_at(at);
        let action = key.as_ref().map(|k| k.action);
        if let Some(key) = &key {
            let cue = match self.osk_secret() {
                // A password's keys are not told apart by their sound.
                true if matches!(key.action, Action::Char(_) | Action::Space) => crate::feedback::Cue::Key(Class::Letter, None),
                true => crate::feedback::Cue::Key(class_of(key.action), None),
                false => crate::feedback::Cue::Key(class_of(key.action), key_id(key)),
            };
            self.cue_felt(cue, slot != POINTER_SLOT);
        }
        if action == Some(Action::Shift) {
            self.osk.board.shift_tap(slot);
            self.osk.touch(slot).done = true;
            return;
        }
        if let Some(Action::Mod(_) | Action::Symbols | Action::Function) = action {
            match action {
                Some(Action::Mod(m)) => {
                    self.osk.board.mods.tap(m);
                    // Latched on the function page, it is for a letter: the letters come back.
                    if self.osk.board.locked == Some(Layer::Function) && self.osk.board.mods.get(m) == Latch::Latched {
                        self.osk.board.locked = None;
                    }
                }
                Some(Action::Symbols) => self.osk.board.hold = Some((Layer::Symbols, slot)),
                _ => self.osk.board.hold = Some((Layer::Function, slot)),
            }
            if matches!(action, Some(Action::Symbols | Action::Function)) {
                self.osk.board.hold_used = false;
            }
            self.osk.touch(slot).done = true;
            return;
        }
        if matches!(action, Some(Action::Language | Action::Page(None))) || matches!(action, Some(Action::Char(_))) && self.settings.flag("keyboard.long_press") {
            crate::touch::LongPress::arm(&self.loop_handle, OSK_LONG_PRESS, (slot, since), |state, _, (slot, since)| state.osk_long_press(slot, since));
        }
        self.osk.board.hold_used = true;
        let code = match action {
            Some(Action::Key(code)) => code,
            Some(Action::Backspace) if self.osk.automaton.is_empty() => code::BACKSPACE,
            Some(Action::Backspace) => {
                let preedit = self.osk.automaton.backspace().preedit;
                self.type_text("", &preedit);
                self.osk.touch(slot).done = true;
                self.osk_compose_repeat(slot, since);
                return;
            }
            _ => return,
        };
        self.compose_flush();
        let mut held: Vec<u32> = self.osk.board.mods.active().map(|m| m.evdev()).collect();
        if self.osk.board.shifted() {
            held.push(code::LEFTSHIFT);
        }
        held.push(code);
        self.osk.board.mods.used();
        self.osk.board.shift_spent();
        for &c in &held {
            self.osk_send(c, KeyState::Pressed);
        }
        let t = self.osk.touch(slot);
        t.held = held;
        t.done = true;
    }

    /// ⌫ held over a syllable being composed: the app cannot repeat what it has not been sent,
    /// so the keyboard takes the syllable apart at the key repeat pace, then keeps deleting.
    fn osk_compose_repeat(&mut self, slot: u32, since: Instant) {
        let delay = Duration::from_millis(self.settings.number("keyboard.repeat_delay_ms") as u64);
        let every = Duration::from_secs_f64(1.0 / self.settings.number("keyboard.repeat_rate").max(1.0));
        let _ = self.loop_handle.insert_source(Timer::from_duration(delay), move |_, _, state| {
            if !state.osk.touches.iter().any(|t| t.slot == slot && t.since == since && !t.swiped) || !state.osk.is_up() {
                return TimeoutAction::Drop;
            }
            if state.osk.automaton.is_empty() {
                state.osk_send(code::BACKSPACE, KeyState::Pressed);
                state.osk_send(code::BACKSPACE, KeyState::Released);
            } else {
                let preedit = state.osk.automaton.backspace().preedit;
                state.type_text("", &preedit);
            }
            state.request_redraw();
            TimeoutAction::ToDuration(every)
        });
    }

    /// A character key still under the finger that landed on it at `since`: its alternates come
    /// up above it.
    fn osk_long_press(&mut self, slot: u32, since: Instant) {
        let Some((form, rect)) = self.osk_rect() else { return };
        let Some(t) = self.osk.touches.iter().find(|t| t.slot == slot && t.since == since) else { return };
        if t.done || t.popup.is_some() {
            return;
        }
        let (Some(landed), Some(now)) = (self.osk_key_at(t.start), self.osk_key_at(t.at)) else { return };
        if landed.rect != now.rect {
            return;
        }
        if matches!(landed.action, Action::Language | Action::Page(None)) {
            if self.osk_menu_open(landed.rect, slot != POINTER_SLOT) {
                self.osk.touch(slot).done = true;
                self.osk.touch(slot).menu = Some(true);
            }
            return;
        }
        let size = (rect.size.w as f64, rect.size.h as f64);
        let cells = alternates(&self.osk.arrangement, form, self.osk.board.shown_layer(), size, &landed);
        if cells.is_empty() {
            return;
        }
        let popup = popup_rect(landed.rect, cells.len(), size.0);
        let t = self.osk.touches.iter_mut().find(|t| t.slot == slot).unwrap();
        t.popup = Some(Popup { cells, rect: popup, picked: Some(0) });
        self.cue_felt(crate::feedback::Cue::Key(Class::Letter, None), slot != POINTER_SLOT);
        self.request_redraw();
    }

    pub fn osk_touch(&mut self, t_us: u64, event: TouchEvent) {
        match event {
            TouchEvent::Motion { slot, x, y } => {
                let Some(pos) = self.denormalized(x, y) else { return };
                let threshold = self.mm(4.0 * self.recognizer.config.move_threshold_mm);
                let origin = self.osk_rect().map_or(Point::default(), |(_, r)| r.loc.to_f64());
                let travel = self.osk_travel();
                let pad = self.input_pad_display().is_some();
                let window_us = self.recognizer.config.velocity_window_us;
                let reveal = self.osk.reveal(Instant::now());
                let Some(t) = self.osk.touches.iter_mut().find(|t| t.slot == slot) else { return };
                t.at = pos;
                if t.menu.is_some() {
                    self.osk_menu_touch(pos);
                    return;
                }
                if let Some(popup) = &mut t.popup {
                    let local = pos - origin;
                    popup.picked = popup_pick(popup, local.x);
                    return;
                }
                if let Some(away) = &mut t.away {
                    let (right, gone) = (away.right, if away.right { (pos.x - away.from.x) / travel.0 } else { (pos.y - away.from.y) / travel.1 });
                    let value = (away.reveal - gone).clamp(0.0, away.reveal);
                    away.speed.push(t_us, value);
                    self.osk_hold(value, right);
                    return;
                }
                let (dx, dy) = (pos.x - t.start.x, pos.y - t.start.y);
                // Sideways a finger also slides to the neighboring key, so it must go further.
                let right = dx > 1.5 * threshold && dx > dy.abs();
                if t.done && t.held.is_empty() || !(dy > threshold || right) {
                    return;
                }
                t.done = true;
                t.swiped = true;
                let held = std::mem::take(&mut t.held);
                if !pad {
                    let mut speed = VelocityTracker::new(window_us);
                    speed.push(t_us, reveal);
                    t.away = Some(Away { right, from: pos, reveal, speed });
                }
                for code in held.into_iter().rev() {
                    self.osk_send(code, KeyState::Released);
                }
                if pad {
                    self.osk_dismiss(right);
                } else {
                    self.osk_hold(reveal, right);
                }
            }
            TouchEvent::Up { slot } => {
                let Some(i) = self.osk.touches.iter().position(|t| t.slot == slot) else { return };
                let t = self.osk.touches.remove(i);
                if let Some(opener) = t.menu {
                    self.osk_menu_lift(t.at, opener);
                    return;
                }
                self.osk.board.shift_lift(slot);
                if let Some((layer, s)) = self.osk.board.hold
                    && s == slot
                {
                    self.osk.board.hold = None;
                    if layer == Layer::Symbols && !self.osk.board.hold_used {
                        self.osk.board.toggle_symbols();
                    }
                }
                for &code in t.held.iter().rev() {
                    self.osk_send(code, KeyState::Released);
                }
                if let Some(away) = &t.away {
                    let velocity = away.speed.velocity();
                    let config = &self.recognizer.config;
                    let value = self.osk.reveal(Instant::now());
                    if subline_gesture::projected(value, velocity, config.projection_decel_s) <= config.commit_fraction {
                        self.osk_dismiss(away.right);
                    }
                    self.osk_let_go(velocity);
                    return;
                }
                let key = (!t.swiped).then(|| self.osk_key_at(t.pressed_at())).flatten();
                let mut preview = None;
                if let Some(popup) = &t.popup {
                    if let Some(i) = popup.picked {
                        preview = Some((popup.cells[i].label.clone(), popup_cell(popup, i), self.osk_color(Role::OskPreviewPicked)));
                        self.osk_press(popup.cells[i].action);
                    }
                } else if !t.done
                    && let Some(key) = &key
                {
                    if matches!(key.action, Action::Char(_)) && self.settings.flag("keyboard.preview") {
                        preview = Some((key.label.clone(), preview_rect(key.rect, self.osk_width()), self.osk_color(Role::OskPreview)));
                    }
                    self.osk_press(key.action);
                }
                if let Some(key) = key {
                    self.osk.fades.push(Fade { key: key.rect, preview, at: Instant::now() });
                }
            }
            TouchEvent::Cancel => {
                self.osk_release_held();
                let away = self.osk.touches.iter().any(|t| t.away.is_some());
                self.osk.touches.clear();
                if away {
                    self.osk_let_go(0.0);
                }
                self.osk.board.hold = None;
                self.osk.board.shift_hold = None;
            }
            _ => {}
        }
    }

    /// How far the keyboard goes to be away: to the right, and down.
    fn osk_travel(&self) -> (f64, f64) {
        let view = self.osk_view().unwrap_or_default();
        let top = self.osk_form().map_or(view.loc.y, |(_, r)| r.loc.y);
        (view.size.w.max(1) as f64, (view.loc.y + view.size.h - top).max(1) as f64)
    }

    fn osk_width(&self) -> f64 {
        self.osk_form().map_or(0.0, |(_, r)| r.size.w as f64)
    }

    /// Swiping the keyboard down puts it away downward; swiping it right pushes it back into
    /// the right edge it is called from.
    fn osk_dismiss(&mut self, right: bool) {
        if self.input_pad_display().is_some() {
            self.input_pad.keys = false;
            self.osk_aim();
            self.request_redraw();
            return;
        }
        let osk = &mut self.osk;
        osk.manual = false;
        osk.dismissed = true;
        osk.from_side = right;
        self.osk_aim();
        self.relayout();
    }

    pub(crate) fn osk_press(&mut self, action: Action) {
        // A password is typed in Latin letters: no Hangul behind the lock, nor for a secret field.
        if action == Action::Language && (self.lock.locked || self.field.as_ref().is_some_and(|f| f.secret())) {
            return;
        }
        // The outside input method composes from keys: characters go to it as their keys.
        let external = self.text_owner() == crate::input::TextOwner::External;
        let typing = self.typing() && !external;
        let composing = self.composing();
        let osk = &mut self.osk;
        let (mut commit, mut preedit) = (String::new(), None);
        let mut key = None;
        if !matches!(action, Action::Shift | Action::Language) {
            osk.board.hold_used = true;
        }
        match action {
            // With a modifier on, or nothing to type into, a character goes out as its key.
            Action::Char(c) if (osk.board.mods.any() || !typing) && osk.arrangement.keymap.key(c).is_some() => {
                commit = osk.automaton.flush();
                preedit = Some(String::new());
                key = osk.arrangement.keymap.key(c);
            }
            Action::Char(c) if composing && osk.board.hold.is_none() && osk.board.locked.is_none() && matches!(osk.board.layer, Layer::Hangul | Layer::HangulShift) => {
                let step = osk.automaton.key(c);
                commit = step.commit;
                if !step.consumed {
                    commit.push(c);
                }
                preedit = Some(step.preedit);
            }
            Action::Char(c) => {
                commit = osk.automaton.flush();
                commit.push(c);
                preedit = Some(String::new());
            }
            Action::Space if osk.board.mods.any() || !typing => {
                commit = osk.automaton.flush();
                preedit = Some(String::new());
                key = Some((code::SPACE, false));
            }
            Action::Space => {
                commit = osk.automaton.flush() + " ";
                preedit = Some(String::new());
            }
            Action::Page(page) => osk.board.locked = page,
            Action::Backspace | Action::Key(_) | Action::Mod(_) | Action::Symbols | Action::Function | Action::Shift => {}
            Action::Enter => {
                commit = osk.automaton.flush();
                preedit = Some(String::new());
                key = Some((code::ENTER, false));
            }
            Action::Language => {
                commit = osk.automaton.flush();
                preedit = Some(String::new());
                let hangul = !osk.board.hangul;
                osk.board.set_hangul(hangul);
                if external {
                    key = Some((KEY_HANGEUL, false));
                }
            }
        }
        if matches!(action, Action::Char(_)) {
            osk.board.shift_spent();
        }
        // Clearing a preedit the built-in composition never set would clear the input method's.
        if let Some(preedit) = preedit
            && !(external && commit.is_empty() && preedit.is_empty())
        {
            self.type_text(&commit, &preedit);
        }
        if let Some((code, shift)) = key {
            self.osk_tap_key(code, shift);
        }
        self.osk_aim();
    }

    fn osk_tap_key(&mut self, code: u32, shift: bool) {
        let mut keys: Vec<u32> = self.osk.board.mods.active().map(|m| m.evdev()).collect();
        if shift || self.osk.board.shifted() {
            keys.push(code::LEFTSHIFT);
        }
        keys.push(code);
        self.osk.board.mods.used();
        self.osk.board.shift_spent();
        for &c in &keys {
            self.osk_send(c, KeyState::Pressed);
        }
        for &c in keys.iter().rev() {
            self.osk_send(c, KeyState::Released);
        }
    }

    fn osk_send(&mut self, evdev: u32, state: KeyState) {
        tracing::debug!(evdev, ?state, "osk key");
        let time = self.start_time.elapsed().as_micros() as u64;
        self.key_input(Keycode::new(evdev + 8), state, InputTime::from_micros(time), false);
    }

    /// The keys, their labels and the panel are drawn once into two textures (`OskBaked`) and
    /// again only when what they show changes; pressed keys, previews and popups go over them.
    /// The labels' texture is over the pressed keys, which are over the keys' texture.
    pub fn osk_elements<R>(&mut self, renderer: &mut R, scale: f64) -> Vec<ShellElement<R>>
    where
        R: Bake,
        R::TextureId: Clone + Send + 'static,
    {
        let Some((form, rect)) = self.osk_rect() else { return Vec::new() };
        let now = self.frame;
        let keys = self.osk_keys(form, rect);
        let show_preview = self.settings.flag("keyboard.preview");
        let origin = rect.loc.to_f64();
        let geometry = Geometry::of(rect.size, rows(&keys), self.osk_skin());
        let shades = [Role::OskPreview, Role::OskShadow, Role::OskPreviewPicked, Role::OskPreviewText, Role::OskPressed].map(|r| (r, self.osk_color(r)));
        let role = |r: Role| shades.iter().find(|(s, _)| *s == r).map_or_else(|| crate::look::role(r), |(_, c)| *c);
        let (radius, width) = (geometry.radius, rect.size.w as f64);
        let on_screen = |r: Rectangle<f64, Logical>| geometry.on_screen(origin, r);

        // Keys under a finger, and keys let go fading back, with how pressed they look.
        let mut pressed: Vec<((f64, f64, f64, f64), f32)> = Vec::new();
        let mut previews: Vec<(String, Rectangle<f64, Logical>, [u8; 4], f32)> = Vec::new();
        let mut popups: Vec<(Vec<String>, Rectangle<f64, Logical>, Option<usize>)> = Vec::new();
        for t in &self.osk.touches {
            if t.swiped || t.menu.is_some() {
                continue;
            }
            let local = t.pressed_at() - origin;
            let Some(key) = hit(&keys, local.x, local.y) else { continue };
            pressed.push((key.rect, 1.0));
            if let Some(popup) = &t.popup {
                popups.push((popup.cells.iter().map(|c| c.label.clone()).collect(), popup.rect, popup.picked));
            } else if show_preview && !t.done && matches!(key.action, Action::Char(_)) {
                previews.push((key.label.clone(), preview_rect(key.rect, width), role(Role::OskPreview), 1.0));
            }
        }
        for fade in &self.osk.fades {
            let t = now.saturating_duration_since(fade.at).as_secs_f64() * crate::motion::pace();
            let press = (1.0 - t / PRESS_FADE.as_secs_f64()).max(0.0);
            pressed.push((fade.key, (press * press) as f32));
            if let Some((label, r, color)) = &fade.preview {
                let f = (t / PREVIEW_FADE.as_secs_f64()).min(1.0);
                let r = Rectangle::new(r.loc - Point::from((0.0, 0.08 * r.size.h * f)), r.size);
                previews.push((label.clone(), r, *color, (1.0 - f) as f32));
            }
        }

        let mut front = Vec::new();
        let callout = |marks: &mut Vec<Mark>, r: Rectangle<i32, Logical>, color: [u8; 4], alpha: f32| {
            marks.push(Mark::Shape { rect: r, radius, color, alpha });
            let shadow = Rectangle::new(r.loc + Point::from((-1, 2)), r.size + Size::from((2, 2)));
            marks.push(Mark::Shape { rect: shadow, radius: radius + 1, color: role(Role::OskShadow), alpha: 0.4 * alpha });
        };
        for (cells, r, picked) in popups {
            let n = cells.len();
            let mut texts = Vec::new();
            let mut shapes = Vec::new();
            for (i, label) in cells.into_iter().enumerate() {
                let cell = on_screen(popup_cell_rect(r, n, i));
                let inner = Rectangle::new(cell.loc + Point::from((3, 3)), cell.size - Size::from((6, 6)));
                if picked == Some(i) {
                    shapes.push(Mark::Shape { rect: inner, radius, color: role(Role::OskPreviewPicked), alpha: 1.0 });
                }
                let color = if picked == Some(i) { role(Role::OskPreviewText) } else { pal().white };
                texts.push(Mark::Text { text: label, font: PREVIEW_FONT * 0.85, color, center: center(cell), alpha: 1.0 });
            }
            front.extend(texts);
            front.extend(shapes);
            callout(&mut front, on_screen(r), role(Role::OskPreview), 1.0);
        }
        for (label, r, color, alpha) in previews {
            let r = on_screen(r);
            front.push(Mark::Text { text: label, font: PREVIEW_FONT, color: role(Role::OskPreviewText), center: center(r), alpha });
            callout(&mut front, r, color, alpha);
        }

        let board = &self.osk.board;
        let mut presses = Vec::new();
        for key in &keys {
            let press = pressed.iter().filter(|p| p.0 == key.rect).map(|p| p.1).fold(0.0, f32::max);
            if press > 0.0 {
                // A latched key keeps showing its state while pressed.
                let press = if latch(board, key.action) == Latch::Off { press } else { 0.5 * press };
                presses.push(Mark::Shape { rect: geometry.key_rect(origin, key.rect), radius, color: role(Role::OskPressed), alpha: press });
            }
        }

        let panel = self.osk_panel(rect);
        let mut elements = self.osk_menu_elements(renderer, scale);
        let mut solids = 0;
        draw_marks(&mut self.paint, &mut self.osk.solids, renderer, scale, &front, &mut elements, &mut solids);
        let shading = self.osk_shading(renderer, &keys, origin, panel);
        let fill = shading.as_ref().and_then(|s| s.background);
        self.osk_bake(renderer, form, rect.size, panel.size, scale, fill.is_none());
        let mut shown = [&mut self.osk.baked.labels, &mut self.osk.baked.keys].map(|textures| R::kept(textures).as_mut().map(|b| b.element(0, panel.loc, panel.size, scale, 1.0))).into_iter();
        let commit = self.osk.shaders.commit;
        let through = |element: Option<ShellElement<R>>, layer: f32| match (element, &shading) {
            (Some(ShellElement::Baked(e)), Some(Shades { keys: Some(key), inputs, .. })) => Some(ShellElement::Shaded(crate::osk_shader::Shaded::new(e, *key, std::sync::Arc::new(inputs.uniforms(layer)), commit))),
            (element, _) => element,
        };
        elements.extend(through(shown.next().flatten(), 1.0));
        draw_marks(&mut self.paint, &mut self.osk.solids, renderer, scale, &presses, &mut elements, &mut solids);
        elements.extend(through(shown.next().flatten(), 0.0));
        if let (Some(key), Some(s)) = (fill, &shading) {
            let geometry = panel.to_physical_precise_round(scale);
            let id = self.osk.shaders.fill.get_or_insert_with(smithay::backend::renderer::element::Id::new).clone();
            elements.push(ShellElement::ShadedFill(crate::osk_shader::ShadedFill::new(id, geometry, key, std::sync::Arc::new(s.inputs.uniforms(0.0)), commit)));
        }

        // A soft shadow over what is behind: the keyboard is a sheet laid on it.
        let mut back = Vec::new();
        for i in 0..SHADOW_PX {
            let f = 1.0 - i as f32 / SHADOW_PX as f32;
            let strip = Rectangle::new(panel.loc - Point::from((0, i + 1)), (panel.size.w, 1).into());
            back.push(Mark::Solid { rect: strip, color: [0.0, 0.0, 0.0, 1.0], alpha: 0.28 * f * f });
        }
        draw_marks(&mut self.paint, &mut self.osk.solids, renderer, scale, &back, &mut elements, &mut solids);
        elements
    }

    /// The skin's shaders this renderer draws with now, and what they are told; none where it has
    /// no shaders, behind the lock, or where none compiles.
    fn osk_shading<R: Bake>(&mut self, renderer: &mut R, keys: &[Key], origin: Point<f64, Logical>, panel: Rectangle<i32, Logical>) -> Option<Shades> {
        if self.osk_skin().is_none() || !self.osk.shaders.any() {
            return None;
        }
        let usable = |shader: &Option<crate::osk_shader::Shader>, texture: bool, renderer: &mut R| {
            let shader = shader.as_ref()?;
            matches!(renderer.user_shader(shader, texture), Some(Ok(()))).then_some(shader.key)
        };
        let (background, keys_shader) = (usable(&self.osk.shaders.background, false, renderer), usable(&self.osk.shaders.keys, true, renderer));
        if background.is_none() && keys_shader.is_none() {
            return None;
        }
        let now = self.frame;
        let moving = self.osk.slide.motion.is_moving();
        let awake = self.osk.shaders.awake(now, self.osk.is_up(), moving);
        let time = self.osk.shaders.tick(now, awake);
        let (w, h) = (panel.size.w.max(1) as f64, panel.size.h.max(1) as f64);
        let across = |r: (f64, f64, f64, f64)| {
            let (x, y) = (origin.x + r.0 - panel.loc.x as f64, origin.y + r.1 - panel.loc.y as f64);
            [(x / w) as f32, (1.0 - (y + r.3) / h) as f32, (r.2 / w) as f32, (r.3 / h) as f32]
        };
        let pressed = self.osk.touches.iter().filter(|t| !t.swiped && t.menu.is_none()).filter_map(|t| hit(keys, t.pressed_at().x - origin.x, t.pressed_at().y - origin.y)).map(|k| across(k.rect)).collect();
        // The ages of the presses stand still with the time.
        let ages = |at: Instant| if awake { now.saturating_duration_since(at).as_secs_f32() } else { 1000.0 };
        let inputs = crate::osk_shader::Inputs {
            time,
            size: (panel.size.w as f32, panel.size.h as f32),
            reveal: self.osk.reveal(now) as f32,
            presses: self.osk.shaders.presses.iter().map(|(at, when)| (*at, ages(*when))).collect(),
            pressed,
        };
        Some(Shades { background, keys: keys_shader, inputs })
    }

    /// Draws the keyboard's textures anew if they do not show what it shows now.
    fn osk_bake<R>(&mut self, renderer: &mut R, form: Form, size: Size<i32, Logical>, panel: Size<i32, Logical>, scale: f64, panel_fill: bool)
    where
        R: Bake,
        R::TextureId: Clone + Send + 'static,
    {
        let hints = self.settings.flag("keyboard.long_press");
        let dark = self.lock.locked;
        let context = renderer.context_id();
        // Laying out every key to find the textures still right is most of a frame's work for the
        // keyboard: what the picture is made from is told first.
        let quick = {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            (format!("{:?} {form:?}", self.osk.board), self.osk.rearranged, size.w, size.h, panel.w, panel.h, hints, dark, panel_fill).hash(&mut h);
            ((scale * 1000.0) as u64, crate::look::generation(), self.paint.text_scale().to_bits()).hash(&mut h);
            h.finish()
        };
        let made = |t: &mut Textures<PictureKey>| R::kept(t).as_ref().is_some_and(|b| b.made_in(&context));
        if self.osk.baked.quick == Some(quick) && made(&mut self.osk.baked.labels) && made(&mut self.osk.baked.keys) {
            return;
        }
        self.osk.baked.quick = Some(quick);
        let skin = self.osk.skin.as_ref().filter(|_| !dark);
        let picture = Self::osk_picture(&mut self.paint, &self.osk.arrangement, &self.osk.board, form, size, panel, hints, dark, skin, panel_fill);
        let Osk { baked, solids_baked, .. } = &mut self.osk;
        if baked.held != Some((panel, scale)) {
            self.paint.release(Hold::Osk);
            baked.held = Some((panel, scale));
        }
        let pixels = panel.to_f64().to_physical(scale).to_i32_round();
        for (textures, marks) in [(&mut baked.labels, picture.labels), (&mut baked.keys, picture.keys)] {
            let key = (panel, scale, marks);
            let kept = R::kept(textures);
            if kept.as_ref().is_some_and(|b| b.shows(&key, &context)) {
                continue;
            }
            let start = Instant::now();
            self.paint.hold_more(Hold::Osk);
            let mut content = Vec::new();
            draw_marks(&mut self.paint, solids_baked, renderer, scale, &key.2, &mut content, &mut 0);
            self.paint.hold_end();
            if bake_into(renderer, kept, key, pixels, scale, &content) {
                baked.bakes += 1;
            }
            tracing::debug!(us = start.elapsed().as_micros() as u64, "osk bake");
        }
    }

    /// Once its labels are ready (`osk_prepare`), the keyboard still down on `output` is drawn
    /// into its textures for the state it is in, so that it comes up without drawing them.
    pub fn osk_bake_ahead<R>(&mut self, output: &smithay::output::Output, renderer: &mut R, scale: f64)
    where
        R: Bake,
        R::TextureId: Clone + Send + 'static,
    {
        if !self.osk.baked.ahead || !self.osk.baked.waiting.is_empty() {
            return;
        }
        self.osk.baked.ahead = false;
        let Some(view) = self.space.output_geometry(output) else { return };
        let (form, rect) = self.osk_form_in(view);
        let panel = Size::from((rect.size.w, view.loc.y + view.size.h - rect.loc.y));
        self.osk_bake(renderer, form, rect.size, panel, scale, true);
    }

    /// What the keyboard's textures show, in the panel's own coordinates: the panel and the
    /// keys, and over them the labels.
    /// `dark`: the lock's keyboard, black keys and a white Enter.
    #[allow(clippy::too_many_arguments)]
    #[allow(clippy::too_many_arguments)]
    fn osk_picture(paint: &mut crate::text::Paint, arrangement: &Arrangement, board: &Board, form: Form, size: Size<i32, Logical>, panel: Size<i32, Logical>, hints_on: bool, dark: bool, skin: Option<&Skin>, panel_fill: bool) -> Picture {
        let role = |r: Role| skinned(skin, r);
        let keys_drawn = skin.map(|s| s.keys).unwrap_or_default();
        let area = (size.w as f64, size.h as f64);
        let keys = layout(arrangement, form, board.shown_layer(), area);
        let hints = if hints_on { hints(arrangement, form, board.shown_layer(), area) } else { Vec::new() };
        let geometry = Geometry::of(size, rows(&keys), skin);
        let (row_h, radius) = (geometry.row_h, geometry.radius);
        let panel_color = if dark { [11, 11, 11, 255] } else { role(Role::OskPanel) };
        let origin = Point::default();
        let mut labels = Vec::new();
        let mut bodies = Vec::new();
        for key in &keys {
            let r = geometry.key_rect(origin, key.rect);
            let latch = latch(board, key.action);
            let color = match (key.action, latch) {
                (_, Latch::Latched) => role(Role::OskLatched),
                (_, Latch::Locked) => role(Role::OskLocked),
                (Action::Enter, _) if dark => DARK_ENTER,
                (Action::Char(_) | Action::Space, _) if dark => DARK_KEY,
                (Action::Char(_) | Action::Space, _) => role(Role::OskKey),
                _ if dark => DARK_SPECIAL,
                (Action::Enter, _) => role(Role::OskEnter),
                _ => role(Role::OskSpecial),
            };
            let ink = match key.action {
                Action::Enter if dark => DARK_PANEL_INK,
                _ if dark => pal().white,
                Action::Char(_) | Action::Space => role(Role::OskKeyText),
                Action::Enter => role(Role::OskEnterText),
                _ => role(Role::OskSpecialText),
            };
            match keys_drawn.style.unwrap_or(KeyStyle::Fill) {
                KeyStyle::Fill => {
                    bodies.push(Mark::Shape { rect: r, radius, color, alpha: 1.0 });
                    bodies.push(Mark::Shape { rect: Rectangle::new(r.loc + Point::from((0, 1)), r.size), radius, color: role(Role::OskEdge), alpha: 1.0 });
                }
                KeyStyle::Flat => bodies.push(Mark::Shape { rect: r, radius, color, alpha: 1.0 }),
                KeyStyle::Outline => {
                    let w = i32::from(keys_drawn.outline.unwrap_or(1));
                    let inner = Rectangle::new(r.loc + Point::from((w, w)), r.size - Size::from((2 * w, 2 * w)));
                    bodies.push(Mark::Shape { rect: inner, radius: (radius - w).max(0), color: panel_color, alpha: 1.0 });
                    bodies.push(Mark::Shape { rect: r, radius, color, alpha: 1.0 });
                }
            }
            if latch == Latch::Locked {
                let w = ((r.size.w as f64 * 0.3).min(row_h * 0.4)).round() as i32;
                let h = (row_h * 0.06).round().max(2.0) as i32;
                let mark = Rectangle::new((r.loc.x + (r.size.w - w) / 2, r.loc.y + r.size.h - h - (row_h * 0.1).round() as i32).into(), (w, h).into());
                labels.push(Mark::Shape { rect: mark, radius: h / 2, color: role(Role::OskLockMark), alpha: 1.0 });
            }
            let c = center(r);
            match key.action {
                Action::Language => {
                    let side = (row_h * 0.36 * keys_drawn.text_scale.unwrap_or(1.0)).round().clamp(12.0, 40.0) as u8;
                    labels.push(Mark::Glyph { glyph: Glyph::Globe { color: ink, size: side }, center: c, alpha: 1.0 });
                }
                Action::Space if keys_drawn.space_label == Some(false) => {}
                Action::Space => {
                    let name = if board.hangul { "한국어" } else { "English" };
                    let dim = if dark { pal().faint_cool } else { role(Role::OskLanguageDim) };
                    labels.push(Mark::Text { text: name.into(), font: FONT_SMALL, color: dim, center: c, alpha: 1.0 });
                }
                _ if !key.label.is_empty() => {
                    let text = match (key.action, latch) {
                        (Action::Shift, Latch::Latched) => "⬆",
                        (Action::Shift, Latch::Locked) => "⇪",
                        _ => key.label.as_str(),
                    };
                    let hint = hints.iter().find(|(h, _, _)| *h == key.rect);
                    let fonts = label_fonts(text, r.size.w as f32, row_h as f32, hint.is_some(), paint.text_scale() * keys_drawn.text_scale.unwrap_or(1.0) as f32);
                    // Clear of the lock mark beneath.
                    let lift = if latch == Latch::Locked { row_h * 0.06 } else { 0.0 };
                    let c = Point::from((c.x, c.y - lift));
                    labels.push(Mark::Text { text: text.into(), font: fonts.label, color: ink, center: c, alpha: 1.0 });
                    let faint = if dark { pal().faint_cool } else { role(Role::OskHint) };
                    if let Some((_, shift, symbol)) = hint {
                        let y = r.loc.y as f64 + row_h * 0.17;
                        if let Some(shift) = shift {
                            let at = Point::from((r.loc.x as f64 + row_h * 0.16, y));
                            labels.push(Mark::Text { text: shift.clone(), font: fonts.hint, color: faint, center: at, alpha: 1.0 });
                        }
                        if let Some(symbol) = symbol {
                            let at = Point::from((r.loc.x as f64 + r.size.w as f64 - row_h * 0.16, y));
                            labels.push(Mark::Text { text: symbol.clone(), font: fonts.hint, color: faint, center: at, alpha: 1.0 });
                        }
                    }
                }
                _ => {}
            }
        }
        bodies.push(Mark::Solid { rect: Rectangle::from_size((panel.w, 1).into()), color: [1.0; 4], alpha: 0.07 });
        if panel_fill {
            bodies.push(Mark::Solid { rect: Rectangle::from_size(panel), color: if dark { DARK_PANEL } else { role(Role::OskPanel).map(|c| c as f32 / 255.0) }, alpha: 1.0 });
        }
        Picture { labels, keys: bodies }
    }

    /// The labels and keys of every layer the keyboard would show on `output` are rasterized a
    /// few at a time while the loop is idle, so that neither its first frame nor a layer change
    /// has to.
    pub fn osk_prepare(&mut self, output: &smithay::output::Output, scale: f64) {
        let Some(view) = self.space.output_geometry(output) else { return };
        let (form, rect) = self.osk_form_in(view);
        let panel = Size::from((rect.size.w, view.loc.y + view.size.h - rect.loc.y));
        if self.osk.baked.prepared == Some((panel, scale)) {
            return;
        }
        self.osk.baked.prepared = Some((panel, scale));
        self.osk.baked.ahead = true;
        if self.osk.baked.held != Some((panel, scale)) {
            self.paint.release(Hold::Osk);
            self.osk.baked.held = Some((panel, scale));
        }
        let hints = self.settings.flag("keyboard.long_press");
        let mut boards = Vec::new();
        for hangul in [self.osk.board.hangul, !self.osk.board.hangul] {
            let mut board = Board { hold: None, ..self.osk.board.clone() };
            board.set_hangul(hangul);
            boards.push(board.clone());
            board.set_shift(true);
            boards.push(board.clone());
            board.shift_locked = true;
            boards.push(board.clone());
            board.set_shift(false);
            for page in [Layer::Symbols, Layer::Symbols2, Layer::Function] {
                board.locked = Some(page);
                boards.push(board.clone());
            }
            board.locked = None;
            board.hold = Some((Layer::Function, 0));
            boards.push(board);
        }
        let mut waiting = Vec::new();
        for board in &boards {
            let picture = Self::osk_picture(&mut self.paint, &self.osk.arrangement, board, form, rect.size, panel, hints, false, self.osk.skin.as_ref(), true);
            for mark in picture.labels.into_iter().chain(picture.keys) {
                let raster = match mark {
                    Mark::Text { text, font, color, .. } => Mark::Text { text, font, color, center: Point::default(), alpha: 1.0 },
                    Mark::Shape { rect, radius, color, .. } => Mark::Shape { rect: Rectangle::from_size(rect.size), radius, color, alpha: 1.0 },
                    Mark::Glyph { glyph, .. } => Mark::Glyph { glyph, center: Point::default(), alpha: 1.0 },
                    Mark::Solid { .. } => continue,
                };
                if !waiting.contains(&raster) {
                    waiting.push(raster);
                }
            }
        }
        let idle = self.osk.baked.waiting.is_empty();
        self.osk.baked.waiting = waiting;
        if idle {
            // A step at a time between the loop's other events, not only when it next wakes.
            let _ = self.loop_handle.insert_source(Timer::immediate(), |_, _, state| {
                if state.osk_rasterize() { TimeoutAction::ToDuration(Duration::from_millis(1)) } else { TimeoutAction::Drop }
            });
        }
    }

    /// Rasterizes a few of what `osk_prepare` left; whether more are left.
    fn osk_rasterize(&mut self) -> bool {
        let Some((_, scale)) = self.osk.baked.prepared else { return false };
        let waiting = &mut self.osk.baked.waiting;
        let marks = waiting.split_off(waiting.len().saturating_sub(RASTER_STEP));
        self.paint.hold_more(Hold::Osk);
        for mark in marks {
            match mark {
                Mark::Text { text, font, color, .. } => _ = self.paint.label(&text, font, color, scale),
                Mark::Shape { rect, radius, color, .. } => _ = self.paint.rounded(rect.size, radius, color, scale),
                Mark::Glyph { glyph, .. } => _ = self.paint.glyph(glyph, scale),
                Mark::Solid { .. } => {}
            }
        }
        self.paint.hold_end();
        !self.osk.baked.waiting.is_empty()
    }
}

/// How many labels and keys are rasterized at a time: about a millisecond on the device.
const RASTER_STEP: usize = 8;

/// A soft shadow this many pixels tall above the keyboard.
const SHADOW_PX: i32 = 8;

type PictureKey = (Size<i32, Logical>, f64, Vec<Mark>);

/// The keyboard's pictures, each drawn once for what it shows, its size and scale.
#[derive(Default)]
pub struct OskBaked {
    labels: Textures<PictureKey>,
    keys: Textures<PictureKey>,
    /// How many times one of them has been drawn anew.
    pub bakes: u64,
    /// The size and scale of the labels held for them.
    held: Option<(Size<i32, Logical>, f64)>,
    /// The size and scale every layer's labels and keys are being rasterized for, and those
    /// still to go.
    prepared: Option<(Size<i32, Logical>, f64)>,
    waiting: Vec<Mark>,
    /// To be drawn while still down once `waiting` is done.
    ahead: bool,
    /// What the textures were last drawn from, cheaply told: the same again needs no picture.
    quick: Option<u64>,
}

impl OskBaked {
    /// What it drew shows text of another size now: drawn anew.
    pub fn forget(&mut self) {
        self.labels = Textures::default();
        self.keys = Textures::default();
        self.held = None;
        self.prepared = None;
    }
}

struct Picture {
    labels: Vec<Mark>,
    keys: Vec<Mark>,
}

/// Rows, gaps and corners of a key area.
#[derive(Clone, Copy)]
struct Geometry {
    row_h: f64,
    gap: f64,
    radius: i32,
}

impl Geometry {
    /// A skin may space the keys and round their corners otherwise.
    fn of(size: Size<i32, Logical>, rows: f64, skin: Option<&Skin>) -> Self {
        let row_h = size.h as f64 / rows;
        let keys = skin.map(|s| s.keys).unwrap_or_default();
        let gap = keys.gap.map_or(row_h * GAP, |g| row_h * g / 2.0).max(1.0);
        Self { row_h, gap, radius: ((row_h - 2.0 * gap) * keys.radius.unwrap_or(RADIUS)).round() as i32 }
    }

    fn on_screen(&self, origin: Point<f64, Logical>, r: Rectangle<f64, Logical>) -> Rectangle<i32, Logical> {
        let (x0, y0) = ((origin.x + r.loc.x).round(), (origin.y + r.loc.y).round());
        let (x1, y1) = ((origin.x + r.loc.x + r.size.w).round(), (origin.y + r.loc.y + r.size.h).round());
        Rectangle::new((x0 as i32, y0 as i32).into(), (((x1 - x0) as i32).max(1), ((y1 - y0) as i32).max(1)).into())
    }

    fn key_rect(&self, origin: Point<f64, Logical>, (x, y, w, h): (f64, f64, f64, f64)) -> Rectangle<i32, Logical> {
        let gap = self.gap;
        self.on_screen(origin, Rectangle::new((x + gap, y + gap).into(), (w - 2.0 * gap, h - 2.0 * gap).into()))
    }
}

/// How many rows `keys` are in.
fn rows(keys: &[Key]) -> f64 {
    let mut tops: Vec<i64> = keys.iter().map(|k| k.rect.1.round() as i64).collect();
    tops.sort_unstable();
    tops.dedup();
    tops.len().max(1) as f64
}

/// What each key position types in the keymap xkb makes of these names; the US layout when xkb
/// cannot make it. The first layout of several. A dead key shows its accent.
pub fn keymap_of(layout: &str, variant: &str, options: &str) -> Keymap {
    let context = xkb::Context::new(xkb::CONTEXT_NO_FLAGS);
    let Some(map) = xkb::Keymap::new_from_names(&context, "", "", layout, variant, (!options.is_empty()).then(|| options.to_owned()), xkb::KEYMAP_COMPILE_NO_FLAGS) else {
        return Keymap::US;
    };
    Keymap::new((1..=255u32).filter_map(|code| {
        let at = |level| map.key_get_syms_by_level(Keycode::new(code + 8), 0, level).first().copied().and_then(printable);
        let plain = at(0)?;
        Some((code, [Some(plain), at(1).or(Some(plain))]))
    }))
}

fn printable(sym: Keysym) -> Option<char> {
    match char::from_u32(xkb::keysym_to_utf32(sym)) {
        Some(c) if c != '\0' && !c.is_control() => Some(c),
        _ => Some(match xkb::keysym_get_name(sym).as_str() {
            "dead_grave" => '`',
            "dead_acute" => '´',
            "dead_circumflex" => '^',
            "dead_tilde" => '~',
            "dead_diaeresis" => '¨',
            "dead_cedilla" => '¸',
            "dead_abovering" => '°',
            "dead_caron" => 'ˇ',
            "dead_macron" => '¯',
            "dead_breve" => '˘',
            "dead_doubleacute" => '˝',
            "dead_ogonek" => '˛',
            "dead_abovedot" => '˙',
            _ => return None,
        }),
    }
}

impl Subline {
    /// The keymap changed: the Latin keys show and type what it does.
    pub fn osk_follow_keymap(&mut self, layout: &str, variant: &str, options: &str) {
        let keymap = keymap_of(layout, variant, options);
        if keymap != self.osk.arrangement.keymap {
            self.osk.arrangement.keymap = keymap;
            self.osk.rearranged += 1;
            self.osk_rearranged();
        }
    }

    /// A touch at `at`, for the skin's shaders: where on the panel, and now.
    fn osk_shader_press(&mut self, at: Point<f64, Logical>) {
        if !self.osk.shaders.any() {
            return;
        }
        let Some((_, rect)) = self.osk_rect() else { return };
        let panel = self.osk_panel(rect);
        let x = (at.x - panel.loc.x as f64) / panel.size.w.max(1) as f64;
        let y = 1.0 - (at.y - panel.loc.y as f64) / panel.size.h.max(1) as f64;
        let now = Instant::now();
        let shading = &mut self.osk.shaders;
        shading.presses.push_front(((x as f32, y as f32), now));
        shading.presses.truncate(crate::osk_shader::PRESSES);
        shading.last_touch = Some(now);
    }

    /// Typing a password: behind the lock, in the shell's secret field, or in an app's field whose
    /// content type says so.
    pub fn osk_secret(&self) -> bool {
        self.lock.locked || self.field.as_ref().is_some_and(|f| f.secret()) || self.text_input_secret()
    }

    /// `keyboard.style_portrait` and `_landscape`: the board of the full-width keyboard and of
    /// the split one; `keyboard.split_width`, how wide the split one's halves are.
    pub fn osk_style_choose(&mut self) {
        let style = |key| Style::named(self.settings.choice(key)).unwrap_or(Style::Mobile);
        let (full, split) = (style("keyboard.style_portrait"), style("keyboard.style_landscape"));
        let split_width = self.settings.number("keyboard.split_width");
        let arrangement = &mut self.osk.arrangement;
        if (arrangement.style, arrangement.split_style, arrangement.split_width) != (full, split, split_width) {
            (arrangement.style, arrangement.split_style, arrangement.split_width) = (full, split, split_width);
            self.osk.board.locked = None;
            self.osk.rearranged += 1;
            self.osk_rearranged();
        }
    }

    /// The skin the keyboard is drawn in now: none behind the lock, which keeps its black keys.
    fn osk_skin(&self) -> Option<&Skin> {
        self.osk.skin.as_ref().filter(|_| !self.lock.locked)
    }

    fn osk_color(&self, role: Role) -> [u8; 4] {
        skinned(self.osk_skin(), role)
    }

    /// `keyboard.skin` names the skin, for the look in use: the look's own keyboard when empty.
    pub fn osk_skin_choose(&mut self) {
        let name = self.settings.text("keyboard.skin").to_owned();
        if self.osk.skin_file.choose(&name, &subline_config::osk_skin::FOLDER) {
            self.osk_skin_load();
        }
    }

    pub fn osk_skin_poll(&mut self) {
        if self.osk.skin_file.changed() {
            self.osk_skin_load();
        }
    }

    /// A broken or missing skin leaves the look's keyboard, with one warning for it.
    fn osk_skin_load(&mut self) {
        let name = self.osk.skin_file.name().to_owned();
        let read = match name.is_empty() {
            true => Ok(None),
            false => self.osk.skin_file.read(subline_config::osk_skin::load, "not a skin's name: letters, digits, - and _").map(Some),
        };
        let skin = match self.osk.skin_file.settle(read) {
            Ok(skin) => {
                if skin.is_some() {
                    tracing::info!(skin = name, "keyboard skin read");
                }
                skin
            }
            Err(why) => {
                if let Some(why) = why {
                    tracing::warn!(skin = name, why, "keyboard.skin: the look's keyboard stays");
                }
                None
            }
        };
        let shaders = skin.as_ref().map(|s| self.osk_shaders_load(s)).unwrap_or_default();
        let same_shaders = [&shaders.0, &shaders.1].map(|s| s.as_ref().map(|s| s.key)) == [&self.osk.shaders.background, &self.osk.shaders.keys].map(|s| s.as_ref().map(|s| s.key));
        if skin != self.osk.skin || !same_shaders {
            self.osk.shaders.always = skin.as_ref().is_some_and(|s| s.shaders.animate == crate::look::skin::Animate::Always);
            (self.osk.shaders.background, self.osk.shaders.keys) = shaders;
            self.osk.skin = skin;
            self.osk.rearranged += 1;
            self.osk_rearranged();
        }
    }

    /// The shaders `skin` names, read from beside its file and prepared; one that cannot be is
    /// left out with a warning, and the skin drawn without it.
    fn osk_shaders_load(&self, skin: &Skin) -> (Option<crate::osk_shader::Shader>, Option<crate::osk_shader::Shader>) {
        let Some(path) = self.osk.skin_file.path() else { return (None, None) };
        let load = |file: &Option<String>, texture: bool| {
            let file = file.as_ref()?;
            let values = skin.shaders.values.iter().find(|(f, _)| f == file).map(|(_, v)| v.as_slice()).unwrap_or_default();
            let prepared = subline_config::osk_skin::shader_source(path, file, values).and_then(|source| crate::user_shader::prepare(&source));
            match prepared {
                Ok(prepared) => Some(crate::osk_shader::Shader::new(prepared, texture)),
                Err(why) => {
                    tracing::warn!(file, why, "keyboard skin: a shader left out");
                    None
                }
            }
        };
        (load(&skin.shaders.background, false), load(&skin.shaders.keys, true))
    }

    /// `keyboard.osk_layout` names the shape: the built-in one when empty.
    pub fn osk_shape_choose(&mut self) {
        let name = self.settings.text("keyboard.osk_layout").to_owned();
        if self.osk.shape.choose(&name, &osk_shape::FOLDER) {
            self.osk_shape_load();
        }
    }

    /// The shape's file changed on disk: read again.
    pub fn osk_shape_poll(&mut self) {
        if self.osk.shape.changed() {
            self.osk_shape_load();
        }
    }

    /// A broken or missing file leaves the built-in shape, with one warning for it.
    fn osk_shape_load(&mut self) {
        let name = self.osk.shape.name().to_owned();
        let read = match name.is_empty() {
            true => Ok(None),
            false => self.osk.shape.read(osk_shape::load, "not a shape's name: letters, digits, - and _").map(Some),
        };
        let shape = match self.osk.shape.settle(read) {
            Ok(shape) => {
                if shape.is_some() {
                    tracing::info!(shape = name, "keyboard shape read");
                }
                shape
            }
            Err(why) => {
                if let Some(why) = why {
                    tracing::warn!(shape = name, why, "keyboard.osk_layout: the built-in keyboard stays");
                }
                None
            }
        };
        if shape != self.osk.arrangement.shape {
            self.osk.arrangement.shape = shape;
            self.osk.rearranged += 1;
            self.osk_rearranged();
        }
    }

    fn osk_rearranged(&mut self) {
        self.osk.baked.forget();
        self.request_redraw();
    }
}

fn latch(board: &Board, action: Action) -> Latch {
    match action {
        Action::Mod(m) => board.mods.get(m),
        Action::Symbols if board.locked == Some(Layer::Symbols) => Latch::Locked,
        Action::Symbols | Action::Function if board.hold.map(|h| h.0) == Some(layer_of(action)) => Latch::Latched,
        Action::Shift => board.shift_latch(),
        _ => Latch::Off,
    }
}

/// A key's label and corner hints, as sizes before the text scale.
#[derive(Debug, Clone, Copy, PartialEq)]
struct LabelFonts {
    label: f32,
    hint: f32,
}

/// How wide a character is, in em: a Hangul syllable or jamo is square, most else about 0.6.
fn em(c: char) -> f32 {
    if c.is_ascii() { 0.6 } else { 1.0 }
}

/// The sizes `text` is set at on a key `w` wide in a row `row_h` tall, at text scale `scale`:
/// the text grows with the scale only as far as it stays inside the key, clear of the corner
/// hints (one character each, a row's 0.16 in from the sides).
fn label_fonts(text: &str, w: f32, row_h: f32, hinted: bool, scale: f32) -> LabelFonts {
    let n = text.chars().count();
    let base = match text.chars().next() {
        _ if n > 1 => WORD_FONT,
        Some(c) if GLYPHS.contains(c) => GLYPH_FONT,
        _ => FONT,
    };
    let hint = (HINT_FONT * scale).min(row_h * 0.26);
    let room = if hinted { w - 2.0 * (row_h * 0.16 + hint / 2.0 + 2.0) } else { 0.85 * w };
    let wide: f32 = text.chars().map(em).sum();
    let label = (base * scale).min(room / wide.max(0.6)).min(row_h * 0.6).max(MIN_FONT);
    LabelFonts { label: (label / scale).floor().max(1.0), hint: hint / scale }
}

/// `marks` (front first) as elements; the solid ones take `buffers` from the `solids`th on.
fn draw_marks<R>(paint: &mut crate::text::Paint, buffers: &mut Vec<SolidColorBuffer>, renderer: &mut R, scale: f64, marks: &[Mark], elements: &mut Vec<ShellElement<R>>, solids: &mut usize)
where
    R: Renderer + ImportAll + ImportMem,
    R::TextureId: Clone + Send + 'static,
{
    for mark in marks {
        match mark {
            Mark::Text { text, font, color, center, alpha } => {
                let label = paint.label(text, *font, *color, scale);
                let loc = Point::from(((center.x - label.size.w as f64 / 2.0).round() as i32, (center.y - label.size.h as f64 / 2.0).round() as i32));
                elements.extend(label.shell(renderer, loc, scale, *alpha));
            }
            Mark::Shape { rect, radius, color, alpha } => {
                let shape = paint.rounded(rect.size, *radius, *color, scale);
                elements.extend(shape.shell(renderer, rect.loc, scale, *alpha));
            }
            Mark::Glyph { glyph, center, alpha } => {
                let label = paint.glyph(*glyph, scale);
                let loc = Point::from(((center.x - label.size.w as f64 / 2.0).round() as i32, (center.y - label.size.h as f64 / 2.0).round() as i32));
                elements.extend(label.shell(renderer, loc, scale, *alpha));
            }
            Mark::Solid { rect, color, alpha } => {
                if buffers.len() <= *solids {
                    buffers.push(SolidColorBuffer::new((1, 1), [0.0; 4]));
                }
                let buffer = &mut buffers[*solids];
                *solids += 1;
                buffer.update(rect.size, *color);
                elements.push(ShellElement::Solid(SolidColorRenderElement::from_buffer(
                    buffer,
                    rect.loc.to_physical_precise_round(scale),
                    scale,
                    *alpha,
                    Kind::Unspecified,
                )));
            }
        }
    }
}

const GLYPHS: &str = "⌫⏎⇧⬆⇪←→↑↓";

#[derive(Debug, Clone, PartialEq)]
enum Mark {
    Text { text: String, font: f32, color: [u8; 4], center: Point<f64, Logical>, alpha: f32 },
    Shape { rect: Rectangle<i32, Logical>, radius: i32, color: [u8; 4], alpha: f32 },
    Glyph { glyph: Glyph, center: Point<f64, Logical>, alpha: f32 },
    Solid { rect: Rectangle<i32, Logical>, color: [f32; 4], alpha: f32 },
}

fn center(r: Rectangle<i32, Logical>) -> Point<f64, Logical> {
    (r.loc.x as f64 + r.size.w as f64 / 2.0, r.loc.y as f64 + r.size.h as f64 / 2.0).into()
}

impl Touch {
    /// Where its key is: where it landed if the key acted then or was long-pressed, else where
    /// the finger is now (a character is the key under the lift).
    fn pressed_at(&self) -> Point<f64, Logical> {
        if self.done || self.popup.is_some() { self.start } else { self.at }
    }
}

/// A key's preview (keyboard-local, as `Key::rect`): the character enlarged above the key, clear
/// of the finger on it, kept on the keyboard's width.
fn preview_rect((x, y, w, h): (f64, f64, f64, f64), width: f64) -> Rectangle<f64, Logical> {
    let (pw, ph) = ((w * 1.3).max(h * 1.2), h * 1.45);
    let px = (x + (w - pw) / 2.0).clamp(0.0, (width - pw).max(0.0));
    Rectangle::new((px, y - ph + h * 0.04).into(), (pw, ph).into())
}

/// A long press's alternates in a row above the key, the first over it.
fn popup_rect((x, y, w, h): (f64, f64, f64, f64), n: usize, width: f64) -> Rectangle<f64, Logical> {
    let (cw, ph) = (w.min(h * 1.6).max(h * 1.15), h * 1.3);
    let pw = cw * n as f64;
    let px = (x + (w - cw) / 2.0).min(width - pw).max(0.0);
    Rectangle::new((px, y - ph + h * 0.04).into(), (pw, ph).into())
}

fn popup_cell_rect(r: Rectangle<f64, Logical>, n: usize, i: usize) -> Rectangle<f64, Logical> {
    let cw = r.size.w / n as f64;
    Rectangle::new((r.loc.x + cw * i as f64, r.loc.y).into(), (cw, r.size.h).into())
}

fn popup_cell(popup: &Popup, i: usize) -> Rectangle<f64, Logical> {
    popup_cell_rect(popup.rect, popup.cells.len(), i)
}

/// The cell over keyboard-local `x`; none once the finger is well off the row, which types nothing.
fn popup_pick(popup: &Popup, x: f64) -> Option<usize> {
    let n = popup.cells.len();
    let cw = popup.rect.size.w / n as f64;
    let i = ((x - popup.rect.loc.x) / cw).floor();
    (i >= -1.0 && i <= n as f64).then(|| (i.max(0.0) as usize).min(n - 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_keymap_says_what_each_position_types() {
        let de = keymap_of("de", "", "");
        if de == Keymap::US {
            return; // No xkb data here.
        }
        assert_eq!((de.char(21, false), de.char(44, false), de.char(26, true)), (Some('z'), Some('y'), Some('Ü')));
        assert_eq!(de.char(41, false), Some('^'), "a dead key shows its accent");
        assert_eq!(de.char(86, false), Some('<'), "the ISO key");
        assert_eq!(keymap_of("fr", "", "").char(16, false), Some('a'));
        assert_eq!(keymap_of("us", "dvorak", "").char(16, false), Some('\''));
        assert_eq!(keymap_of("nowhere", "", ""), Keymap::US, "what xkb cannot make is the US layout");
    }

    #[test]
    fn labels_stay_inside_their_keys_and_clear_of_the_hints() {
        // A letter key of the 952 px portrait keyboard, 50 px rows.
        let (w, row_h) = (57.0, 50.0);
        assert_eq!(label_fonts("ㅂ", w, row_h, true, 1.0), LabelFonts { label: FONT, hint: HINT_FONT }, "size 1 as it was");
        assert_eq!(label_fonts("Super", w, row_h, false, 1.0).label, WORD_FONT);
        for scale in [0.8, 1.0, 1.25, 1.5, 1.6] {
            for (text, hinted) in [("ㅂ", true), ("q", true), ("Super", false), ("PgUp", false), ("⌫", false)] {
                let f = label_fonts(text, w, row_h, hinted, scale);
                let (label, hint) = (f.label * scale, f.hint * scale);
                let half = text.chars().map(em).sum::<f32>() * label / 2.0;
                let inside = if hinted { w / 2.0 - (row_h * 0.16 + hint / 2.0) } else { w / 2.0 };
                assert!(half <= inside, "{text} at {scale}: {half} past {inside}");
                assert!(label <= row_h * 0.6 + 0.01, "{text} at {scale}: taller than its row allows");
            }
        }
        assert!(label_fonts("ㅂ", 12.0, 20.0, true, 1.6).label >= 1.0, "a key too narrow for its hints still has a size");
    }
}
