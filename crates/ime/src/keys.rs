//! Keysyms, as X11/keysymdef.h numbers them.

pub const BACKSPACE: u32 = 0xff08;
pub const TAB: u32 = 0xff09;
pub const RETURN: u32 = 0xff0d;
pub const ESCAPE: u32 = 0xff1b;
pub const MUHENKAN: u32 = 0xff22;
pub const HENKAN: u32 = 0xff23;
pub const HOME: u32 = 0xff50;
pub const LEFT: u32 = 0xff51;
pub const UP: u32 = 0xff52;
pub const RIGHT: u32 = 0xff53;
pub const DOWN: u32 = 0xff54;
pub const PAGE_UP: u32 = 0xff55;
pub const PAGE_DOWN: u32 = 0xff56;
pub const END: u32 = 0xff57;
pub const KP_ENTER: u32 = 0xff8d;
pub const KP_MULTIPLY: u32 = 0xffaa;
pub const KP_ADD: u32 = 0xffab;
pub const KP_SUBTRACT: u32 = 0xffad;
pub const KP_DECIMAL: u32 = 0xffae;
pub const KP_DIVIDE: u32 = 0xffaf;
pub const KP_0: u32 = 0xffb0;
pub const KP_9: u32 = 0xffb9;
pub const KP_EQUAL: u32 = 0xffbd;
pub const F6: u32 = 0xffc3;
pub const F7: u32 = 0xffc4;
pub const F8: u32 = 0xffc5;
pub const F9: u32 = 0xffc6;
pub const F10: u32 = 0xffc7;
pub const DELETE: u32 = 0xffff;
pub const ISO_LEFT_TAB: u32 = 0xfe20;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Key {
    pub sym: u32,
    pub shift: bool,
    pub us: Option<char>,
}

impl Key {
    /// The character the layout gives. Caps Lock is undone: a letter is a capital only with Shift.
    pub fn typed(self) -> Option<char> {
        let c = match self.sym {
            0x20..=0x7e | 0xa0..=0xff => char::from_u32(self.sym)?,
            0x0100_0100..=0x0110_ffff => char::from_u32(self.sym - 0x0100_0000)?,
            _ => return None,
        };
        Some(match (c.is_ascii_alphabetic(), self.shift) {
            (true, true) => c.to_ascii_uppercase(),
            (true, false) => c.to_ascii_lowercase(),
            (false, _) => c,
        })
    }

    /// A capital that Caps Lock made.
    pub fn is_caps(self) -> bool {
        !self.shift && matches!(self.sym, 0x41..=0x5a)
    }

    /// What a US keyboard gives for the key, Shift applied, whether or not `us` has it already.
    pub fn at_us_position(self) -> Option<char> {
        const PLAIN: &str = "`1234567890-=[]\\;',./";
        const SHIFTED: &str = "~!@#$%^&*()_+{}|:\"<>?";
        let us = self.us?;
        if !self.shift {
            return Some(us);
        }
        Some(match PLAIN.find(us) {
            Some(at) => char::from(SHIFTED.as_bytes()[at]),
            None => us.to_ascii_uppercase(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(sym: u32, shift: bool, us: char) -> Key {
        Key {
            sym,
            shift,
            us: Some(us),
        }
    }

    #[test]
    fn caps_lock_is_undone() {
        assert_eq!(key('A' as u32, false, 'a').typed(), Some('a'));
        assert_eq!(key('a' as u32, true, 'a').typed(), Some('A'));
        assert!(key('A' as u32, false, 'a').is_caps());
        assert!(!key('A' as u32, true, 'a').is_caps());
    }

    #[test]
    fn characters_beyond_ascii_are_read_and_function_keys_are_none() {
        assert_eq!(key(0xe9, false, '2').typed(), Some('é'));
        assert_eq!(key(0x0100_3042, false, '3').typed(), Some('あ'));
        assert_eq!(key(RETURN, false, ' ').typed(), None);
    }

    #[test]
    fn shift_is_applied_to_a_position_once() {
        assert_eq!(key(0, true, '1').at_us_position(), Some('!'));
        assert_eq!(key(0, true, '!').at_us_position(), Some('!'));
        assert_eq!(key(0, true, 'q').at_us_position(), Some('Q'));
        assert_eq!(key(0, false, ';').at_us_position(), Some(';'));
    }
}
