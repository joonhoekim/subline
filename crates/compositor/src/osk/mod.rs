//! The built-in on-screen keyboard: drawn by the compositor, which is also the input method.

use std::{
    collections::BTreeMap,
    sync::Arc,
    time::{Duration, Instant},
};

use smithay::{
    backend::input::{InputTime, KeyState},
    input::keyboard::{Keycode, Keysym, ModifiersState, xkb},
    reexports::calloop::timer::{TimeoutAction, Timer},
    utils::{Logical, Point, Rectangle, Size},
};
use subline_config::{
    file::Chosen,
    osk_shape,
    sound_pack::{Class, KeyId},
};
use subline_gesture::{TouchEvent, VelocityTracker};
use subline_hangul::Automaton;
use subline_osk_layout::{
    Action, Arrangement, Board, Form, Gives, Key, Keymap, LEVELS, Language, Latch, Layer, Letters,
    Stroke, Style, Typed, View, code, hit, is_mark, us_char, us_key,
};

use crate::look::{
    Role,
    skin::{KeyStyle, Skin},
};
use crate::{
    bake::{Bake, Textures, bake_into},
    motion::Slide,
    render::ShellElement,
    state::Subline,
    text::PaintHold,
};
use crate::{
    input::POINTER_SLOT,
    look::pal,
    status::Glyph,
    theme::{FONT_SMALL, OSK_LONG_PRESS, SPACE_M, SPACE_S},
    touch::TouchTrack,
};

mod draw;
mod keys;
pub mod menu;
pub mod shader;
mod show;
mod skin;

pub use draw::OskBaked;
pub use keys::is_modifier;

/// A keyboard colour: the skin's if it gives one, else the look's.
fn skinned(skin: Option<&Skin>, role: Role) -> [u8; 4] {
    skin.and_then(|s| s.color(role))
        .unwrap_or_else(|| crate::look::role(role))
}

/// What a key's sound is for.
fn class_of(action: &Action) -> Class {
    match action {
        Action::Type(_) | Action::CycleKana => Class::Letter,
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
    match (&key.action, label.next(), label.next()) {
        (Action::Type(_), Some(c), None) => Some(KeyId::Char(c)),
        (Action::Type(typed), ..) => match &typed.gives {
            Gives::Us(c) => Some(KeyId::Char(*c)),
            Gives::Text(text) => text.chars().next().map(KeyId::Char),
        },
        (action, ..) => subline_osk_layout::action_word(action).map(KeyId::Word),
    }
}

fn layer_of(action: &Action) -> Layer {
    if *action == Action::Function {
        Layer::Function
    } else {
        Layer::Symbols
    }
}

const ROW_H: f64 = 50.0;
const ROWS: f64 = 5.0;
/// Half the space between two keys, as a share of the row height.
const GAP: f64 = 0.06;
/// Corner radius of a key, as a share of its height.
const RADIUS: f64 = 0.14;
/// Extra room between the lowest keys and the bottom-edge zone.
const EDGE_GAP: i32 = SPACE_S;
/// Space kept between the cursor and the keyboard when the cell view shifts up.
const MARGIN: i32 = SPACE_M;
const FONT: f32 = 20.0;
/// 한/영, sent to an outside input method.
const KEY_HANGEUL: Stroke = Stroke::plain(122);
const KEY_HANJA: u32 = 123;
/// Words on keys (Ctrl, Tab, 한/영) are set smaller than the characters.
const WORD_FONT: f32 = 14.0;
/// Arrows and symbols like ⌫ ⏎ ⇧ are drawn small by the font; they get more room.
const GLYPH_FONT: f32 = 24.0;
const PREVIEW_FONT: f32 = 38.0;
/// How far a finger goes on a flick key, in its height, before it picks another than the first.
const FLICK: f64 = 0.4;
/// The least a key's label shrinks to on a narrow keyboard.
const MIN_FONT: f32 = 6.0;
/// What a long press gives, in a key's top right corner.
const HINT_FONT: f32 = 11.0;
/// A pressed key fades back over this long once let go; its preview a little faster.
const PRESS_FADE: Duration = Duration::from_millis(140);
const PREVIEW_FADE: Duration = Duration::from_millis(110);
struct Touch {
    track: TouchTrack,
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
    /// On a flick key, which is this finger's until it lifts.
    flick: Option<Flick>,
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

/// The five characters of the key a finger landed on, and the one it has gone to.
struct Flick {
    key: Key,
    picked: usize,
}

/// A key let go, fading back; the character it typed rising off its preview.
struct Fade {
    key: (f64, f64, f64, f64),
    preview: Option<(String, Rectangle<f64, Logical>, [u8; 4])>,
    at: Instant,
}

/// The boards the language key goes between.
struct Boards {
    korean: Arc<Letters>,
    keymap: Arc<Letters>,
}

pub struct Osk {
    /// What the keys show. Its letters follow `osk_board_pick` once the event at hand is done.
    board: Board,
    boards: Boards,
    /// 한/영: the Korean board picked, for the physical keyboard's composition too.
    hangul: bool,
    /// A touch or key event is being handled: the board stays as it is until it is done.
    busy: bool,
    automaton: Automaton,
    /// Called up by hand (control center); stays until put away.
    manual: bool,
    /// Swiped away; stays down until a text input is enabled again.
    dismissed: bool,
    /// Slides in and out sideways, having been called from the right edge.
    from_side: bool,
    /// 0 hidden, 1 fully up.
    slide: Slide,
    touches: Vec<Touch>,
    fades: Vec<Fade>,
    solids: crate::draw::Solids,
    solids_baked: crate::draw::Solids,
    pub baked: OskBaked,
    /// The board of each form and the shape of one's own.
    arrangement: Arrangement,
    /// Counts changes of `arrangement` and `boards`.
    rearranged: u64,
    /// Logical px kept free above the keys, within the keyboard's height, for a strip.
    strip: i32,
    /// The language files read, by board, as last looked at.
    languages: BTreeMap<&'static str, Chosen>,
    /// `keyboard.osk_layout` as last chosen, and its file.
    shape: Chosen,
    pub menu: crate::osk::menu::Menu,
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
    background: Option<crate::osk::shader::Shader>,
    keys: Option<crate::osk::shader::Shader>,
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
    inputs: crate::osk::shader::Inputs,
}

/// After a touch, a keyboard shader's time runs this long.
const SHADER_AWAKE: Duration = Duration::from_secs(1);

impl Shading {
    fn any(&self) -> bool {
        self.background.is_some() || self.keys.is_some()
    }

    fn animated(&self) -> bool {
        [&self.background, &self.keys]
            .into_iter()
            .flatten()
            .any(|s| s.prepared.animated)
    }

    /// Whether time runs now, for a keyboard up and `moving` or not.
    fn awake(&self, now: Instant, up: bool, moving: bool) -> bool {
        self.animated()
            && up
            && !crate::motion::off()
            && (self.always
                || moving
                || self
                    .last_touch
                    .is_some_and(|t| now.saturating_duration_since(t) < SHADER_AWAKE))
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
        let time = self.run
            + self
                .since
                .map_or(0.0, |s| now.saturating_duration_since(s).as_secs_f32());
        if time != self.time {
            self.time = time;
            self.commit.increment();
        }
        time
    }
}

impl Default for Osk {
    fn default() -> Self {
        let boards = Boards::of(Arc::new(Keymap::us()));
        Self {
            board: Board::new(boards.korean.clone()),
            boards,
            hangul: true,
            busy: false,
            automaton: Automaton::new(),
            manual: false,
            dismissed: false,
            from_side: false,
            slide: Slide::at(0.0),
            touches: Vec::new(),
            fades: Vec::new(),
            solids: Default::default(),
            solids_baked: Default::default(),
            baked: OskBaked::default(),
            arrangement: Arrangement::default(),
            rearranged: 0,
            strip: 0,
            languages: BTreeMap::new(),
            shape: Chosen::default(),
            menu: Default::default(),
            skin_file: Chosen::default(),
            skin: None,
            shaders: Shading::default(),
        }
    }
}

/// The Korean board's name, and its file's.
const KOREAN: &str = "ko";

impl Boards {
    fn of(keymap: Arc<Keymap>) -> Self {
        let korean = Letters::built_in(KOREAN, keymap.clone());
        let keymap = Arc::new(Letters::of_keymap(keymap));
        Self {
            korean: korean.map_or_else(|| keymap.clone(), Arc::new),
            keymap,
        }
    }
}

impl Osk {
    /// The syllable or letter being composed, not in the app's text yet.
    pub fn composed(&self) -> String {
        self.automaton.preedit()
    }

    /// What is being composed is not typed after all.
    pub fn compose_drop(&mut self) {
        self.automaton = Automaton::new();
    }

    /// 0 hidden, 1 fully up.
    pub fn reveal(&self, now: Instant) -> f64 {
        self.slide.value(now).clamp(0.0, 1.0)
    }

    pub fn is_moving(&self) -> bool {
        let moving = self.slide.motion.is_moving() || !self.fades.is_empty();
        moving || self.menu.is_moving() || self.shaders.awake(Instant::now(), self.is_up(), moving)
    }

    pub fn tick(&mut self, now: Instant) -> bool {
        self.fades.retain(|f| {
            crate::motion::timed(now.saturating_duration_since(f.at).as_secs_f64())
                < PRESS_FADE.max(PREVIEW_FADE).as_secs_f64()
        });
        self.menu.tick(now);
        !self.slide.settled(now, crate::motion::SETTLED)
            || !self.fades.is_empty()
            || self.menu.is_moving()
    }

    pub fn is_up(&self) -> bool {
        self.slide.target > 0.5
    }

    pub fn manual(&self) -> bool {
        self.manual
    }

    pub fn dismissed(&self) -> bool {
        self.dismissed
    }

    /// Put away by hand, or not: whether text inputs call it.
    pub fn set_dismissed(&mut self, dismissed: bool) {
        self.dismissed = dismissed;
    }

    /// No longer up by hand: it comes for what is typed into, unless it was put away.
    pub fn unpin(&mut self) {
        self.manual = false;
    }

    /// No longer put away.
    pub fn recall(&mut self) {
        self.dismissed = false;
    }

    /// Kept up as if called by hand, or put away.
    pub fn keep(&mut self, up: bool) {
        self.manual = up;
        if !up {
            self.dismissed = true;
        }
    }

    fn touch(&mut self, slot: u32) -> &mut Touch {
        self.touches
            .iter_mut()
            .find(|t| t.track.slot == slot)
            .unwrap()
    }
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
        Self {
            row_h,
            gap,
            radius: ((row_h - 2.0 * gap) * keys.radius.unwrap_or(RADIUS)).round() as i32,
        }
    }

    fn on_screen(
        &self,
        origin: Point<f64, Logical>,
        r: Rectangle<f64, Logical>,
    ) -> Rectangle<i32, Logical> {
        let (x0, y0) = ((origin.x + r.loc.x).round(), (origin.y + r.loc.y).round());
        let (x1, y1) = (
            (origin.x + r.loc.x + r.size.w).round(),
            (origin.y + r.loc.y + r.size.h).round(),
        );
        Rectangle::new(
            (x0 as i32, y0 as i32).into(),
            (((x1 - x0) as i32).max(1), ((y1 - y0) as i32).max(1)).into(),
        )
    }

    fn key_rect(
        &self,
        origin: Point<f64, Logical>,
        (x, y, w, h): (f64, f64, f64, f64),
    ) -> Rectangle<i32, Logical> {
        let gap = self.gap;
        self.on_screen(
            origin,
            Rectangle::new(
                (x + gap, y + gap).into(),
                (w - 2.0 * gap, h - 2.0 * gap).into(),
            ),
        )
    }
}

/// How many rows `keys` are in.
fn rows(keys: &[Key]) -> f64 {
    let mut tops: Vec<i64> = keys.iter().map(|k| k.rect.1.round() as i64).collect();
    tops.sort_unstable();
    tops.dedup();
    tops.len().max(1) as f64
}

impl Touch {
    /// Where its key is: where it landed if the key acted then or was long-pressed, else where
    /// the finger is now (a character is the key under the lift).
    fn pressed_at(&self) -> Point<f64, Logical> {
        if self.done || self.popup.is_some() || self.flick.is_some() {
            self.track.start
        } else {
            self.track.last
        }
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
    let (cw, ph) = (w.min(h * 1.6).max(h * 1.15).min(width / n as f64), h * 1.3);
    let pw = cw * n as f64;
    let px = (x + (w - cw) / 2.0).min(width - pw).max(0.0);
    Rectangle::new((px, y - ph + h * 0.04).into(), (pw, ph).into())
}

fn popup_cell_rect(r: Rectangle<f64, Logical>, n: usize, i: usize) -> Rectangle<f64, Logical> {
    let cw = r.size.w / n as f64;
    Rectangle::new(
        (r.loc.x + cw * i as f64, r.loc.y).into(),
        (cw, r.size.h).into(),
    )
}

fn popup_cell(popup: &Popup, i: usize) -> Rectangle<f64, Logical> {
    popup_cell_rect(popup.rect, popup.cells.len(), i)
}

/// Where the five characters of the flick key at `key` stand, in `Key::flick`'s order: the first
/// over the key, the others to its sides, above `bottom`.
fn flick_cells(
    (x, y, w, h): (f64, f64, f64, f64),
    (width, bottom): (f64, f64),
) -> [Rectangle<f64, Logical>; 5] {
    let (cw, ch) = (w.min(h * 1.3), h * 0.72);
    let (cx, cy) = (x + (w - cw) / 2.0, y + (h - ch) / 2.0);
    [(0.0, 0.0), (-1.0, 0.0), (0.0, -1.0), (1.0, 0.0), (0.0, 1.0)].map(|(right, down)| {
        let at = (
            (cx + right * cw).clamp(0.0, (width - cw).max(0.0)),
            (cy + down * ch).min(bottom - ch),
        );
        Rectangle::new(at.into(), (cw, ch).into())
    })
}

/// Which of a flick key's five a finger gone `by` picks: the first until it has gone `far`.
fn flick_pick(by: Point<f64, Logical>, far: f64) -> usize {
    let across = by.x.abs() >= by.y.abs();
    match (by.x.hypot(by.y) < far, across) {
        (true, _) => 0,
        (_, true) if by.x < 0.0 => 1,
        (_, true) => 3,
        (_, false) if by.y < 0.0 => 2,
        (_, false) => 4,
    }
}

/// The cell over keyboard-local `x`; none once the finger is well off the row, which types nothing.
fn popup_pick(popup: &Popup, x: f64) -> Option<usize> {
    let n = popup.cells.len();
    let cw = popup.rect.size.w / n as f64;
    let i = ((x - popup.rect.loc.x) / cw).floor();
    (i >= -1.0 && i <= n as f64).then(|| (i.max(0.0) as usize).min(n - 1))
}
