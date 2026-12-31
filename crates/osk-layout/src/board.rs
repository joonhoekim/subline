use std::sync::Arc;

use crate::{
    Gives, Letters, Stroke,
    keymap::{code, named_keys},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layer {
    /// The language's letters.
    Letters,
    LettersShift,
    /// 123: digits and symbols on the letter keys.
    Symbols,
    /// The mobile board's second page of symbols (#+=).
    Symbols2,
    /// Fn: F1–F12, Home/End/PgUp/PgDn, Del.
    Function,
}

/// What a key types, apart from what it shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Typed {
    /// What the text or the input method gets.
    pub gives: Gives,
    /// The press that makes the active keymap type it, if there is one.
    pub stroke: Option<Stroke>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    Type(Typed),
    /// ゛゜小: the last kana to its voiced, half-voiced and small form, and round again.
    CycleKana,
    Shift,
    Backspace,
    Space,
    Enter,
    Language,
    /// Layers that can be tapped or held.
    Symbols,
    Function,
    /// A key sent as is (evdev code); held while the finger is down so the app repeats it.
    Key(u32),
    Mod(Modifier),
    /// Turns to a page and keeps it: the letters (`None`), or a layer of symbols or functions.
    Page(Option<Layer>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Modifier {
    Ctrl,
    Alt,
    Super,
}

impl Modifier {
    pub const ALL: [Self; 3] = [Self::Ctrl, Self::Alt, Self::Super];

    pub fn evdev(self) -> u32 {
        match self {
            Self::Ctrl => code::LEFTCTRL,
            Self::Alt => code::LEFTALT,
            Self::Super => code::LEFTMETA,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Latch {
    #[default]
    Off,
    /// For the next key only.
    Latched,
    Locked,
}

impl Latch {
    fn tapped(self) -> Self {
        match self {
            Self::Off => Self::Latched,
            Self::Latched => Self::Locked,
            Self::Locked => Self::Off,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Button {
    latch: Latch,
    finger: Option<u32>,
    used: bool,
}

/// One tap latches a modifier, the next locks it, the next releases it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Modifiers([Button; 3]);

impl Modifiers {
    pub fn get(&self, m: Modifier) -> Latch {
        self.0[m as usize].latch
    }

    pub fn tap(&mut self, m: Modifier) {
        let button = &mut self.0[m as usize];
        button.latch = button.latch.tapped();
    }

    pub fn down(&mut self, m: Modifier, slot: u32) {
        self.tap(m);
        let button = &mut self.0[m as usize];
        button.finger = Some(slot);
        button.used = false;
    }

    fn lift(&mut self, slot: u32, hold_only: bool) {
        for button in &mut self.0 {
            if button.finger == Some(slot) {
                button.finger = None;
                if hold_only || button.used && button.latch == Latch::Latched {
                    button.latch = Latch::Off;
                }
            }
        }
    }

    pub fn active(&self) -> impl Iterator<Item = Modifier> + '_ {
        Modifier::ALL
            .into_iter()
            .filter(|&m| self.get(m) != Latch::Off)
    }

    pub fn any(&self) -> bool {
        self.active().next().is_some()
    }

    /// A key went out: latched modifiers are used up.
    pub fn used(&mut self) {
        for button in &mut self.0 {
            if button.finger.is_some() {
                button.used = true;
            } else if button.latch == Latch::Latched {
                button.latch = Latch::Off;
            }
        }
    }
}

/// Which keys the keyboard shows and what is latched on it: the language, Shift tapped or
/// held, the symbol and function layers held or locked, and the modifiers.
#[derive(Debug, Clone)]
pub struct Board {
    pub layer: Layer,
    /// The letters picked; what shows is `shown`.
    pub letters: Arc<Letters>,
    /// Where it types takes no text (no text-input: characters go out as their keys), so only
    /// what the keymap types shows, whatever is picked: what is seen is what is typed.
    pub keys_only: bool,
    pub mods: Modifiers,
    /// A hold layer key under a finger: the layer and the finger's slot.
    pub hold: Option<(Layer, u32)>,
    /// A key went out while the hold layer key was down.
    pub hold_used: bool,
    /// Ignore taps on modifiers and layers, keeping them active only while held.
    pub hold_only: bool,
    /// A layer tapped once, for the next key.
    pub latched: Option<Layer>,
    /// A layer tapped twice, or a page selected by a navigation key.
    pub locked: Option<Layer>,
    /// The finger on Shift, if any; while it stays, shift lasts for every key, as on a physical
    /// board. Tapped and let go, it lasts one key.
    pub shift_hold: Option<u32>,
    pub shift_used: bool,
    /// Shift tapped twice: it stays for every key until tapped again.
    pub shift_locked: bool,
}

impl Board {
    pub fn new(letters: Arc<Letters>) -> Self {
        Self {
            layer: Layer::Letters,
            letters,
            keys_only: false,
            mods: Modifiers::default(),
            hold: None,
            hold_used: false,
            hold_only: false,
            latched: None,
            locked: None,
            shift_hold: None,
            shift_used: false,
            shift_locked: false,
        }
    }

    /// Other letters: whatever was shifted, latched, held or kept up lets go.
    pub fn show(&mut self, letters: Arc<Letters>) {
        *self = Self {
            keys_only: self.keys_only,
            hold_only: self.hold_only,
            ..Self::new(letters)
        };
    }

    /// Back on the letters, not shifted for good.
    pub fn letters_back(&mut self) {
        self.let_go();
        self.mods = Modifiers::default();
        self.layer = Layer::Letters;
        self.latched = None;
        self.locked = None;
        self.shift_locked = false;
    }

    /// The fingers holding a layer or Shift are gone.
    pub fn let_go(&mut self) {
        self.hold = None;
        for button in &mut self.mods.0 {
            if button.finger.is_some() {
                *button = Button::default();
            }
        }
        if self.shift_hold.take().is_some() {
            self.set_shift(false);
        }
    }

    /// The letters that show, and type.
    pub fn shown(&self) -> &Letters {
        self.letters.shown(self.keys_only)
    }

    pub fn shifted(&self) -> bool {
        self.layer == Layer::LettersShift
    }

    pub fn set_shift(&mut self, on: bool) {
        if !on {
            self.shift_locked = false;
        }
        self.layer = match (self.layer, on) {
            (Layer::Letters, true) => Layer::LettersShift,
            (Layer::LettersShift, false) => Layer::Letters,
            (other, _) => other,
        };
    }

    /// Shift lands: off, it latches (held, it lasts while the finger stays); latched, it locks;
    /// locked, it lets go.
    pub fn shift_tap(&mut self, slot: u32) {
        if self.shift_locked {
            self.set_shift(false);
        } else if self.shifted() && self.shift_hold.is_none() {
            self.shift_locked = true;
        } else {
            self.set_shift(true);
            self.shift_hold = Some(slot);
            self.shift_used = false;
        }
    }

    /// The finger on Shift lifted: if keys went out under it, it is done; if not, it stays
    /// latched as a tap.
    pub fn shift_lift(&mut self, slot: u32) {
        if self.shift_hold == Some(slot) {
            self.shift_hold = None;
            if self.shift_used || self.hold_only {
                self.set_shift(false);
            }
        }
    }

    pub fn shift_latch(&self) -> Latch {
        match (self.shifted(), self.shift_locked) {
            (_, true) => Latch::Locked,
            (true, _) => Latch::Latched,
            _ => Latch::Off,
        }
    }

    /// A key went out: a held or locked Shift stays, a tapped one is used up.
    pub fn shift_spent(&mut self) {
        if self.shift_locked {
            return;
        }
        if self.shift_hold.is_some() {
            self.shift_used = true;
        } else {
            self.set_shift(false);
        }
    }

    pub fn layer_latch(&self, layer: Layer) -> Latch {
        if self.locked == Some(layer) {
            Latch::Locked
        } else if self.latched == Some(layer) || self.hold.map(|h| h.0) == Some(layer) {
            Latch::Latched
        } else {
            Latch::Off
        }
    }

    /// An input key consumes each one-shot state, including a layer selected by a tap.
    pub fn spent(&mut self) {
        self.latched = None;
        self.shift_spent();
        self.mods.used();
    }

    pub fn layer_down(&mut self, layer: Layer, slot: u32) {
        self.hold = Some((layer, slot));
        self.hold_used = false;
    }

    pub fn lift(&mut self, slot: u32, mobile: bool) {
        self.shift_lift(slot);
        self.mods.lift(slot, self.hold_only);
        let Some((layer, finger)) = self.hold else {
            return;
        };
        if finger != slot {
            return;
        }
        self.hold = None;
        if self.hold_used {
            return;
        }
        // Mobile replaces 123 with ABC, so the same key cannot be tapped twice.
        if mobile && layer == Layer::Symbols {
            self.toggle_symbols();
        } else if !self.hold_only {
            let next = self.layer_latch(layer).tapped();
            self.latched = (next == Latch::Latched).then_some(layer);
            self.locked = (next == Latch::Locked).then_some(layer);
        }
    }

    /// The layer the keys show now: a held layer key wins, then the page kept up.
    pub fn shown_layer(&self) -> Layer {
        match self.hold {
            Some((layer, _)) => layer,
            None => self.latched.or(self.locked).unwrap_or(self.layer),
        }
    }

    /// 123 tapped on its own: the symbols kept up, or let go.
    pub fn toggle_symbols(&mut self) {
        self.locked = if self.locked == Some(Layer::Symbols) {
            None
        } else {
            Some(Layer::Symbols)
        };
    }
}

/// What an action's key shows when a shape does not say.
pub fn action_label(action: &Action) -> String {
    match action {
        Action::Shift => "⇧".into(),
        Action::Backspace => "⌫".into(),
        Action::Space => String::new(),
        Action::Enter => "⏎".into(),
        Action::Language => "한/영".into(),
        Action::Symbols => "123".into(),
        Action::Function => "Fn".into(),
        Action::Page(None) => "ABC".into(),
        Action::Page(Some(Layer::Symbols2)) => "#+=".into(),
        Action::Page(Some(Layer::Function)) => "Fn".into(),
        Action::Page(Some(_)) => "123".into(),
        Action::Mod(Modifier::Ctrl) => "Ctrl".into(),
        Action::Mod(Modifier::Alt) => "Alt".into(),
        Action::Mod(Modifier::Super) => "Super".into(),
        Action::CycleKana => "゛゜小".into(),
        Action::Key(code) => named_keys()
            .iter()
            .find(|(_, c, _)| c == code)
            .map_or_else(|| code.to_string(), |(_, _, label)| (*label).into()),
        Action::Type(typed) => match &typed.gives {
            Gives::Text(text) | Gives::Dead(text) => text.clone(),
            Gives::Us(c) => c.to_string(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Keymap;

    fn korean() -> Board {
        Board::new(Arc::new(
            Letters::built_in("ko", Arc::new(Keymap::us())).unwrap(),
        ))
    }

    fn english() -> Arc<Letters> {
        Arc::new(Letters::of_keymap(Arc::new(Keymap::us())))
    }

    #[test]
    fn shift_tapped_lasts_one_key_held_lasts_all() {
        let mut b = korean();
        b.set_shift(true);
        assert!(b.shifted());
        b.shift_spent();
        assert!(!b.shifted(), "tapped: one key");
        b.set_shift(true);
        b.shift_hold = Some(0);
        b.shift_spent();
        b.shift_spent();
        assert!(b.shifted() && b.shift_used, "held: every key");
    }

    #[test]
    fn a_held_layer_wins_over_the_symbols_lock() {
        let mut b = korean();
        assert_eq!(b.shown_layer(), Layer::Letters);
        b.toggle_symbols();
        assert_eq!(b.shown_layer(), Layer::Symbols);
        b.hold = Some((Layer::Function, 1));
        assert_eq!(b.shown_layer(), Layer::Function);
        b.hold = None;
        b.toggle_symbols();
        assert_eq!(b.shown_layer(), Layer::Letters, "123 tapped again lets go");
        b.locked = Some(Layer::Symbols2);
        b.toggle_symbols();
        assert_eq!(b.shown_layer(), Layer::Symbols, "from #+= to 123");
    }

    #[test]
    fn layers_share_the_tap_cycle_and_a_hold_can_cover_a_lock() {
        let mut b = korean();
        for layer in [Layer::Function, Layer::Symbols] {
            for state in [Latch::Latched, Latch::Locked, Latch::Off] {
                b.layer_down(layer, 0);
                b.lift(0, false);
                assert_eq!(b.layer_latch(layer), state);
                if state == Latch::Locked {
                    b.spent();
                    assert_eq!(b.shown_layer(), layer);
                }
            }
        }
        b.locked = Some(Layer::Symbols);
        b.layer_down(Layer::Function, 0);
        b.hold_used = true;
        b.lift(0, false);
        assert_eq!(b.shown_layer(), Layer::Symbols);
    }

    #[test]
    fn held_modifiers_release_separately_and_cancel_together() {
        let mut b = korean();
        b.mods.down(Modifier::Ctrl, 1);
        b.mods.down(Modifier::Alt, 2);
        b.spent();
        b.lift(2, false);
        assert_eq!(b.mods.active().collect::<Vec<_>>(), [Modifier::Ctrl]);
        b.layer_down(Layer::Function, 3);
        b.shift_tap(4);
        b.let_go();
        assert!(!b.mods.any());
        assert_eq!(b.shown_layer(), Layer::Letters);
    }

    #[test]
    fn shift_latches_locks_and_lets_go() {
        let mut b = korean();
        b.shift_tap(0);
        b.shift_lift(0);
        assert_eq!(b.shift_latch(), Latch::Latched, "a tap latches");
        b.shift_tap(0);
        b.shift_lift(0);
        assert_eq!(b.shift_latch(), Latch::Locked, "a second tap locks");
        b.shift_spent();
        b.shift_spent();
        assert!(b.shifted(), "locked: every key");
        b.shift_tap(0);
        assert_eq!(b.shift_latch(), Latch::Off);
        b.shift_tap(1);
        b.shift_spent();
        b.shift_lift(1);
        assert_eq!(
            b.shift_latch(),
            Latch::Off,
            "held and used, it lets go with the finger"
        );
        b.shift_tap(0);
        b.shift_tap(0);
        b.show(english());
        assert_eq!((b.layer, b.shift_latch()), (Layer::Letters, Latch::Off));
    }

    #[test]
    fn where_only_keys_go_a_composed_board_shows_the_keymaps_letters() {
        let mut b = korean();
        b.set_shift(true);
        b.keys_only = true;
        assert_eq!(b.shown().id(), &crate::BoardId::Keymap);
        assert!(b.shifted(), "the same Shift over other letters");
        b.show(english());
        assert!(b.keys_only && b.shown() == &*b.letters);
        b.keys_only = false;
        b.show(korean().letters);
        assert_eq!(b.shown().id(), &crate::BoardId::Language("ko".into()));
    }

    #[test]
    fn modifiers_latch_lock_and_release() {
        let mut m = Modifiers::default();
        m.tap(Modifier::Ctrl);
        assert_eq!(m.get(Modifier::Ctrl), Latch::Latched);
        m.used();
        assert!(!m.any(), "a latch lasts one key");
        m.tap(Modifier::Ctrl);
        m.tap(Modifier::Ctrl);
        m.used();
        assert_eq!(m.get(Modifier::Ctrl), Latch::Locked);
        m.tap(Modifier::Alt);
        assert_eq!(
            m.active().collect::<Vec<_>>(),
            [Modifier::Ctrl, Modifier::Alt]
        );
        m.used();
        m.tap(Modifier::Ctrl);
        assert!(!m.any());
    }
}
