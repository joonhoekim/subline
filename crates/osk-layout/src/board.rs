use crate::keymap::{code, named_keys};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layer {
    Hangul,
    HangulShift,
    Latin,
    LatinShift,
    /// While 123 is held: digits and symbols on the letter keys.
    Symbols,
    /// The mobile board's second page of symbols (#+=).
    Symbols2,
    /// While Fn is held: F1–F12, Home/End/PgUp/PgDn, Del.
    Function,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// A QWERTY key; in the Hangul layers it goes through the 2-bul automaton.
    Char(char),
    Shift,
    Backspace,
    Space,
    Enter,
    Language,
    /// Hold layers: they act when the finger lands and last while it stays.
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

/// One tap latches a modifier, the next locks it, the next releases it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Modifiers([Latch; 3]);

impl Modifiers {
    pub fn get(&self, m: Modifier) -> Latch {
        self.0[m as usize]
    }

    pub fn tap(&mut self, m: Modifier) {
        let l = &mut self.0[m as usize];
        *l = match l {
            Latch::Off => Latch::Latched,
            Latch::Latched => Latch::Locked,
            Latch::Locked => Latch::Off,
        };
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
        for l in &mut self.0 {
            if *l == Latch::Latched {
                *l = Latch::Off;
            }
        }
    }
}

/// Which keys the keyboard shows and what is latched on it: the language, Shift tapped or
/// held, the symbol and function layers held or locked, and the modifiers.
#[derive(Debug, Clone)]
pub struct Board {
    pub layer: Layer,
    /// Hangul picked with 한/영; what shows is `hangul_shown`.
    pub hangul: bool,
    /// Where it types takes no composed text (no text-input: the characters go out as their
    /// keys), so the Latin letters show whatever is picked: what is seen is what is typed.
    pub latin_only: bool,
    pub mods: Modifiers,
    /// A hold layer key under a finger: the layer and the finger's slot.
    pub hold: Option<(Layer, u32)>,
    /// A key went out while the hold layer key was down.
    pub hold_used: bool,
    /// A page kept up instead of the letters: 123 tapped on its own, or a page key.
    pub locked: Option<Layer>,
    /// The finger on Shift, if any; while it stays, shift lasts for every key, as on a physical
    /// board. Tapped and let go, it lasts one key.
    pub shift_hold: Option<u32>,
    pub shift_used: bool,
    /// Shift tapped twice: it stays for every key until tapped again.
    pub shift_locked: bool,
}

impl Default for Board {
    fn default() -> Self {
        Self {
            layer: Layer::Hangul,
            hangul: true,
            latin_only: false,
            mods: Modifiers::default(),
            hold: None,
            hold_used: false,
            locked: None,
            shift_hold: None,
            shift_used: false,
            shift_locked: false,
        }
    }
}

impl Board {
    pub fn shifted(&self) -> bool {
        matches!(self.layer, Layer::HangulShift | Layer::LatinShift)
    }

    pub fn set_shift(&mut self, on: bool) {
        if !on {
            self.shift_locked = false;
        }
        self.layer = match (self.layer, on) {
            (Layer::Hangul, true) => Layer::HangulShift,
            (Layer::Latin, true) => Layer::LatinShift,
            (Layer::HangulShift, false) => Layer::Hangul,
            (Layer::LatinShift, false) => Layer::Latin,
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
            if self.shift_used {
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

    /// Hangul shows, and types.
    pub fn hangul_shown(&self) -> bool {
        self.hangul && !self.latin_only
    }

    /// The letters follow where it types: Latin there takes only keys; the pick is kept for the
    /// next place that takes text.
    pub fn set_latin_only(&mut self, on: bool) {
        if self.latin_only == on {
            return;
        }
        self.latin_only = on;
        if matches!(
            self.layer,
            Layer::Hangul | Layer::HangulShift | Layer::Latin | Layer::LatinShift
        ) {
            let shifted = self.shifted();
            self.layer = self.base_layer();
            self.set_shift(shifted);
        }
    }

    /// 한/영: the letters change and anything shifted or locked lets go.
    pub fn set_hangul(&mut self, hangul: bool) {
        self.hangul = hangul;
        self.layer = self.base_layer();
        self.locked = None;
        self.shift_locked = false;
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

    pub(crate) fn base_layer(&self) -> Layer {
        if self.hangul_shown() {
            Layer::Hangul
        } else {
            Layer::Latin
        }
    }

    /// The layer the keys show now: a held layer key wins, then the page kept up.
    pub fn shown_layer(&self) -> Layer {
        match self.hold {
            Some((layer, _)) => layer,
            None => self.locked.unwrap_or(self.layer),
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
pub fn action_label(action: Action) -> String {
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
        Action::Key(code) => named_keys()
            .iter()
            .find(|(_, c, _)| *c == code)
            .map_or_else(|| code.to_string(), |(_, _, label)| (*label).into()),
        Action::Char(c) => c.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shift_tapped_lasts_one_key_held_lasts_all() {
        let mut b = Board::default();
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
        let mut b = Board::default();
        assert_eq!(b.shown_layer(), Layer::Hangul);
        b.toggle_symbols();
        assert_eq!(b.shown_layer(), Layer::Symbols);
        b.hold = Some((Layer::Function, 1));
        assert_eq!(b.shown_layer(), Layer::Function);
        b.hangul = false;
        assert_eq!(b.base_layer(), Layer::Latin);
        b.hold = None;
        b.toggle_symbols();
        assert_eq!(b.shown_layer(), Layer::Hangul, "123 tapped again lets go");
        b.locked = Some(Layer::Symbols2);
        b.toggle_symbols();
        assert_eq!(b.shown_layer(), Layer::Symbols, "from #+= to 123");
    }

    #[test]
    fn shift_latches_locks_and_lets_go() {
        let mut b = Board::default();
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
        b.set_hangul(false);
        assert_eq!((b.layer, b.shift_latch()), (Layer::Latin, Latch::Off));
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
